//! Direct drawing edits, Batch 16: split a segment with a branch point and merge it back, merge
//! two wires through their splice, move a cavity's wires, set bend points, and route wires on a
//! newly drawn segment.
use super::{
    commands::MAX_WAYPOINTS,
    edit::{check_free, check_node_name, endpoint, point, refuse, um},
    geometry,
    model::{End, Harness, LabelOn, Length, LengthSource, MAX_ITEMS, Node, Segment, Um, Wire, next_designator},
};
use crate::CommandError;
use serde_json::Value;
use std::collections::BTreeSet;
use uuid::Uuid;

/// `part` of `whole`, rounded to the micrometre: the share of a tolerance that a split part keeps.
fn share(value: Um, part: Um, whole: Um) -> Um {
    if whole <= 0 {
        return 0;
    }
    let scaled = (i128::from(value) * i128::from(part) * 2 + i128::from(whole)) / (i128::from(whole) * 2);
    Um::try_from(scaled).unwrap_or(value)
}

/// The drawn polyline of a segment: its first node, its bend points, its last node.
fn polyline(harness: &Harness, segment: &Segment) -> Vec<[Um; 2]> {
    let position = |id: Uuid| harness.nodes.iter().find(|node| node.id == id).map_or([0, 0], |node| node.position);
    let mut points = vec![position(segment.from)];
    points.extend_from_slice(&segment.waypoints);
    points.push(position(segment.to));
    points
}

/// The drawn length of `segment` on the layout, through its bend points, in micrometres.
pub fn drawn_um(harness: &Harness, segment: &Segment) -> Um {
    let points = polyline(harness, segment);
    points.windows(2).map(|pair| ((pair[1][0] - pair[0][0]) as f64).hypot((pair[1][1] - pair[0][1]) as f64)).sum::<f64>().round() as Um
}

/// Whether a segment is drawn off scale on the layout: its drawn length strays from its nominal
/// length by more than 10 %, or by more than its tolerance when that is wider.
pub fn off_scale(harness: &Harness, segment: &Segment) -> bool {
    let nominal = segment.length.nominal_um;
    let slack = (nominal / 10).max(segment.length.plus_um.max(segment.length.minus_um));
    nominal > 0 && (drawn_um(harness, segment) - nominal).abs() > slack
}

/// The point at `fraction` (0 to 1) of a polyline's drawn length, and the index of the piece it
/// falls on (the bend points before it are `points[1..=index]`).
fn along(points: &[[Um; 2]], fraction: f64) -> ([Um; 2], usize) {
    let pieces: Vec<f64> = points.windows(2).map(|pair| ((pair[1][0] - pair[0][0]) as f64).hypot((pair[1][1] - pair[0][1]) as f64)).collect();
    let total: f64 = pieces.iter().sum();
    let mut left = fraction * total;
    for (index, (pair, length)) in points.windows(2).zip(&pieces).enumerate() {
        if left <= *length || index + 1 == pieces.len() {
            let t = if *length > 0.0 { (left / length).clamp(0.0, 1.0) } else { 0.0 };
            let at = |axis: usize| (pair[0][axis] as f64 + (pair[1][axis] - pair[0][axis]) as f64 * t).round() as Um;
            return ([at(0), at(1)], index);
        }
        left -= length;
    }
    (points.first().copied().unwrap_or([0, 0]), 0)
}

/// Whether a wire's walk enters `segment` at its `from` node: by the segment before it in the
/// path, by the segment after it, or by the wire's own from-end node.
fn enters_at_from(harness: &Harness, wire: &Wire, index: usize, segment: &Segment) -> bool {
    let find = |id: &Uuid| harness.segments.iter().find(|item| item.id == *id);
    if let Some(before) = index.checked_sub(1).and_then(|before| wire.path.get(before)).and_then(find) {
        return before.from == segment.from || before.to == segment.from;
    }
    if let Some(after) = wire.path.get(index + 1).and_then(find) {
        return after.from == segment.to || after.to == segment.to;
    }
    geometry::end_node(harness, &wire.to) != Some(segment.from)
}

/// The harness after `harness.split_segment`: a new node at `at_um` along the segment splits it
/// in two. The first part keeps the segment's ID; tolerances split in proportion so a merge sums
/// back exactly; coverings, clips and labels stay where they are; routed wires run on both parts.
pub(super) fn split_segment(harness: &Harness, params: &Value) -> Result<Harness, CommandError> {
    let reference = params["segment"].as_str().unwrap_or_default();
    let segment = harness.segment(reference).ok_or_else(|| refuse("harness.unknown_item", format!("No segment {reference} in this harness.")))?;
    let at = um("at_um", &params["at_um"])?;
    let whole = segment.length.nominal_um;
    if at <= 0 || at >= whole {
        return Err(refuse("harness.range_outside_segment", format!("Split strictly inside the segment: 0 < at_um < {whole}.")));
    }
    if harness.nodes.len() >= MAX_ITEMS || harness.segments.len() >= MAX_ITEMS {
        return Err(CommandError::CapExceeded(format!("A harness keeps at most {MAX_ITEMS} nodes and segments.")));
    }
    let name = match params["name"].as_str().map(str::trim) {
        Some(name) if !name.is_empty() => name.to_owned(),
        _ => next_designator("N", harness.nodes.iter().map(|node| node.name.as_str()).chain(harness.designators())),
    };
    check_node_name(harness, &name, None)?;
    let points = polyline(harness, segment);
    let (on_drawing, piece) = along(&points, at as f64 / whole as f64);
    let position = if params["position"].is_null() { on_drawing } else { point(&params["position"])? };
    let (node, second) = (crate::fresh_id()?, crate::fresh_id()?);
    let half = |nominal: Um, plus: Um, minus: Um| Length { nominal_um: nominal, plus_um: plus, minus_um: minus, source: segment.length.source };
    let (plus, minus) = (share(segment.length.plus_um, at, whole), share(segment.length.minus_um, at, whole));
    let mut first_part = Segment {
        id: segment.id,
        from: segment.from,
        to: node,
        length: half(at, plus, minus),
        coverings: Vec::new(),
        waypoints: points[1..=piece].to_vec(),
    };
    let mut second_part = Segment {
        id: second,
        from: node,
        to: segment.to,
        length: half(whole - at, segment.length.plus_um - plus, segment.length.minus_um - minus),
        coverings: Vec::new(),
        waypoints: points[piece + 1..points.len() - 1].to_vec(),
    };
    for covering in &segment.coverings {
        if covering.start_um < at {
            first_part.coverings.push(super::model::Covering { end_um: covering.end_um.min(at), ..covering.clone() });
        }
        if covering.end_um > at {
            let id = if covering.start_um < at { crate::fresh_id()? } else { covering.id };
            let (start_um, end_um) = ((covering.start_um - at).max(0), covering.end_um - at);
            second_part.coverings.push(super::model::Covering { id, start_um, end_um, ..covering.clone() });
        }
    }
    let mut next = harness.clone();
    next.nodes.push(Node { id: node, name, position, at: None });
    for clip in next.clips.iter_mut().filter(|clip| clip.segment == segment.id && clip.at_um > at) {
        (clip.segment, clip.at_um) = (second, clip.at_um - at);
    }
    for label in &mut next.labels {
        if let LabelOn::Segment(id, offset) = label.on
            && id == segment.id
            && offset > at
        {
            label.on = LabelOn::Segment(second, offset - at);
        }
    }
    for wire in &mut next.wires {
        if let Some(index) = wire.path.iter().position(|id| *id == segment.id) {
            let parts = if enters_at_from(harness, wire, index, segment) { [segment.id, second] } else { [second, segment.id] };
            wire.path.splice(index..=index, parts);
        }
    }
    next.segments.retain(|item| item.id != segment.id);
    next.segments.extend([first_part, second_part]);
    Ok(next)
}

/// Clear a wire's route and keep its last length as a typed one.
fn unroute(wire: &mut Wire) {
    wire.path.clear();
    if let Some(length) = wire.length.as_mut() {
        length.source = LengthSource::Typed;
    }
}

/// The harness after `harness.move_connections`: every wire end on the `from` cavity moves to
/// the `to` cavity. A routed wire whose path no longer joins its ends is unrouted.
pub(super) fn move_connections(harness: &Harness, params: &Value) -> Result<Harness, CommandError> {
    let from = endpoint(harness, params["from"].as_str().unwrap_or_default())?;
    let to = endpoint(harness, params["to"].as_str().unwrap_or_default())?;
    if !matches!(from, End::Cavity { .. }) || !matches!(to, End::Cavity { .. }) {
        return Err(CommandError::InvalidParams("`from` and `to` must both be plug cavities, such as X1:6.".into()));
    }
    if from == to {
        return Ok(harness.clone());
    }
    check_free(harness, &to, None)?;
    let mut next = harness.clone();
    for wire in &mut next.wires {
        for end in [&mut wire.from, &mut wire.to] {
            if *end == from {
                *end = to.clone();
            }
        }
    }
    let unfit: Vec<Uuid> =
        next.wires.iter().filter(|wire| !wire.path.is_empty() && geometry::route(&next, wire, &wire.path).is_err()).map(|wire| wire.id).collect();
    for wire in next.wires.iter_mut().filter(|wire| unfit.contains(&wire.id)) {
        unroute(wire);
    }
    Ok(next)
}

/// The harness after `harness.set_waypoints`: the bend points of a wire or a segment replaced.
pub(super) fn set_waypoints(harness: &Harness, params: &Value) -> Result<Harness, CommandError> {
    let reference = params["item"].as_str().unwrap_or_default();
    let list = params["points"].as_array().ok_or_else(|| CommandError::InvalidParams("`points` must be a list of [x, y].".into()))?;
    if list.len() > MAX_WAYPOINTS {
        return Err(CommandError::CapExceeded(format!("A wire or segment keeps at most {MAX_WAYPOINTS} bend points.")));
    }
    let points = list.iter().map(point).collect::<Result<Vec<_>, _>>()?;
    let mut next = harness.clone();
    if let Some(wire) = harness.wire(reference) {
        if let Some(slot) = next.wires.iter_mut().find(|item| item.id == wire.id) {
            slot.waypoints = points;
        }
    } else if let Some(segment) = harness.segment(reference) {
        if let Some(slot) = next.segments.iter_mut().find(|item| item.id == segment.id) {
            slot.waypoints = points;
        }
    } else {
        return Err(refuse("harness.unknown_item", format!("No wire or segment {reference} in this harness.")));
    }
    Ok(next)
}

/// The harness after `harness.fit_segment`: the nodes on the segment's far (`to`) side, found
/// without crossing back through its near node, move along its last drawn piece with the bend
/// points of the segments among them, so the segment is drawn at its nominal length. Bend points
/// that leave the last piece no room are dropped. Already at its length: unchanged.
pub(super) fn fit_segment(harness: &Harness, params: &Value) -> Result<Harness, CommandError> {
    let reference = params["segment"].as_str().unwrap_or_default();
    let segment =
        harness.segment(reference).ok_or_else(|| refuse("harness.unknown_item", format!("No segment {reference} in this harness.")))?.clone();
    let target = segment.length.nominal_um as f64;
    if (drawn_um(harness, &segment) as f64 - target).abs() <= 1.0 || target <= 0.0 {
        return Ok(harness.clone());
    }
    let piece = |a: [Um; 2], b: [Um; 2]| ((b[0] - a[0]) as f64).hypot((b[1] - a[1]) as f64);
    let mut fitted = segment.clone();
    let mut points = polyline(harness, &fitted);
    let mut before: f64 = points.windows(2).rev().skip(1).map(|pair| piece(pair[0], pair[1])).sum();
    if before >= target {
        fitted.waypoints.clear();
        points = polyline(harness, &fitted);
        before = 0.0;
    }
    let [start, end] = [points[points.len() - 2], points[points.len() - 1]];
    let length = piece(start, end);
    let unit = if length > 0.0 { [(end[0] - start[0]) as f64 / length, (end[1] - start[1]) as f64 / length] } else { [1.0, 0.0] };
    let reach = target - before;
    let goal = [start[0] as f64 + unit[0] * reach, start[1] as f64 + unit[1] * reach];
    let delta = [goal[0].round() as Um - end[0], goal[1].round() as Um - end[1]];
    let mut far = BTreeSet::from([segment.to]);
    let mut queue = vec![segment.to];
    while let Some(id) = queue.pop() {
        for other in harness.segments.iter().filter(|item| item.id != segment.id) {
            for (here, next) in [(other.from, other.to), (other.to, other.from)] {
                if here == id && next != segment.from && far.insert(next) {
                    queue.push(next);
                }
            }
        }
    }
    let mut next = harness.clone();
    for node in next.nodes.iter_mut().filter(|node| far.contains(&node.id)) {
        node.position = [node.position[0] + delta[0], node.position[1] + delta[1]];
    }
    for item in next.segments.iter_mut() {
        if item.id == segment.id {
            item.waypoints = fitted.waypoints.clone();
        } else if far.contains(&item.from) && far.contains(&item.to) {
            item.waypoints.iter_mut().for_each(|point| *point = [point[0] + delta[0], point[1] + delta[1]]);
        }
    }
    Ok(next)
}

/// After `harness.add_segment` with `route`: route on its tree path every unrouted wire whose
/// path now runs over `segment`.
pub(super) fn route_over(harness: &mut Harness, segment: Uuid) {
    let routes: Vec<(Uuid, Vec<Uuid>)> = harness
        .wires
        .iter()
        .filter(|wire| wire.path.is_empty())
        .filter_map(|wire| geometry::auto_route(harness, wire).ok().filter(|path| path.contains(&segment)).map(|path| (wire.id, path)))
        .collect();
    for (id, path) in routes {
        if let Some(wire) = harness.wires.iter_mut().find(|wire| wire.id == id) {
            wire.path = path;
        }
    }
}

/// The sum of two optional lengths, typed; `None` only when both are.
fn sum(a: Option<Length>, b: Option<Length>) -> Option<Length> {
    match (a, b) {
        (Some(a), Some(b)) => Some(Length {
            nominal_um: a.nominal_um.saturating_add(b.nominal_um),
            plus_um: a.plus_um.saturating_add(b.plus_um),
            minus_um: a.minus_um.saturating_add(b.minus_um),
            source: LengthSource::Typed,
        }),
        (one, None) | (None, one) => one.map(|length| Length { source: LengthSource::Typed, ..length }),
    }
}

/// Merge the two wires through each splice in `items` that joins exactly two wires not deleted
/// with it: the first wire takes the second's far end and the summed length, and the second wire
/// goes. The splice then holds no wire and is deleted as usual.
pub(super) fn merge_splices(harness: &mut Harness, items: &BTreeSet<Uuid>) {
    let splices: Vec<Uuid> = harness.splices.iter().map(|splice| splice.id).filter(|id| items.contains(id)).collect();
    for splice in splices {
        let at = End::Splice { splice };
        let wires: Vec<Uuid> =
            harness.wires.iter().filter(|wire| !items.contains(&wire.id) && (wire.from == at || wire.to == at)).map(|wire| wire.id).collect();
        let [keep, gone] = wires[..] else { continue };
        let Some(other) = harness.wires.iter().find(|wire| wire.id == gone).cloned() else { continue };
        // The far end of the removed wire, and its path walked from the splice outwards.
        let (far, mut tail) =
            if other.from == at { (other.to.clone(), other.path.clone()) } else { (other.from.clone(), other.path.iter().rev().copied().collect()) };
        let Some(wire) = harness.wires.iter_mut().find(|wire| wire.id == keep) else { continue };
        let both_routed = !wire.path.is_empty() && !tail.is_empty();
        let mut path = std::mem::take(&mut wire.path);
        if wire.to == at {
            wire.to = far;
            path.append(&mut tail);
        } else {
            wire.from = far;
            tail.reverse();
            tail.append(&mut path);
            path = tail;
        }
        wire.length = sum(wire.length, other.length);
        let merged = wire.clone();
        harness.wires.retain(|wire| wire.id != gone);
        // The joined path stands only when both halves were routed and it still joins the ends.
        let routed = if both_routed { geometry::route(harness, &merged, &path).ok() } else { None };
        if let Some((wire, path)) = harness.wires.iter_mut().find(|wire| wire.id == keep).zip(routed) {
            wire.path = path;
        }
    }
}

/// Delete `nodes` and `segments` from the layout. A node with exactly two segments, neither one
/// deleted, merges them into one segment of the summed length and tolerance that keeps the
/// first one's ID, the dress on both and the node's position as a bend point. Any other node
/// goes with its segments. Wires routed over a deleted segment, or ending on a deleted node, are
/// unrouted.
pub(super) fn delete_layout(harness: &mut Harness, nodes: &BTreeSet<Uuid>, segments: &BTreeSet<Uuid>) {
    let mut gone: BTreeSet<Uuid> = segments.clone();
    for node in nodes {
        let attached: Vec<Uuid> =
            harness.segments.iter().filter(|s| (s.from == *node || s.to == *node) && !gone.contains(&s.id)).map(|s| s.id).collect();
        let degree = harness.segments.iter().filter(|s| s.from == *node || s.to == *node).count();
        match attached[..] {
            [first, second] if degree == 2 => merge_at(harness, *node, first, second),
            _ => gone.extend(attached),
        }
    }
    for wire in harness.wires.iter_mut().filter(|wire| wire.path.iter().any(|id| gone.contains(id))) {
        unroute(wire);
    }
    harness.segments.retain(|segment| !gone.contains(&segment.id));
    harness.clips.retain(|clip| !gone.contains(&clip.segment));
    harness.labels.retain(|label| !matches!(label.on, LabelOn::Segment(id, _) if gone.contains(&id)));
    harness.nodes.retain(|node| !nodes.contains(&node.id));
    for splice in &mut harness.splices {
        splice.node.take_if(|node| nodes.contains(node));
    }
}

/// Merge segments `first` and `second`, which meet at `node`, into `first` running from the far
/// node of `first` to the far node of `second`.
fn merge_at(harness: &mut Harness, node: Uuid, first: Uuid, second: Uuid) {
    let find = |id: Uuid| harness.segments.iter().find(|segment| segment.id == id).cloned();
    let (Some(a), Some(b)) = (find(first), find(second)) else { return };
    let position = harness.nodes.iter().find(|item| item.id == node).map_or([0, 0], |item| item.position);
    let (a_len, b_len) = (a.length.nominal_um, b.length.nominal_um);
    // Distances along `a` measured from its far node, along `b` from the node.
    let a_forward = a.to == node;
    let b_forward = b.from == node;
    let on_a = |x: Um| if a_forward { x } else { a_len - x };
    let on_b = |x: Um| a_len + if b_forward { x } else { b_len - x };
    let mut merged = Segment {
        id: a.id,
        from: if a_forward { a.from } else { a.to },
        to: if b_forward { b.to } else { b.from },
        length: Length {
            nominal_um: a_len.saturating_add(b_len),
            plus_um: a.length.plus_um.saturating_add(b.length.plus_um),
            minus_um: a.length.minus_um.saturating_add(b.length.minus_um),
            source: a.length.source,
        },
        coverings: Vec::new(),
        waypoints: Vec::new(),
    };
    let mut a_points = a.waypoints.clone();
    if !a_forward {
        a_points.reverse();
    }
    let mut b_points = b.waypoints.clone();
    if !b_forward {
        b_points.reverse();
    }
    merged.waypoints = a_points.into_iter().chain([position]).chain(b_points).collect();
    for covering in &a.coverings {
        let (start, end) = (on_a(covering.start_um), on_a(covering.end_um));
        merged.coverings.push(super::model::Covering { start_um: start.min(end), end_um: start.max(end), ..covering.clone() });
    }
    for covering in &b.coverings {
        let (start, end) = (on_b(covering.start_um), on_b(covering.end_um));
        merged.coverings.push(super::model::Covering { start_um: start.min(end), end_um: start.max(end), ..covering.clone() });
    }
    for clip in &mut harness.clips {
        if clip.segment == a.id {
            clip.at_um = on_a(clip.at_um);
        } else if clip.segment == b.id {
            (clip.segment, clip.at_um) = (a.id, on_b(clip.at_um));
        }
    }
    for label in &mut harness.labels {
        match label.on {
            LabelOn::Segment(id, x) if id == a.id => label.on = LabelOn::Segment(a.id, on_a(x)),
            LabelOn::Segment(id, x) if id == b.id => label.on = LabelOn::Segment(a.id, on_b(x)),
            _ => {}
        }
    }
    for wire in &mut harness.wires {
        let (has_a, has_b) = (wire.path.contains(&a.id), wire.path.contains(&b.id));
        if has_a && has_b {
            wire.path.retain(|id| *id != b.id);
        } else if has_a || has_b {
            unroute(wire);
        }
    }
    harness.segments.retain(|segment| segment.id != b.id);
    if let Some(slot) = harness.segments.iter_mut().find(|segment| segment.id == a.id) {
        *slot = merged;
    }
}
