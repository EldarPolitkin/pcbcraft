//! The wiring view model, Batch 18: cavity signal names pasted as a column and propagated over
//! the net, diode and resistor inline parts that break a net, notes with pictures, and named
//! frames (a device or a region) that collapse, lock, list a device in the BOM and can stand for
//! a board footprint.
use super::{
    edit::{check_designator, item_part, refuse},
    model::{End, Frame, FrameKind, FrameMate, Harness, Inline, InlineKind, MAX_ITEMS, Note, SHELL, Um, next_designator},
};
use crate::{CommandError, Project};
use base64::Engine as _;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

/// Maximum encoded length of a harness note picture or a connector photograph.
pub const MAX_PICTURE: usize = 512 * 1024;
/// Maximum side length in pixels of a connector photograph stored in a harness.
pub const MAX_PHOTO_SIDE: u32 = 768;
/// The longest note text.
pub const MAX_NOTE: usize = 2000;

/// The print colour of one colour word: a DIN IEC 60757 two-letter code or a few names. `None`
/// for a word that is not a colour.
pub fn known_rgb(word: &str) -> Option<[u8; 3]> {
    Some(match word.trim().to_ascii_uppercase().as_str() {
        "BK" | "BLACK" => [40, 40, 40],
        "BN" | "BROWN" => [130, 80, 40],
        "RD" | "RED" => [220, 50, 47],
        "OG" | "ORANGE" => [245, 140, 30],
        "YE" | "YELLOW" => [240, 210, 40],
        "GN" | "GREEN" => [40, 170, 70],
        "BU" | "BLUE" => [40, 110, 220],
        "VT" | "VIOLET" => [140, 70, 200],
        "GY" | "GREY" | "GRAY" => [150, 150, 150],
        "WH" | "WHITE" => [240, 240, 240],
        "PK" | "PINK" => [240, 130, 180],
        "TQ" | "TURQUOISE" => [40, 200, 200],
        "GD" | "GOLD" => [200, 160, 60],
        "SR" | "SILVER" => [190, 190, 195],
        _ => return None,
    })
}

/// The print colour of a wire colour code, as RGB. The first colour of a striped code counts;
/// unknown codes are grey.
pub fn wire_rgb(code: &str) -> [u8; 3] {
    known_rgb(code.split(['/', '-', '+']).next().unwrap_or_default()).unwrap_or([120, 120, 120])
}

/// The first part of a colour code that is not a colour: `BLE` in `BLE`, `YEL` in `GN/YEL`.
/// Parts are split at `/`, `-` and `+`; a part of joined two-letter codes (`GNYE`) is fine, and
/// so is an empty code.
pub fn unknown_color(code: &str) -> Option<&str> {
    let joined =
        |part: &str| part.len().is_multiple_of(2) && part.is_ascii() && (0..part.len()).step_by(2).all(|at| known_rgb(&part[at..at + 2]).is_some());
    code.split(['/', '-', '+']).map(str::trim).find(|part| !part.is_empty() && known_rgb(part).is_none() && !joined(part))
}

/// The connectors that stand in the right column of the Wiring view: each one wired straight to
/// a connector that already stands in the left column, taken in designator order.
pub fn right_connectors(harness: &Harness) -> BTreeSet<Uuid> {
    let mut left: BTreeSet<Uuid> = BTreeSet::new();
    let mut right = BTreeSet::new();
    let plug_of = |end: &End| if let End::Cavity { plug, .. } = end { Some(*plug) } else { None };
    for plug in harness.plugs.iter().filter(|plug| plug.kind == super::model::PlugKind::Connector) {
        let to_left = harness.wires.iter().any(|wire| match (plug_of(&wire.from), plug_of(&wire.to)) {
            (Some(a), Some(b)) => (a == plug.id && left.contains(&b)) || (b == plug.id && left.contains(&a)),
            _ => false,
        });
        if to_left {
            right.insert(plug.id)
        } else {
            left.insert(plug.id)
        };
    }
    right
}

/// One cavity's signal: the name and whether it came over the net from another cavity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signal {
    pub name: String,
    pub propagated: bool,
}

/// The signal of every cavity that has one. A cavity label is its own signal; a cavity with no
/// label takes the signal of its net (the first labelled cavity of the net in designator order,
/// else a wire's net name). A wire with an inline part breaks the net, so a signal stops there.
pub fn signals(harness: &Harness) -> BTreeMap<(Uuid, String), Signal> {
    // Union-find over net points: cavities and splices.
    let mut points: Vec<End> = Vec::new();
    let index = |end: &End, points: &mut Vec<End>| -> Option<usize> {
        if *end == End::Open {
            return None;
        }
        Some(points.iter().position(|known| known == end).unwrap_or_else(|| {
            points.push(end.clone());
            points.len() - 1
        }))
    };
    for plug in &harness.plugs {
        for cavity in &plug.cavities {
            index(&End::Cavity { plug: plug.id, cavity: cavity.name.clone() }, &mut points);
        }
    }
    let broken: BTreeSet<Uuid> = harness.inlines.iter().map(|inline| inline.wire).collect();
    let mut joins = Vec::new();
    for wire in harness.wires.iter().filter(|wire| !broken.contains(&wire.id)) {
        if let (Some(a), Some(b)) = (index(&wire.from, &mut points), index(&wire.to, &mut points)) {
            joins.push((a, b, wire.net.clone()));
        }
    }
    let mut parent: Vec<usize> = (0..points.len()).collect();
    fn root(parent: &mut [usize], mut at: usize) -> usize {
        while parent[at] != at {
            parent[at] = parent[parent[at]];
            at = parent[at];
        }
        at
    }
    for (a, b, _) in &joins {
        let (ra, rb) = (root(&mut parent, *a), root(&mut parent, *b));
        parent[ra.max(rb)] = ra.min(rb);
    }
    // The net name: the first labelled cavity in plug designator order, else a wire's net.
    let mut names: BTreeMap<usize, String> = BTreeMap::new();
    let mut plugs: Vec<_> = harness.plugs.iter().collect();
    plugs.sort_by(|a, b| super::model::natural(&a.designator, &b.designator));
    for plug in &plugs {
        for cavity in plug.cavities.iter().filter(|cavity| !cavity.label.is_empty()) {
            let at = points.iter().position(|known| matches!(known, End::Cavity { plug: p, cavity: c } if *p == plug.id && *c == cavity.name));
            if let Some(at) = at {
                let top = root(&mut parent, at);
                names.entry(top).or_insert_with(|| cavity.label.clone());
            }
        }
    }
    for (a, _, net) in &joins {
        if let Some(net) = net.as_ref().filter(|net| !net.is_empty()) {
            let top = root(&mut parent, *a);
            names.entry(top).or_insert_with(|| net.clone());
        }
    }
    let mut found = BTreeMap::new();
    for plug in &harness.plugs {
        for cavity in &plug.cavities {
            let key = (plug.id, cavity.name.clone());
            if !cavity.label.is_empty() {
                found.insert(key, Signal { name: cavity.label.clone(), propagated: false });
                continue;
            }
            let at = points.iter().position(|known| matches!(known, End::Cavity { plug: p, cavity: c } if *p == plug.id && *c == cavity.name));
            if let Some(at) = at
                && let Some(name) = names.get(&root(&mut parent, at))
            {
                found.insert(key, Signal { name: name.clone(), propagated: true });
            }
        }
    }
    found
}

/// The `signals` rows of `harness.inspect`: `{location, plug, cavity, signal, propagated}` per
/// cavity that has a signal, in plug and cavity order.
pub(crate) fn signal_rows(harness: &Harness) -> Vec<Value> {
    let found = signals(harness);
    harness
        .plugs
        .iter()
        .flat_map(|plug| plug.cavities.iter().map(move |cavity| (plug, cavity)))
        .filter_map(|(plug, cavity)| {
            let signal = found.get(&(plug.id, cavity.name.clone()))?;
            Some(json!({
                "location": format!("{}:{}", plug.designator, cavity.name),
                "plug": plug.id,
                "cavity": cavity.name,
                "signal": signal.name,
                "propagated": signal.propagated,
            }))
        })
        .collect()
}

/// Refuse with `harness.frame_locked` when one of `items` is a plug in a locked frame.
pub(crate) fn check_unlocked(harness: &Harness, items: &[Uuid]) -> Result<(), CommandError> {
    if let Some((frame, item)) = harness
        .frames
        .iter()
        .filter(|frame| frame.locked)
        .find_map(|frame| items.iter().find(|item| frame.members.contains(item)).map(|item| (frame, *item)))
    {
        let name = harness.designated().find(|(id, _)| *id == item).map_or("?", |(_, name)| name);
        return Err(refuse("harness.frame_locked", format!("{name} is in locked frame {} {}; unlock it first.", frame.designator, frame.name)));
    }
    Ok(())
}

/// The harness after `harness.set_signals`: consecutive cavity labels from `start` (default the
/// first cavity), one per line of `text` or item of `signals`. Blank lines clear a label. More
/// lines than cavities left is refused with `harness.invalid_cavities`.
pub(crate) fn set_signals(harness: &Harness, params: &Value) -> Result<Harness, CommandError> {
    let reference = params["plug"].as_str().unwrap_or_default();
    let plug = harness.plug(reference).ok_or_else(|| refuse("harness.unknown_item", format!("No plug {reference} in this harness.")))?;
    check_unlocked(harness, &[plug.id])?;
    let lines: Vec<String> = match params["signals"].as_array() {
        Some(items) => items.iter().map(|item| item.as_str().unwrap_or_default().trim().to_owned()).collect(),
        None => {
            let text = params["text"].as_str().unwrap_or_default();
            let mut lines: Vec<String> = text.lines().map(|line| line.split('\t').next().unwrap_or_default().trim().to_owned()).collect();
            while lines.last().is_some_and(String::is_empty) {
                lines.pop();
            }
            lines
        }
    };
    if lines.is_empty() {
        return Err(refuse("harness.invalid_cavities", "Give at least one signal name.".into()));
    }
    let pins: Vec<usize> = plug.cavities.iter().enumerate().filter(|(_, cavity)| cavity.name != SHELL).map(|(index, _)| index).collect();
    let first = match params["start"].as_str() {
        Some(name) => pins
            .iter()
            .position(|index| plug.cavities[*index].name == name)
            .ok_or_else(|| refuse("harness.unknown_cavity", format!("Plug {} has no cavity {name}.", plug.designator)))?,
        None => 0,
    };
    if first + lines.len() > pins.len() {
        return Err(refuse(
            "harness.invalid_cavities",
            format!("{} signal names do not fit: {} has {} cavities from there.", lines.len(), plug.designator, pins.len() - first),
        ));
    }
    if let Some(line) = lines.iter().find(|line| line.chars().count() > super::commands::MAX_TEXT) {
        return Err(refuse("harness.invalid_cavities", format!("Signal name {line:.20}... is over 200 characters.")));
    }
    let mut next = harness.clone();
    if let Some(slot) = next.plugs.iter_mut().find(|item| item.id == plug.id) {
        for (line, index) in lines.into_iter().zip(&pins[first..]) {
            slot.cavities[*index].label = line;
        }
    }
    Ok(next)
}

/// The harness after `harness.add_inline`: a diode (D1, ...) or a resistor (R1, ...) on a wire.
pub(crate) fn add_inline(harness: &Harness, params: &Value) -> Result<Harness, CommandError> {
    let reference = params["wire"].as_str().unwrap_or_default();
    let wire = harness.wire(reference).ok_or_else(|| refuse("harness.unknown_item", format!("No wire {reference} in this harness.")))?;
    let kind_name = params["kind"].as_str().unwrap_or_default();
    let kind = InlineKind::parse(kind_name)
        .ok_or_else(|| refuse("harness.unknown_kind", format!("An inline part is a diode or a resistor, not {kind_name}.")))?;
    if harness.inlines.len() >= MAX_ITEMS {
        return Err(CommandError::CapExceeded(format!("A harness keeps at most {MAX_ITEMS} inline parts.")));
    }
    let designator = designator(harness, params, kind.names().0)?;
    let value = params["value"].as_str().map(str::trim).unwrap_or_default().to_owned();
    let mut next = harness.clone();
    next.inlines.push(Inline { id: crate::fresh_id()?, designator, kind, wire: wire.id, value, item: item_part(params)? });
    Ok(next)
}

/// The `designator` parameter, or the next free `<prefix>N`, checked against the harness.
fn designator(harness: &Harness, params: &Value, prefix: &str) -> Result<String, CommandError> {
    let designator = match params["designator"].as_str().map(str::trim) {
        Some(designator) if !designator.is_empty() => designator.to_owned(),
        _ => next_designator(prefix, harness.designators()),
    };
    check_designator(harness, &designator, None)?;
    Ok(designator)
}

/// Accept an empty string to clear a plug photo, or one static, bounded PNG with valid pixels.
pub(super) fn check_plug_photo(text: &str) -> Result<(), &'static str> {
    if text.is_empty() {
        return Ok(());
    }
    if text.len() > MAX_PICTURE {
        return Err("A connector photo exceeds 512 KiB of base64 text.");
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(text).map_err(|_| "A connector photo needs base64 PNG data.")?;
    let mut options = png::DecodeOptions::default();
    options.set_ignore_checksums(false);
    options.set_skip_ancillary_crc_failures(false);
    options.set_ignore_text_chunk(true);
    options.set_ignore_iccp_chunk(true);
    let mut decoder = png::Decoder::new_with_options(std::io::Cursor::new(bytes), options);
    decoder.set_limits(png::Limits { bytes: 8 * 1024 * 1024 });
    let mut reader = decoder.read_info().map_err(|_| "Invalid connector photo PNG header.")?;
    let info = reader.info();
    if info.animation_control.is_some() || info.width > MAX_PHOTO_SIDE || info.height > MAX_PHOTO_SIDE {
        return Err("A connector photo must be a static PNG no larger than 768 by 768 pixels.");
    }
    while reader.next_row().map_err(|_| "Invalid connector photo PNG pixels.")?.is_some() {}
    reader.finish().map_err(|_| "Incomplete connector photo PNG.")
}

/// Apply the same image checks to stored photos as to a live edit. Absent or empty photos stay absent.
pub(super) fn deserialize_plug_photo<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Option<std::sync::Arc<str>>, D::Error> {
    use serde::Deserialize as _;
    let photo = Option::<std::sync::Arc<str>>::deserialize(de)?.filter(|s| !s.is_empty());
    if let Some(text) = &photo {
        check_plug_photo(text).map_err(serde::de::Error::custom)?;
    }
    Ok(photo)
}

/// A note picture: base64 PNG or JPEG text, at most 512 KiB, else `harness.invalid_picture`.
fn picture(value: &Value) -> Result<String, CommandError> {
    let text = value.as_str().unwrap_or_default().trim();
    if text.is_empty() {
        return Ok(String::new());
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(text).ok().filter(|_| text.len() <= MAX_PICTURE);
    let image = bytes.is_some_and(|bytes| bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.starts_with(&[0xFF, 0xD8, 0xFF]));
    if !image {
        return Err(refuse("harness.invalid_picture", "A note picture is a base64 PNG or JPEG of at most 512 KiB.".into()));
    }
    Ok(text.to_owned())
}

/// A note text: 1-2000 characters, else `harness.invalid_note`.
fn note_text(value: &Value) -> Result<String, CommandError> {
    let text = value.as_str().map(str::trim).unwrap_or_default();
    if text.is_empty() || text.chars().count() > MAX_NOTE {
        return Err(refuse("harness.invalid_note", "A note has 1 to 2000 characters of text.".into()));
    }
    Ok(text.to_owned())
}

/// A canvas position `[x, y]` in micrometres.
fn position(value: &Value) -> Result<[Um; 2], CommandError> {
    let limit = super::commands::MAX_UM;
    match value.as_array().map(Vec::as_slice) {
        Some([x, y]) => match (x.as_i64(), y.as_i64()) {
            (Some(x), Some(y)) if x.abs() <= limit && y.abs() <= limit => Ok([x, y]),
            _ => Err(CommandError::InvalidParams("`position` must be [x, y] in micrometres.".into())),
        },
        _ => Err(CommandError::InvalidParams("`position` must be [x, y] in micrometres.".into())),
    }
}

/// The harness after `harness.add_note`: a note (NT1, ...) with an optional picture.
pub(crate) fn add_note(harness: &Harness, params: &Value) -> Result<Harness, CommandError> {
    if harness.notes.len() >= MAX_ITEMS {
        return Err(CommandError::CapExceeded(format!("A harness keeps at most {MAX_ITEMS} notes.")));
    }
    let note = Note {
        id: crate::fresh_id()?,
        designator: designator(harness, params, "NT")?,
        text: note_text(&params["text"])?,
        position: position(&params["position"])?,
        picture: picture(&params["picture"])?,
    };
    let mut next = harness.clone();
    next.notes.push(note);
    Ok(next)
}

/// A note after `harness.set_item` `fields`: `text`, `position`, `picture` or `designator`.
pub(crate) fn set_note(harness: &Harness, mut note: Note, fields: &Map<String, Value>) -> Result<Note, CommandError> {
    for (name, value) in fields {
        match name.as_str() {
            "text" => note.text = note_text(value)?,
            "position" => note.position = position(value)?,
            "picture" => note.picture = picture(value)?,
            "designator" => {
                let designator = value.as_str().unwrap_or_default().trim().to_owned();
                check_designator(harness, &designator, Some(note.id))?;
                note.designator = designator;
            }
            other => return Err(refuse("harness.unknown_field", format!("A note has no field {other}."))),
        }
    }
    Ok(note)
}

/// The plug IDs a `members` list names, refused with `harness.unknown_item` for one that is no plug.
fn members(harness: &Harness, value: &Value) -> Result<Vec<Uuid>, CommandError> {
    let mut found = Vec::new();
    for reference in value.as_array().into_iter().flatten().filter_map(Value::as_str) {
        let plug = harness.plug(reference).ok_or_else(|| refuse("harness.unknown_item", format!("No plug {reference} in this harness.")))?;
        if !found.contains(&plug.id) {
            found.push(plug.id);
        }
    }
    Ok(found)
}

/// The harness after `harness.frame`: a new frame (F1, ...) around plugs, or, with `frame`, a
/// change of an existing one. A plug sits in at most one frame (`harness.already_framed`). A
/// device frame may stand for a board footprint, whose reference `harness.review_boards` follows.
pub(crate) fn frame(harness: &Harness, project: &Project, params: &Value) -> Result<Harness, CommandError> {
    let mut next = harness.clone();
    let existing = match params["frame"].as_str() {
        Some(reference) => {
            let id = Uuid::parse_str(reference).ok();
            let frame = harness
                .frames
                .iter()
                .find(|frame| Some(frame.id) == id || frame.designator.eq_ignore_ascii_case(reference))
                .ok_or_else(|| refuse("harness.unknown_item", format!("No frame {reference} in this harness.")))?;
            Some(frame.clone())
        }
        None => None,
    };
    let mut frame = match existing {
        Some(frame) => frame,
        None => {
            if harness.frames.len() >= MAX_ITEMS {
                return Err(CommandError::CapExceeded(format!("A harness keeps at most {MAX_ITEMS} frames.")));
            }
            Frame {
                id: crate::fresh_id()?,
                designator: designator(harness, params, "F")?,
                name: String::new(),
                kind: FrameKind::Region,
                members: Vec::new(),
                collapsed: false,
                locked: false,
                item: Default::default(),
                mates: None,
            }
        }
    };
    if let Some(kind) = params["kind"].as_str() {
        frame.kind = match kind {
            "device" => FrameKind::Device,
            "region" => FrameKind::Region,
            other => return Err(refuse("harness.unknown_kind", format!("A frame is a device or a region, not {other}."))),
        };
    }
    if let Some(name) = params["name"].as_str() {
        frame.name = name.trim().to_owned();
    }
    if frame.name.is_empty() {
        frame.name = frame.designator.clone();
    }
    if !params["members"].is_null() {
        let found = members(harness, &params["members"])?;
        if let Some(other) = harness.frames.iter().find(|other| other.id != frame.id && found.iter().any(|id| other.members.contains(id))) {
            return Err(refuse("harness.already_framed", format!("A plug is already in frame {} {}.", other.designator, other.name)));
        }
        frame.members = found;
    }
    for (flag, slot) in [("collapsed", &mut frame.collapsed), ("locked", &mut frame.locked)] {
        if let Some(value) = params[flag].as_bool() {
            *slot = value;
        }
    }
    if ["part", "description", "manufacturer", "mpn"].iter().any(|name| !params[*name].is_null()) {
        frame.item = item_part(params)?;
    }
    match &params["footprint"] {
        Value::Null => {}
        Value::String(reference) if reference.is_empty() => frame.mates = None,
        footprint => {
            let header = super::edit::header(project, footprint.as_str().unwrap_or_default())?;
            frame.mates = Some(FrameMate { board: header.board, footprint: header.id, reference: header.reference });
        }
    }
    match next.frames.iter_mut().find(|slot| slot.id == frame.id) {
        Some(slot) => *slot = frame,
        None => next.frames.push(frame),
    }
    Ok(next)
}

/// Drop references to deleted items: inline parts on a deleted wire, and frame members that went.
pub(crate) fn prune(harness: &mut Harness) {
    let wires: BTreeSet<Uuid> = harness.wires.iter().map(|wire| wire.id).collect();
    harness.inlines.retain(|inline| wires.contains(&inline.wire));
    let plugs: BTreeSet<Uuid> = harness.plugs.iter().map(|plug| plug.id).collect();
    for frame in &mut harness.frames {
        frame.members.retain(|member| plugs.contains(member));
    }
}
