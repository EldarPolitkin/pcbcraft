//! Harness edits and reads through the shared session: one revision check, one undo step.
use super::{
    commands::{
        ADD_ACCESSORY, ADD_INLINE, ADD_NODE, ADD_NOTE, ADD_PLUG, ADD_SEGMENT, ADD_SPLICE, ADD_VARIANT, ADD_WIRE, AUTO_LAYOUT, BOM, CATALOG,
        CAVITY_LOADS, CHECK, CREATE, CROSS_SECTION, DELETE, DELETE_ITEMS, DRESS, EXPORT, FIT_SEGMENT, FRAME, GROUP, IMPORT_FROMTO, IMPORT_WIREVIZ,
        INSPECT, MATE, MATING_PARTS, MAX_UM, MOVE_CONNECTIONS, PLUG_FROM_BOARD, RELEASE, RENAME, REVIEW_BOARDS, ROUTE_WIRE, SET_CAVITY, SET_ITEM,
        SET_SIGNALS, SET_VARIANT, SET_WAYPOINTS, SPLIT_SEGMENT, SPLIT_WIRE, SYNC_BOARDS, TRACE,
    },
    model::{
        Accessory, Cavity, Clip, Covering, CoveringKind, End, Gauge, GroupKind, Harness, ItemPart, Label, LabelOn, Length, LengthSource,
        MAX_CAVITIES, MAX_HARNESSES, MAX_ITEMS, Mate, Node, NodeAt, Plug, PlugKind, Qty, SHELL, Segment, TerminalKind, Um, Wire, next_designator,
        split_endpoint, valid_designator,
    },
};
use crate::{CommandError, Project, Session, library::sources::Catalog, netlist::DefinitionRef};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

/// A refusal with its stable harness reason first, such as `harness.unknown_cavity: ...`.
pub(super) fn refuse(reason: &str, message: String) -> CommandError {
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
    let item = ItemPart {
        description: text(params, "description"),
        manufacturer: text(params, "manufacturer"),
        mpn: text(params, "mpn"),
        ..ItemPart::default()
    };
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
pub(super) fn check_designator(harness: &Harness, designator: &str, except: Option<Uuid>) -> Result<(), CommandError> {
    if !valid_designator(designator) {
        return Err(refuse("harness.invalid_designator", format!("Designator {designator:?} must be 1-32 characters with no spaces or colons.")));
    }
    if harness.designated().any(|(id, name)| Some(id) != except && name.eq_ignore_ascii_case(designator)) {
        return Err(refuse("harness.designator_in_use", format!("Designator {designator} is already used in this harness.")));
    }
    Ok(())
}

/// Resolve an endpoint to a wire end of `harness`: a plug cavity such as `X1:6` (or a one-cavity
/// plug `T1`), a splice such as `S1`, or `open` for a free end.
pub(super) fn endpoint(harness: &Harness, text: &str) -> Result<End, CommandError> {
    let (reference, cavity) = split_endpoint(text);
    if cavity.is_none() && harness.plug(reference).is_none() {
        if let Some(splice) = harness.splice(reference) {
            return Ok(End::Splice { splice: splice.id });
        }
        if reference.eq_ignore_ascii_case("open") {
            return Ok(End::Open);
        }
    }
    let plug = harness.plug(reference).ok_or_else(|| refuse("harness.unknown_item", format!("No plug {reference} in this harness.")))?;
    let found = plug.cavity(cavity).ok_or_else(|| {
        refuse("harness.unknown_cavity", format!("Plug {} has no cavity {}.", plug.designator, cavity.unwrap_or("(name one, such as X1:1)")))
    })?;
    Ok(End::Cavity { plug: plug.id, cavity: found.name.clone() })
}

/// Refuse when a cavity plug seals the cavity `end`. A cavity that holds a wire takes another
/// one (a double crimp, a jumper, a daisy chain); `harness.check` warns past what its terminal takes.
pub(super) fn check_free(harness: &Harness, end: &End) -> Result<(), CommandError> {
    let End::Cavity { plug, cavity } = end else { return Ok(()) };
    let plugged = harness.plugs.iter().find(|item| item.id == *plug).and_then(|item| item.cavity(Some(cavity))).is_some_and(|found| found.plugged);
    if plugged {
        return Err(refuse("harness.cavity_in_use", format!("{} is sealed by a cavity plug; unplug it first.", harness.end_text(end))));
    }
    Ok(())
}

/// Build a new plug from `harness.add_plug` parameters.
fn new_plug(harness: &Harness, libraries: &Catalog, params: &Value) -> Result<Plug, CommandError> {
    if harness.plugs.len() >= MAX_ITEMS {
        return Err(CommandError::CapExceeded(format!("A harness keeps at most {MAX_ITEMS} plugs.")));
    }
    let kind = match params["kind"].as_str() {
        Some("terminal") => PlugKind::Terminal,
        _ => PlugKind::Connector,
    };
    // A catalog part gives its cavities and its sourcing text. A caller that names the cavities
    // itself, with no option or configuration, keeps the plain part reference of before the
    // catalog; only a count other than the part's is refused.
    let asks = ["option", "config", "allow_obsolete"].iter().any(|name| !params[*name].is_null());
    let reference = if params["part"].is_null() { None } else { Some(part(&params["part"])?) };
    let picked = match &reference {
        Some(reference) if params["cavities"].is_null() || asks => Some(super::catalog::pick(libraries, reference, params)?),
        _ => None,
    };
    let names: Vec<String> = match (&params["cavities"], &picked) {
        (Value::Null, Some(picked)) => picked.cavities.clone(),
        (Value::Null, None) => vec!["1".into()],
        (Value::Array(names), _) => names.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
        (count, _) => (1..=count.as_u64().unwrap_or(1).min(MAX_CAVITIES as u64)).map(|n| n.to_string()).collect(),
    };
    let of_part = match (&picked, &reference) {
        (Some(picked), _) => Some(picked.cavities.len()),
        (None, Some(reference)) => super::catalog::connector(libraries, reference).ok().map(|part| super::catalog::cavity_names(part).len()),
        (None, None) => None,
    };
    if let Some(count) = of_part.filter(|count| *count != names.len() && kind == PlugKind::Connector) {
        return Err(refuse(
            "harness.conflicting_params",
            format!("The part has {count} cavities and `cavities` asks for {}; give the part alone.", names.len()),
        ));
    }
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
            nc: false,
        })
        .collect();
    // Typed text wins over what the part gives.
    let typed = |name: &str, from_part: String| Some(text(params, name)).filter(|text| !text.is_empty()).unwrap_or(from_part);
    let item = match picked {
        Some(picked) => ItemPart {
            description: typed("description", picked.item.description.clone()),
            manufacturer: typed("manufacturer", picked.item.manufacturer.clone()),
            mpn: typed("mpn", picked.item.mpn.clone()),
            ..picked.item
        },
        None => ItemPart {
            part: if params["part"].is_null() { None } else { Some(part(&params["part"])?) },
            description: text(params, "description"),
            manufacturer: text(params, "manufacturer"),
            mpn: text(params, "mpn"),
            ..ItemPart::default()
        },
    };
    Ok(Plug {
        id: crate::fresh_id()?,
        photo: None,
        designator,
        kind,
        item,
        cavities,
        mates: None,
        accessories: Vec::new(),
        position: if params["position"].is_null() { None } else { Some(point(&params["position"])?) },
        terminal_kind: None,
        rotation: 0,
        card_width: None,
    })
}

/// Build a new wire from `harness.add_wire` parameters, checking both ends.
fn new_wire(harness: &Harness, libraries: &Catalog, params: &Value) -> Result<Wire, CommandError> {
    if harness.wires.len() >= MAX_ITEMS {
        return Err(CommandError::CapExceeded(format!("A harness keeps at most {MAX_ITEMS} wires.")));
    }
    let from = endpoint(harness, params["from"].as_str().unwrap_or_default())?;
    let to = endpoint(harness, params["to"].as_str().unwrap_or_default())?;
    if from == to {
        return Err(refuse("harness.same_cavity", "A wire needs two different ends; at most one may be open.".into()));
    }
    check_free(harness, &from)?;
    check_free(harness, &to)?;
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
    let wire = Wire {
        id: crate::fresh_id()?,
        designator,
        spec,
        gauge,
        color: text(params, "color"),
        stripe: text(params, "stripe"),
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
        waypoints: Vec::new(),
        idents: Vec::new(),
    };
    // The part text and typed length go through set_item's checks, so both commands bound them alike.
    let fields: Map<String, Value> = ["description", "manufacturer", "mpn", "length_um"]
        .iter()
        .filter_map(|&name| Some((name.to_owned(), params.get(name).filter(|value| !value.is_null())?.clone())))
        .collect();
    set_wire(harness, libraries, wire, &fields)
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
fn set_plug(harness: &Harness, libraries: &Catalog, mut plug: Plug, fields: &Map<String, Value>) -> Result<Plug, CommandError> {
    // A part change with `option` or `adopt_cavities` is a catalog pick: the plug takes the
    // part's sourcing text and, when asked, its cavities. A wired cavity is never lost.
    let option = fields.get("option").filter(|option| !option.is_null());
    let adopt = fields.get("adopt_cavities").is_some_and(|adopt| *adopt == Value::Bool(true));
    if option.is_some() || adopt {
        let reference = match fields.get("part").filter(|part| !part.is_null()) {
            Some(value) => part(value)?,
            None => plug
                .item
                .part
                .clone()
                .ok_or_else(|| refuse("harness.unknown_part", format!("{} has no part to take an option from.", plug.designator)))?,
        };
        let picked = super::catalog::pick(libraries, &reference, &json!({"option":option,"allow_obsolete":fields.get("allow_obsolete")}))?;
        plug.item = ItemPart { config: plug.item.config.clone(), ..picked.item };
        if adopt {
            if let Some(lost) = plug.cavities.iter().find(|cavity| {
                !picked.cavities.contains(&cavity.name) && cavity.name != SHELL && harness.wire_on(plug.id, &cavity.name, None).is_some()
            }) {
                return Err(refuse(
                    "harness.cavity_in_use",
                    format!("{}:{} holds a wire and the new part has no cavity {}; move the wire first.", plug.designator, lost.name, lost.name),
                ));
            }
            let shell = plug.cavities.iter().find(|cavity| cavity.name == SHELL).cloned();
            let kept = std::mem::take(&mut plug.cavities);
            plug.cavities = picked
                .cavities
                .iter()
                .map(|name| {
                    kept.iter().find(|cavity| cavity.name == *name).cloned().unwrap_or(Cavity {
                        name: name.clone(),
                        label: String::new(),
                        contact: None,
                        plugged: false,
                        nc: false,
                    })
                })
                .chain(shell)
                .collect();
            if let Some(mate) = plug.mates.as_mut() {
                mate.pin_map.retain(|cavity, _| picked.cavities.contains(cavity));
            }
        }
    }
    for (name, value) in fields {
        match name.as_str() {
            "option" | "adopt_cavities" | "allow_obsolete" => {}
            "part" if option.is_some() || adopt => {}
            "designator" => {
                let designator = field_text(name, value)?;
                check_designator(harness, &designator, Some(plug.id))?;
                plug.designator = designator;
            }
            "description" => plug.item.description = field_text(name, value)?,
            "manufacturer" => plug.item.manufacturer = field_text(name, value)?,
            "mpn" => plug.item.mpn = field_text(name, value)?,
            "photo" => {
                let text = value.as_str().ok_or_else(|| refuse("harness.invalid_photo", "A connector photo must be base64 PNG text.".into()))?;
                super::wiring::check_plug_photo(text).map_err(|reason| refuse("harness.invalid_photo", reason.into()))?;
                plug.photo = (!text.is_empty()).then(|| text.into());
            }
            "part" if value.is_null() => plug.item.part = None,
            "part" => plug.item.part = Some(part(value)?),
            "terminal_kind" if value.is_null() => plug.terminal_kind = None,
            "terminal_kind" => {
                let name = field_text(name, value)?;
                plug.terminal_kind = Some(TerminalKind::parse(&name).ok_or_else(|| {
                    refuse("harness.unknown_kind", format!("No terminal kind {name}; use ring, spade, ferrule, quick_connect or loose."))
                })?);
            }
            "labels" => {
                let labels = value
                    .as_array()
                    .filter(|labels| labels.len() <= plug.cavities.len())
                    .ok_or_else(|| refuse("harness.invalid_cavities", format!("Field labels must list at most {} labels.", plug.cavities.len())))?;
                for (cavity, label) in plug.cavities.iter_mut().zip(labels) {
                    cavity.label = field_text("labels", label)?;
                }
            }
            "rotation" => {
                plug.rotation = value
                    .as_u64()
                    .filter(|turn| [0, 90, 180, 270].contains(turn))
                    .and_then(|turn| u16::try_from(turn).ok())
                    .ok_or_else(|| refuse("harness.invalid_rotation", "Field rotation must be 0, 90, 180 or 270.".into()))?;
            }
            "card_width" if value.is_null() => plug.card_width = None,
            "card_width" => {
                plug.card_width = Some(
                    value
                        .as_u64()
                        .filter(|width| (80..=600).contains(width))
                        .and_then(|width| u32::try_from(width).ok())
                        .ok_or_else(|| refuse("harness.invalid_width", "Field card_width must be 80 to 600 points.".into()))?,
                );
            }
            "shell" => {
                let wanted = value.as_bool().ok_or_else(|| CommandError::InvalidParams("Field shell must be true or false.".into()))?;
                let has = plug.cavity(Some(SHELL)).is_some();
                if wanted && !has {
                    if plug.cavities.len() >= MAX_CAVITIES {
                        return Err(refuse("harness.invalid_cavities", format!("A plug has at most {MAX_CAVITIES} cavities.")));
                    }
                    plug.cavities.push(Cavity { name: SHELL.into(), label: "Shell".into(), contact: None, plugged: false, nc: false });
                } else if !wanted && has {
                    if let Some(wire) = harness.wire_on(plug.id, SHELL, None) {
                        return Err(refuse(
                            "harness.cavity_in_use",
                            format!("{}:shell holds wire {}; delete it first.", plug.designator, wire.designator),
                        ));
                    }
                    plug.cavities.retain(|cavity| cavity.name != SHELL);
                }
            }
            "position" if value.is_null() => plug.position = None,
            "position" => plug.position = Some(point(value)?),
            "config" if value.is_null() => plug.item.config.clear(),
            "config" => plug.item.config = field_text(name, value)?,
            // Null unmates the plug; `harness.mate` makes a mate.
            "mates" if value.is_null() => plug.mates = None,
            other => return Err(refuse("harness.unknown_field", format!("A plug has no field {other}."))),
        }
    }
    // Checked last, so a part and its configuration can change in one call.
    let offered = super::config::configurations(&plug);
    if !plug.item.config.is_empty() && !offered.contains(&plug.item.config) {
        let names = if offered.is_empty() { "none".to_owned() } else { offered.join(", ") };
        return Err(refuse(
            "harness.unknown_config",
            format!("{} has no configuration {}; its part offers {names}.", plug.designator, plug.item.config),
        ));
    }
    Ok(plug)
}

/// Apply `harness.set_item` fields to one wire.
fn set_wire(harness: &Harness, libraries: &Catalog, mut wire: Wire, fields: &Map<String, Value>) -> Result<Wire, CommandError> {
    // The length first, so a tolerance in the same call applies to it.
    let mut fields: Vec<_> = fields.iter().collect();
    fields.sort_by_key(|(name, _)| name.as_str() != "length_um");
    for (name, value) in fields {
        match name.as_str() {
            "designator" => {
                let designator = field_text(name, value)?;
                check_designator(harness, &designator, Some(wire.id))?;
                wire.designator = designator;
            }
            "color" => wire.color = field_text(name, value)?,
            "stripe" => wire.stripe = field_text(name, value)?,
            // One end moves to a cavity, a splice or open; the route goes when it no longer fits.
            "from" | "to" => {
                let end =
                    endpoint(harness, value.as_str().ok_or_else(|| CommandError::InvalidParams(format!("Field {name} must be an endpoint.")))?)?;
                check_free(harness, &end)?;
                if name == "from" {
                    wire.from = end
                } else {
                    wire.to = end
                }
                if wire.from == wire.to {
                    return Err(refuse("harness.same_cavity", "A wire needs two different ends; at most one may be open.".into()));
                }
                if !wire.path.is_empty() && super::geometry::route(harness, &wire, &wire.path).is_err() {
                    wire.path.clear();
                    if let Some(length) = wire.length.as_mut() {
                        length.source = LengthSource::Typed;
                    }
                }
            }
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
                // The spec's own maker and MPN win; a spec with none leaves what the wire had.
                let kept = if spec.item.mpn.is_empty() {
                    (wire.spec.manufacturer, wire.spec.mpn)
                } else {
                    (spec.item.manufacturer.clone(), spec.item.mpn.clone())
                };
                wire.spec = ItemPart { manufacturer: kept.0, mpn: kept.1, ..spec.item };
                wire.gauge = spec.gauge;
                wire.od_um = spec.od_um;
            }
            "spare" => wire.spare = value.as_bool().ok_or_else(|| CommandError::InvalidParams("Field spare must be true or false.".into()))?,
            "description" => wire.spec.description = field_text(name, value)?,
            "manufacturer" => wire.spec.manufacturer = field_text(name, value)?,
            "mpn" => wire.spec.mpn = field_text(name, value)?,
            "od_um" if value.is_null() => wire.od_um = None,
            "od_um" => wire.od_um = Some(um(name, value)?),
            "strip_um" => wire.strip_um = ends_um(name, value)?,
            "slack_um" => wire.slack_um = ends_um(name, value)?,
            "length_um" | "plus_um" | "minus_um" if !wire.path.is_empty() => {
                return Err(refuse(
                    "harness.length_from_path",
                    format!("{} is routed, so its length is its path; change the segments, or route it with no segments.", wire.designator),
                ));
            }
            "length_um" if value.is_null() => wire.length = None,
            "length_um" => {
                let nominal_um = um(name, value)?;
                let (plus_um, minus_um) = wire.length.map_or((0, 0), |length| (length.plus_um, length.minus_um));
                wire.length = Some(Length { nominal_um, plus_um, minus_um, source: LengthSource::Typed });
            }
            "plus_um" | "minus_um" => {
                let tolerance = um(name, value)?;
                let length = wire
                    .length
                    .as_mut()
                    .ok_or_else(|| refuse("harness.invalid_length", format!("{} has no length; set length_um first.", wire.designator)))?;
                if name == "plus_um" {
                    length.plus_um = tolerance;
                } else {
                    length.minus_um = tolerance;
                }
            }
            "idents" => {
                let idents = value
                    .as_array()
                    .filter(|idents| idents.len() <= 8)
                    .ok_or_else(|| CommandError::InvalidParams("Field idents must list up to 8 texts.".into()))?;
                wire.idents = idents.iter().map(|ident| field_text("idents", ident)).collect::<Result<_, _>>()?;
            }
            other => return Err(refuse("harness.unknown_field", format!("A wire has no field {other}."))),
        }
    }
    Ok(wire)
}

/// Read a length field in micrometres, 0 to 1 km.
pub(super) fn um(name: &str, value: &Value) -> Result<Um, CommandError> {
    value
        .as_i64()
        .filter(|um| (0..=MAX_UM).contains(um))
        .ok_or_else(|| refuse("harness.invalid_length", format!("Field {name} must be a length in micrometres, 0 to {MAX_UM}.")))
}

/// Read a `[from end, to end]` pair of lengths in micrometres, such as a wire's strip or slack.
fn ends_um(name: &str, value: &Value) -> Result<[Um; 2], CommandError> {
    match value.as_array().map(Vec::as_slice) {
        Some([a, b]) => Ok([um(name, a)?, um(name, b)?]),
        _ => Err(refuse("harness.invalid_length", format!("Field {name} must be [from end, to end] in micrometres."))),
    }
}

/// Apply `harness.set_item` fields to one segment: its length and tolerance.
fn set_segment(mut segment: Segment, fields: &Map<String, Value>) -> Result<Segment, CommandError> {
    for (name, value) in fields {
        match name.as_str() {
            "length_um" => segment.length.nominal_um = um(name, value)?,
            "plus_um" => segment.length.plus_um = um(name, value)?,
            "minus_um" => segment.length.minus_um = um(name, value)?,
            other => return Err(refuse("harness.unknown_field", format!("A segment has no field {other}."))),
        }
    }
    Ok(segment)
}

/// Apply `harness.set_item` fields to one node: its name and drawing position.
fn set_node(harness: &Harness, mut node: Node, fields: &Map<String, Value>) -> Result<Node, CommandError> {
    for (name, value) in fields {
        match name.as_str() {
            "name" => {
                let text = field_text(name, value)?;
                check_node_name(harness, &text, Some(node.id))?;
                node.name = text;
            }
            "position" => node.position = point(value)?,
            other => return Err(refuse("harness.unknown_field", format!("A node has no field {other}."))),
        }
    }
    Ok(node)
}

/// Read a drawing position `[x, y]` in micrometres.
pub(super) fn point(value: &Value) -> Result<[Um; 2], CommandError> {
    let fits = |value: &Value| value.as_i64().filter(|um| um.abs() <= MAX_UM);
    match value.as_array().map(Vec::as_slice) {
        Some([x, y]) => fits(x).zip(fits(y)).map(|(x, y)| [x, y]),
        _ => None,
    }
    .ok_or_else(|| CommandError::InvalidParams(format!("A position must be [x, y] in micrometres, each within {MAX_UM}.")))
}

/// Check a node name: valid characters and used by no other node, plug, wire, group or splice.
pub(super) fn check_node_name(harness: &Harness, name: &str, except: Option<Uuid>) -> Result<(), CommandError> {
    check_designator(harness, name, None)?;
    if harness.nodes.iter().any(|node| Some(node.id) != except && node.name.eq_ignore_ascii_case(name)) {
        return Err(refuse("harness.designator_in_use", format!("Node name {name} is already used in this harness.")));
    }
    Ok(())
}

/// The harness after `harness.add_node`: a node at a drawing position, optionally where a plug
/// or a splice sits. One node per plug or splice.
fn add_node(harness: &Harness, params: &Value) -> Result<Harness, CommandError> {
    if harness.nodes.len() >= MAX_ITEMS {
        return Err(CommandError::CapExceeded(format!("A harness keeps at most {MAX_ITEMS} nodes.")));
    }
    let position = point(&params["position"])?;
    let at = match params["at"].as_str() {
        None => None,
        Some(reference) => Some(match (harness.plug(reference), harness.splice(reference)) {
            (Some(plug), _) => NodeAt::Plug(plug.id),
            (None, Some(splice)) => NodeAt::Splice(splice.id),
            (None, None) => return Err(refuse("harness.unknown_item", format!("No plug or splice {reference} in this harness."))),
        }),
    };
    if let Some(node) = at.and_then(|at| harness.nodes.iter().find(|node| node.at == Some(at))) {
        return Err(refuse("harness.node_in_use", format!("Node {} already sits at {}.", node.name, params["at"].as_str().unwrap_or_default())));
    }
    let name = match params["name"].as_str().map(str::trim) {
        Some(name) if !name.is_empty() => name.to_owned(),
        _ => next_designator("N", harness.nodes.iter().map(|node| node.name.as_str()).chain(harness.designators())),
    };
    check_node_name(harness, &name, None)?;
    let mut next = harness.clone();
    next.nodes.push(Node { id: crate::fresh_id()?, name, position, at });
    Ok(next)
}

/// The harness after `harness.add_segment`: a segment of typed length and tolerance between two
/// nodes. A harness is a tree, so a segment that closes a loop is refused. With `route`, the
/// unrouted wires whose tree path now runs over it are routed.
fn add_segment(harness: &Harness, params: &Value) -> Result<Harness, CommandError> {
    if harness.segments.len() >= MAX_ITEMS {
        return Err(CommandError::CapExceeded(format!("A harness keeps at most {MAX_ITEMS} segments.")));
    }
    let node = |name: &str| {
        let reference = params[name].as_str().unwrap_or_default();
        harness.node(reference).map(|node| node.id).ok_or_else(|| refuse("harness.unknown_item", format!("No node {reference} in this harness.")))
    };
    let (from, to) = (node("from")?, node("to")?);
    if super::geometry::closes_loop(harness, from, to) {
        return Err(refuse("harness.topology_cycle", "A harness is a tree: these nodes are the same or already joined.".into()));
    }
    let tolerance = |name: &str| if params[name].is_null() { Ok(0) } else { um(name, &params[name]) };
    let length = Length {
        nominal_um: um("length_um", &params["length_um"])?,
        plus_um: tolerance("plus_um")?,
        minus_um: tolerance("minus_um")?,
        source: LengthSource::Typed,
    };
    let mut next = harness.clone();
    let id = crate::fresh_id()?;
    next.segments.push(Segment { id, from, to, length, coverings: Vec::new(), waypoints: Vec::new() });
    if params["route"].as_bool() == Some(true) {
        super::drawing::route_over(&mut next, id);
    }
    Ok(next)
}

/// The harness after `harness.route_wire`: the wire runs along the given segments, or along the
/// one tree path between its end nodes when none are given. Its length then follows the path. An
/// empty list unroutes it and keeps the last length as a typed one.
fn route_wire(harness: &Harness, params: &Value) -> Result<Harness, CommandError> {
    let reference = params["wire"].as_str().unwrap_or_default();
    let wire = harness.wire(reference).ok_or_else(|| refuse("harness.unknown_item", format!("No wire {reference} in this harness.")))?;
    let path = match params["segments"].as_array() {
        None => super::geometry::auto_route(harness, wire),
        Some(references) => {
            let mut segments = Vec::new();
            for reference in references.iter().filter_map(Value::as_str) {
                let segment =
                    harness.segment(reference).ok_or_else(|| refuse("harness.unknown_item", format!("No segment {reference} in this harness.")))?;
                segments.push(segment.id);
            }
            super::geometry::route(harness, wire, &segments)
        }
    }
    .map_err(|(reason, message)| refuse(reason, message))?;
    let mut next = harness.clone();
    if let Some(slot) = next.wires.iter_mut().find(|item| item.id == wire.id) {
        if path.is_empty()
            && let Some(length) = slot.length.as_mut()
        {
            length.source = LengthSource::Typed;
        }
        slot.path = path;
    }
    Ok(next)
}

/// Update one covering in place; verify both ends against the segment before changing the document.
fn set_covering(segment: &Segment, index: usize, libraries: &Catalog, fields: &Map<String, Value>) -> Result<Covering, CommandError> {
    let mut covering = segment.coverings[index].clone();
    if let Some(value) = fields.get("part") {
        let part = part(value)?;
        let key = crate::library::parts::Reference { library: part.library.clone(), id: part.id.clone(), revision: part.revision };
        let resolved = libraries.resolve_part(&key).map_err(|why| refuse("harness.unknown_part", why))?;
        if super::catalog::kind(resolved) != Some(super::catalog::PartKind::Covering) {
            return Err(refuse("harness.invalid_spec", format!("{} is not a covering.", resolved.definition.name)));
        }
        let spec = super::library::dress_spec(libraries, &part).map_err(|why| refuse("harness.invalid_spec", why))?;
        covering.kind = spec.kind.as_deref().and_then(CoveringKind::parse).unwrap_or_default();
        covering.inner_d_um = spec.lengths.get(super::library::INNER_DIAMETER_MAX).copied().unwrap_or_default();
        covering.wall_um = spec.lengths.get(super::library::WALL).copied().unwrap_or_else(|| covering.kind.default_wall_um());
        if covering.item.part.as_ref() != Some(&part) {
            covering.item = spec.item;
        }
        if let Some(option) = fields.get("option") {
            let mpn = field_text("option", option)?;
            let offered = super::catalog::options(libraries, resolved);
            let selected = offered
                .iter()
                .find(|option| option.mpn == mpn)
                .ok_or_else(|| refuse("harness.unknown_option", format!("Unknown covering MPN {mpn}.")))?;
            covering.item.manufacturer = selected.manufacturer.clone();
            covering.item.mpn = selected.mpn.clone();
            covering.item.ppn = super::catalog::ppn(selected);
        }
    }
    for (name, value) in fields {
        match name.as_str() {
            "part" => {}
            "option" if fields.contains_key("part") => {}
            "description" => covering.item.description = field_text(name, value)?,
            "manufacturer" => covering.item.manufacturer = field_text(name, value)?,
            "mpn" => covering.item.mpn = field_text(name, value)?,
            "start_um" => covering.start_um = on_segment(segment, name, um(name, value)?)?,
            "end_um" => covering.end_um = on_segment(segment, name, um(name, value)?)?,
            _ => return Err(refuse("harness.unknown_field", format!("A covering has no field {name} without a matching part."))),
        }
    }
    if covering.start_um >= covering.end_um {
        return Err(refuse("harness.range_outside_segment", "The covering must end after it starts.".into()));
    }
    Ok(covering)
}

/// The harness after `harness.set_item`.
fn set_item(harness: &Harness, libraries: &Catalog, params: &Value) -> Result<Harness, CommandError> {
    let reference = params["item"].as_str().unwrap_or_default();
    let fields = params["fields"].as_object().ok_or_else(|| CommandError::InvalidParams("`fields` must be an object.".into()))?;
    let mut next = harness.clone();
    if let Some(note) = harness.notes.iter().find(|note| note.designator.eq_ignore_ascii_case(reference) || note.id.to_string() == reference) {
        let changed = super::wiring::set_note(harness, note.clone(), fields)?;
        if let Some(slot) = next.notes.iter_mut().find(|item| item.id == note.id) {
            *slot = changed;
        }
    } else if let Some(plug) = harness.plug(reference) {
        super::wiring::check_unlocked(harness, &[plug.id])?;
        let changed = set_plug(harness, libraries, plug.clone(), fields)?;
        let photo_grew = changed.photo.as_deref().map_or(0, str::len) > plug.photo.as_deref().map_or(0, str::len);
        if let Some(slot) = next.plugs.iter_mut().find(|item| item.id == plug.id) {
            *slot = changed;
        }
        if photo_grew && next.encode().map_err(CommandError::Unavailable)?.len() > crate::persistence::MAX_DOCUMENT_BYTES {
            return Err(CommandError::CapExceeded("Adding this photo would exceed the harness document size limit.".into()));
        }
    } else if let Some(wire) = harness.wire(reference) {
        let changed = set_wire(harness, libraries, wire.clone(), fields)?;
        if let Some(slot) = next.wires.iter_mut().find(|item| item.id == wire.id) {
            *slot = changed;
        }
    } else if let Some(segment) = harness.segment(reference) {
        let changed = set_segment(segment.clone(), fields)?;
        if let Some(slot) = next.segments.iter_mut().find(|item| item.id == segment.id) {
            *slot = changed;
        }
    } else if let Some(node) = harness.node(reference) {
        let changed = set_node(harness, node.clone(), fields)?;
        if let Some(slot) = next.nodes.iter_mut().find(|item| item.id == node.id) {
            *slot = changed;
        }
    } else if let Some(index) =
        harness.groups.iter().position(|group| group.designator.eq_ignore_ascii_case(reference) || group.id.to_string() == reference)
    {
        let mut fields = fields.clone();
        let group = &mut next.groups[index];
        if let Some(references) = fields.remove("members") {
            group.members = group_members(harness, &group.kind, &references, Some(group.id))?;
            if matches!(group.kind, GroupKind::Cable { .. }) {
                for wire in &mut next.wires {
                    match (group.members.contains(&wire.id), wire.group == Some(group.id)) {
                        (true, _) => wire.group = Some(group.id),
                        (false, true) => wire.group = None,
                        (false, false) => {}
                    }
                }
            }
        }
        // A shield also takes its drain wire and where it terminates.
        if let GroupKind::Shield { drain, termination } = &mut group.kind {
            if let Some(value) = fields.remove("drain") {
                *drain = match value.as_str() {
                    Some(wire) => {
                        Some(harness.wire(wire).ok_or_else(|| refuse("harness.unknown_item", format!("No drain wire {wire} in this harness.")))?.id)
                    }
                    None if value.is_null() => None,
                    None => return Err(CommandError::InvalidParams("Field drain must be a wire or null.".into())),
                };
            }
            if let Some(value) = fields.remove("termination") {
                *termination = match value.as_str() {
                    Some(text) => endpoint(harness, text)?,
                    None if value.is_null() => End::Open,
                    None => return Err(CommandError::InvalidParams("Field termination must be a cavity, a splice, open or null.".into())),
                };
            }
        }
        set_part_item(harness, group.id, &mut group.designator, &mut group.item, &fields)?;
    } else if let Some(index) =
        harness.splices.iter().position(|splice| splice.designator.eq_ignore_ascii_case(reference) || splice.id.to_string() == reference)
    {
        let mut fields = fields.clone();
        let splice = &mut next.splices[index];
        if let Some(value) = fields.remove("position") {
            splice.position = if value.is_null() { None } else { Some(point(&value)?) };
        }
        set_part_item(harness, splice.id, &mut splice.designator, &mut splice.item, &fields)?;
    } else if let Some((segment, index)) = harness
        .segments
        .iter()
        .find_map(|segment| segment.coverings.iter().position(|covering| covering.id.to_string() == reference).map(|index| (segment, index)))
    {
        let covering = set_covering(segment, index, libraries, fields)?;
        if let Some(slot) = next.segments.iter_mut().find(|item| item.id == segment.id) {
            slot.coverings[index] = covering;
        }
    } else if let Some(index) =
        harness.clips.iter().position(|clip| clip.designator.eq_ignore_ascii_case(reference) || clip.id.to_string() == reference)
    {
        let mut fields = fields.clone();
        let clip = &mut next.clips[index];
        if let Some(value) = fields.remove("at_um") {
            let segment = harness.segments.iter().find(|segment| segment.id == clip.segment);
            let at_um = um("at_um", &value)?;
            clip.at_um = segment.map_or(Ok(at_um), |segment| on_segment(segment, "at_um", at_um))?;
        }
        set_part_item(harness, clip.id, &mut clip.designator, &mut clip.item, &fields)?;
    } else if let Some(index) =
        harness.labels.iter().position(|label| label.designator.eq_ignore_ascii_case(reference) || label.id.to_string() == reference)
    {
        let mut fields = fields.clone();
        let label = &mut next.labels[index];
        if let Some(value) = fields.remove("text") {
            label.text = field_text("text", &value)?;
        }
        if let Some(value) = fields.remove("at_um") {
            let LabelOn::Segment(on, _) = label.on else {
                return Err(refuse("harness.unknown_field", format!("{} is on a wire or a plug, not at a point of a segment.", label.designator)));
            };
            let at_um = um("at_um", &value)?;
            let at_um = harness.segments.iter().find(|segment| segment.id == on).map_or(Ok(at_um), |segment| on_segment(segment, "at_um", at_um))?;
            label.on = LabelOn::Segment(on, at_um);
        }
        set_part_item(harness, label.id, &mut label.designator, &mut label.item, &fields)?;
    } else if let Some(index) =
        harness.inlines.iter().position(|inline| inline.designator.eq_ignore_ascii_case(reference) || inline.id.to_string() == reference)
    {
        let mut fields = fields.clone();
        let inline = &mut next.inlines[index];
        if let Some(value) = fields.remove("value") {
            inline.value = field_text("value", &value)?;
        }
        set_part_item(harness, inline.id, &mut inline.designator, &mut inline.item, &fields)?;
    } else {
        return Err(refuse(
            "harness.unknown_item",
            format!("No plug, wire, cable, splice, clip, label, inline part, segment, node or note {reference} in this harness."),
        ));
    }
    Ok(next)
}

/// Apply `harness.set_item` fields to a cable, pair, shield or splice: its designator and the
/// part text. Any other field is refused with `harness.unknown_field`.
fn set_part_item(harness: &Harness, id: Uuid, designator: &mut String, item: &mut ItemPart, fields: &Map<String, Value>) -> Result<(), CommandError> {
    for (name, value) in fields {
        match name.as_str() {
            "designator" => {
                let text = field_text(name, value)?;
                check_designator(harness, &text, Some(id))?;
                *designator = text;
            }
            "description" => item.description = field_text(name, value)?,
            "manufacturer" => item.manufacturer = field_text(name, value)?,
            "mpn" => item.mpn = field_text(name, value)?,
            _ => return Err(refuse("harness.unknown_field", format!("Field {name} cannot be set on this item."))),
        }
    }
    Ok(())
}

/// The harness after `harness.delete_items`. A plug or splice that keeps a wire is refused,
/// except a splice of exactly two wires, which merges them; groups lose deleted members and go
/// when they have none left. Nodes and segments go through `drawing::delete_layout`.
fn delete_items(harness: &Harness, params: &Value) -> Result<Harness, CommandError> {
    let (mut items, mut nodes, mut segments) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    for reference in params["items"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        match (item_id(harness, reference), harness.node(reference), harness.segment(reference)) {
            (Ok(id), ..) => items.insert(id),
            (Err(_), Some(node), _) => nodes.insert(node.id),
            (Err(_), None, Some(segment)) => segments.insert(segment.id),
            (Err(error), None, None) => return Err(error),
        };
    }
    super::wiring::check_unlocked(harness, &items.iter().copied().collect::<Vec<_>>())?;
    let mut next = harness.clone();
    super::drawing::merge_splices(&mut next, &items);
    let ends_on = |end: &End| match end {
        End::Cavity { plug, .. } => items.contains(plug),
        End::Splice { splice } => items.contains(splice),
        End::Open => false,
    };
    if let Some(wire) = next.wires.iter().find(|wire| !items.contains(&wire.id) && (ends_on(&wire.from) || ends_on(&wire.to))) {
        let item = [&wire.from, &wire.to].into_iter().find(|end| ends_on(end)).map(|end| next.end_text(end)).unwrap_or_default();
        return Err(refuse("harness.item_in_use", format!("Wire {} ends on {item}; delete it too, or first.", wire.designator)));
    }
    next.plugs.retain(|plug| !items.contains(&plug.id));
    next.wires.retain(|wire| !items.contains(&wire.id));
    next.groups.retain(|group| !items.contains(&group.id));
    next.splices.retain(|splice| !items.contains(&splice.id));
    next.clips.retain(|clip| !items.contains(&clip.id));
    next.labels.retain(|label| !items.contains(&label.id));
    next.inlines.retain(|inline| !items.contains(&inline.id));
    next.notes.retain(|note| !items.contains(&note.id));
    next.frames.retain(|frame| !items.contains(&frame.id));
    for segment in &mut next.segments {
        segment.coverings.retain(|covering| !items.contains(&covering.id));
    }
    super::drawing::delete_layout(&mut next, &nodes, &segments);
    prune(&mut next);
    super::variant::prune_variants(&mut next);
    Ok(next)
}

/// The plug, wire, group, splice, clip, label or covering a reference names: its UUID or its
/// designator without regard to case. Else refused with `harness.unknown_item`.
pub(super) fn item_id(harness: &Harness, reference: &str) -> Result<Uuid, CommandError> {
    let id = Uuid::parse_str(reference).ok();
    let found = harness.designated().find(|(item, designator)| id == Some(*item) || designator.eq_ignore_ascii_case(reference)).map(|(item, _)| item);
    found
        .or(id.filter(|id| harness.variant_items().contains(id)))
        .ok_or_else(|| refuse("harness.unknown_item", format!("No plug, wire, group, splice, clip, label or covering {reference} in this harness.")))
}

/// Drop references to deleted items: group members, a wire's cable, a shield's drain and
/// termination. A group left with no members goes too, and so on up, so a shield over a deleted
/// cable goes with it.
pub(super) fn prune(harness: &mut Harness) {
    loop {
        let wires: BTreeSet<Uuid> = harness.wires.iter().map(|wire| wire.id).collect();
        let groups: BTreeSet<Uuid> = harness.groups.iter().map(|group| group.id).collect();
        let plugs: BTreeSet<Uuid> = harness.plugs.iter().map(|plug| plug.id).collect();
        let splices: BTreeSet<Uuid> = harness.splices.iter().map(|splice| splice.id).collect();
        for group in &mut harness.groups {
            group.members.retain(|member| wires.contains(member) || groups.contains(member));
            if let GroupKind::Shield { drain, termination } = &mut group.kind {
                drain.take_if(|drain| !wires.contains(drain));
                let gone = match termination {
                    End::Cavity { plug, .. } => !plugs.contains(plug),
                    End::Splice { splice } => !splices.contains(splice),
                    End::Open => false,
                };
                if gone {
                    *termination = End::Open;
                }
            }
        }
        let before = harness.groups.len();
        harness.groups.retain(|group| !group.members.is_empty());
        if harness.groups.len() == before {
            break;
        }
    }
    let groups: BTreeSet<Uuid> = harness.groups.iter().map(|group| group.id).collect();
    for wire in &mut harness.wires {
        wire.group.take_if(|group| !groups.contains(group));
    }
    // A node whose plug or splice went stays as a breakout point.
    let (plugs, splices): (BTreeSet<Uuid>, BTreeSet<Uuid>) =
        (harness.plugs.iter().map(|plug| plug.id).collect(), harness.splices.iter().map(|splice| splice.id).collect());
    for node in &mut harness.nodes {
        node.at.take_if(|at| match at {
            NodeAt::Plug(plug) => !plugs.contains(plug),
            NodeAt::Splice(splice) => !splices.contains(splice),
            NodeAt::Clip(_) => false,
        });
    }
    super::wiring::prune(harness);
    // A label goes with the wire or plug it is on.
    let wires: BTreeSet<Uuid> = harness.wires.iter().map(|wire| wire.id).collect();
    harness.labels.retain(|label| match label.on {
        LabelOn::Wire(wire) => wires.contains(&wire),
        LabelOn::Plug(plug) => plugs.contains(&plug),
        LabelOn::Segment(..) => true,
    });
}

/// A point or a range end on `segment`, refused with `harness.range_outside_segment` when it lies
/// past the segment's nominal length.
fn on_segment(segment: &Segment, name: &str, um: Um) -> Result<Um, CommandError> {
    if um > segment.length.nominal_um {
        return Err(refuse(
            "harness.range_outside_segment",
            format!("{name} {um} um is past the end of the segment, which is {} um long.", segment.length.nominal_um),
        ));
    }
    Ok(um)
}

/// The sourcing record of a dress item, its part's stated lengths and covering kind: from its `part`, then its
/// own `description`, `manufacturer` and `mpn` over the part's.
fn dress_item(libraries: &Catalog, fields: &Value) -> Result<super::library::DressSpec, CommandError> {
    let mut spec = if fields["part"].is_null() {
        super::library::DressSpec { item: ItemPart::default(), lengths: BTreeMap::new(), kind: None }
    } else {
        super::library::dress_spec(libraries, &part(&fields["part"])?).map_err(|reason| refuse("harness.invalid_spec", reason))?
    };
    let item = &mut spec.item;
    for (name, slot) in [("description", &mut item.description), ("manufacturer", &mut item.manufacturer), ("mpn", &mut item.mpn)] {
        if let Some(text) = fields[name].as_str().map(str::trim).filter(|text| !text.is_empty()) {
            *slot = text.to_owned();
        }
    }
    Ok(spec)
}

/// A length field of a dress object, else the part's `field`, else zero.
fn dress_um(fields: &Value, name: &str, part: &BTreeMap<&'static str, Um>, field: &str) -> Um {
    fields[name].as_i64().or_else(|| part.get(field).copied()).unwrap_or(0)
}

/// The harness after `harness.dress`: one covering over a range of a segment, one clip at a point
/// of it, or one label on a wire, a plug or a point of a segment.
fn dress(harness: &Harness, libraries: &Catalog, params: &Value) -> Result<Harness, CommandError> {
    use super::library::{BUNDLE_MAX, BUNDLE_MIN, INNER_DIAMETER_MAX, WALL};
    let given: Vec<&str> = ["covering", "clip", "label"].into_iter().filter(|name| !params[*name].is_null()).collect();
    let [kind] = given[..] else {
        return Err(CommandError::InvalidParams("Give exactly one of covering, clip or label.".into()));
    };
    let fields = &params[kind];
    let segment = match params["segment"].as_str() {
        Some(reference) => {
            Some(harness.segment(reference).ok_or_else(|| refuse("harness.unknown_item", format!("No segment {reference} in this harness.")))?)
        }
        None => None,
    };
    let needs_segment = || segment.ok_or_else(|| CommandError::InvalidParams(format!("A {kind} needs `segment`, such as N1-N2.")));
    let super::library::DressSpec { item, lengths, kind: part_kind } = dress_item(libraries, fields)?;
    let mut next = harness.clone();
    match kind {
        "covering" => {
            let segment = needs_segment()?;
            let (start_um, end_um) = (dress_um(fields, "start_um", &lengths, ""), dress_um(fields, "end_um", &lengths, ""));
            if start_um >= end_um {
                return Err(refuse("harness.range_outside_segment", format!("A covering must end after it starts ({start_um} to {end_um} um).")));
            }
            on_segment(segment, "end_um", end_um)?;
            // The kind given, else the part's, else other; the wall given, else the part's, else the kind's.
            let kind = match fields["kind"].as_str().or(part_kind.as_deref()) {
                Some(name) => CoveringKind::parse(name).ok_or_else(|| {
                    refuse(
                        "harness.unknown_kind",
                        format!("No covering kind {name}; use heat_shrink, tape, corrugated, spiral, tubing, braid or other."),
                    )
                })?,
                None => CoveringKind::Other,
            };
            let wall_um = fields["wall_um"].as_i64().or_else(|| lengths.get(WALL).copied()).unwrap_or_else(|| kind.default_wall_um());
            let covering = Covering {
                id: crate::fresh_id()?,
                kind,
                inner_d_um: dress_um(fields, "inner_d_um", &lengths, INNER_DIAMETER_MAX),
                wall_um,
                item,
                start_um,
                end_um,
            };
            if let Some(slot) = next.segments.iter_mut().find(|item| item.id == segment.id) {
                slot.coverings.push(covering);
            }
        }
        "clip" => {
            let segment = needs_segment()?;
            if harness.clips.len() >= MAX_ITEMS {
                return Err(CommandError::CapExceeded(format!("A harness keeps at most {MAX_ITEMS} clips.")));
            }
            let at_um = on_segment(segment, "at_um", dress_um(fields, "at_um", &lengths, ""))?;
            let bundle_range_um = [dress_um(fields, "bundle_min_um", &lengths, BUNDLE_MIN), dress_um(fields, "bundle_max_um", &lengths, BUNDLE_MAX)];
            let designator = new_designator(harness, fields, "K")?;
            next.clips.push(Clip { id: crate::fresh_id()?, designator, item, segment: segment.id, at_um, bundle_range_um });
        }
        _ => {
            if harness.labels.len() >= MAX_ITEMS {
                return Err(CommandError::CapExceeded(format!("A harness keeps at most {MAX_ITEMS} labels.")));
            }
            let on = match fields["on"].as_str() {
                Some(reference) => match (harness.wire(reference), harness.plug(reference)) {
                    (Some(wire), _) => LabelOn::Wire(wire.id),
                    (None, Some(plug)) => LabelOn::Plug(plug.id),
                    (None, None) => return Err(refuse("harness.unknown_item", format!("No wire or plug {reference} in this harness."))),
                },
                None => {
                    let segment = needs_segment()?;
                    LabelOn::Segment(segment.id, on_segment(segment, "at_um", dress_um(fields, "at_um", &lengths, ""))?)
                }
            };
            let designator = new_designator(harness, fields, "L")?;
            next.labels.push(Label { id: crate::fresh_id()?, designator, text: text(fields, "text"), on, item });
        }
    }
    Ok(next)
}

/// The wire IDs a list of references names, each once. Every reference must name a wire.
fn wire_ids(harness: &Harness, references: &Value) -> Result<Vec<Uuid>, CommandError> {
    let mut ids = Vec::new();
    for reference in references.as_array().into_iter().flatten().filter_map(Value::as_str) {
        let wire = harness.wire(reference).ok_or_else(|| refuse("harness.unknown_item", format!("No wire {reference} in this harness.")))?;
        if !ids.contains(&wire.id) {
            ids.push(wire.id);
        }
    }
    Ok(ids)
}

/// The sourcing record of an item from its `part`, `description`, `manufacturer` and `mpn` parameters.
pub(super) fn item_part(params: &Value) -> Result<ItemPart, CommandError> {
    Ok(ItemPart {
        part: if params["part"].is_null() { None } else { Some(part(&params["part"])?) },
        description: text(params, "description"),
        manufacturer: text(params, "manufacturer"),
        mpn: text(params, "mpn"),
        ..ItemPart::default()
    })
}

/// The designator a new item gets: the `designator` parameter, or the next free `<prefix>N`.
fn new_designator(harness: &Harness, params: &Value, prefix: &str) -> Result<String, CommandError> {
    let designator = match params["designator"].as_str().map(str::trim) {
        Some(designator) if !designator.is_empty() => designator.to_owned(),
        _ => next_designator(prefix, harness.designators()),
    };
    check_designator(harness, &designator, None)?;
    Ok(designator)
}

/// The members of a new or changed group of `kind`: wires, or wires and groups under a shield.
/// A group needs a member, a pair exactly two, and no member may be in another group of the
/// kind; `except` is the group being changed.
fn group_members(harness: &Harness, kind: &GroupKind, references: &Value, except: Option<Uuid>) -> Result<Vec<Uuid>, CommandError> {
    let kind_name = match kind {
        GroupKind::Cable { .. } => "cable",
        GroupKind::Pair { .. } => "pair",
        GroupKind::Shield { .. } => "shield",
    };
    let members: Vec<Uuid> = if kind_name == "shield" {
        let mut members = Vec::new();
        for reference in references.as_array().into_iter().flatten().filter_map(Value::as_str) {
            let id = harness.wire(reference).map(|wire| wire.id).or_else(|| harness.group(reference).map(|group| group.id));
            let id = id
                .filter(|id| Some(*id) != except)
                .ok_or_else(|| refuse("harness.unknown_item", format!("No wire or group {reference} in this harness.")))?;
            if !members.contains(&id) {
                members.push(id);
            }
        }
        members
    } else {
        wire_ids(harness, references)?
    };
    if members.is_empty() {
        return Err(refuse("harness.unknown_item", "A group needs at least one member.".into()));
    }
    if kind_name == "pair" && members.len() != 2 {
        return Err(refuse("harness.pair_needs_two", format!("A twisted pair has two wires, not {}.", members.len())));
    }
    let same_kind = |group: &&super::model::Group| Some(group.id) != except && std::mem::discriminant(&group.kind).eq(&std::mem::discriminant(kind));
    if let Some((group, member)) = harness
        .groups
        .iter()
        .filter(same_kind)
        .find_map(|group| members.iter().find(|member| group.members.contains(member)).map(|member| (group, *member)))
    {
        let name = harness.designated().find(|(id, _)| *id == member).map_or("?", |(_, name)| name);
        return Err(refuse("harness.already_grouped", format!("{name} is already in {} {}.", kind_name, group.designator)));
    }
    Ok(members)
}

/// The harness after `harness.group`: a cable or a pair of wires, or a shield over wires and
/// groups. A wire is in at most one cable and one pair, and an item under at most one shield.
fn group(harness: &Harness, params: &Value) -> Result<Harness, CommandError> {
    if harness.groups.len() >= MAX_ITEMS {
        return Err(CommandError::CapExceeded(format!("A harness keeps at most {MAX_ITEMS} groups.")));
    }
    let kind_name = params["kind"].as_str().unwrap_or_default();
    let members = group_members(harness, &kind(kind_name), &params["members"], None)?;
    let (kind, prefix) = match kind_name {
        "cable" => (GroupKind::Cable { jacket_od_um: params["jacket_od_um"].as_i64().unwrap_or(0) }, "C"),
        "pair" => {
            let count = |name: &str| params[name].as_u64().and_then(|count| u32::try_from(count).ok()).unwrap_or(0);
            (GroupKind::Pair { twist_per_m: count("twist_per_m"), take_up_permille: count("take_up_permille") }, "P")
        }
        _ => {
            let drain = match params["drain"].as_str() {
                Some(reference) => Some(
                    harness.wire(reference).ok_or_else(|| refuse("harness.unknown_item", format!("No drain wire {reference} in this harness.")))?.id,
                ),
                None => None,
            };
            let termination = match params["termination"].as_str() {
                Some(text) => endpoint(harness, text)?,
                None => End::Open,
            };
            (GroupKind::Shield { drain, termination }, "SH")
        }
    };
    let designator = new_designator(harness, params, prefix)?;
    let id = crate::fresh_id()?;
    let mut next = harness.clone();
    if matches!(kind, GroupKind::Cable { .. }) {
        for wire in next.wires.iter_mut().filter(|wire| members.contains(&wire.id)) {
            wire.group = Some(id);
        }
    }
    next.groups.push(super::model::Group { id, designator, kind, members, item: item_part(params)? });
    Ok(next)
}

/// A group kind with empty fields, to compare kinds.
fn kind(name: &str) -> GroupKind {
    match name {
        "cable" => GroupKind::Cable { jacket_od_um: 0 },
        "pair" => GroupKind::Pair { twist_per_m: 0, take_up_permille: 0 },
        _ => GroupKind::Shield { drain: None, termination: End::Open },
    }
}

/// The harness after `harness.add_splice`: a new splice joins each wire at its open end (the
/// `to` end first), or at its `to` end when both ends are taken.
fn add_splice(harness: &Harness, params: &Value) -> Result<Harness, CommandError> {
    let wires = wire_ids(harness, &params["wires"])?;
    if wires.len() < 2 {
        return Err(refuse("harness.splice_needs_two", "A splice joins at least two different wires.".into()));
    }
    if harness.splices.len() >= MAX_ITEMS {
        return Err(CommandError::CapExceeded(format!("A harness keeps at most {MAX_ITEMS} splices.")));
    }
    let designator = new_designator(harness, params, "S")?;
    let splice = crate::fresh_id()?;
    let mut next = harness.clone();
    for wire in next.wires.iter_mut().filter(|wire| wires.contains(&wire.id)) {
        if wire.from == End::Open && wire.to != End::Open {
            wire.from = End::Splice { splice };
        } else {
            wire.to = End::Splice { splice };
        }
    }
    next.splices.push(super::model::Splice { id: splice, designator, item: item_part(params)?, node: None, position: None });
    Ok(next)
}

/// The harness after `harness.split_wire`: a new splice on the wire. The wire keeps its `from`
/// end and now ends at the splice; a new wire of the same spec, colour and net runs from the
/// splice to the old `to` end and is in no group. Each half takes half the length and tolerance
/// as a typed one, the strip and slack of its own old end, and no route.
fn split_wire(harness: &Harness, params: &Value) -> Result<Harness, CommandError> {
    let reference = params["wire"].as_str().unwrap_or_default();
    let wire = harness.wire(reference).ok_or_else(|| refuse("harness.unknown_item", format!("No wire {reference} in this harness.")))?;
    if harness.wires.len() >= MAX_ITEMS || harness.splices.len() >= MAX_ITEMS {
        return Err(CommandError::CapExceeded(format!("A harness keeps at most {MAX_ITEMS} wires and {MAX_ITEMS} splices.")));
    }
    let designator = new_designator(harness, params, "W")?;
    let splice = super::model::Splice {
        id: crate::fresh_id()?,
        designator: next_designator("S", harness.designators().chain([designator.as_str()])),
        item: ItemPart::default(),
        node: None,
        position: None,
    };
    let half = |length: Length, second: bool| {
        let part = |um: Um| if second { um - um / 2 } else { um / 2 };
        Length { nominal_um: part(length.nominal_um), plus_um: part(length.plus_um), minus_um: part(length.minus_um), source: LengthSource::Typed }
    };
    let far = Wire {
        id: crate::fresh_id()?,
        designator,
        from: End::Splice { splice: splice.id },
        length: wire.length.map(|length| half(length, true)),
        path: Vec::new(),
        group: None,
        strip_um: [0, wire.strip_um[1]],
        slack_um: [0, wire.slack_um[1]],
        waypoints: Vec::new(),
        idents: Vec::new(),
        ..wire.clone()
    };
    let mut next = harness.clone();
    if let Some(near) = next.wires.iter_mut().find(|item| item.id == wire.id) {
        near.to = End::Splice { splice: splice.id };
        near.length = wire.length.map(|length| half(length, false));
        near.path.clear();
        near.strip_um[1] = 0;
        near.slack_um[1] = 0;
        near.waypoints.clear();
    }
    next.wires.push(far);
    next.splices.push(splice);
    Ok(next)
}

/// The harness after `harness.set_cavity`: seal an empty cavity with a cavity plug, or set or
/// clear the contact crimped into it.
fn set_cavity(harness: &Harness, params: &Value) -> Result<Harness, CommandError> {
    let reference = params["plug"].as_str().unwrap_or_default();
    let plug = harness.plug(reference).ok_or_else(|| refuse("harness.unknown_item", format!("No plug {reference} in this harness.")))?;
    let name = params["cavity"].as_str().unwrap_or_default();
    let cavity =
        plug.cavity(Some(name)).ok_or_else(|| refuse("harness.unknown_cavity", format!("Plug {} has no cavity {name}.", plug.designator)))?;
    super::wiring::check_unlocked(harness, &[plug.id])?;
    let mut changed = cavity.clone();
    if let Some(nc) = params["nc"].as_bool() {
        changed.nc = nc;
    }
    if let Some(plugged) = params["plugged"].as_bool() {
        if plugged && let Some(wire) = harness.wire_on(plug.id, name, None) {
            return Err(refuse(
                "harness.cavity_in_use",
                format!("{}:{name} holds wire {}; a cavity plug seals an empty cavity.", plug.designator, wire.designator),
            ));
        }
        changed.plugged = plugged;
    }
    match &params["contact"] {
        Value::Null => {}
        Value::Object(fields) if fields.is_empty() => changed.contact = None,
        contact => changed.contact = Some(item_part(contact)?),
    }
    let mut next = harness.clone();
    if let Some(slot) = next.plugs.iter_mut().find(|item| item.id == plug.id).and_then(|item| item.cavities.iter_mut().find(|item| item.name == name))
    {
        *slot = changed;
    }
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
fn plug_from_board(harness: &Harness, project: &Project, libraries: &Catalog, params: &Value) -> Result<Harness, CommandError> {
    let header = header(project, params["footprint"].as_str().unwrap_or_default())?;
    if !params["part"].is_null() {
        // A catalog housing: it must name this header as a mate. Cavity N meets pad N; a pad
        // with no cavity of its name, such as a retention tab, gets none.
        let reference = part(&params["part"])?;
        let housing = super::catalog::connector(libraries, &reference)?;
        let mpn = super::catalog::header_mpn(project, &header.id).unwrap_or_default();
        if !super::catalog::names_mate(housing, &mpn) {
            return Err(refuse(
                "harness.not_a_mate",
                format!("{} does not name {} ({mpn}) as a mating header.", housing.definition.name, header.reference),
            ));
        }
        let mut fields = json!({"kind":"connector","part":params["part"],"designator":params["designator"]});
        for name in ["option", "config", "allow_obsolete"] {
            fields[name] = params[name].clone();
        }
        let mut plug = new_plug(harness, libraries, &fields)?;
        let pin_map = linked_map(&plug, &header);
        for cavity in &mut plug.cavities {
            if let Some((_, net)) = header.pads.iter().find(|(pad, _)| *pad == cavity.name) {
                cavity.label = net.clone();
            }
        }
        plug.mates = Some(Mate { board: header.board, footprint: header.id, reference: header.reference, pin_map });
        let mut next = harness.clone();
        next.plugs.push(plug);
        return Ok(next);
    }
    if header.pads.len() > MAX_CAVITIES || header.pads.iter().any(|(number, _)| !valid_designator(number)) {
        return Err(refuse("harness.invalid_cavities", format!("{} has pads a plug cannot name as cavities.", header.reference)));
    }
    let (names, labels): (Vec<_>, Vec<_>) = header.pads.iter().cloned().unzip();
    let mut plug = new_plug(harness, libraries, &json!({"kind":"connector","cavities":names,"labels":labels,"designator":params["designator"]}))?;
    let pin_map = names.iter().map(|name| (name.clone(), name.clone())).collect();
    plug.mates = Some(Mate { board: header.board, footprint: header.id, reference: header.reference, pin_map });
    let mut next = harness.clone();
    next.plugs.push(plug);
    Ok(next)
}

/// The pin map of a linked pair: each cavity meets the pad of its own name; other pads get none.
fn linked_map(plug: &Plug, header: &Header) -> BTreeMap<String, String> {
    plug.cavities
        .iter()
        .filter(|cavity| header.pads.iter().any(|(pad, _)| *pad == cavity.name))
        .map(|cavity| (cavity.name.clone(), cavity.name.clone()))
        .collect()
}

/// Whether the housing part of `plug` names the board header `header` as a mate.
pub(crate) fn linked(project: &Project, libraries: &Catalog, plug: &Plug, footprint: &str) -> bool {
    let Some(housing) = plug.item.part.as_ref().and_then(|part| libraries.resolve_part(&part_key(part)).ok()) else { return false };
    super::catalog::header_mpn(project, footprint).is_some_and(|mpn| super::catalog::names_mate(housing, &mpn))
}

/// The library key of a harness part reference.
pub(crate) fn part_key(part: &crate::netlist::DefinitionRef) -> crate::library::parts::Reference {
    crate::library::parts::Reference { library: part.library.clone(), id: part.id.clone(), revision: part.revision }
}

/// The harness after `harness.mate`. Without a pin map, a plug whose housing names the header as
/// a mate maps by cavity name; else cavity n meets pad n and the counts must match.
fn mate(harness: &Harness, project: &Project, libraries: &Catalog, params: &Value) -> Result<Harness, CommandError> {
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
        None if linked(project, libraries, plug, &header.id) && !linked_map(plug, &header).is_empty() => linked_map(plug, &header),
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
    /// `delete_items`, `add_accessory`, `import_wireviz`, `import_fromto`, `plug_from_board`, `mate`,
    /// `group`, `add_splice`, `set_cavity`, `set_signals`, `add_inline`, `add_note`, `frame`, `add_node`, `add_segment`, `route_wire`, `split_segment`, `move_connections`, `set_waypoints`, `fit_segment`, `dress`, `sync_boards`, `add_variant`,
    /// `set_variant`, `release`) as one undo step. An edit that changes nothing publishes nothing. The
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
            ADD_PLUG | ADD_WIRE | SET_ITEM | DELETE_ITEMS | ADD_ACCESSORY | IMPORT_FROMTO | PLUG_FROM_BOARD | MATE | GROUP | ADD_SPLICE
            | SET_CAVITY | ADD_NODE | ADD_SEGMENT | ROUTE_WIRE | SPLIT_SEGMENT | MOVE_CONNECTIONS | SET_WAYPOINTS | FIT_SEGMENT | AUTO_LAYOUT
            | SPLIT_WIRE | DRESS | SYNC_BOARDS | ADD_VARIANT | SET_VARIANT | RELEASE | SET_SIGNALS | ADD_INLINE | ADD_NOTE | FRAME => {
                let id = resolve(original, params)?;
                let Some(harness) = original.harness(id) else { return Err(CommandError::InvalidParams("Unknown harness.".into())) };
                let mut next = match command {
                    ADD_PLUG => {
                        let mut next = harness.clone();
                        next.plugs.push(new_plug(harness, &self.libraries, params)?);
                        next
                    }
                    ADD_WIRE => {
                        let mut next = harness.clone();
                        next.wires.push(new_wire(harness, &self.libraries, params)?);
                        next
                    }
                    SET_ITEM => match params["variant"].as_str() {
                        Some(variant) => {
                            super::variant::only_ends(harness, params)?;
                            super::variant::reconnect(harness, variant, |built| set_item(built, &self.libraries, params))?
                        }
                        None => set_item(harness, &self.libraries, params)?,
                    },
                    ADD_ACCESSORY => add_accessory(harness, params)?,
                    PLUG_FROM_BOARD => plug_from_board(harness, original, &self.libraries, params)?,
                    MATE => mate(harness, original, &self.libraries, params)?,
                    GROUP => group(harness, params)?,
                    ADD_SPLICE => add_splice(harness, params)?,
                    SET_CAVITY => set_cavity(harness, params)?,
                    SET_SIGNALS => super::wiring::set_signals(harness, params)?,
                    ADD_INLINE => super::wiring::add_inline(harness, params)?,
                    ADD_NOTE => super::wiring::add_note(harness, params)?,
                    FRAME => super::wiring::frame(harness, original, params)?,
                    ADD_NODE => add_node(harness, params)?,
                    ADD_SEGMENT => add_segment(harness, params)?,
                    ROUTE_WIRE => route_wire(harness, params)?,
                    SPLIT_SEGMENT => super::drawing::split_segment(harness, params)?,
                    MOVE_CONNECTIONS => match params["variant"].as_str() {
                        Some(variant) => super::variant::reconnect(harness, variant, |built| super::drawing::move_connections(built, params))?,
                        None => super::drawing::move_connections(harness, params)?,
                    },
                    SET_WAYPOINTS => super::drawing::set_waypoints(harness, params)?,
                    FIT_SEGMENT => super::drawing::fit_segment(harness, params)?,
                    AUTO_LAYOUT => super::drawing::auto_layout(harness)?,
                    SPLIT_WIRE => split_wire(harness, params)?,
                    DRESS => dress(harness, &self.libraries, params)?,
                    SYNC_BOARDS => super::sync::apply(original, harness),
                    ADD_VARIANT => super::variant::add(harness, params)?,
                    SET_VARIANT => super::variant::set(harness, params)?,
                    RELEASE => super::release::run(original, harness, &self.libraries, params)?,
                    IMPORT_FROMTO => {
                        let separator = if params["separator"].as_str() == Some("\t") { b'\t' } else { b',' };
                        super::import::fromto::apply(harness, params["text"].as_str().unwrap_or_default(), separator)?
                    }
                    _ => delete_items(harness, params)?,
                };
                next.sort();
                super::geometry::recompute(&mut next);
                if next == *harness {
                    return Ok(());
                }
                super::variant::settle(&mut next)?;
                original.with_harness(next)
            }
            _ => return Err(CommandError::Unavailable(format!("{command} is not a harness edit."))),
        };
        super::model::validate(next.harnesses()).map_err(CommandError::InvalidParams)?;
        self.change(next)
    }

    /// Answer `harness.list` (ID, name, revision and item counts per harness), `harness.inspect`
    /// (one harness in full), `harness.bom` (its BOM rows), `harness.export` (one output file) or
    /// `harness.check` (the check report), `harness.follow_signal` (the hops of a signal) or
    /// `harness.review_boards` (the board changes), `harness.cross_section` (one segment's packed
    /// wires) or `harness.cavity_loads` (each plug's configured loads), with the session revision.
    pub(crate) fn harness_query(&self, command: &str, params: &Value) -> Result<Value, CommandError> {
        if matches!(command, CATALOG | MATING_PARTS) {
            // The catalog is the loaded libraries; only the board lookups of a mate need a project.
            let mut reply = if command == CATALOG {
                super::catalog::reply(&self.libraries, params)?
            } else {
                super::catalog::mating(&self.libraries, self.project.as_deref(), params)?
            };
            reply["revision"] = json!(self.revision());
            return Ok(reply);
        }
        let project = self.open_project()?;
        if matches!(command, TRACE | REVIEW_BOARDS) {
            let harness = project.harness(resolve(project, params)?).ok_or_else(|| CommandError::InvalidParams("Unknown harness.".into()))?;
            if command == TRACE {
                return Ok(json!({"revision":self.revision(),"hops":super::trace::run(project, harness, params)?}));
            }
            let changes: Vec<Value> = super::sync::diff(project, harness).iter().map(super::sync::Change::reply).collect();
            return Ok(json!({"revision":self.revision(),"changes":changes}));
        }
        if command == CAVITY_LOADS {
            let id = resolve(project, params)?;
            let harness = project.inspected_harness(id).ok_or_else(|| CommandError::InvalidParams("Unknown harness.".into()))?;
            let harness = super::variant::chosen(harness, params)?;
            let wanted = params["plug"].as_str().filter(|plug| !plug.is_empty());
            if let Some(reference) = wanted
                && harness.plug(reference).is_none()
            {
                return Err(refuse("harness.unknown_item", format!("No plug {reference} in this harness.")));
            }
            let plugs: Vec<_> = harness
                .plugs
                .iter()
                .filter(|plug| wanted.is_none_or(|reference| harness.plug(reference).is_some_and(|found| found.id == plug.id)))
                .map(|plug| {
                    // The reply carries the picture of every plug, not only a part's own drawing.
                    let (drawing, source) = super::face::of(project, &self.libraries, plug);
                    let loads = super::config::plug_loads(&harness, &self.libraries, plug);
                    super::config::PlugLoads { drawing: Some(drawing), source: source.name().to_owned(), ..loads }
                })
                .collect();
            return Ok(json!({"revision":self.revision(),"plugs":plugs}));
        }
        if command == CROSS_SECTION {
            let id = resolve(project, params)?;
            let harness = project.inspected_harness(id).ok_or_else(|| CommandError::InvalidParams("Unknown harness.".into()))?;
            let harness = super::variant::chosen(harness, params)?;
            let reference = params["segment"].as_str().unwrap_or_default();
            let segment =
                harness.segment(reference).ok_or_else(|| refuse("harness.unknown_item", format!("No segment {reference} in this harness.")))?;
            let mut reply = super::geometry::cross_section(&harness, segment);
            reply["revision"] = json!(self.revision());
            return Ok(reply);
        }
        if command == CHECK {
            let harness = project.harness(resolve(project, params)?).ok_or_else(|| CommandError::InvalidParams("Unknown harness.".into()))?;
            let harness = super::variant::chosen(harness.clone(), params)?;
            let mut reply = super::check::reply(&super::check::run(project, &harness, &self.libraries));
            reply["revision"] = json!(self.revision());
            return Ok(reply);
        }
        if matches!(command, BOM | EXPORT) {
            let harness = project.harness(resolve(project, params)?).ok_or_else(|| CommandError::InvalidParams("Unknown harness.".into()))?;
            if command == EXPORT {
                let kind = params["kind"].as_str().unwrap_or_default();
                let harness = project.inspected_harness(harness.id).unwrap_or_else(|| harness.clone());
                let harness = super::variant::chosen(harness, params)?;
                let output = super::outputs::export(&harness, &self.libraries, kind, params)?;
                let mut reply = json!({"revision":self.revision(),"file":output.file.reply()});
                if let Some(pages) = output.pages {
                    reply["pages"] = json!(pages);
                }
                return Ok(reply);
            }
            let grid = super::bom::grid(
                &super::variant::chosen(harness.clone(), params)?,
                &self.libraries,
                params["grouped"].as_bool().unwrap_or(true),
                params["ppn"] == true,
            );
            return Ok(json!({"revision":self.revision(),"columns":grid.header,"rows":grid.rows}));
        }
        if command == INSPECT {
            let id = resolve(project, params)?;
            let harness = project.inspected_harness(id).map(|harness| super::variant::chosen(harness, params)).transpose()?;
            let lengths = harness.as_ref().map(super::geometry::lengths);
            let segments = harness.as_ref().map(super::geometry::fit);
            let signals = harness.as_ref().map(super::wiring::signal_rows);
            let shared: Option<Vec<Value>> = harness
                .as_ref()
                .map(|harness| harness.shared_cavities().into_iter().map(|(endpoint, wires)| json!({"endpoint":endpoint,"wires":wires})).collect());
            return Ok(
                json!({"revision":self.revision(),"harness":harness,"lengths":lengths,"segments":segments,"signals":signals,"shared_cavities":shared}),
            );
        }
        let harnesses: Vec<_> = project
            .harnesses()
            .map(|harness| {
                json!({"id":harness.id,"name":harness.name,"revision":harness.revision,"plugs":harness.plugs.len(),"wires":harness.wires.len()})
            })
            .collect();
        Ok(json!({"revision":self.revision(),"harnesses":harnesses}))
    }

    /// The `release` and `files` of the last release of the harness `params["harness"]` names,
    /// for the `harness.release` reply.
    pub fn release_reply(&self, params: &Value) -> Result<Value, CommandError> {
        let project = self.open_project()?;
        let harness = project.inspected_harness(resolve(project, params)?).ok_or_else(|| CommandError::InvalidParams("Unknown harness.".into()))?;
        super::release::reply(&harness, &self.libraries)
    }

    /// The output set of the last release of the harness `params["harness"]` names, as one ZIP:
    /// its file name and bytes, for the app's save. `None` before the first release.
    pub fn release_archive(&self, params: &Value) -> Result<Option<(String, Vec<u8>)>, CommandError> {
        let project = self.open_project()?;
        let harness = project.inspected_harness(resolve(project, params)?).ok_or_else(|| CommandError::InvalidParams("Unknown harness.".into()))?;
        Ok(super::release::archive(&harness, &self.libraries)?.map(|file| (file.name, file.bytes)))
    }

    /// The ID of the one harness in this project that `before` lacks, for the `harness.create` reply.
    pub(crate) fn created_harness(&self, before: &[Uuid]) -> Option<Uuid> {
        self.project.as_ref()?.harnesses().map(|harness| harness.id).find(|id| !before.contains(id))
    }

    /// The IDs of every plug, wire, group, splice, clip, label, node, segment and covering in the open project's harnesses.
    pub(crate) fn harness_item_ids(&self) -> BTreeSet<Uuid> {
        let Some(project) = self.project.as_ref() else { return BTreeSet::new() };
        project
            .harnesses()
            .flat_map(|harness| {
                let coverings = harness.segments.iter().flat_map(|segment| segment.coverings.iter().map(|covering| covering.id));
                let layout = harness.nodes.iter().map(|node| node.id).chain(harness.segments.iter().map(|segment| segment.id)).chain(coverings);
                harness.designated().map(|(id, _)| id).chain(layout).collect::<Vec<_>>()
            })
            .collect()
    }

    /// The reply field and `{id, designator}` of the one plug, wire, group, splice, node, segment, clip, label or covering that
    /// `before` lacks, for the replies of the commands that add one.
    pub(crate) fn created_harness_item(&self, before: &BTreeSet<Uuid>) -> (&'static str, Value) {
        let Some(project) = self.project.as_ref() else { return ("item", Value::Null) };
        for harness in project.harnesses() {
            if let Some(plug) = harness.plugs.iter().find(|plug| !before.contains(&plug.id)) {
                return ("plug", json!({"id":plug.id,"designator":plug.designator}));
            }
            if let Some(wire) = harness.wires.iter().find(|wire| !before.contains(&wire.id)) {
                return ("wire", json!({"id":wire.id,"designator":wire.designator}));
            }
            if let Some(group) = harness.groups.iter().find(|group| !before.contains(&group.id)) {
                return ("group", json!({"id":group.id,"designator":group.designator}));
            }
            if let Some(splice) = harness.splices.iter().find(|splice| !before.contains(&splice.id)) {
                return ("splice", json!({"id":splice.id,"designator":splice.designator}));
            }
            if let Some(node) = harness.nodes.iter().find(|node| !before.contains(&node.id)) {
                return ("node", json!({"id":node.id,"designator":node.name}));
            }
            if let Some(segment) = harness.segments.iter().find(|segment| !before.contains(&segment.id)) {
                return ("segment", json!({"id":segment.id,"designator":harness.segment_name(segment)}));
            }
            if let Some(clip) = harness.clips.iter().find(|clip| !before.contains(&clip.id)) {
                return ("clip", json!({"id":clip.id,"designator":clip.designator}));
            }
            if let Some(label) = harness.labels.iter().find(|label| !before.contains(&label.id)) {
                return ("label", json!({"id":label.id,"designator":label.designator}));
            }
            if let Some(inline) = harness.inlines.iter().find(|inline| !before.contains(&inline.id)) {
                return ("inline", json!({"id":inline.id,"designator":inline.designator}));
            }
            if let Some(note) = harness.notes.iter().find(|note| !before.contains(&note.id)) {
                return ("note", json!({"id":note.id,"designator":note.designator}));
            }
            if let Some(frame) = harness.frames.iter().find(|frame| !before.contains(&frame.id)) {
                return ("frame", json!({"id":frame.id,"designator":frame.designator}));
            }
            for segment in &harness.segments {
                if let Some(covering) = segment.coverings.iter().find(|covering| !before.contains(&covering.id)) {
                    return ("covering", json!({"id":covering.id,"designator":harness.segment_name(segment)}));
                }
            }
        }
        ("item", Value::Null)
    }

    /// The IDs of the open project's harnesses, empty when no project is open.
    pub(crate) fn harness_ids(&self) -> Vec<Uuid> {
        self.project.as_ref().map(|project| project.harnesses().map(|harness| harness.id).collect()).unwrap_or_default()
    }
}
