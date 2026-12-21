//! The Harness Properties card body: the fields of the selected plug, wire, cable, shield,
//! splice, segment, node, clip or label (the harness itself with nothing selected), in titled
//! sections with the Schematic inspector's field rows. A field with a known set of values
//! (colour, stripe, gauge, wire type, terminal kind, a shield's drain and termination) is a
//! dropdown. A text field commits when it loses focus (Tab, Enter or a click away) and a
//! dropdown when a value is picked, as one `harness.set_item` with that field alone, so each
//! edit is one undo step. A plug also shows its mate: the board header and the pin map, one row
//! per cavity with the pad it meets and that pad's net; a pick there is one `harness.mate`.
//! Fields publish `harness.properties.<field>`.
use super::board_pick::Header;
use egui::Ui;
use pcbcraft_chrome::properties;
use pcbcraft_engine::harness::{
    Harness,
    model::{Gauge, GroupKind, LabelOn, Length, Plug, PlugKind, TerminalKind},
    units::parse_length_um,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

/// The fields being typed, by name, for one item: dropped when the selection moves.
#[derive(Clone, Debug, Default)]
pub(super) struct Draft {
    item: Option<Uuid>,
    typed: BTreeMap<&'static str, String>,
    /// The field that takes the keyboard on the next paint, set by a menu row such as Rename.
    focus: Option<&'static str>,
    /// The field that holds the keyboard: it shows its whole text, the others cut a long one.
    focused: Option<&'static str>,
    /// A mate that was refused because the cavity and pad counts differ: its pin map is filled here.
    mate: Option<PendingMate>,
}

/// A mate not made yet: the plug, the header's reference and the pad of each mated cavity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct PendingMate {
    pub(super) plug: Uuid,
    pub(super) footprint: String,
    pub(super) map: BTreeMap<String, String>,
}

impl Draft {
    /// Put the keyboard in `field` on the next paint.
    pub(super) fn focus(&mut self, field: Option<&'static str>) {
        self.focus = field;
    }

    /// Show the pin map of a mate still to make, or drop it once the mate is made.
    pub(super) fn pending_mate(&mut self, mate: Option<PendingMate>) {
        self.mate = mate;
    }
}

/// The key of a pin map row with no pad.
const NO_PAD: &str = "none";

/// What a finished field edit asks for.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Commit {
    /// Run `harness.set_item` on this item (a UUID, or a segment as `N1-N2`) with these fields.
    Set(String, Value),
    /// Run `harness.rename` on the shown harness with this name.
    Rename(String),
    /// Run `harness.mate` on this plug with this board header and this pin map (null for 1:1).
    Mate(String, String, Value),
    /// Open the Parts Catalog to change this plug's part (a terminal when the flag is set).
    ChangePart(Uuid, bool),
    /// Choose an image for this connector.
    ChoosePhoto(Uuid),
    /// The typed text does not read as the field's value; show why.
    Refused(String),
}

/// A length in millimetres as the fields show it: `650` or `12.5`.
fn mm(um: i64) -> String {
    format!("{}", um as f64 / 1000.0)
}

/// The typed gauge as `harness.set_item` takes it: an AWG number, or a cross-section in mm².
fn gauge(text: &str) -> Result<Value, String> {
    let lower = text.trim().to_lowercase();
    let number = |text: &str| text.trim().parse::<f64>().ok().filter(|value| value.is_finite() && *value > 0.0);
    if let Some(area) = lower.strip_suffix("mm²").or_else(|| lower.strip_suffix("mm2")).and_then(number) {
        return Ok(json!({"mm2_milli": (area * 1000.0).round() as u64}));
    }
    lower
        .strip_suffix("awg")
        .unwrap_or(&lower)
        .trim()
        .parse::<u8>()
        .map(|awg| json!(awg))
        .map_err(|_| "Type the gauge as an AWG number or as mm², such as 22 or 0.5 mm2.".to_owned())
}

/// The typed length in micrometres (a bare number is mm); empty clears a field that can be empty.
fn length(text: &str, name: &str, clears: bool) -> Result<Value, String> {
    if text.trim().is_empty() && clears {
        return Ok(Value::Null);
    }
    parse_length_um(text).map(|um| json!(um)).map_err(|error| format!("{name}: {error}"))
}

/// `text` cut to `width` points of the field font, ending in an ellipsis; None when it fits.
fn elided(ui: &Ui, text: &str, width: f32) -> Option<String> {
    let t = pcbcraft_chrome::Tokens::get();
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), egui::FontId::monospace(t.font_label), t.text);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    let galley = ui.painter().layout_job(job);
    galley.elided.then(|| galley.rows.first().map(|row| row.text()).unwrap_or_default())
}

/// One editable row: the typed text while it is edited, else `current`. Returns the new text when
/// the field loses focus changed. A value longer than its field is cut with an ellipsis while it
/// only shows (the whole text on hover), and is whole while the field holds the keyboard, so a
/// long value never widens the card.
fn edit(ui: &mut Ui, draft: &mut Draft, field: &'static str, label: &str, current: &str) -> Option<String> {
    let t = pcbcraft_chrome::Tokens::get();
    // The room for text in the field as it was last painted.
    let room_key = ui.scope_id().with(("harness_field_room", field));
    let resting = draft.focused != Some(field) && draft.focus != Some(field) && !draft.typed.contains_key(field);
    let room = ui.data(|data| data.get_temp::<f32>(room_key));
    let cut = room.filter(|_| resting).and_then(|room| elided(ui, current, room));
    let mut text = cut.clone().or_else(|| draft.typed.get(field).cloned()).unwrap_or_else(|| current.to_owned());
    let response = properties::named_text(ui, label, &mut text, format!("harness.properties.{field}"));
    let painted = response.rect.width() - 2.0 * t.space_8 - t.space_4;
    if room != Some(painted) {
        ui.data_mut(|data| data.insert_temp(room_key, painted));
        ui.ctx().request_repaint();
    }
    if draft.focus == Some(field) {
        draft.focus = None;
        response.request_focus();
    }
    if response.has_focus() {
        draft.focused = Some(field);
    } else if draft.focused == Some(field) {
        draft.focused = None;
    }
    if cut.is_some() {
        // The cut text is only a picture of the value: the next paint edits the whole text.
        if response.has_focus() {
            ui.ctx().request_repaint();
        }
        response.on_hover_text(current);
        return None;
    }
    if response.changed() {
        draft.typed.insert(field, text.clone());
    }
    if response.lost_focus() {
        draft.typed.remove(field);
        return (text.trim() != current).then(|| text.trim().to_owned());
    }
    None
}

/// One dropdown row of `options` (key and text): returns the key picked when it is not `current`.
/// A `current` value outside the set shows as itself, so a typed or imported value stays visible.
fn choose(ui: &mut Ui, field: &'static str, label: &str, current: &str, options: &[(&str, String)]) -> Option<String> {
    let mut all = options.to_vec();
    let current = options.iter().find(|(key, _)| key.eq_ignore_ascii_case(current)).map_or(current, |(key, _)| key);
    if !options.iter().any(|(key, _)| *key == current) {
        all.push((current, current.to_owned()));
    }
    let mut value = current.to_owned();
    properties::named_choice(ui, label, ("harness_properties", field), &mut value, &all, &format!("harness.properties.{field}"));
    (value != current).then_some(value)
}

/// The colour options of a dropdown: each code with its name, such as `White (WH)`.
fn color_options() -> Vec<(&'static str, String)> {
    super::colors::WIRE_COLORS.iter().map(|(code, name)| (*code, format!("{name} ({code})"))).collect()
}

/// A row that only reads.
fn shown(ui: &mut Ui, label: &str, text: impl Into<String>) {
    properties::field(ui, label, |ui| ui.add(egui::Label::new(text.into()).truncate()));
}

/// The designator, description, manufacturer and MPN rows every part item has.
fn part_rows(ui: &mut Ui, draft: &mut Draft, designator: &str, item: &pcbcraft_engine::harness::model::ItemPart) -> Option<Value> {
    let mut fields = None;
    for (field, label, current) in [
        ("designator", "Designator", designator),
        ("description", "Description", item.description.as_str()),
        ("manufacturer", "Manufacturer", item.manufacturer.as_str()),
        ("mpn", "MPN", item.mpn.as_str()),
    ] {
        if let Some(text) = edit(ui, draft, field, label, current) {
            fields = Some(json!({ field: text }));
        }
    }
    fields
}

/// The length, plus and minus rows of a wire or a segment; `clears` when an empty length means none.
fn length_rows(ui: &mut Ui, draft: &mut Draft, length: Option<&Length>, clears: bool) -> Option<Result<Value, String>> {
    let mut fields = None;
    let rows = [
        ("length", "Length", "length_um", length.map(|length| mm(length.nominal_um))),
        ("plus", "Plus", "plus_um", length.map(|length| mm(length.plus_um))),
        ("minus", "Minus", "minus_um", length.map(|length| mm(length.minus_um))),
    ];
    for (field, label, key, current) in rows {
        if let Some(text) = edit(ui, draft, field, label, current.as_deref().unwrap_or_default()) {
            fields = Some(self::length(&text, label, clears && field == "length").map(|value| json!({ key: value })));
        }
    }
    fields
}

/// The pad options of a pin map row: no pad, then each pad of the header with its net.
fn pad_options(header: &Header) -> Vec<(&str, String)> {
    let pads = header.pads.iter().map(|(pad, net)| (pad.as_str(), if net.is_empty() { pad.clone() } else { format!("{pad}  {net}") }));
    std::iter::once((NO_PAD, "Not mated".to_owned())).chain(pads).collect()
}

/// The Mate section of a plug: the board header it mates with (a pick runs `harness.mate` with
/// the 1:1 map, None unmates) and the pin map, one row per cavity. On a mated plug a pad pick is
/// one `harness.mate`; on a mate still to make the rows are filled first and Mate sends them.
fn mate_rows(ui: &mut Ui, draft: &mut Draft, plug: &Plug, headers: &[Header]) -> Option<Commit> {
    let mut commit = None;
    let pending = draft.mate.clone().filter(|mate| mate.plug == plug.id);
    let mated = plug.mates.as_ref().map(|mate| (mate.reference.as_str(), &mate.pin_map));
    let (reference, map) = pending.as_ref().map(|mate| (mate.footprint.as_str(), &mate.map)).or(mated).unzip();
    let mut options = vec![("", "None".to_owned())];
    options.extend(headers.iter().map(|header| (header.reference.as_str(), format!("{} ({} pads)", header.reference, header.pads.len()))));
    if let Some(picked) = choose(ui, "mate", "Header", reference.unwrap_or_default(), &options) {
        draft.mate = None;
        commit = Some(if picked.is_empty() {
            Commit::Set(plug.id.to_string(), json!({"mates": null}))
        } else {
            Commit::Mate(plug.designator.clone(), picked, Value::Null)
        });
    }
    let (Some(reference), Some(map)) = (reference, map) else { return commit };
    let Some(header) = headers.iter().find(|header| header.reference == reference) else { return commit };
    let options = pad_options(header);
    for cavity in &plug.cavities {
        let pad = map.get(&cavity.name).map_or(NO_PAD, String::as_str);
        let mut value = pad.to_owned();
        let handle = format!("harness.properties.pin.{}", cavity.name);
        properties::named_choice(ui, &format!("Pin {}", cavity.name), ("harness_properties_pin", &cavity.name), &mut value, &options, &handle);
        if value == pad {
            continue;
        }
        let mut next = map.clone();
        match value.as_str() {
            NO_PAD => _ = next.remove(&cavity.name),
            pad => _ = next.insert(cavity.name.clone(), pad.to_owned()),
        }
        match draft.mate.as_mut().filter(|mate| mate.plug == plug.id) {
            Some(mate) => mate.map = next,
            None => commit = Some(Commit::Mate(plug.designator.clone(), reference.to_owned(), json!(next))),
        }
    }
    if pending.is_some() {
        let apply = pcbcraft_chrome::controls::small_button(ui, "Mate");
        pcbcraft_chrome::automation::publish(ui, &apply, "harness.properties.mate_apply");
        if apply.clicked() {
            commit = Some(Commit::Mate(plug.designator.clone(), reference.to_owned(), json!(map)));
        }
    }
    commit
}

/// Paint the card body for `selection` in the harness `shown` (with the variant shown, if any) (`marked` more items are selected with it)
/// and return the edit a field finished this frame. `headers` are the board's connectors, for
/// the Mate section of a plug. `types` are the wire specs of the catalog, for the Type row of a wire.
pub(super) fn body(
    ui: &mut Ui,
    shown: (&Harness, Option<&str>),
    selection: Option<Uuid>,
    marked: usize,
    draft: &mut Draft,
    headers: &[Header],
    types: &[super::wire_specs::Spec],
) -> Option<Commit> {
    properties::inspector_body(ui);
    // One label column as wide as the widest label, up to half the card, so every label reads in full.
    let widest = ui.available_width() / 2.0;
    properties::label_column(ui, widest, |ui| rows(ui, shown, selection, marked, draft, headers, types))
}

/// The rows of [`body`].
fn rows(
    ui: &mut Ui,
    (harness, variant): (&Harness, Option<&str>),
    selection: Option<Uuid>,
    marked: usize,
    draft: &mut Draft,
    headers: &[Header],
    types: &[super::wire_specs::Spec],
) -> Option<Commit> {
    if draft.item != selection {
        let mate = draft.mate.take().filter(|mate| Some(mate.plug) == selection);
        *draft = Draft { item: selection, typed: BTreeMap::new(), focus: draft.focus.take(), focused: None, mate };
    }
    let set = |item: String, fields: Option<Value>| fields.map(|fields| Commit::Set(item, fields));
    let Some(id) = selection else {
        properties::identity(ui, &harness.name, "Harness");
        let renamed = properties::group(ui, "Harness", |ui| edit(ui, draft, "name", "Name", &harness.name));
        properties::group(ui, "Contents", |ui| {
            for (label, count) in [
                ("Plugs", harness.plugs.len()),
                ("Wires", harness.wires.len()),
                ("Cables", harness.groups.len()),
                ("Splices", harness.splices.len()),
                ("Segments", harness.segments.len()),
            ] {
                shown(ui, label, count.to_string());
            }
        });
        return renamed.map(Commit::Rename);
    };
    if marked > 0 {
        ui.label(format!("{} items selected", marked + 1));
        return None;
    }
    let reference = id.to_string();
    if let Some(plug) = harness.plugs.iter().find(|plug| plug.id == id) {
        let kind = if plug.kind == PlugKind::Terminal { "Terminal".to_owned() } else { format!("Plug, {} cavities", plug.cavities.len()) };
        properties::identity(ui, &plug.designator, &kind);
        let mut change = false;
        let mut fields = properties::group(ui, "Part", |ui| {
            let fields = part_rows(ui, draft, &plug.designator, &plug.item);
            if let Some(part) = &plug.item.part {
                shown(ui, "Library part", format!("{}/{}", part.library, part.id));
            }
            if !plug.item.ppn.is_empty() {
                shown(ui, "PPN", plug.item.ppn.clone());
            }
            let response = pcbcraft_chrome::controls::small_button(ui, "Change part…");
            pcbcraft_chrome::automation::publish(ui, &response, "harness.properties.change_part");
            change = response.on_hover_text("Pick this plug's part in the Parts Catalog").clicked();
            fields
        });
        if change {
            return Some(Commit::ChangePart(plug.id, plug.kind == PlugKind::Terminal));
        }
        let mut choose_photo = false;
        properties::group(ui, "Photo", |ui| {
            ui.horizontal_wrapped(|ui| {
                let label = if plug.photo.is_some() { "Replace photo…" } else { "Add photo…" };
                let add = pcbcraft_chrome::controls::named_button(ui, !crate::IN_BROWSER, label, "harness.properties.photo.add");
                choose_photo = add.on_hover_text("Choose a PNG or JPEG of this connector").clicked();
                if plug.photo.is_some() {
                    let clear = pcbcraft_chrome::controls::named_button(ui, true, "Remove photo", "harness.properties.photo.remove");
                    if clear.clicked() {
                        fields = Some(json!({"photo":""}));
                    }
                }
            });
        });
        if choose_photo {
            return Some(Commit::ChoosePhoto(plug.id));
        }
        properties::group(ui, "Drawing", |ui| {
            if plug.kind == PlugKind::Terminal {
                let kinds = [
                    ("", "Automatic"),
                    ("ring", "Ring"),
                    ("spade", "Spade"),
                    ("ferrule", "Ferrule"),
                    ("quick_connect", "Quick connect"),
                    ("loose", "Loose end"),
                ];
                let current = kinds
                    .iter()
                    .find(|(key, _)| plug.terminal_kind.is_some() && TerminalKind::parse(key) == plug.terminal_kind)
                    .map_or("", |(key, _)| key);
                let options: Vec<(&str, String)> = kinds.iter().map(|(key, text)| (*key, (*text).to_owned())).collect();
                if let Some(kind) = choose(ui, "terminal_kind", "Terminal", current, &options) {
                    fields = Some(json!({"terminal_kind": if kind.is_empty() { Value::Null } else { json!(kind) }}));
                }
            }
            let turns: Vec<(&str, String)> = ["0", "90", "180", "270"].iter().map(|turn| (*turn, format!("{turn} degrees"))).collect();
            if let Some(turn) = choose(ui, "rotation", "Rotation", &plug.rotation.to_string(), &turns) {
                fields = Some(json!({"rotation": turn.parse::<u16>().unwrap_or(0)}));
            }
        });
        let mate = properties::group(ui, "Mate", |ui| mate_rows(ui, draft, plug, headers));
        return mate.or(set(reference, fields));
    }
    if let Some(wire) = harness.wires.iter().find(|wire| wire.id == id) {
        properties::identity(ui, &wire.designator, &format!("Wire, {} - {}", harness.end_text(&wire.from), harness.end_text(&wire.to)));
        let mut commit = None;
        properties::group(ui, "Wire", |ui| {
            if let Some(text) = edit(ui, draft, "designator", "Designator", &wire.designator) {
                commit = Some(Commit::Set(reference.clone(), json!({"designator": text})));
            }
            // From and To: the unplugged cavities and the splices of the build shown. A pick moves
            // that end; a cavity that holds other wires takes this one too, and names them.
            let places: Vec<(String, String)> = harness
                .plugs
                .iter()
                .flat_map(|plug| {
                    plug.cavities.iter().filter(|cavity| !cavity.plugged).map(move |cavity| {
                        let place = format!("{}:{}", plug.designator, cavity.name);
                        let others: Vec<&str> = harness
                            .wires_on(plug.id, &cavity.name)
                            .filter(|other| other.id != wire.id)
                            .map(|other| other.designator.as_str())
                            .collect();
                        let label = if others.is_empty() { place.clone() } else { format!("{place} (with {})", others.join(", ")) };
                        (place, label)
                    })
                })
                .chain(harness.splices.iter().map(|splice| (splice.designator.clone(), splice.designator.clone())))
                .collect();
            let mut options = vec![("open", "Not connected".to_owned())];
            options.extend(places.iter().map(|(place, label)| (place.as_str(), label.clone())));
            let own = variant.and_then(|name| harness.variant(name)).and_then(|found| Some((&found.name, found.ends.get(&wire.id)?)));
            for (field, label, end, mine) in [
                ("from", "From", &wire.from, own.is_some_and(|(_, e)| e.from.is_some())),
                ("to", "To", &wire.to, own.is_some_and(|(_, e)| e.to.is_some())),
            ] {
                if let Some(place) = choose(ui, field, label, &harness.end_text(end), &options) {
                    commit = Some(Commit::Set(reference.clone(), json!({ field: place })));
                }
                if let Some((name, _)) = own.filter(|_| mine) {
                    shown(ui, "", format!("Only in {name}"));
                }
            }
            if let Some(code) = choose(ui, "color", "Color", &wire.color, &color_options()) {
                commit = Some(Commit::Set(reference.clone(), json!({"color": code})));
            }
            let mut stripes = vec![("", "None".to_owned())];
            stripes.extend(color_options());
            if let Some(code) = choose(ui, "stripe", "Stripe", &wire.stripe, &stripes) {
                commit = Some(Commit::Set(reference.clone(), json!({"stripe": code})));
            }
            let shown_gauge = match wire.gauge {
                Gauge::Awg(awg) => awg.to_string(),
                Gauge::Mm2Milli(_) => wire.gauge.to_string().replace('²', "2"),
            };
            let mut gauges: Vec<(&str, String)> = super::menus::GAUGE_KEYS.iter().map(|awg| (*awg, format!("{awg} AWG"))).collect();
            gauges.extend(super::menus::AREA_KEYS.iter().map(|area| (*area, (*area).to_owned())));
            if let Some(text) = choose(ui, "gauge", "Gauge", &shown_gauge, &gauges) {
                commit = Some(gauge(&text).map_or_else(Commit::Refused, |value| Commit::Set(reference.clone(), json!({"gauge": value}))));
            }
            // Every wire spec of the catalog: the bundled ones and a person's own.
            let keys: Vec<String> = types.iter().map(super::wire_specs::Spec::key).collect();
            let mut options = vec![("", "No type".to_owned())];
            options.extend(types.iter().zip(&keys).map(|(spec, key)| (key.as_str(), spec.name.clone())));
            let part = wire.spec.part.as_ref().map(|part| format!("{}/{}", part.library, part.id)).unwrap_or_default();
            if let Some(key) = choose(ui, "type", "Type", &part, &options) {
                let spec = types.iter().zip(&keys).find(|(_, known)| **known == key).map_or(Value::Null, |(spec, _)| spec.part.clone());
                commit = Some(Commit::Set(reference.clone(), json!({"spec": spec})));
            }
            if let Some(text) = edit(ui, draft, "net", "Net", wire.net.as_deref().unwrap_or_default()) {
                commit = Some(Commit::Set(reference.clone(), json!({"net": if text.is_empty() { Value::Null } else { json!(text) }})));
            }
        });
        properties::group(ui, "Length (mm)", |ui| {
            if wire.path.is_empty() {
                if let Some(fields) = length_rows(ui, draft, wire.length.as_ref(), true) {
                    commit = Some(fields.map_or_else(Commit::Refused, |fields| Commit::Set(reference.clone(), fields)));
                }
            } else {
                // A routed wire takes its length from its segments.
                shown(ui, "Length", wire.length.as_ref().map(super::layout::with_tolerance).unwrap_or_default());
            }
            let source = match wire.length.as_ref().map(|length| length.source) {
                Some(pcbcraft_engine::harness::model::LengthSource::Path) => "Path of its segments",
                Some(pcbcraft_engine::harness::model::LengthSource::Typed) => "Typed length",
                None => "No length set",
            };
            shown(ui, "Source", source);
            let cut =
                pcbcraft_engine::harness::geometry::cut_um(harness, wire).map_or_else(|| "No length set".to_owned(), |um| format!("{} mm", mm(um)));
            let value = properties::field(ui, "Cut length", |ui| ui.add(egui::Label::new(cut).truncate()));
            pcbcraft_chrome::automation::publish(ui, &value, "harness.properties.cut_length");
        });
        properties::group(ui, "Notes", |ui| {
            for (field, label, current) in [
                ("description", "Description", wire.spec.description.as_str()),
                ("manufacturer", "Manufacturer", wire.spec.manufacturer.as_str()),
                ("mpn", "MPN", wire.spec.mpn.as_str()),
            ] {
                if let Some(text) = edit(ui, draft, field, label, current) {
                    commit = Some(Commit::Set(reference.clone(), json!({ field: text })));
                }
            }
        });
        return commit;
    }
    if let Some(group) = harness.groups.iter().find(|group| group.id == id) {
        let members: Vec<&str> = harness.wires.iter().filter(|wire| group.members.contains(&wire.id)).map(|wire| wire.designator.as_str()).collect();
        let kind = super::browser::kind_name(&group.kind);
        properties::identity(ui, &group.designator, &format!("{}{}", kind[..1].to_uppercase(), &kind[1..]));
        let mut fields = properties::group(ui, "Part", |ui| {
            let fields = part_rows(ui, draft, &group.designator, &group.item);
            shown(ui, "Wires", members.join(", "));
            fields
        });
        // A shield: the drain wire that carries it and the cavity or splice it ends on.
        if let GroupKind::Shield { drain, termination } = &group.kind {
            properties::group(ui, "Shield", |ui| {
                let mut wires = vec![("", "None".to_owned())];
                wires.extend(harness.wires.iter().map(|wire| (wire.designator.as_str(), wire.designator.clone())));
                let current = harness.wires.iter().find(|wire| Some(wire.id) == *drain).map_or("", |wire| wire.designator.as_str());
                if let Some(wire) = choose(ui, "drain", "Drain wire", current, &wires) {
                    fields = Some(json!({"drain": if wire.is_empty() { Value::Null } else { json!(wire) }}));
                }
                let ends: Vec<String> = harness
                    .plugs
                    .iter()
                    .flat_map(|plug| plug.cavities.iter().map(move |cavity| format!("{}:{}", plug.designator, cavity.name)))
                    .chain(harness.splices.iter().map(|splice| splice.designator.clone()))
                    .collect();
                let mut options = vec![("open", "Not connected".to_owned())];
                options.extend(ends.iter().map(|end| (end.as_str(), end.clone())));
                if let Some(end) = choose(ui, "termination", "Connect to", &harness.end_text(termination), &options) {
                    fields = Some(json!({"termination": end}));
                }
            });
        }
        return set(reference, fields);
    }
    if let Some(splice) = harness.splices.iter().find(|splice| splice.id == id) {
        let wires: Vec<&str> = harness
            .wires
            .iter()
            .filter(|wire| {
                [&wire.from, &wire.to].into_iter().any(|end| matches!(end, pcbcraft_engine::harness::model::End::Splice { splice: at } if *at == id))
            })
            .map(|wire| wire.designator.as_str())
            .collect();
        properties::identity(ui, &splice.designator, "Splice");
        let fields = properties::group(ui, "Part", |ui| {
            let fields = part_rows(ui, draft, &splice.designator, &splice.item);
            shown(ui, "Wires", wires.join(", "));
            fields
        });
        return set(reference, fields);
    }
    if let Some(segment) = harness.segments.iter().find(|segment| segment.id == id) {
        let name = harness.segment_name(segment);
        properties::identity(ui, &name, "Segment");
        let fields = properties::group(ui, "Length (mm)", |ui| {
            let fields = length_rows(ui, draft, Some(&segment.length), false);
            shown(ui, "Coverings", segment.coverings.len().to_string());
            fields
        });
        return fields.map(|fields| fields.map_or_else(Commit::Refused, |fields| Commit::Set(name.clone(), fields)));
    }
    if let Some(node) = harness.nodes.iter().find(|node| node.id == id) {
        properties::identity(ui, &node.name, "Node");
        let fields = properties::group(ui, "Node", |ui| {
            let fields = edit(ui, draft, "name", "Name", &node.name).map(|text| json!({"name": text}));
            shown(ui, "Position", format!("{} mm, {} mm", mm(node.position[0]), mm(node.position[1])));
            fields
        });
        return set(reference, fields);
    }
    if let Some(inline) = harness.inlines.iter().find(|inline| inline.id == id) {
        let wire = harness.wires.iter().find(|wire| wire.id == inline.wire).map_or("", |wire| wire.designator.as_str());
        properties::identity(ui, &inline.designator, &format!("{} on {wire}", super::menus::inline_kind(inline.kind)));
        let fields = properties::group(ui, "Part", |ui| {
            let mut fields = part_rows(ui, draft, &inline.designator, &inline.item);
            if let Some(text) = edit(ui, draft, "value", "Value", &inline.value) {
                fields = Some(json!({"value": text}));
            }
            shown(ui, "Wire", wire);
            fields
        });
        return set(reference, fields);
    }
    if let Some((segment, covering)) = harness.segments.iter().find_map(|s| s.coverings.iter().find(|c| c.id == id).map(|c| (s, c))) {
        properties::identity(ui, "Covering", &harness.segment_name(segment));
        let mut commit = None;
        properties::group(ui, "Component", |ui| {
            let mut choices = Vec::new();
            for spec in types {
                let key = spec.key();
                if spec.options().is_empty() {
                    choices.push((key, spec.name.clone(), json!({"part":spec.part})));
                } else {
                    for option in spec.options() {
                        let mpn = option["mpn"].as_str().unwrap_or_default();
                        choices.push((format!("{key}/{mpn}"), format!("{} · {mpn}", spec.name), json!({"part":spec.part,"option":mpn})));
                    }
                }
            }
            let base = covering.item.part.as_ref().map(|p| format!("{}/{}", p.library, p.id)).unwrap_or_default();
            let current = format!("{base}/{}", covering.item.mpn);
            let current = if choices.iter().any(|(k, ..)| k == &current) { &current } else { &base };
            let options = choices.iter().map(|(k, n, _)| (k.as_str(), n.clone())).collect::<Vec<_>>();
            if let Some(key) = choose(ui, "covering-type", "Type", current, &options)
                && let Some((_, _, fields)) = choices.iter().find(|(k, ..)| k == &key)
            {
                commit = Some(Commit::Set(reference.clone(), fields.clone()));
            }
            for (key, label, text) in [
                ("description", "Description", &covering.item.description),
                ("manufacturer", "Manufacturer", &covering.item.manufacturer),
                ("mpn", "MPN", &covering.item.mpn),
            ] {
                if let Some(value) = edit(ui, draft, key, label, text) {
                    commit = Some(Commit::Set(reference.clone(), json!({key:value})));
                }
            }
        });
        properties::group(ui, "Position", |ui| {
            for (key, label, value) in [("start_um", "Start (mm)", covering.start_um), ("end_um", "End (mm)", covering.end_um)] {
                if let Some(value) = edit(ui, draft, key, label, &mm(value)) {
                    commit = Some(length(&value, label, false).map_or_else(Commit::Refused, |v| Commit::Set(reference.clone(), json!({key:v}))));
                }
            }
            shown(ui, "Cut length (mm)", mm(covering.end_um - covering.start_um));
        });
        return commit;
    }
    // A clip or a label: its part, and where it sits along its segment.
    let along = |ui: &mut Ui, draft: &mut Draft, at_um: i64| {
        edit(ui, draft, "at", "At (mm)", &mm(at_um)).map(|text| length(&text, "At", false).map(|value| json!({"at_um": value})))
    };
    if let Some(clip) = harness.clips.iter().find(|clip| clip.id == id) {
        properties::identity(ui, &clip.designator, "Clip");
        let mut commit = properties::group(ui, "Part", |ui| part_rows(ui, draft, &clip.designator, &clip.item))
            .map(|fields| Commit::Set(reference.clone(), fields));
        properties::group(ui, "Position", |ui| {
            if let Some(fields) = along(ui, draft, clip.at_um) {
                commit = Some(fields.map_or_else(Commit::Refused, |fields| Commit::Set(reference.clone(), fields)));
            }
        });
        return commit;
    }
    if let Some(label) = harness.labels.iter().find(|label| label.id == id) {
        properties::identity(ui, &label.designator, "Label");
        let mut commit = None;
        properties::group(ui, "Label", |ui| {
            if let Some(text) = edit(ui, draft, "text", "Text", &label.text) {
                commit = Some(Commit::Set(reference.clone(), json!({"text": text})));
            }
            if let LabelOn::Segment(_, at_um) = label.on
                && let Some(fields) = along(ui, draft, at_um)
            {
                commit = Some(fields.map_or_else(Commit::Refused, |fields| Commit::Set(reference.clone(), fields)));
            }
        });
        if let Some(fields) = properties::group(ui, "Part", |ui| part_rows(ui, draft, &label.designator, &label.item)) {
            commit = Some(Commit::Set(reference, fields));
        }
        return commit;
    }
    ui.label("Nothing selected");
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_values_read_as_set_item_takes_them() {
        assert_eq!(gauge("22"), Ok(json!(22)));
        assert_eq!(gauge(" 20 AWG"), Ok(json!(20)));
        assert_eq!(gauge("0.5 mm2"), Ok(json!({"mm2_milli": 500})));
        assert_eq!(gauge("0.35mm²"), Ok(json!({"mm2_milli": 350})));
        assert!(gauge("thick").is_err());
        assert_eq!(length("650", "Length", true), Ok(json!(650_000)));
        assert_eq!(length(" ", "Length", true), Ok(Value::Null));
        assert!(length(" ", "Plus", false).is_err() && length("long", "Length", true).is_err());
        assert_eq!(mm(12_500), "12.5");
    }

    #[test]
    fn pin_map_rows_offer_each_pad_with_its_net() {
        let header = Header { reference: "J1".into(), pads: vec![("1".into(), "A".into()), ("2".into(), String::new())] };
        assert_eq!(pad_options(&header), [("none", "Not mated".to_owned()), ("1", "1  A".to_owned()), ("2", "2".to_owned())]);
    }
}
