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
