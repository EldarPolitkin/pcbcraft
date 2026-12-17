//! `harness.follow_signal`: walk a signal from a board net, a cavity or a wire through the harness and
//! across its mated boards: net -> mated pad -> cavity -> wires and splices -> far cavity -> its
//! pad and net, then on to every other mated pad of that net. The walk is depth first, so a
//! straight path reads in order, and each hop names the hop it came from, so a splice's branches
//! stay apart.
use super::{
    edit::{Header, endpoint, refuse},
    model::{End, Harness},
};
use crate::{CommandError, Project};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use uuid::Uuid;

/// One stop of the walk.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Stop {
    Net(String),
    /// A board pad: the footprint placement ID and the pad number.
    Pad(String, String),
    Cavity(Uuid, String),
    Wire(Uuid),
    Splice(Uuid),
}

/// One mated cavity: the plug and cavity, and the board pad it meets with that pad's net (empty for none).
struct Mated {
    plug: Uuid,
    cavity: String,
    footprint: String,
    reference: String,
    pad: String,
    net: String,
}

/// Every mated cavity of `harness` whose footprint is still on the board, in plug then pin-map order.
fn mated(project: &Project, harness: &Harness) -> Vec<Mated> {
    let mut found = Vec::new();
    for plug in &harness.plugs {
        let Some(mate) = &plug.mates else { continue };
        let Some(view) = project.board_view(mate.board).and_then(|board| board.footprint(&mate.footprint)) else { continue };
        let header = Header::of(view);
        for (cavity, pad) in &mate.pin_map {
            if let Some((_, net)) = header.pads.iter().find(|(number, _)| number == pad) {
                let (footprint, reference) = (header.id.clone(), header.reference.clone());
                found.push(Mated { plug: plug.id, cavity: cavity.clone(), footprint, reference, pad: pad.clone(), net: net.clone() });
            }
        }
    }
    found
}

/// The stops one step away from `stop`, in a stable order: a pad's net before its cavities, a
/// cavity's pad before its wires, a wire's `from` end before its `to` end.
fn next(harness: &Harness, mated: &[Mated], stop: &Stop) -> Vec<Stop> {
    let ends = |end: &End| match end {
        End::Cavity { plug, cavity } => Some(Stop::Cavity(*plug, cavity.clone())),
        End::Splice { splice } => Some(Stop::Splice(*splice)),
        End::Open => None,
    };
    match stop {
        Stop::Net(net) => mated.iter().filter(|item| item.net == *net).map(|item| Stop::Pad(item.footprint.clone(), item.pad.clone())).collect(),
        Stop::Pad(footprint, pad) => {
            let on_pad: Vec<_> = mated.iter().filter(|item| item.footprint == *footprint && item.pad == *pad).collect();
            let net = on_pad.first().filter(|item| !item.net.is_empty()).map(|item| Stop::Net(item.net.clone()));
            net.into_iter().chain(on_pad.iter().map(|item| Stop::Cavity(item.plug, item.cavity.clone()))).collect()
        }
        Stop::Cavity(plug, cavity) => {
            let pad = mated
                .iter()
                .find(|item| item.plug == *plug && item.cavity == *cavity)
                .map(|item| Stop::Pad(item.footprint.clone(), item.pad.clone()));
            let on = |end: &End| matches!(end, End::Cavity { plug: p, cavity: c } if p == plug && c == cavity);
            pad.into_iter().chain(harness.wires.iter().filter(|wire| on(&wire.from) || on(&wire.to)).map(|wire| Stop::Wire(wire.id))).collect()
        }
        Stop::Wire(id) => harness.wires.iter().filter(|wire| wire.id == *id).flat_map(|wire| [ends(&wire.from), ends(&wire.to)]).flatten().collect(),
        Stop::Splice(splice) => {
            let on = |end: &End| matches!(end, End::Splice { splice: s } if s == splice);
            harness.wires.iter().filter(|wire| on(&wire.from) || on(&wire.to)).map(|wire| Stop::Wire(wire.id)).collect()
        }
    }
}

/// The reply object of one hop: its kind, designator, ID (a UUID, `footprint-N:pad` for a pad,
/// null for a net) and the index of the hop it came from.
fn hop(harness: &Harness, mated: &[Mated], stop: &Stop, parent: Option<usize>) -> Value {
    let (kind, designator, id) = match stop {
        Stop::Net(net) => ("net", net.clone(), Value::Null),
        Stop::Pad(footprint, pad) => {
            let reference = mated.iter().find(|item| item.footprint == *footprint).map_or(footprint.as_str(), |item| item.reference.as_str());
            ("pad", format!("{reference}:{pad}"), json!(format!("{footprint}:{pad}")))
        }
        Stop::Cavity(plug, cavity) => ("cavity", harness.end_text(&End::Cavity { plug: *plug, cavity: cavity.clone() }), json!(plug)),
        Stop::Wire(id) => {
            ("wire", harness.wires.iter().find(|wire| wire.id == *id).map_or_else(String::new, |wire| wire.designator.clone()), json!(id))
        }
        Stop::Splice(id) => ("splice", harness.end_text(&End::Splice { splice: *id }), json!(id)),
    };
    json!({"kind":kind,"designator":designator,"id":id,"parent":parent})
}

/// The start a `harness.follow_signal` call names: exactly one of `net`, `endpoint` or `wire`. A net no
/// mated pad carries has no start, so its trace is empty. Refuses `harness.trace_start` for no
/// or several starts or an open end, and the endpoint and wire lookup reasons.
fn start(harness: &Harness, mated: &[Mated], params: &Value) -> Result<Option<Stop>, CommandError> {
    let given: Vec<&str> = ["net", "endpoint", "wire"].into_iter().filter(|name| params[*name].is_string()).collect();
    if given.len() != 1 {
        return Err(refuse("harness.trace_start", "Give one of net, endpoint or wire to start the trace.".into()));
    }
    let text = params[given[0]].as_str().unwrap_or_default();
    match given[0] {
        "net" => Ok(mated.iter().any(|item| item.net == text && !text.is_empty()).then(|| Stop::Net(text.to_owned()))),
        "wire" => {
            let wire = harness.wire(text).ok_or_else(|| refuse("harness.unknown_item", format!("No wire {text} in this harness.")))?;
            Ok(Some(Stop::Wire(wire.id)))
        }
        _ => match endpoint(harness, text)? {
            End::Cavity { plug, cavity } => Ok(Some(Stop::Cavity(plug, cavity))),
            End::Splice { splice } => Ok(Some(Stop::Splice(splice))),
            End::Open => Err(refuse("harness.trace_start", "An open end has nothing to trace.".into())),
        },
    }
}

/// The hops of a trace of `harness` from the start `params` names, depth first, each stop once.
pub(crate) fn run(project: &Project, harness: &Harness, params: &Value) -> Result<Vec<Value>, CommandError> {
    let mated = mated(project, harness);
    let Some(first) = start(harness, &mated, params)? else { return Ok(Vec::new()) };
    let mut hops = Vec::new();
    let mut seen = BTreeSet::new();
    let mut stack = vec![(first, None)];
    while let Some((stop, parent)) = stack.pop() {
        if !seen.insert(stop.clone()) {
            continue;
        }
        let index = hops.len();
        hops.push(hop(harness, &mated, &stop, parent));
        // Reversed, so the first neighbour is walked first.
        stack.extend(next(harness, &mated, &stop).into_iter().rev().filter(|item| !seen.contains(item)).map(|item| (item, Some(index))));
    }
    Ok(hops)
}
