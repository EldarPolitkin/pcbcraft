//! Board change review: compare each mated plug with its board header as it is now. A pad the
//! pin map lacks is `pad_added`, a mapped pad the header lost is `pad_removed` (or
//! `pad_removed_wired` when a wire ends on its cavity), and a cavity label that differs from its
//! pad's net is `net_renamed`. `harness.review_boards` lists the changes; `harness.sync_boards`
//! applies them, except that a wired cavity is never deleted. A device frame bound to a footprint
//! whose reference changed is `frame_renamed`; the sync renames the frame with it.
use super::{
    edit::Header,
    model::{Cavity, Harness, MAX_CAVITIES, natural, valid_designator},
};
use crate::Project;
use serde_json::{Value, json};
use uuid::Uuid;

/// What changed on one mated header.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Kind {
    NetRenamed,
    PadAdded,
    PadRemoved,
    PadRemovedWired,
    /// A device frame's footprint has a new reference.
    FrameRenamed,
}

/// One difference between a mated plug and its board header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Change {
    pub(crate) kind: Kind,
    pub(crate) plug: Uuid,
    pub(crate) designator: String,
    /// The mapped cavity; empty for an added pad.
    pub(crate) cavity: String,
    pub(crate) reference: String,
    pub(crate) pad: String,
    /// The cavity label before and the pad net now; for an added pad, `to` is its net.
    pub(crate) from: String,
    pub(crate) to: String,
}

impl Change {
    /// The `{kind, plug, location, detail, cavity?, pad, from?, to?}` reply object.
    pub(crate) fn reply(&self) -> Value {
        let kind = match self.kind {
            Kind::NetRenamed => "net_renamed",
            Kind::PadAdded => "pad_added",
            Kind::PadRemoved => "pad_removed",
            Kind::PadRemovedWired => "pad_removed_wired",
            Kind::FrameRenamed => "frame_renamed",
        };
        let pad = format!("{}:{}", self.reference, self.pad);
        let shown = |text: &str| if text.is_empty() { "(none)".to_owned() } else { text.to_owned() };
        let (location, detail) = match self.kind {
            Kind::NetRenamed => (format!("{}:{}", self.designator, self.cavity), format!("{}->{}", shown(&self.from), shown(&self.to))),
            Kind::PadAdded => (self.designator.clone(), format!("{pad} {}", self.to).trim_end().to_owned()),
            Kind::PadRemoved | Kind::PadRemovedWired => (format!("{}:{}", self.designator, self.cavity), pad),
            Kind::FrameRenamed => (self.designator.clone(), format!("{}->{}", self.from, self.to)),
        };
        let mut reply = json!({"kind":kind,"plug":self.plug,"location":location,"detail":detail,"pad":self.pad});
        if !self.cavity.is_empty() {
            reply["cavity"] = json!(self.cavity);
        }
        if matches!(self.kind, Kind::NetRenamed | Kind::FrameRenamed) {
            (reply["from"], reply["to"]) = (json!(self.from), json!(self.to));
        }
        if self.kind == Kind::PadAdded {
            reply["net"] = json!(self.to);
        }
        reply
    }
}

/// The changes between each mated plug of `harness` and its header on the board, sorted by plug,
/// kind and pad. A plug whose footprint left the board is skipped; `harness.check` reports it.
pub(crate) fn diff(project: &Project, harness: &Harness) -> Vec<Change> {
    let mut changes = Vec::new();
    for plug in &harness.plugs {
        let Some(mate) = &plug.mates else { continue };
        let Some(view) = project.board_view(mate.board).and_then(|board| board.footprint(&mate.footprint)) else { continue };
        let header = Header::of(view);
        let change = |kind, cavity: &str, pad: &str, from: &str, to: &str| Change {
            kind,
            plug: plug.id,
            designator: plug.designator.clone(),
            cavity: cavity.to_owned(),
            reference: header.reference.clone(),
            pad: pad.to_owned(),
            from: from.to_owned(),
            to: to.to_owned(),
        };
        for (pad, net) in header.pads.iter().filter(|(pad, _)| !mate.pin_map.values().any(|mapped| mapped == pad)) {
            changes.push(change(Kind::PadAdded, "", pad, "", net));
        }
        for (cavity, pad) in &mate.pin_map {
            let label = plug.cavity(Some(cavity)).map_or("", |item| item.label.as_str());
            match header.pads.iter().find(|(number, _)| number == pad) {
                Some((_, net)) if net != label => changes.push(change(Kind::NetRenamed, cavity, pad, label, net)),
                Some(_) => {}
                None if harness.wire_on(plug.id, cavity, None).is_some() => changes.push(change(Kind::PadRemovedWired, cavity, pad, label, "")),
                None => changes.push(change(Kind::PadRemoved, cavity, pad, label, "")),
            }
        }
    }
    for frame in &harness.frames {
        let Some(mate) = &frame.mates else { continue };
        let Some(view) = project.board_view(mate.board).and_then(|board| board.footprint(&mate.footprint)) else { continue };
        let reference = view.reference.into_owned();
        if reference != mate.reference {
            changes.push(Change {
                kind: Kind::FrameRenamed,
                plug: frame.id,
                designator: frame.designator.clone(),
                cavity: String::new(),
                reference: reference.clone(),
                pad: String::new(),
                from: mate.reference.clone(),
                to: reference,
            });
        }
    }
    changes.sort_by(|a, b| natural(&a.designator, &b.designator).then(a.kind.cmp(&b.kind)).then_with(|| natural(&a.pad, &b.pad)));
    changes
}

/// `harness` with the board changes applied: renamed nets relabel their cavities, an added pad
/// gets a cavity of its number (skipped when that name is taken or not a valid cavity name), and
/// a removed pad's empty cavity leaves the plug and its pin map. A wired cavity stays, so
/// `harness.check` keeps flagging its pin map.
pub(crate) fn apply(project: &Project, harness: &Harness) -> Harness {
    let mut next = harness.clone();
    for change in diff(project, harness) {
        if change.kind == Kind::FrameRenamed {
            // The frame follows its footprint; a name that was the old reference follows too.
            if let Some(frame) = next.frames.iter_mut().find(|frame| frame.id == change.plug) {
                if frame.name == change.from {
                    frame.name = change.to.clone();
                }
                if let Some(mate) = frame.mates.as_mut() {
                    mate.reference = change.to;
                }
            }
            continue;
        }
        let Some(plug) = next.plugs.iter_mut().find(|plug| plug.id == change.plug) else { continue };
        match change.kind {
            Kind::NetRenamed => {
                if let Some(cavity) = plug.cavities.iter_mut().find(|cavity| cavity.name == change.cavity) {
                    cavity.label = change.to;
                }
            }
            Kind::PadAdded => {
                if !valid_designator(&change.pad) || plug.cavities.len() >= MAX_CAVITIES || plug.cavity(Some(&change.pad)).is_some() {
                    continue;
                }
                plug.cavities.push(Cavity { name: change.pad.clone(), label: change.to, contact: None, plugged: false, nc: false });
                if let Some(mate) = plug.mates.as_mut() {
                    mate.pin_map.insert(change.pad.clone(), change.pad);
                }
            }
            Kind::PadRemoved => {
                plug.cavities.retain(|cavity| cavity.name != change.cavity);
                if let Some(mate) = plug.mates.as_mut() {
                    mate.pin_map.remove(&change.cavity);
                }
            }
            Kind::PadRemovedWired | Kind::FrameRenamed => {}
        }
    }
    next
}
