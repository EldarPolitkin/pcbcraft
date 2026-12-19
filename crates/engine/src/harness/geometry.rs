//! The harness layout as a tree: nodes (plugs, splices, breakouts) joined by segments of typed
//! length. A routed wire's length is the sum of its segments, and its cut length adds the slack
//! at both ends and the take-up of a twisted pair it is in.
use super::model::{End, GroupKind, Harness, Length, LengthSource, NodeAt, Um, Wire};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use uuid::Uuid;

/// Each node's neighbours, with the segment that joins them.
fn adjacency(harness: &Harness) -> BTreeMap<Uuid, Vec<(Uuid, Uuid)>> {
    let mut next: BTreeMap<Uuid, Vec<(Uuid, Uuid)>> = BTreeMap::new();
    for segment in &harness.segments {
        next.entry(segment.from).or_default().push((segment.to, segment.id));
        next.entry(segment.to).or_default().push((segment.from, segment.id));
    }
    next
}

/// The segments of the one path from node `from` to node `to`, in order: empty when they are the
/// same node, `None` when no segments join them.
pub(crate) fn tree_path(harness: &Harness, from: Uuid, to: Uuid) -> Option<Vec<Uuid>> {
    let next = adjacency(harness);
    let mut came: BTreeMap<Uuid, (Uuid, Uuid)> = BTreeMap::new();
    let mut queue = VecDeque::from([from]);
    while let Some(node) = queue.pop_front() {
        if node == to {
            let mut path = Vec::new();
            let mut at = to;
            while let Some((previous, segment)) = came.get(&at) {
                path.push(*segment);
                at = *previous;
            }
            path.reverse();
            return Some(path);
        }
        for (other, segment) in next.get(&node).into_iter().flatten() {
            if *other != from && !came.contains_key(other) {
                came.insert(*other, (node, *segment));
                queue.push_back(*other);
            }
        }
    }
    None
}

/// Whether a segment from `a` to `b` would close a loop: the same node, or nodes already joined.
pub(crate) fn closes_loop(harness: &Harness, a: Uuid, b: Uuid) -> bool {
    tree_path(harness, a, b).is_some()
}

/// The node a wire end sits at: the node at its plug or splice. `None` for an open end or an
/// item with no node.
pub(crate) fn end_node(harness: &Harness, end: &End) -> Option<Uuid> {
    let at = match end {
        End::Cavity { plug, .. } => NodeAt::Plug(*plug),
        End::Splice { splice } => NodeAt::Splice(*splice),
        End::Open => return None,
    };
    harness.nodes.iter().find(|node| node.at == Some(at)).map(|node| node.id)
}

/// Why a route is refused: its stable reason and a message.
pub(crate) type Refusal = (&'static str, String);

/// The far node of a walk over `segments` from `start`, or `None` when a segment does not
/// continue from the node before it.
fn walk_from(harness: &Harness, start: Uuid, segments: &[Uuid]) -> Option<Uuid> {
    segments.iter().try_fold(start, |at, id| {
        let segment = harness.segments.iter().find(|segment| segment.id == *id)?;
        match (segment.from == at, segment.to == at) {
            (true, _) => Some(segment.to),
            (_, true) => Some(segment.from),
            _ => None,
        }
    })
}

/// Order `segments` into a path from `wire`'s from-end node to its to-end node. The path may be
/// given from either end; an open end takes any node. Refuses with `harness.path_gap` when the
/// segments do not form one path and `harness.path_ends` when it misses a wire end.
pub(crate) fn route(harness: &Harness, wire: &Wire, segments: &[Uuid]) -> Result<Vec<Uuid>, Refusal> {
    let Some(first) = segments.first().and_then(|id| harness.segments.iter().find(|segment| segment.id == *id)) else {
        return Ok(Vec::new());
    };
    if (1..segments.len()).any(|index| segments[..index].contains(&segments[index])) {
        return Err(("harness.path_gap", format!("The path of {} uses a segment twice.", wire.designator)));
    }
    let ends = [&wire.from, &wire.to].map(|end| match end {
        End::Open => Ok(None),
        end => end_node(harness, end)
            .map(Some)
            .ok_or_else(|| ("harness.path_ends", format!("{} has no node; add a node at it first.", harness.end_text(end)))),
    });
    let [from, to] = ends;
    let (from, to) = (from?, to?);
    let fits = |node: Uuid, end: Option<Uuid>| end.is_none_or(|end| end == node);
    let mut walked = false;
    for start in [first.from, first.to] {
        let Some(finish) = walk_from(harness, start, segments) else { continue };
        walked = true;
        if fits(start, from) && fits(finish, to) {
            return Ok(segments.to_vec());
        }
        if fits(finish, from) && fits(start, to) {
            return Ok(segments.iter().rev().copied().collect());
        }
    }
    if !walked {
        return Err(("harness.path_gap", format!("The segments for {} do not join end to end.", wire.designator)));
    }
    Err(("harness.path_ends", format!("The path does not run from {} to {}.", harness.end_text(&wire.from), harness.end_text(&wire.to))))
}

/// The one tree path between `wire`'s end nodes, for a route with no segments given.
pub(crate) fn auto_route(harness: &Harness, wire: &Wire) -> Result<Vec<Uuid>, Refusal> {
    let node = |end: &End| {
        end_node(harness, end).ok_or_else(|| {
            ("harness.path_ends", format!("{} has no node; add a node at each wire end, or give the segments.", harness.end_text(end)))
        })
    };
    let (from, to) = (node(&wire.from)?, node(&wire.to)?);
    tree_path(harness, from, to)
        .ok_or_else(|| ("harness.path_gap", format!("No segments join {} and {}.", harness.end_text(&wire.from), harness.end_text(&wire.to))))
}

/// Set every routed wire's length to the sum of its segments' lengths and tolerances.
pub(crate) fn recompute(harness: &mut Harness) {
    let segments: BTreeMap<Uuid, Length> = harness.segments.iter().map(|segment| (segment.id, segment.length)).collect();
    for wire in harness.wires.iter_mut().filter(|wire| !wire.path.is_empty()) {
        let mut sum = Length { nominal_um: 0, plus_um: 0, minus_um: 0, source: LengthSource::Path };
        for length in wire.path.iter().filter_map(|id| segments.get(id)) {
            sum.nominal_um = sum.nominal_um.saturating_add(length.nominal_um);
            sum.plus_um = sum.plus_um.saturating_add(length.plus_um);
            sum.minus_um = sum.minus_um.saturating_add(length.minus_um);
        }
        wire.length = Some(sum);
    }
}

/// A wire's cut length: its nominal length, plus the slack at both ends, plus the take-up of each
/// twisted pair it is in (rounded to the micrometre). `None` when the wire has no length.
pub fn cut_um(harness: &Harness, wire: &Wire) -> Option<Um> {
    let nominal = wire.length?.nominal_um;
    let take_up: Um = harness
        .groups
        .iter()
        .filter(|group| group.members.contains(&wire.id))
        .filter_map(|group| match group.kind {
            GroupKind::Pair { take_up_permille, .. } => Some((nominal * Um::from(take_up_permille) + 500).div_euclid(1000)),
            _ => None,
        })
        .sum();
    Some(nominal.saturating_add(wire.slack_um[0]).saturating_add(wire.slack_um[1]).saturating_add(take_up))
}

/// The `lengths` rows of `harness.inspect`: each wire with a length, its nominal length and
/// tolerance, where the nominal comes from, and its cut length.
pub(crate) fn lengths(harness: &Harness) -> Value {
    let rows: Vec<Value> = harness
        .wires
        .iter()
        .filter_map(|wire| {
            let length = wire.length?;
            Some(json!({
                "wire": wire.designator,
                "nominal_um": length.nominal_um,
                "plus_um": length.plus_um,
                "minus_um": length.minus_um,
                "source": length.source,
                "cut_um": cut_um(harness, wire),
            }))
        })
        .collect();
    Value::Array(rows)
}

/// The diameter of a round bundle of items with outer diameters `diameters`, in whole
/// micrometres: `1.155 * sqrt(sum(d_i^2))` for two or more, the item itself for one, zero for none.
pub fn bundle_diameter(diameters: &[Um]) -> Um {
    match diameters {
        [] => 0,
        [one] => *one,
        many => {
            let squares: f64 = many.iter().map(|d| (*d as f64).powi(2)).sum();
            (1.155 * squares.sqrt()).round() as Um
        }
    }
}

/// The round items on `segment`: each routed wire's outer diameter, except that the members of a
/// multicore cable with a jacket count once, as the jacket. A wire with no outer diameter counts
/// with the estimate from its gauge. Also returns how many wires run on it.
fn segment_items(harness: &Harness, segment: Uuid) -> (Vec<Um>, usize) {
    let wires: Vec<&Wire> = harness.wires.iter().filter(|wire| wire.path.contains(&segment)).collect();
    let mut cables = std::collections::BTreeSet::new();
    let mut items = Vec::new();
    for wire in &wires {
        let jacket = harness.groups.iter().find_map(|group| match group.kind {
            GroupKind::Cable { jacket_od_um } if jacket_od_um > 0 && group.members.contains(&wire.id) => Some((group.id, jacket_od_um)),
            _ => None,
        });
        match jacket {
            Some((cable, od)) => {
                if cables.insert(cable) {
                    items.push(od);
                }
            }
            None => items.push(wire.od_um.unwrap_or_else(|| estimate_od_um(wire.gauge))),
        }
    }
    (items, wires.len())
}

/// The bare bundle diameter of segment `segment`: the routed wires on it, without coverings.
pub fn segment_bundle_um(harness: &Harness, segment: Uuid) -> Um {
    bundle_diameter(&segment_items(harness, segment).0)
}

/// How full a covering of inner diameter `inner_d_um` is around a bundle of diameter `bundle_um`:
/// the bundle area over the inner area, to three decimals. `None` when the inner diameter is unknown.
pub fn fill(bundle_um: Um, inner_d_um: Um) -> Option<f64> {
    (inner_d_um > 0).then(|| ((bundle_um as f64 / inner_d_um as f64).powi(2) * 1000.0).round() / 1000.0)
}

/// The `segments` rows of `harness.inspect`: each segment's name, wire count, bare bundle
/// diameter, dressed diameter (plus twice each covering's wall, as if they all stack), the drawn
/// widths of both on the layout in points, and each covering's kind and fill.
pub fn fit(harness: &Harness) -> Value {
    let rows: Vec<Value> = harness
        .segments
        .iter()
        .map(|segment| {
            let (items, wires) = segment_items(harness, segment.id);
            let bundle = bundle_diameter(&items);
            let walls: Um = segment.coverings.iter().map(|covering| covering.wall_um.saturating_mul(2)).sum();
            let dressed = bundle.saturating_add(walls);
            let coverings: Vec<Value> = segment
                .coverings
                .iter()
                .map(|covering| {
                    json!({
                        "id": covering.id,
                        "kind": covering.kind,
                        "description": covering.item.description,
                        "start_um": covering.start_um,
                        "end_um": covering.end_um,
                        "inner_d_um": covering.inner_d_um,
                        "fill": fill(bundle, covering.inner_d_um),
                    })
                })
                .collect();
            json!({
                "segment": harness.segment_name(segment),
                "id": segment.id,
                "wires": wires,
                "bundle_um": bundle,
                "dressed_um": dressed,
                "bare_pt": drawn_width_pt(bundle),
                "drawn_pt": drawn_width_pt(dressed),
                "coverings": coverings,
            })
        })
        .collect();
    Value::Array(rows)
}

/// The outer diameter of a thin-wall stranded wire of `gauge`, in micrometres: a stranded
/// conductor 1.2 times the solid diameter, plus a wall of 0.3 mm up to 0.75 mm², 0.4 mm up to
/// 2.5 mm², 0.5 mm up to 6 mm², else 0.7 mm.
pub fn estimate_od_um(gauge: super::model::Gauge) -> Um {
    use std::f64::consts::PI;
    let area_mm2 = match gauge {
        super::model::Gauge::Awg(awg) => {
            let solid_mm = 0.127 * 92f64.powf((36.0 - f64::from(awg)) / 39.0);
            PI / 4.0 * solid_mm * solid_mm
        }
        super::model::Gauge::Mm2Milli(milli) => f64::from(milli) / 1000.0,
    };
    let conductor_mm = 1.2 * (4.0 * area_mm2 / PI).sqrt();
    let wall_mm = match area_mm2 {
        area if area <= 0.75 => 0.3,
        area if area <= 2.5 => 0.4,
        area if area <= 6.0 => 0.5,
        _ => 0.7,
    };
    ((conductor_mm + 2.0 * wall_mm) * 1000.0).round() as Um
}

/// Layout points per millimetre of bundle diameter.
const POINTS_PER_MM: f32 = 4.0;
/// The thinnest and the thickest a bundle is drawn, in points.
const DRAWN_MIN: f32 = 3.0;
const DRAWN_MAX: f32 = 30.0;

/// The drawn width on the layout of a bundle `diameter_um` across, in points: 4 points per
/// millimetre, clamped to 3-30 points so a thin branch stays visible and a trunk stays in bounds.
pub fn drawn_width_pt(diameter_um: Um) -> f32 {
    (diameter_um.max(0) as f32 / 1000.0 * POINTS_PER_MM).clamp(DRAWN_MIN, DRAWN_MAX)
}

/// Tidy bend points so a drawn line from `from` to `to` runs in horizontal and vertical pieces:
/// with no bend points a step at the middle x, else a corner after each bend point, with points
/// on a straight run dropped. Returns the new bend points, without the two ends.
pub fn orthogonal(from: [Um; 2], to: [Um; 2], waypoints: &[[Um; 2]]) -> Vec<[Um; 2]> {
    let mut stops = vec![from];
    if waypoints.is_empty() {
        let middle = from[0] + (to[0] - from[0]) / 2;
        stops.extend([[middle, from[1]], [middle, to[1]]]);
    } else {
        for point in waypoints.iter().chain([&to]) {
            let last = stops.last().copied().unwrap_or(from);
            stops.push([point[0], last[1]]);
            stops.push(*point);
        }
    }
    stops.push(to);
    let mut tidy: Vec<[Um; 2]> = Vec::new();
    for point in stops {
        if tidy.last() == Some(&point) {
            continue;
        }
        if let [.., a, b] = tidy[..]
            && ((a[0] == b[0] && b[0] == point[0]) || (a[1] == b[1] && b[1] == point[1]))
        {
            tidy.pop();
        }
        tidy.push(point);
    }
    if tidy.len() < 2 {
        return Vec::new();
    }
    tidy[1..tidy.len() - 1].to_vec()
}

/// Pack circles of `diameters` into a round bundle: the largest at the middle, then each next
/// (largest first) touching two placed circles as close to the middle as it fits. Returns each
/// circle's centre (in the order given) about the bundle centre, and the bundle diameter, in
/// micrometres. Seven equal circles give the hexagon, three diameters across.
/// shortcut: greedy, O(n^4), and centred on the centres' mean rather than the smallest enclosing
/// circle; a lopsided pack of mixed sizes reads a little large. Fine up to some 100 wires.
pub fn pack_circles(diameters: &[Um]) -> (Vec<[Um; 2]>, Um) {
    let mut order: Vec<usize> = (0..diameters.len()).collect();
    order.sort_by_key(|index| std::cmp::Reverse(diameters[*index]));
    let radius = |index: usize| diameters[index].max(0) as f64 / 2.0;
    let mut placed: Vec<(usize, f64, f64)> = Vec::new();
    for &index in &order {
        let r = radius(index);
        let spot = match placed.as_slice() {
            [] => (0.0, 0.0),
            [(first, x, y)] => (x + radius(*first) + r, *y),
            _ => {
                let free = |x: f64, y: f64| placed.iter().all(|(other, ox, oy)| (x - ox).hypot(y - oy) >= radius(*other) + r - 1e-6);
                let mut best: Option<(f64, f64)> = None;
                for (i, (a, ax, ay)) in placed.iter().enumerate() {
                    for (b, bx, by) in &placed[i + 1..] {
                        // Both points at distance ra + r from a and rb + r from b.
                        let (da, db) = (radius(*a) + r, radius(*b) + r);
                        let (dx, dy) = (bx - ax, by - ay);
                        let d = dx.hypot(dy);
                        if d <= 0.0 || d > da + db || d < (da - db).abs() {
                            continue;
                        }
                        let along = (da * da - db * db + d * d) / (2.0 * d);
                        let across = (da * da - along * along).max(0.0).sqrt();
                        let (mx, my) = (ax + dx * along / d, ay + dy * along / d);
                        for sign in [1.0, -1.0] {
                            let (x, y) = (mx - sign * dy * across / d, my + sign * dx * across / d);
                            if free(x, y) && best.is_none_or(|(bx, by)| x.hypot(y) < bx.hypot(by) - 1e-6) {
                                best = Some((x, y));
                            }
                        }
                    }
                }
                // No gap between two circles fits it: put it outside everything on the right.
                best.unwrap_or_else(|| (placed.iter().map(|(other, x, _)| x + radius(*other)).fold(0.0, f64::max) + r, 0.0))
            }
        };
        placed.push((index, spot.0, spot.1));
    }
    if placed.is_empty() {
        return (Vec::new(), 0);
    }
    let count = placed.len() as f64;
    let (cx, cy) = (placed.iter().map(|p| p.1).sum::<f64>() / count, placed.iter().map(|p| p.2).sum::<f64>() / count);
    let outer = placed.iter().map(|(index, x, y)| (x - cx).hypot(y - cy) + radius(*index)).fold(0.0, f64::max);
    let mut centres = vec![[0, 0]; diameters.len()];
    for (index, x, y) in placed {
        centres[index] = [(x - cx).round() as Um, (y - cy).round() as Um];
    }
    (centres, (2.0 * outer).round() as Um)
}

/// The conductor diameter of `gauge` in micrometres, from its cross-section.
pub fn conductor_um(gauge: super::model::Gauge) -> Um {
    let area_mm2 = super::check::cross_section_milli(gauge) as f64 / 1000.0;
    ((4.0 * area_mm2 / std::f64::consts::PI).sqrt() * 1000.0).round() as Um
}

/// The `harness.cross_section` reply for `segment`: each routed wire as a circle (colour, stripe,
/// outer and conductor diameter, centre), the packed diameter, the bundle estimate, the wire
/// count, and each covering's fill (with its MPN and the fill `limits`) and each clip's range
/// with `ok` from the dress check limits.
pub fn cross_section(harness: &Harness, segment: &super::model::Segment) -> Value {
    let wires: Vec<&Wire> = harness.wires.iter().filter(|wire| wire.path.contains(&segment.id)).collect();
    let diameters: Vec<Um> = wires.iter().map(|wire| wire.od_um.unwrap_or_else(|| estimate_od_um(wire.gauge))).collect();
    let (centres, diameter) = pack_circles(&diameters);
    let bundle = segment_bundle_um(harness, segment.id);
    let circles: Vec<Value> = wires
        .iter()
        .zip(&diameters)
        .zip(&centres)
        .map(|((wire, od), at)| {
            json!({"id":wire.id,"designator":wire.designator,"color":wire.color,"stripe":wire.stripe,"od_um":od,"conductor_um":conductor_um(wire.gauge),"at_um":at})
        })
        .collect();
    let coverings: Vec<Value> = segment
        .coverings
        .iter()
        .map(|covering| {
            let fill = fill(bundle, covering.inner_d_um).filter(|_| bundle > 0);
            let ok = fill.map(|ratio| (super::check::FILL_MIN..=super::check::FILL_MAX).contains(&ratio));
            json!({"id":covering.id,"kind":covering.kind,"description":covering.item.description,"mpn":covering.item.mpn,"inner_d_um":covering.inner_d_um,"fill":fill,"limits":[super::check::FILL_MIN,super::check::FILL_MAX],"ok":ok})
        })
        .collect();
    let clips: Vec<Value> = harness
        .clips
        .iter()
        .filter(|clip| clip.segment == segment.id)
        .map(|clip| {
            let [low, high] = clip.bundle_range_um;
            let ok = (low != 0 || high != 0).then_some((low..=high).contains(&bundle));
            json!({"id":clip.id,"designator":clip.designator,"range_um":clip.bundle_range_um,"ok":ok})
        })
        .collect();
    json!({"segment":harness.segment_name(segment),"id":segment.id,"count":wires.len(),"diameter_um":diameter,"bundle_um":bundle,"wires":circles,"coverings":coverings,"clips":clips})
}

#[cfg(test)]
mod tests {
    use super::orthogonal;

    #[test]
    fn orthogonal_steps_at_the_middle_with_no_bend_points() {
        assert_eq!(orthogonal([0, 0], [100, 50], &[]), [[50, 0], [50, 50]]);
        assert!(orthogonal([0, 0], [100, 0], &[]).is_empty(), "already straight");
    }

    #[test]
    fn orthogonal_adds_corners_and_drops_straight_runs() {
        assert_eq!(orthogonal([0, 0], [100, 100], &[[40, 30]]), [[40, 0], [40, 30], [100, 30]]);
        assert_eq!(orthogonal([0, 0], [100, 0], &[[50, 0]]), Vec::<[i64; 2]>::new());
    }
}
