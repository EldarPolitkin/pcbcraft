//! WireViz YAML to a harness. Connectors become plugs (`style: simple` makes a terminal),
//! cables become wires (a multicore cable that is not a `bundle` also becomes a cable group),
//! and `connections` set the wire ends. Anchors, aliases and `<<` merge keys resolve. A key the
//! harness does not keep, such as `image:` or `notes:`, is a warning with its path and line.
use super::{ImportError, MAX_TEXT_BYTES, Warning, gauge, length_um};
use crate::harness::{
    commands::MAX_TEXT,
    model::{
        Accessory, Cavity, End, Group, GroupKind, Harness, ItemPart, Length, LengthSource, MAX_CAVITIES, MAX_ITEMS, Plug, PlugKind, Qty, Wire,
        valid_designator,
    },
};
use saphyr::{LoadableYamlNode, MarkedYaml, Scalar, YamlData};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

type Node<'a> = MarkedYaml<'a>;

/// DIN 47100 colours in core order, for `color_code: DIN`.
const DIN: [&str; 20] =
    ["WH", "BN", "GN", "YE", "GY", "PK", "BU", "RD", "BK", "VT", "GYPK", "RDBU", "WHGN", "BNGN", "WHYE", "YEBN", "WHGY", "GYBN", "WHPK", "PKBN"];
/// IEC 60757 colours in core order, for `color_code: IEC`.
const IEC: [&str; 10] = ["BN", "RD", "OG", "YE", "GN", "BU", "VT", "GY", "WH", "BK"];

/// The 1-based line a node starts on.
fn line(node: &Node) -> usize {
    node.span.start.line()
}

/// The node under any tag.
fn inner<'n, 'a>(node: &'n Node<'a>) -> &'n Node<'a> {
    match &node.data {
        YamlData::Tagged(_, inner) => self::inner(inner),
        _ => node,
    }
}

/// A scalar as text: `1.2`, `20 AWG`, `6`. `None` for null, a list or a map.
fn scalar(node: &Node) -> Option<String> {
    match &inner(node).data {
        YamlData::Value(Scalar::String(text)) => Some(text.to_string()),
        YamlData::Value(Scalar::Integer(number)) => Some(number.to_string()),
        YamlData::Value(Scalar::FloatingPoint(number)) => Some(number.0.to_string()),
        YamlData::Value(Scalar::Boolean(flag)) => Some(flag.to_string()),
        YamlData::Representation(text, ..) => Some(text.to_string()),
        _ => None,
    }
}

/// The items of a sequence.
fn items<'n, 'a>(node: &'n Node<'a>) -> Option<&'n [Node<'a>]> {
    match &inner(node).data {
        YamlData::Sequence(list) => Some(list),
        _ => None,
    }
}

/// The entries of a mapping with scalar keys, in document order, with `<<` merge keys applied:
/// an own key wins over a merged one, and an earlier merged map wins over a later one.
fn entries<'n, 'a>(node: &'n Node<'a>) -> Option<Vec<(String, &'n Node<'a>)>> {
    let YamlData::Mapping(map) = &inner(node).data else { return None };
    let mut own: Vec<(String, &Node)> = Vec::new();
    let mut merged = Vec::new();
    for (key, value) in map {
        let Some(key) = scalar(key) else { continue };
        if key == "<<" {
            let sources: Vec<&Node> = items(value).map_or_else(|| vec![value], |list| list.iter().collect());
            merged.extend(sources.into_iter().filter_map(entries).flatten());
        } else {
            own.push((key, value));
        }
    }
    for (key, value) in merged {
        if !own.iter().any(|(taken, _)| *taken == key) {
            own.push((key, value));
        }
    }
    Some(own)
}

/// A refusal of a value the harness cannot hold.
fn invalid(node: &Node, message: String) -> ImportError {
    ImportError::at("harness.import_invalid_value", line(node), message)
}

/// A bounded text value at `path`.
fn text(node: &Node, path: &str) -> Result<String, ImportError> {
    let value = scalar(node).ok_or_else(|| invalid(node, format!("{path} must be a text.")))?;
    if value.chars().count() > MAX_TEXT {
        return Err(invalid(node, format!("{path} is longer than {MAX_TEXT} characters.")));
    }
    Ok(value.trim().to_owned())
}

/// A whole number at `path` within `range`.
fn count(node: &Node, path: &str, range: std::ops::RangeInclusive<usize>) -> Result<usize, ImportError> {
    scalar(node)
        .and_then(|value| value.trim().parse::<usize>().ok())
        .filter(|value| range.contains(value))
        .ok_or_else(|| invalid(node, format!("{path} must be a whole number {}-{}.", range.start(), range.end())))
}

/// A fresh item ID.
fn fresh() -> Result<Uuid, ImportError> {
    crate::fresh_id().map_err(|error| ImportError { reason: "harness.import_failed", line: None, message: format!("{error:?}") })
}

/// One WireViz cable: the IDs of its wires, in core order.
struct Cable {
    wires: Vec<usize>,
}

/// The harness being read and what was skipped.
#[derive(Default)]
struct Reader {
    plugs: Vec<Plug>,
    wires: Vec<Wire>,
    groups: Vec<Group>,
    cables: BTreeMap<String, Cable>,
    /// Every designator so far, lower case, so connectors and cables cannot share one.
    taken: BTreeSet<String>,
    warnings: Vec<Warning>,
}

impl Reader {
    /// Note a key the harness does not keep.
    fn skip(&mut self, path: String, node: &Node) {
        self.warnings.push(Warning { path, line: line(node), message: "Not imported: the harness has no field for it.".into() });
    }

    /// Claim a designator: valid characters and not used yet.
    fn claim(&mut self, designator: &str, node: &Node) -> Result<(), ImportError> {
        if !valid_designator(designator) {
            return Err(ImportError::at(
                "harness.invalid_designator",
                line(node),
                format!("Designator {designator:?} must be 1-32 characters with no spaces or colons."),
            ));
        }
        if !self.taken.insert(designator.to_lowercase()) {
            return Err(ImportError::at("harness.duplicate_designator", line(node), format!("Designator {designator} is used twice.")));
        }
        Ok(())
    }

    /// Read one `connectors:` entry as a plug.
    fn connector(&mut self, designator: &str, node: &Node) -> Result<(), ImportError> {
        let path = format!("connectors.{designator}");
        self.claim(designator, node)?;
        let fields = entries(node).ok_or_else(|| invalid(node, format!("{path} must be a map.")))?;
        let (mut item, mut kind) = (ItemPart::default(), PlugKind::Connector);
        let (mut pincount, mut pins, mut labels, mut accessories) = (None, None, Vec::new(), Vec::new());
        for (key, value) in fields {
            let at = format!("{path}.{key}");
            match key.as_str() {
                "type" => item.description = text(value, &at)?,
                "manufacturer" => item.manufacturer = text(value, &at)?,
                "mpn" => item.mpn = text(value, &at)?,
                "pincount" => pincount = Some((count(value, &at, 1..=MAX_CAVITIES)?, value)),
                "pins" => {
                    let list = items(value).ok_or_else(|| invalid(value, format!("{at} must be a list.")))?;
                    pins = Some((list.iter().map(|pin| text(pin, &at)).collect::<Result<Vec<_>, _>>()?, value));
                }
                "pinlabels" => {
                    let list = items(value).ok_or_else(|| invalid(value, format!("{at} must be a list.")))?;
                    labels = list.iter().map(|label| text(label, &at)).collect::<Result<_, _>>()?;
                }
                "style" if scalar(value).as_deref() == Some("simple") => kind = PlugKind::Terminal,
                "additional_components" => {
                    let list = items(value).ok_or_else(|| invalid(value, format!("{at} must be a list.")))?;
                    for (index, component) in list.iter().enumerate() {
                        accessories.push(self.accessory(component, &format!("{at}[{index}]"))?);
                    }
                }
                _ => self.skip(at, value),
            }
        }
        let names = match (pins, pincount) {
            (Some((names, _)), _) => names,
            (None, Some((count, _))) => (1..=count).map(|n| n.to_string()).collect(),
            (None, None) if !labels.is_empty() => (1..=labels.len()).map(|n| n.to_string()).collect(),
            (None, None) if kind == PlugKind::Terminal => vec!["1".into()],
            (None, None) => return Err(invalid(node, format!("{path} needs pincount, pins or pinlabels."))),
        };
        if names.is_empty() || names.len() > MAX_CAVITIES || names.iter().any(|name| !valid_designator(name)) {
            return Err(invalid(node, format!("{path} needs 1-{MAX_CAVITIES} pin names with no spaces or colons.")));
        }
        if names.iter().collect::<BTreeSet<_>>().len() != names.len() || labels.len() > names.len() {
            return Err(invalid(node, format!("{path} has repeated pin names, or more pin labels than pins.")));
        }
        let cavities = names
            .into_iter()
            .enumerate()
            .map(|(index, name)| Cavity { name, label: labels.get(index).cloned().unwrap_or_default(), contact: None, plugged: false, nc: false })
            .collect();
        self.plugs.push(Plug {
            id: fresh()?,
            photo: None,
            designator: designator.into(),
            kind,
            item,
            cavities,
            mates: None,
            accessories,
            position: None,
            terminal_kind: None,
            rotation: 0,
            card_width: None,
        });
        Ok(())
    }

    /// Read one `additional_components:` item as an accessory.
    fn accessory(&mut self, node: &Node, path: &str) -> Result<Accessory, ImportError> {
        let fields = entries(node).ok_or_else(|| invalid(node, format!("{path} must be a map.")))?;
        let (mut item, mut qty, mut multiplier, mut unit) = (ItemPart::default(), 1, None, String::new());
        for (key, value) in fields {
            let at = format!("{path}.{key}");
            match key.as_str() {
                "type" => item.description = text(value, &at)?,
                "manufacturer" => item.manufacturer = text(value, &at)?,
                "mpn" => item.mpn = text(value, &at)?,
                "unit" => unit = text(value, &at)?,
                "qty" => qty = u32::try_from(count(value, &at, 1..=1_000_000)?).unwrap_or(1),
                "qty_multiplier" => match scalar(value).as_deref() {
                    Some("populated") => multiplier = Some(Qty::PerPopulated),
                    Some("pincount") => multiplier = Some(Qty::PerCavity),
                    Some("unpopulated") => multiplier = Some(Qty::PerEmpty),
                    _ => self.skip(at, value),
                },
                _ => self.skip(at, value),
            }
        }
        Ok(Accessory { item, qty: multiplier.unwrap_or(Qty::Fixed(qty)), unit })
    }

    /// Read one `cables:` entry as wires, plus a cable group for a multicore cable.
    fn cable(&mut self, designator: &str, node: &Node) -> Result<(), ImportError> {
        let path = format!("cables.{designator}");
        self.claim(designator, node)?;
        let fields = entries(node).ok_or_else(|| invalid(node, format!("{path} must be a map.")))?;
        let (mut item, mut bundle, mut size, mut length) = (ItemPart::default(), false, None, None);
        let (mut wirecount, mut colors, mut code) = (None, Vec::new(), None);
        for (key, value) in fields {
            let at = format!("{path}.{key}");
            match key.as_str() {
                "type" => item.description = text(value, &at)?,
                "manufacturer" => item.manufacturer = text(value, &at)?,
                "mpn" => item.mpn = text(value, &at)?,
                "category" => bundle = scalar(value).as_deref() == Some("bundle"),
                "gauge" => {
                    let typed = text(value, &at)?;
                    size = Some(
                        gauge(&typed, false).ok_or_else(|| invalid(value, format!("{at} {typed:?} is not a gauge such as 20 AWG or 0.5 mm2.")))?,
                    );
                }
                "length" => {
                    let typed = text(value, &at)?;
                    length =
                        Some(length_um(&typed, 6).ok_or_else(|| invalid(value, format!("{at} {typed:?} is not a length such as 1.2 m or 120 cm.")))?);
                }
                "wirecount" => wirecount = Some(count(value, &at, 1..=MAX_CAVITIES)?),
                "colors" => {
                    let list = items(value).ok_or_else(|| invalid(value, format!("{at} must be a list.")))?;
                    colors = list.iter().map(|color| text(color, &at)).collect::<Result<_, _>>()?;
                }
                "color_code" => match scalar(value).as_deref() {
                    Some("DIN") => code = Some(&DIN[..]),
                    Some("IEC") => code = Some(&IEC[..]),
                    _ => self.skip(at, value),
                },
                "shield" if scalar(value).as_deref() == Some("false") => {}
                _ => self.skip(at, value),
            }
        }
        let gauge = size.ok_or_else(|| invalid(node, format!("{path} needs a gauge, such as 20 AWG.")))?;
        let wirecount = wirecount.unwrap_or(colors.len().max(1));
        if colors.len() > wirecount {
            return Err(invalid(node, format!("{path} lists {} colours for {wirecount} wires.", colors.len())));
        }
        if self.wires.len() + wirecount > MAX_ITEMS {
            return Err(ImportError::at("harness.import_too_large", line(node), format!("A harness keeps at most {MAX_ITEMS} wires.")));
        }
        let group = wirecount > 1 && !bundle;
        let mut members = Vec::new();
        for core in 0..wirecount {
            let name = if wirecount == 1 { designator.to_owned() } else { format!("{designator}.{}", core + 1) };
            if wirecount > 1 {
                self.claim(&name, node)?;
            }
            let color =
                colors.get(core).cloned().or_else(|| code.and_then(|code| code.get(core)).map(|color| (*color).to_owned())).unwrap_or_default();
            let id = fresh()?;
            members.push(id);
            self.wires.push(Wire {
                id,
                designator: name,
                spec: if group { ItemPart::default() } else { item.clone() },
                gauge,
                color,
                stripe: String::new(),
                net: None,
                od_um: None,
                from: End::Open,
                to: End::Open,
                length: length.map(|nominal_um| Length { nominal_um, plus_um: 0, minus_um: 0, source: LengthSource::Typed }),
                path: Vec::new(),
                group: None,
                spare: false,
                strip_um: [0; 2],
                slack_um: [0; 2],
                waypoints: Vec::new(),
                idents: Vec::new(),
            });
        }
        let first = self.wires.len() - wirecount;
        if group {
            let id = fresh()?;
            for wire in &mut self.wires[first..] {
                wire.group = Some(id);
            }
            self.groups.push(Group { id, designator: designator.into(), kind: GroupKind::Cable { jacket_od_um: 0 }, members, item });
        }
        self.cables.insert(designator.to_lowercase(), Cable { wires: (first..self.wires.len()).collect() });
        Ok(())
    }

    /// The plug index a designator names.
    fn plug_index(&self, designator: &str) -> Option<usize> {
        self.plugs.iter().position(|plug| plug.designator.eq_ignore_ascii_case(designator))
    }

    /// Apply one `connections:` set: alternate connectors and cables, one column per wire.
    fn connection(&mut self, set: &Node, used: &mut BTreeMap<(Uuid, String), String>) -> Result<(), ImportError> {
        let refuse = |node: &Node, message: String| ImportError::at("harness.import_invalid_connection", line(node), message);
        let list = items(set).ok_or_else(|| refuse(set, "A connection must be a list such as [X1: [6], W1: [1], T1].".into()))?;
        // Each item: designator, pins as written (empty for a bare designator), and the node.
        let mut parts = Vec::new();
        for item in list {
            let (designator, pins) = match entries(item) {
                Some(fields) if fields.len() == 1 => {
                    let (designator, value) = &fields[0];
                    let pins = match items(value) {
                        Some(pins) => pins.iter().map(|pin| text(pin, designator)).collect::<Result<Vec<_>, _>>()?,
                        None => vec![text(value, designator)?],
                    };
                    (designator.clone(), pins.iter().flat_map(|pin| range(pin)).collect::<Vec<_>>())
                }
                Some(_) => return Err(refuse(item, "Each connection item names one connector or cable.".into())),
                None => (scalar(item).ok_or_else(|| refuse(item, "Each connection item names one connector or cable.".into()))?, Vec::new()),
            };
            let target = match (self.plug_index(&designator), self.cables.contains_key(&designator.to_lowercase())) {
                (Some(plug), _) => Some(plug),
                (None, true) => None,
                (None, false) => {
                    return Err(ImportError::at(
                        "harness.import_unknown_designator",
                        line(item),
                        format!("No connector or cable {designator} in this file."),
                    ));
                }
            };
            parts.push((designator, target, pins, item));
        }
        let columns = parts.iter().map(|(_, _, pins, _)| pins.len()).max().unwrap_or(0).max(1);
        for (designator, target, pins, item) in &mut parts {
            if pins.is_empty() {
                *pins = match target {
                    Some(plug) if self.plugs[*plug].cavities.len() == 1 => vec![self.plugs[*plug].cavities[0].name.clone()],
                    Some(_) => return Err(refuse(item, format!("Name the pins of {designator}, such as {designator}: [1]."))),
                    None => (1..=columns).map(|n| n.to_string()).collect(),
                };
            }
            if pins.len() == 1 {
                *pins = vec![pins[0].clone(); columns];
            }
            if pins.len() != columns {
                return Err(refuse(item, format!("{designator} lists {} pins where the connection has {columns}.", pins.len())));
            }
        }
        for pair in parts.windows(2) {
            let ((left, left_plug, left_pins, _), (right, right_plug, right_pins, item)) = (&pair[0], &pair[1]);
            let (cable, cable_pins, plug, plug_pins, side_from) = match (left_plug, right_plug) {
                (Some(plug), None) => (right, right_pins, *plug, left_pins, true),
                (None, Some(plug)) => (left, left_pins, *plug, right_pins, false),
                _ => return Err(refuse(item, format!("{left} and {right} are both connectors or both cables; alternate them."))),
            };
            for (core, pin) in cable_pins.iter().zip(plug_pins) {
                let Some(wire) = self.core(cable, core) else {
                    self.warnings.push(Warning {
                        path: format!("connections.{cable}"),
                        line: line(item),
                        message: format!("Core {core} of {cable} is not a wire of the cable; not imported."),
                    });
                    continue;
                };
                let plug = &self.plugs[plug];
                let cavity = plug
                    .cavities
                    .iter()
                    .find(|cavity| cavity.name == *pin)
                    .or_else(|| {
                        let labelled: Vec<_> = plug.cavities.iter().filter(|cavity| cavity.label == *pin).collect();
                        (labelled.len() == 1).then(|| labelled[0])
                    })
                    .ok_or_else(|| ImportError::at("harness.unknown_cavity", line(item), format!("{} has no pin {pin}.", plug.designator)))?;
                let end = End::Cavity { plug: plug.id, cavity: cavity.name.clone() };
                let wire = &mut self.wires[wire];
                if let Some(other) = used.insert((plug.id, cavity.name.clone()), wire.designator.clone()) {
                    return Err(ImportError::at(
                        "harness.cavity_in_use",
                        line(item),
                        format!("{}:{} already holds wire {other}; join two wires with a splice.", plug.designator, cavity.name),
                    ));
                }
                let slot = if side_from { &mut wire.from } else { &mut wire.to };
                if *slot != End::Open {
                    return Err(refuse(item, format!("Wire {} has two ends on one side.", wire.designator)));
                }
                *slot = end;
            }
        }
        Ok(())
    }

    /// The wire index of `core` of `cable`: its 1-based number, or a colour of one of its wires.
    fn core(&self, cable: &str, core: &str) -> Option<usize> {
        let wires = &self.cables.get(&cable.to_lowercase())?.wires;
        match core.parse::<usize>() {
            Ok(number) => wires.get(number.checked_sub(1)?).copied(),
            Err(_) => wires.iter().copied().find(|wire| self.wires[*wire].color.eq_ignore_ascii_case(core)),
        }
    }
}

/// A pin list item: a range `1-4` of whole numbers expands, any other text stays as written.
fn range(pin: &str) -> Vec<String> {
    let parsed = pin.split_once('-').and_then(|(low, high)| Some((low.trim().parse::<usize>().ok()?, high.trim().parse::<usize>().ok()?)));
    match parsed {
        Some((low, high)) if low <= high && high - low < MAX_CAVITIES => (low..=high).map(|n| n.to_string()).collect(),
        _ => vec![pin.to_owned()],
    }
}

/// Read a WireViz YAML document as a harness named `name`, with the keys it did not keep.
pub fn parse(text: &str, name: &str) -> Result<(Harness, Vec<Warning>), ImportError> {
    if text.len() > MAX_TEXT_BYTES {
        return Err(ImportError {
            reason: "harness.import_too_large",
            line: None,
            message: format!("A WireViz file is at most {MAX_TEXT_BYTES} bytes."),
        });
    }
    let documents =
        Node::load_from_str(text).map_err(|error| ImportError::at("harness.import_invalid_yaml", error.marker().line(), error.info().to_owned()))?;
    let Some(root) = documents.first() else {
        return Err(ImportError { reason: "harness.import_invalid_yaml", line: None, message: "The file is empty.".into() });
    };
    let fields = entries(root).ok_or_else(|| {
        ImportError::at("harness.import_invalid_yaml", line(root), "The file must be a map with connectors, cables and connections.")
    })?;
    let mut reader = Reader::default();
    let mut connections = None;
    // Connectors and cables first, wherever they are, so connections can name them.
    for (key, value) in &fields {
        match key.as_str() {
            "connectors" | "cables" => {
                for (designator, item) in entries(value).ok_or_else(|| invalid(value, format!("{key} must be a map.")))? {
                    if key == "connectors" {
                        reader.connector(&designator, item)?;
                    } else {
                        reader.cable(&designator, item)?;
                    }
                }
            }
            "connections" => connections = Some(*value),
            _ => reader.skip(key.clone(), value),
        }
    }
    if reader.plugs.len() > MAX_ITEMS {
        return Err(ImportError { reason: "harness.import_too_large", line: None, message: format!("A harness keeps at most {MAX_ITEMS} plugs.") });
    }
    let mut used = BTreeMap::new();
    if let Some(connections) = connections {
        let sets = items(connections).ok_or_else(|| invalid(connections, "connections must be a list.".into()))?;
        for set in sets {
            reader.connection(set, &mut used)?;
        }
    }
    let mut harness = Harness::new(fresh()?, name.to_owned());
    (harness.plugs, harness.wires, harness.groups) = (reader.plugs, reader.wires, reader.groups);
    harness.sort();
    Ok((harness, reader.warnings))
}

/// The warnings of the `harness.import_wireviz` call `params`, for its reply.
pub(crate) fn warnings(params: &serde_json::Value) -> serde_json::Value {
    let warnings = parse(params["yaml"].as_str().unwrap_or_default(), "").map(|(_, warnings)| warnings).unwrap_or_default();
    serde_json::json!(warnings)
}
