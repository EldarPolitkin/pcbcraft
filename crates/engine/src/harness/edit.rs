//! Harness edits and reads through the shared session: one revision check, one undo step.
use super::{
    commands::{
        ADD_ACCESSORY, ADD_PLUG, ADD_WIRE, BOM, CREATE, DELETE, DELETE_ITEMS, EXPORT, IMPORT_FROMTO, IMPORT_WIREVIZ, INSPECT, MATE, PLUG_FROM_BOARD,
        RENAME, SET_ITEM,
    },
    model::{
        Accessory, Cavity, End, Gauge, Harness, ItemPart, MAX_CAVITIES, MAX_HARNESSES, MAX_ITEMS, Mate, Plug, PlugKind, Qty, Wire, next_designator,
        split_endpoint, valid_designator,
    },
};
use crate::{CommandError, Project, Session, library::sources::Catalog, netlist::DefinitionRef};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

/// A refusal with its stable harness reason first, such as `harness.unknown_cavity: ...`.
fn refuse(reason: &str, message: String) -> CommandError {
    CommandError::InvalidParams(format!("{reason}: {message}"))
}

/// Read a gauge: an AWG number, `{"awg":N}` or `{"mm2_milli":N}`. `None` when it is none of these.
pub(crate) fn gauge(value: &Value) -> Option<Gauge> {
    if let Some(awg) = value.as_u64() {
        return u8::try_from(awg).ok().filter(|awg| *awg <= 50).map(Gauge::Awg);
    }
    match serde_json::from_value::<Gauge>(value.clone()).ok()? {
        Gauge::Awg(awg) if awg <= 50 => Some(Gauge::Awg(awg)),
        Gauge::Mm2Milli(milli) if (1..=1_000_000).contains(&milli) => Some(Gauge::Mm2Milli(milli)),
        _ => None,
    }
}

/// Read an accessory quantity: a count 1-1000000, or `populated`, `cavities` or `empty`.
pub(crate) fn qty(value: &Value) -> Option<Qty> {
    match value {
        Value::String(word) => match word.as_str() {
            "populated" => Some(Qty::PerPopulated),
            "cavities" => Some(Qty::PerCavity),
            "empty" => Some(Qty::PerEmpty),
            _ => None,
        },
        count => count.as_u64().filter(|count| (1..=1_000_000).contains(count)).and_then(|count| u32::try_from(count).ok()).map(Qty::Fixed),
    }
}

/// The harness after `harness.add_accessory`.
fn add_accessory(harness: &Harness, params: &Value) -> Result<Harness, CommandError> {
    let reference = params["plug"].as_str().unwrap_or_default();
    let plug = harness.plug(reference).ok_or_else(|| refuse("harness.unknown_item", format!("No plug {reference} in this harness.")))?;
    let qty = qty(&params["qty"]).ok_or_else(|| CommandError::InvalidParams("`qty` must be a count, or populated, cavities or empty.".into()))?;
    let item =
        ItemPart { part: None, description: text(params, "description"), manufacturer: text(params, "manufacturer"), mpn: text(params, "mpn") };
    let mut next = harness.clone();
    if let Some(slot) = next.plugs.iter_mut().find(|item| item.id == plug.id) {
        slot.accessories.push(Accessory { item, qty, unit: text(params, "unit") });
    }
    Ok(next)
}

/// Read an optional bounded text parameter, trimmed.
fn text(params: &Value, name: &str) -> String {
    params[name].as_str().map(str::trim).unwrap_or_default().to_owned()
}

/// Read a native part reference parameter.
fn part(value: &Value) -> Result<DefinitionRef, CommandError> {
    serde_json::from_value(value.clone()).map_err(|error| CommandError::InvalidParams(format!("Invalid part reference: {error}")))
}

/// Check a designator: valid characters and not used by another plug or wire of `harness`.
fn check_designator(harness: &Harness, designator: &str, except: Option<Uuid>) -> Result<(), CommandError> {
    if !valid_designator(designator) {
        return Err(refuse("harness.invalid_designator", format!("Designator {designator:?} must be 1-32 characters with no spaces or colons.")));
    }
    let taken = harness.plugs.iter().map(|plug| (plug.id, &plug.designator)).chain(harness.wires.iter().map(|wire| (wire.id, &wire.designator)));
    if taken.into_iter().any(|(id, name)| Some(id) != except && name.eq_ignore_ascii_case(designator)) {
        return Err(refuse("harness.designator_in_use", format!("Designator {designator} is already used in this harness.")));
    }
    Ok(())
}

/// Resolve an endpoint such as `X1:6` to a cavity end of `harness`.
fn endpoint(harness: &Harness, text: &str) -> Result<End, CommandError> {
    let (reference, cavity) = split_endpoint(text);
    let plug = harness.plug(reference).ok_or_else(|| refuse("harness.unknown_item", format!("No plug {reference} in this harness.")))?;
    let found = plug.cavity(cavity).ok_or_else(|| {
        refuse("harness.unknown_cavity", format!("Plug {} has no cavity {}.", plug.designator, cavity.unwrap_or("(name one, such as X1:1)")))
    })?;
    Ok(End::Cavity { plug: plug.id, cavity: found.name.clone() })
}

/// Refuse when another wire already ends on the cavity `end`.
fn check_free(harness: &Harness, end: &End, except: Option<Uuid>) -> Result<(), CommandError> {
    if let End::Cavity { plug, cavity } = end
        && let Some(wire) = harness.wire_on(*plug, cavity, except)
    {
        return Err(refuse(
            "harness.cavity_in_use",
            format!("{} already holds wire {}; join two wires with a splice.", harness.end_text(end), wire.designator),
        ));
    }
    Ok(())
}

/// Build a new plug from `harness.add_plug` parameters.
fn new_plug(harness: &Harness, params: &Value) -> Result<Plug, CommandError> {
    if harness.plugs.len() >= MAX_ITEMS {
        return Err(CommandError::CapExceeded(format!("A harness keeps at most {MAX_ITEMS} plugs.")));
    }
    let kind = match params["kind"].as_str() {
        Some("terminal") => PlugKind::Terminal,
        _ => PlugKind::Connector,
    };
    let names: Vec<String> = match &params["cavities"] {
        Value::Null => vec!["1".into()],
        Value::Array(names) => names.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
        count => (1..=count.as_u64().unwrap_or(1).min(MAX_CAVITIES as u64)).map(|n| n.to_string()).collect(),
    };
    if names.iter().collect::<BTreeSet<_>>().len() != names.len() {
        return Err(refuse("harness.invalid_cavities", "Cavity names must be unique.".into()));
    }
    let labels: Vec<&str> = params["labels"].as_array().map(|labels| labels.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    if labels.len() > names.len() {
        return Err(refuse("harness.invalid_cavities", format!("{} labels for {} cavities.", labels.len(), names.len())));
    }
    let designator = match params["designator"].as_str().map(str::trim) {
        Some(designator) if !designator.is_empty() => designator.to_owned(),
        _ => next_designator(if kind == PlugKind::Terminal { "T" } else { "X" }, harness.designators()),
    };
    check_designator(harness, &designator, None)?;
    let cavities = names
        .into_iter()
        .enumerate()
        .map(|(index, name)| Cavity {
            name,
            label: labels.get(index).map(|label| label.trim().to_owned()).unwrap_or_default(),
            contact: None,
            plugged: false,
        })
        .collect();
    let item = ItemPart {
        part: if params["part"].is_null() { None } else { Some(part(&params["part"])?) },
        description: text(params, "description"),
        manufacturer: text(params, "manufacturer"),
        mpn: text(params, "mpn"),
    };
    Ok(Plug { id: crate::fresh_id()?, designator, kind, item, cavities, mates: None, accessories: Vec::new(), position: None })
}

/// Build a new wire from `harness.add_wire` parameters, checking both ends.
fn new_wire(harness: &Harness, libraries: &Catalog, params: &Value) -> Result<Wire, CommandError> {
    if harness.wires.len() >= MAX_ITEMS {
        return Err(CommandError::CapExceeded(format!("A harness keeps at most {MAX_ITEMS} wires.")));
    }
    let from = endpoint(harness, params["from"].as_str().unwrap_or_default())?;
    let to = endpoint(harness, params["to"].as_str().unwrap_or_default())?;
    if from == to {
        return Err(refuse("harness.same_cavity", "A wire needs two different ends.".into()));
    }
    check_free(harness, &from, None)?;
    check_free(harness, &to, None)?;
    let (spec, gauge, od_um) = if params["spec"].is_null() {
        let gauge = gauge(&params["gauge"]).ok_or_else(|| refuse("harness.missing_gauge", "Give a wire `spec` part or a `gauge`.".into()))?;
        (ItemPart::default(), gauge, None)
    } else {
        let spec = super::library::wire_spec(libraries, &part(&params["spec"])?).map_err(|reason| refuse("harness.invalid_spec", reason))?;
        (spec.item, spec.gauge, spec.od_um)
    };
    let designator = match params["designator"].as_str().map(str::trim) {
        Some(designator) if !designator.is_empty() => designator.to_owned(),
        _ => next_designator("W", harness.designators()),
    };
    check_designator(harness, &designator, None)?;
    let net = Some(text(params, "net")).filter(|net| !net.is_empty());
    Ok(Wire {
        id: crate::fresh_id()?,
        designator,
        spec,
        gauge,
        color: text(params, "color"),
        net,
        od_um,
        from,
        to,
        length: None,
        path: Vec::new(),
        group: None,
        spare: params["spare"].as_bool().unwrap_or(false),
        strip_um: [0; 2],
        slack_um: [0; 2],
    })
}

/// Read a text field of `harness.set_item`, bounded like the add commands.
fn field_text(name: &str, value: &Value) -> Result<String, CommandError> {
    value
        .as_str()
        .filter(|text| text.chars().count() <= super::commands::MAX_TEXT)
        .map(|text| text.trim().to_owned())
        .ok_or_else(|| CommandError::InvalidParams(format!("Field {name} must be a text of up to 200 characters.")))
}

/// Apply `harness.set_item` fields to one plug.
fn set_plug(harness: &Harness, mut plug: Plug, fields: &Map<String, Value>) -> Result<Plug, CommandError> {
    for (name, value) in fields {
        match name.as_str() {
            "designator" => {
                let designator = field_text(name, value)?;
                check_designator(harness, &designator, Some(plug.id))?;
                plug.designator = designator;
            }
            "description" => plug.item.description = field_text(name, value)?,
            "manufacturer" => plug.item.manufacturer = field_text(name, value)?,
            "mpn" => plug.item.mpn = field_text(name, value)?,
            "part" if value.is_null() => plug.item.part = None,
            "part" => plug.item.part = Some(part(value)?),
            "labels" => {
                let labels = value
                    .as_array()
                    .filter(|labels| labels.len() <= plug.cavities.len())
                    .ok_or_else(|| refuse("harness.invalid_cavities", format!("Field labels must list at most {} labels.", plug.cavities.len())))?;
                for (cavity, label) in plug.cavities.iter_mut().zip(labels) {
                    cavity.label = field_text("labels", label)?;
                }
            }
            other => return Err(refuse("harness.unknown_field", format!("A plug has no field {other}."))),
        }
    }
    Ok(plug)
}

/// Apply `harness.set_item` fields to one wire.
fn set_wire(harness: &Harness, libraries: &Catalog, mut wire: Wire, fields: &Map<String, Value>) -> Result<Wire, CommandError> {
    for (name, value) in fields {
        match name.as_str() {
            "designator" => {
                let designator = field_text(name, value)?;
                check_designator(harness, &designator, Some(wire.id))?;
                wire.designator = designator;
            }
            "color" => wire.color = field_text(name, value)?,
            "net" if value.is_null() => wire.net = None,
            "net" => wire.net = Some(field_text(name, value)?).filter(|net| !net.is_empty()),
            "gauge" => {
                wire.gauge = gauge(value)
                    .ok_or_else(|| CommandError::InvalidParams("Field gauge must be an AWG number, {\"awg\":N} or {\"mm2_milli\":N}.".into()))?
            }
            "spec" if value.is_null() => {
                wire.spec.part = None;
                wire.od_um = None;
            }
            "spec" => {
                let spec = super::library::wire_spec(libraries, &part(value)?).map_err(|reason| refuse("harness.invalid_spec", reason))?;
                wire.spec = ItemPart { manufacturer: wire.spec.manufacturer, mpn: wire.spec.mpn, ..spec.item };
                wire.gauge = spec.gauge;
                wire.od_um = spec.od_um;
            }
            "spare" => wire.spare = value.as_bool().ok_or_else(|| CommandError::InvalidParams("Field spare must be true or false.".into()))?,
            "description" => wire.spec.description = field_text(name, value)?,
            "manufacturer" => wire.spec.manufacturer = field_text(name, value)?,
            "mpn" => wire.spec.mpn = field_text(name, value)?,
            other => return Err(refuse("harness.unknown_field", format!("A wire has no field {other}."))),
        }
    }
    Ok(wire)
}

/// The harness after `harness.set_item`.
fn set_item(harness: &Harness, libraries: &Catalog, params: &Value) -> Result<Harness, CommandError> {
    let reference = params["item"].as_str().unwrap_or_default();
    let fields = params["fields"].as_object().ok_or_else(|| CommandError::InvalidParams("`fields` must be an object.".into()))?;
    let mut next = harness.clone();
    if let Some(plug) = harness.plug(reference) {
        let changed = set_plug(harness, plug.clone(), fields)?;
        if let Some(slot) = next.plugs.iter_mut().find(|item| item.id == plug.id) {
            *slot = changed;
        }
    } else if let Some(wire) = harness.wire(reference) {
        let changed = set_wire(harness, libraries, wire.clone(), fields)?;
        if let Some(slot) = next.wires.iter_mut().find(|item| item.id == wire.id) {
            *slot = changed;
        }
    } else {
        return Err(refuse("harness.unknown_item", format!("No plug or wire {reference} in this harness.")));
    }
    Ok(next)
}

/// The harness after `harness.delete_items`. A plug that keeps a wire is refused.
fn delete_items(harness: &Harness, params: &Value) -> Result<Harness, CommandError> {
    let mut plugs = BTreeSet::new();
    let mut wires = BTreeSet::new();
    for reference in params["items"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        if let Some(plug) = harness.plug(reference) {
            plugs.insert(plug.id);
        } else if let Some(wire) = harness.wire(reference) {
            wires.insert(wire.id);
        } else {
            return Err(refuse("harness.unknown_item", format!("No plug or wire {reference} in this harness.")));
        }
    }
    let ends_on = |end: &End| matches!(end, End::Cavity { plug, .. } if plugs.contains(plug));
    if let Some(wire) = harness.wires.iter().find(|wire| !wires.contains(&wire.id) && (ends_on(&wire.from) || ends_on(&wire.to))) {
        let plug = [&wire.from, &wire.to].into_iter().find(|end| ends_on(end)).map(|end| harness.end_text(end)).unwrap_or_default();
        return Err(refuse("harness.item_in_use", format!("Wire {} ends on {plug}; delete it too, or first.", wire.designator)));
    }
    let mut next = harness.clone();
    next.plugs.retain(|plug| !plugs.contains(&plug.id));
    next.wires.retain(|wire| !wires.contains(&wire.id));
    Ok(next)
}

/// One board footprint as a harness sees it: its board, placement ID, reference, and each pad
/// number with its net (empty for none), in pad order.
pub(crate) struct Header {
    pub(crate) board: crate::board::view::BoardTarget,
    pub(crate) id: String,
    pub(crate) reference: String,
    pub(crate) pads: Vec<(String, String)>,
}

impl Header {
    /// Read a resolved footprint: each named pad once, in pad order.
    pub(crate) fn of(view: crate::board::view::FootprintView<'_>) -> Self {
        let mut pads: Vec<(String, String)> = Vec::new();
        for pad in view.pads {
            if !pad.number.is_empty() && !pads.iter().any(|(number, _)| *number == pad.number) {
                pads.push((pad.number, pad.net.unwrap_or_default()));
            }
        }
        Self { board: view.board, id: view.id, reference: view.reference.into_owned(), pads }
    }
}

/// Find the board footprint `reference` names: its placement ID `footprint-N`, or its reference
/// without regard to case. Refuses with `harness.no_board` or `harness.unknown_footprint`.
pub(crate) fn header(project: &Project, reference: &str) -> Result<Header, CommandError> {
    let board = project.boards().next().ok_or_else(|| refuse("harness.no_board", "This project has no board; create a board first.".into()))?;
    board
        .footprint(reference)
        .or_else(|| board.footprints().find(|footprint| footprint.reference.eq_ignore_ascii_case(reference)))
        .map(Header::of)
        .filter(|header| !header.pads.is_empty())
        .ok_or_else(|| refuse("harness.unknown_footprint", format!("The board has no footprint {reference} with pads.")))
}

/// The harness after `harness.plug_from_board`: a connector with one cavity per pad, labelled
/// by the pad nets and mated pad to pad.
fn plug_from_board(harness: &Harness, project: &Project, params: &Value) -> Result<Harness, CommandError> {
    let header = header(project, params["footprint"].as_str().unwrap_or_default())?;
    if header.pads.len() > MAX_CAVITIES || header.pads.iter().any(|(number, _)| !valid_designator(number)) {
        return Err(refuse("harness.invalid_cavities", format!("{} has pads a plug cannot name as cavities.", header.reference)));
    }
    let (names, labels): (Vec<_>, Vec<_>) = header.pads.iter().cloned().unzip();
    let mut plug = new_plug(harness, &json!({"kind":"connector","cavities":names,"labels":labels,"designator":params["designator"]}))?;
    let pin_map = names.iter().map(|name| (name.clone(), name.clone())).collect();
    plug.mates = Some(Mate { board: header.board, footprint: header.id, reference: header.reference, pin_map });
    let mut next = harness.clone();
    next.plugs.push(plug);
    Ok(next)
}

/// The harness after `harness.mate`. Without a pin map, cavity n meets pad n and the counts must match.
fn mate(harness: &Harness, project: &Project, params: &Value) -> Result<Harness, CommandError> {
    let reference = params["plug"].as_str().unwrap_or_default();
    let plug = harness.plug(reference).ok_or_else(|| refuse("harness.unknown_item", format!("No plug {reference} in this harness.")))?;
    let header = header(project, params["footprint"].as_str().unwrap_or_default())?;
    let pin_map: BTreeMap<String, String> = match params["pin_map"].as_object() {
        Some(map) => {
            let mut pin_map = BTreeMap::new();
            for (cavity, pad) in map {
                let found = plug
                    .cavity(Some(cavity))
                    .ok_or_else(|| refuse("harness.unknown_cavity", format!("Plug {} has no cavity {cavity}.", plug.designator)))?;
                let pad = pad.as_str().unwrap_or_default();
                if !header.pads.iter().any(|(number, _)| number == pad) {
                    return Err(refuse("harness.unknown_pad", format!("{} has no pad {pad}.", header.reference)));
                }
                pin_map.insert(found.name.clone(), pad.to_owned());
            }
            pin_map
        }
        None if plug.cavities.len() == header.pads.len() => {
            plug.cavities.iter().zip(&header.pads).map(|(cavity, (pad, _))| (cavity.name.clone(), pad.clone())).collect()
        }
        None => {
            return Err(refuse(
                "harness.pin_map_mismatch",
                format!(
                    "{} has {} cavities and {} has {} pads; give a pin_map.",
                    plug.designator,
                    plug.cavities.len(),
                    header.reference,
                    header.pads.len()
                ),
            ));
        }
    };
    let mut next = harness.clone();
    if let Some(slot) = next.plugs.iter_mut().find(|item| item.id == plug.id) {
        slot.mates = Some(Mate { board: header.board, footprint: header.id, reference: header.reference, pin_map });
    }
    Ok(next)
}

/// `harness` as reads show it: each mate's reference read from the board by placement ID, and
/// each wire with no net of its own given the net of a mated pad it ends on. A mate whose
/// footprint left the board keeps its stored reference.
pub(crate) fn refreshed(project: &Project, harness: &Harness) -> Harness {
    let mut next = harness.clone();
    let mut nets: BTreeMap<(uuid::Uuid, String), String> = BTreeMap::new();
    for plug in &mut next.plugs {
        let Some(mate) = plug.mates.as_mut() else { continue };
        let Some(view) = project.board_view(mate.board).and_then(|board| board.footprint(&mate.footprint)) else { continue };
        let header = Header::of(view);
        mate.reference = header.reference;
        for (cavity, pad) in &mate.pin_map {
            if let Some((_, net)) = header.pads.iter().find(|(number, net)| number == pad && !net.is_empty()) {
                nets.insert((plug.id, cavity.clone()), net.clone());
            }
        }
    }
    for wire in next.wires.iter_mut().filter(|wire| wire.net.is_none()) {
        wire.net = [&wire.from, &wire.to].into_iter().find_map(|end| match end {
            End::Cavity { plug, cavity } => nets.get(&(*plug, cavity.clone())).cloned(),
            _ => None,
        });
    }
    next
}

/// Find the harness a `harness` parameter names: its UUID, or its name without regard to case.
fn resolve(project: &Project, params: &Value) -> Result<Uuid, CommandError> {
    let reference = params["harness"].as_str().ok_or_else(|| CommandError::InvalidParams("`harness` must be a harness UUID or name.".into()))?;
    if let Ok(id) = Uuid::parse_str(reference)
        && project.harness(id).is_some()
    {
        return Ok(id);
    }
    let name = reference.to_lowercase();
    project
        .harnesses()
        .find(|harness| harness.name.to_lowercase() == name)
        .map(|harness| harness.id)
        .ok_or_else(|| CommandError::InvalidParams(format!("Unknown harness {reference}.")))
}

/// Read and check the `name` parameter: a valid name that no other harness uses, without regard to case.
fn new_name(project: &Project, params: &Value, renamed: Option<Uuid>) -> Result<String, CommandError> {
    let name = params["name"].as_str().ok_or_else(|| CommandError::InvalidParams("Missing harness name.".into()))?.to_owned();
    crate::named_catalog::validate_name("harness", &name).map_err(CommandError::InvalidParams)?;
    let key = name.to_lowercase();
    if let Some(other) = project.harnesses().find(|harness| Some(harness.id) != renamed && harness.name.to_lowercase() == key) {
        return Err(CommandError::InvalidParams(format!("A harness named {} already exists.", other.name)));
    }
    Ok(name)
}

impl Session {
    /// Run a harness edit (`create`, `rename`, `delete`, `add_plug`, `add_wire`, `set_item`,
    /// `delete_items`, `add_accessory`, `import_wireviz`, `import_fromto`, `plug_from_board`, `mate`) as one undo step. An edit that changes nothing publishes nothing. The
    /// project adopts the folder layout on its first harness.
    pub(crate) fn edit_harness(&mut self, command: &str, params: &Value) -> Result<(), CommandError> {
        self.check_revision(params)?;
        let original = self.open_project()?;
        let next = match command {
            CREATE => {
                if original.harnesses().len() >= MAX_HARNESSES {
                    return Err(CommandError::CapExceeded(format!("A project keeps at most {MAX_HARNESSES} harnesses.")));
                }
                let name = new_name(original, params, None)?;
                original.group_candidate()?.with_harness(Harness::new(crate::fresh_id()?, name))
            }
            RENAME => {
                let id = resolve(original, params)?;
                let name = new_name(original, params, Some(id))?;
                let Some(previous) = original.harness(id) else { return Err(CommandError::InvalidParams("Unknown harness.".into())) };
                if previous.name == name {
                    return Ok(());
                }
                original.with_harness(Harness { name, ..previous.clone() })
            }
            DELETE => original.without_harness(resolve(original, params)?),
            IMPORT_WIREVIZ => {
                if original.harnesses().len() >= MAX_HARNESSES {
                    return Err(CommandError::CapExceeded(format!("A project keeps at most {MAX_HARNESSES} harnesses.")));
                }
                let name = new_name(original, params, None)?;
                let (harness, _) = super::import::wireviz::parse(params["yaml"].as_str().unwrap_or_default(), &name)?;
                original.group_candidate()?.with_harness(harness)
            }
            ADD_PLUG | ADD_WIRE | SET_ITEM | DELETE_ITEMS | ADD_ACCESSORY | IMPORT_FROMTO | PLUG_FROM_BOARD | MATE => {
                let id = resolve(original, params)?;
                let Some(harness) = original.harness(id) else { return Err(CommandError::InvalidParams("Unknown harness.".into())) };
                let mut next = match command {
                    ADD_PLUG => {
                        let mut next = harness.clone();
                        next.plugs.push(new_plug(harness, params)?);
                        next
                    }
                    ADD_WIRE => {
                        let mut next = harness.clone();
                        next.wires.push(new_wire(harness, &self.libraries, params)?);
                        next
                    }
                    SET_ITEM => set_item(harness, &self.libraries, params)?,
                    ADD_ACCESSORY => add_accessory(harness, params)?,
                    PLUG_FROM_BOARD => plug_from_board(harness, original, params)?,
                    MATE => mate(harness, original, params)?,
                    IMPORT_FROMTO => {
                        let separator = if params["separator"].as_str() == Some("\t") { b'\t' } else { b',' };
                        super::import::fromto::apply(harness, params["text"].as_str().unwrap_or_default(), separator)?
                    }
                    _ => delete_items(harness, params)?,
                };
                next.sort();
                if next == *harness {
                    return Ok(());
                }
                original.with_harness(next)
            }
            _ => return Err(CommandError::Unavailable(format!("{command} is not a harness edit."))),
        };
        super::model::validate(next.harnesses()).map_err(CommandError::InvalidParams)?;
        self.change(next)
    }

    /// Answer `harness.list` (ID, name, revision and item counts per harness), `harness.inspect`
    /// (one harness in full), `harness.bom` (its BOM rows) or `harness.export` (one output file),
    /// with the session revision.
    pub(crate) fn harness_query(&self, command: &str, params: &Value) -> Result<Value, CommandError> {
        let project = self.open_project()?;
        if matches!(command, BOM | EXPORT) {
            let harness = project.harness(resolve(project, params)?).ok_or_else(|| CommandError::InvalidParams("Unknown harness.".into()))?;
            let grid = super::bom::grid(harness);
            if command == EXPORT {
                let title = format!("{}-bom", crate::board::assembly::stem(&harness.name, None));
                return Ok(json!({"revision":self.revision(),"file":grid.file(title, params, 0)?.reply()}));
            }
            return Ok(json!({"revision":self.revision(),"columns":grid.header,"rows":grid.rows}));
        }
        if command == INSPECT {
            let id = resolve(project, params)?;
            let harness = project.inspected_harness(id);
            return Ok(json!({"revision":self.revision(),"harness":harness}));
        }
        let harnesses: Vec<_> = project
            .harnesses()
            .map(|harness| {
                json!({"id":harness.id,"name":harness.name,"revision":harness.revision,"plugs":harness.plugs.len(),"wires":harness.wires.len()})
            })
            .collect();
        Ok(json!({"revision":self.revision(),"harnesses":harnesses}))
    }

    /// The ID of the one harness in this project that `before` lacks, for the `harness.create` reply.
    pub(crate) fn created_harness(&self, before: &[Uuid]) -> Option<Uuid> {
        self.project.as_ref()?.harnesses().map(|harness| harness.id).find(|id| !before.contains(id))
    }

    /// The IDs of every plug and wire in the open project's harnesses.
    pub(crate) fn harness_item_ids(&self) -> BTreeSet<Uuid> {
        let Some(project) = self.project.as_ref() else { return BTreeSet::new() };
        project.harnesses().flat_map(|harness| harness.plugs.iter().map(|plug| plug.id).chain(harness.wires.iter().map(|wire| wire.id))).collect()
    }

    /// The reply field and `{id, designator}` of the one plug or wire that `before` lacks, for
    /// the `harness.add_plug` and `harness.add_wire` replies.
    pub(crate) fn created_harness_item(&self, before: &BTreeSet<Uuid>) -> (&'static str, Value) {
        let Some(project) = self.project.as_ref() else { return ("item", Value::Null) };
        for harness in project.harnesses() {
            if let Some(plug) = harness.plugs.iter().find(|plug| !before.contains(&plug.id)) {
                return ("plug", json!({"id":plug.id,"designator":plug.designator}));
            }
            if let Some(wire) = harness.wires.iter().find(|wire| !before.contains(&wire.id)) {
                return ("wire", json!({"id":wire.id,"designator":wire.designator}));
            }
        }
        ("item", Value::Null)
    }

    /// The IDs of the open project's harnesses, empty when no project is open.
    pub(crate) fn harness_ids(&self) -> Vec<Uuid> {
        self.project.as_ref().map(|project| project.harnesses().map(|harness| harness.id).collect()).unwrap_or_default()
    }
}
