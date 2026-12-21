//! The `harness.*` command descriptors. GUI and MCP run the same commands through the
//! ordinary engine catalog; edits take `expected_revision` and are one undo step each.
use super::{
    import::MAX_TEXT_BYTES,
    model::{MAX_CAVITIES, MAX_DESIGNATOR, MAX_ITEMS},
};
use crate::{Command, EXPECTED_REVISION, Param, ParamKind};
use serde_json::{Value, json};

/// Create an empty harness.
pub const CREATE: &str = "harness.create";
/// Rename a harness.
pub const RENAME: &str = "harness.rename";
/// Delete a harness and everything in it.
pub const DELETE: &str = "harness.delete";
/// List the project's harnesses.
pub const LIST: &str = "harness.list";
/// Read one harness in full.
pub const INSPECT: &str = "harness.inspect";
/// Add a connector or a terminal.
pub const ADD_PLUG: &str = "harness.add_plug";
/// Add a wire between two cavities.
pub const ADD_WIRE: &str = "harness.add_wire";
/// Change fields of one plug or wire.
pub const SET_ITEM: &str = "harness.set_item";
/// Delete plugs and wires.
pub const DELETE_ITEMS: &str = "harness.delete_items";
/// Add an accessory, such as a contact or a heat shrink, to a plug.
pub const ADD_ACCESSORY: &str = "harness.add_accessory";
/// Create a harness from a WireViz YAML document.
pub const IMPORT_WIREVIZ: &str = "harness.import_wireviz";
/// Add the wires of a from-to table to a harness.
pub const IMPORT_FROMTO: &str = "harness.import_fromto";
/// List the harness BOM rows.
pub const BOM: &str = "harness.bom";
/// Export one harness output file, such as the BOM.
pub const EXPORT: &str = "harness.export";

/// Add a connector copied from a board header: one cavity per pad, labelled by the pad's net.
pub const PLUG_FROM_BOARD: &str = "harness.plug_from_board";
/// Mate a plug with a board header, with a cavity-to-pad map.
pub const MATE: &str = "harness.mate";

/// Group wires into a multicore cable, a twisted pair or a shield.
pub const GROUP: &str = "harness.group";
/// Join wire ends in a new splice.
pub const ADD_SPLICE: &str = "harness.add_splice";
/// Plug an empty cavity or set its contact.
pub const SET_CAVITY: &str = "harness.set_cavity";

/// Add a topology node: a plug, a splice or a breakout point of the harness layout.
pub const ADD_NODE: &str = "harness.add_node";
/// Join two nodes with a segment of typed length and tolerance.
pub const ADD_SEGMENT: &str = "harness.add_segment";
/// Route a wire along segments; its length becomes the path length.
pub const ROUTE_WIRE: &str = "harness.route_wire";
/// Dress a segment with a covering or a clip, or put a label on a wire, plug or segment.
pub const DRESS: &str = "harness.dress";
/// Run the harness check rules and list the findings.
pub const CHECK: &str = "harness.check";
/// Walk a signal from a board net, a cavity or a wire through the harness to the far boards.
pub const TRACE: &str = "harness.follow_signal";
/// List what changed on the mated board headers since the plugs were made.
pub const REVIEW_BOARDS: &str = "harness.review_boards";
/// Bring the mated plugs up to date with their board headers.
pub const SYNC_BOARDS: &str = "harness.sync_boards";
/// Add a variant: a build of the harness that omits items or swaps their parts.
pub const ADD_VARIANT: &str = "harness.add_variant";
/// Rename, change or delete a variant.
pub const SET_VARIANT: &str = "harness.set_variant";
/// Release the current revision: freeze it with its digest and move to the next letter.
pub const RELEASE: &str = "harness.release";
/// Split a segment with a new node, Batch 16.
pub const SPLIT_SEGMENT: &str = "harness.split_segment";
/// Move every wire end on one cavity to another cavity, Batch 16.
pub const MOVE_CONNECTIONS: &str = "harness.move_connections";
/// Set the bend points of a drawn wire or segment, Batch 16.
pub const SET_WAYPOINTS: &str = "harness.set_waypoints";
/// Move the far side of an off-scale segment so it is drawn at its set length.
pub const FIT_SEGMENT: &str = "harness.fit_segment";
/// Lay out every plug and splice that has no node, join each wired pair and route the wires, Batch 23.
pub const AUTO_LAYOUT: &str = "harness.auto_layout";
/// Split one wire in two with a new splice, Batch 23.
pub const SPLIT_WIRE: &str = "harness.split_wire";
/// Read the cross section of one segment: its wires packed as circles, Batch 17.
pub const CROSS_SECTION: &str = "harness.cross_section";
/// Fill cavity signal names from a pasted column, in one undo step, Batch 18.
pub const SET_SIGNALS: &str = "harness.set_signals";
/// Put a diode or a resistor inline on a wire, which breaks its net, Batch 18.
pub const ADD_INLINE: &str = "harness.add_inline";
/// Put a note, with an optional picture, on the wiring canvas, Batch 18.
pub const ADD_NOTE: &str = "harness.add_note";
/// Add or change a named frame (a device or a region) around plugs, Batch 18.
pub const FRAME: &str = "harness.frame";
/// Read what each plug's cavities load from its part configuration, Batch 19.
pub const CAVITY_LOADS: &str = "harness.cavity_loads";

/// List the connectors (and wire specs) of the loaded libraries, Batch 27.
pub const CATALOG: &str = "harness.catalog";
/// List the mating parts of a plug, a board header, a part or an MPN, Batch 27.
pub const MATING_PARTS: &str = "harness.mating_parts";

/// The outputs `harness.export` writes.
pub const EXPORT_KINDS: [&str; 10] =
    ["bom", "loading_tables", "formboard", "test_netlist", "cut_list", "labels", "wiring_pdf", "layout_pdf", "formboard_data", "wire_list"];
/// The file formats `harness.export` writes; each kind takes some of them.
pub const EXPORT_FORMATS: [&str; 5] = ["csv", "tsv", "xlsx", "html", "pdf"];

/// The longest harness reference a parameter accepts: a UUID or a name.
const MAX_REFERENCE: usize = 200;

/// The longest text field of an item, such as a description or a colour.
pub(crate) const MAX_TEXT: usize = 200;

/// Harness command parameters with their own bounds.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Parameter {
    /// A harness UUID or its name.
    Harness,
    /// One plug or wire: its UUID or designator.
    Item,
    /// A list of plug or wire references.
    Items,
    /// A wire end: `X1:6`, or a one-cavity plug `T1`.
    Endpoint,
    /// `connector` or `terminal`.
    PlugKind,
    /// A cavity count, or the cavity names in order.
    Cavities,
    /// One label per cavity.
    Labels,
    /// A bounded text such as a designator, description or colour.
    Text,
    /// A native part reference `{library, id, revision}`.
    Part,
    /// A gauge: an AWG number, or `{"awg":N}` / `{"mm2_milli":N}`.
    Gauge,
    /// The fields `harness.set_item` changes.
    Fields,
    /// A whole import file as text, up to 1 MiB.
    Document,
    /// The from-to table separator: `,` or a tab.
    Separator,
    /// An accessory quantity: a count, or `populated`, `cavities` or `empty` for one per such cavity.
    Qty,
    /// The output `harness.export` writes: `bom`.
    ExportKind,
    OutputFormat,
    /// A harness variant name, or null for the full harness.
    Variant,
    /// A board footprint: its reference such as `J1`, or its placement ID `footprint-N`.
    Footprint,
    /// A map from plug cavity to board pad, such as `{"5":"1"}`.
    PinMap,
    /// `cable`, `pair` or `shield`.
    GroupKind,
    /// A length in micrometres, 0 to 1 km.
    Micrometres,
    /// Twists per metre of a pair, 0-10000.
    Twist,
    /// A cavity contact `{part?, description?, manufacturer?, mpn?}`; `{}` clears it.
    Contact,
    /// A drawing position `[x, y]` in micrometres.
    Point,
    /// A list of segment references (UUID or `N1-N2`), possibly empty.
    Segments,
    /// Thousandths, 0-1000.
    Permille,
    /// A covering of `harness.dress`.
    Covering,
    /// A clip of `harness.dress`.
    Clip,
    /// A label of `harness.dress`.
    Label,
    /// The items a variant omits: plug, wire, group, splice, clip, label or covering references, possibly none.
    Omit,
    /// The parts a variant swaps: item reference to `{part?, description?, manufacturer?, mpn?}`.
    Replace,
    /// A calendar date `YYYY-MM-DD`.
    Date,
    /// Drawing points `[[x, y], ...]` in micrometres, up to 64, possibly none.
    Points,
    /// Signal names, one per cavity in order, Batch 18.
    Signals,
    /// `diode` or `resistor`, Batch 18.
    InlineKind,
    /// `device` or `region`, Batch 18.
    FrameKind,
    /// A note text, 1-2000 characters, Batch 18.
    NoteText,
    /// A base64 PNG or JPEG of at most 512 KiB, Batch 18.
    Picture,
    /// `housing`, `contact` or `wire`: what `harness.catalog` lists, Batch 27.
    CatalogKind,
    /// The filter object of `harness.catalog`, Batch 27.
    CatalogFilter,
    /// A row count or offset of `harness.catalog`, 0 to 100000, Batch 27.
    Count,
}

/// The keys of a `harness.catalog` filter.
const CATALOG_FILTER: [&str; 11] = [
    "cavities_min",
    "cavities_max",
    "pitch_um",
    "gender",
    "sealing",
    "family",
    "manufacturer",
    "library",
    "has_mate",
    "has_options",
    "show_obsolete",
];

/// Whether `value` is a `harness.catalog` filter: known keys, counts and the pitch as whole
/// numbers, texts of up to 200 characters and flags as booleans.
fn catalog_filter(value: &Value) -> bool {
    value.as_object().is_some_and(|filter| {
        filter.iter().all(|(key, value)| match key.as_str() {
            "cavities_min" | "cavities_max" | "pitch_um" => value.as_u64().is_some_and(|number| number <= MAX_UM as u64),
            "gender" | "sealing" | "family" | "manufacturer" | "library" => value.as_str().is_some_and(|text| text.chars().count() <= MAX_TEXT),
            "has_mate" | "has_options" | "show_obsolete" => value.is_boolean(),
            _ => false,
        })
    })
}

/// The fields of a `harness.dress` covering, clip and label object, and the ones each needs.
const COVERING_FIELDS: [&str; 9] = ["part", "description", "manufacturer", "mpn", "kind", "inner_d_um", "wall_um", "start_um", "end_um"];
const CLIP_FIELDS: [&str; 8] = ["part", "description", "manufacturer", "mpn", "designator", "at_um", "bundle_min_um", "bundle_max_um"];
const LABEL_FIELDS: [&str; 8] = ["part", "description", "manufacturer", "mpn", "designator", "text", "on", "at_um"];

/// Whether `value` is a dress object whose fields are all in `allowed`, hold their kind of value
/// (a part reference, a length in micrometres, a label text of 1-200 characters or a bounded
/// text) and include every one of `needed`.
fn dress_object(value: &Value, allowed: &[&str], needed: &[&str]) -> bool {
    value.as_object().is_some_and(|fields| {
        needed.iter().all(|name| fields.contains_key(*name))
            && fields.iter().all(|(name, field)| {
                allowed.contains(&name.as_str())
                    && match name.as_str() {
                        "part" => part_reference(field),
                        "text" => field.as_str().is_some_and(|text| !text.trim().is_empty() && text.chars().count() <= MAX_TEXT),
                        name if name.ends_with("_um") => field.as_i64().is_some_and(|um| (0..=MAX_UM).contains(&um)),
                        _ => field.as_str().is_some_and(|text| text.chars().count() <= MAX_TEXT),
                    }
            })
    })
}

/// The JSON schema of a dress object with `allowed` fields, of which `needed` are required.
fn dress_schema(allowed: &[&str], needed: &[&str], part: &Value) -> Value {
    let properties: serde_json::Map<String, Value> = allowed
        .iter()
        .map(|name| {
            let schema = match *name {
                "part" => part.clone(),
                "text" => json!({"type":"string","minLength":1,"maxLength":MAX_TEXT}),
                name if name.ends_with("_um") => json!({"type":"integer","minimum":0,"maximum":MAX_UM}),
                _ => json!({"type":"string","maxLength":MAX_TEXT}),
            };
            ((*name).to_owned(), schema)
        })
        .collect();
    json!({"type":"object","additionalProperties":false,"required":needed,"properties":properties})
}

/// The longest length parameter, 1 km in micrometres.
pub(crate) const MAX_UM: i64 = 1_000_000_000;
/// The most bend points one wire or segment keeps.
pub(crate) const MAX_WAYPOINTS: usize = 64;
/// The most twists per metre a pair states.
const MAX_TWIST: u64 = 10_000;

/// Whether `value` is a cavity contact object with a part reference and bounded text fields only.
fn contact(value: &Value) -> bool {
    value.as_object().is_some_and(|fields| {
        fields.iter().all(|(name, field)| match name.as_str() {
            "part" => part_reference(field),
            "description" | "manufacturer" | "mpn" => field.as_str().is_some_and(|text| text.chars().count() <= MAX_TEXT),
            _ => false,
        })
    })
}

/// Whether `value` is a native part reference with a library, an ID and a revision.
fn part_reference(value: &Value) -> bool {
    value.as_object().is_some_and(|fields| fields.len() == 3)
        && value["library"].as_str().is_some_and(|text| !text.is_empty() && text.len() <= MAX_REFERENCE)
        && value["id"].as_str().is_some_and(|text| !text.is_empty() && text.len() <= MAX_REFERENCE)
        && value["revision"].as_u64().is_some_and(|revision| revision >= 1 && revision <= u64::from(u32::MAX))
}

/// Whether `value` is a reference string within the bound.
fn reference(value: &Value) -> bool {
    value.as_str().is_some_and(|text| !text.is_empty() && text.chars().count() <= MAX_REFERENCE)
}

impl Parameter {
    /// The parameter's JSON schema.
    pub(crate) fn schema(self) -> Value {
        let reference = json!({"type":"string","minLength":1,"maxLength":MAX_REFERENCE});
        let part = json!({"type":"object","required":["library","id","revision"],"additionalProperties":false,"properties":{"library":{"type":"string"},"id":{"type":"string"},"revision":{"type":"integer","minimum":1}}});
        match self {
            Self::Harness | Self::Item | Self::Endpoint => reference,
            Self::Items => json!({"type":"array","minItems":1,"maxItems":MAX_ITEMS,"items":reference}),
            Self::PlugKind => json!({"type":"string","enum":["connector","terminal"]}),
            Self::Cavities => json!({"oneOf":[
                {"type":"integer","minimum":1,"maximum":MAX_CAVITIES},
                {"type":"array","minItems":1,"maxItems":MAX_CAVITIES,"items":{"type":"string","minLength":1,"maxLength":MAX_DESIGNATOR}}
            ]}),
            Self::Labels => json!({"type":"array","maxItems":MAX_CAVITIES,"items":{"type":"string","maxLength":MAX_TEXT}}),
            Self::Text => json!({"type":"string","maxLength":MAX_TEXT}),
            Self::Part => part,
            Self::Gauge => json!({"oneOf":[
                {"type":"integer","minimum":0,"maximum":50},
                {"type":"object","required":["awg"],"additionalProperties":false,"properties":{"awg":{"type":"integer","minimum":0,"maximum":50}}},
                {"type":"object","required":["mm2_milli"],"additionalProperties":false,"properties":{"mm2_milli":{"type":"integer","minimum":1,"maximum":1_000_000}}}
            ]}),
            Self::Fields => json!({"type":"object","minProperties":1,"maxProperties":16}),
            Self::Document => json!({"type":"string","minLength":1,"maxLength":MAX_TEXT_BYTES}),
            Self::Separator => json!({"type":"string","enum":[",","\t"]}),
            Self::Qty => json!({"oneOf":[
                {"type":"integer","minimum":1,"maximum":1_000_000},
                {"type":"string","enum":["populated","cavities","empty"]}
            ]}),
            Self::ExportKind => json!({"type":"string","enum":EXPORT_KINDS}),
            Self::OutputFormat => json!({"type":"string","enum":EXPORT_FORMATS}),
            Self::Variant => json!({"type":["string","null"],"maxLength":MAX_TEXT}),
            Self::Footprint => reference,
            Self::PinMap => json!({"type":"object","minProperties":1,"maxProperties":MAX_CAVITIES,"additionalProperties":reference}),
            Self::GroupKind => json!({"type":"string","enum":["cable","pair","shield"]}),
            Self::Micrometres => json!({"type":"integer","minimum":0,"maximum":MAX_UM}),
            Self::Twist => json!({"type":"integer","minimum":0,"maximum":MAX_TWIST}),
            Self::Contact => {
                let text = json!({"type":"string","maxLength":MAX_TEXT});
                json!({"type":"object","additionalProperties":false,"properties":{"part":part,"description":text,"manufacturer":text,"mpn":text}})
            }
            Self::Point => json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":-MAX_UM,"maximum":MAX_UM}}),
            Self::Segments => json!({"type":"array","maxItems":MAX_ITEMS,"items":reference}),
            Self::Permille => json!({"type":"integer","minimum":0,"maximum":1000}),
            Self::Covering => dress_schema(&COVERING_FIELDS, &["start_um", "end_um"], &part),
            Self::Clip => dress_schema(&CLIP_FIELDS, &["at_um"], &part),
            Self::Label => dress_schema(&LABEL_FIELDS, &["text"], &part),
            Self::Omit => json!({"type":"array","maxItems":MAX_ITEMS,"items":reference}),
            Self::Replace => {
                let text = json!({"type":"string","maxLength":MAX_TEXT});
                let contact = json!({"type":"object","additionalProperties":false,"properties":{"part":part,"description":text,"manufacturer":text,"mpn":text}});
                json!({"type":"object","maxProperties":MAX_ITEMS,"additionalProperties":contact})
            }
            Self::Date => json!({"type":"string","pattern":"^[0-9]{4}-[0-9]{2}-[0-9]{2}$"}),
            Self::Points => json!({"type":"array","maxItems":MAX_WAYPOINTS,"items":Self::Point.schema()}),
            Self::Signals => json!({"type":"array","minItems":1,"maxItems":MAX_CAVITIES,"items":{"type":"string","maxLength":MAX_TEXT}}),
            Self::InlineKind => json!({"type":"string","enum":["diode","resistor"]}),
            Self::FrameKind => json!({"type":"string","enum":["device","region"]}),
            Self::NoteText => json!({"type":"string","minLength":1,"maxLength":super::wiring::MAX_NOTE}),
            Self::Picture => json!({"type":"string","maxLength":super::wiring::MAX_PICTURE}),
            Self::CatalogKind => json!({"type":"string","enum":["housing","contact","wire","covering","clip","label","accessory"]}),
            Self::CatalogFilter => {
                let (count, text, flag) = (
                    json!({"type":"integer","minimum":0,"maximum":MAX_UM}),
                    json!({"type":"string","maxLength":MAX_TEXT}),
                    json!({"type":"boolean"}),
                );
                let properties: serde_json::Map<String, Value> = CATALOG_FILTER
                    .iter()
                    .map(|key| {
                        let schema = match *key {
                            "cavities_min" | "cavities_max" | "pitch_um" => &count,
                            "has_mate" | "has_options" | "show_obsolete" => &flag,
                            _ => &text,
                        };
                        ((*key).to_owned(), schema.clone())
                    })
                    .collect();
                json!({"type":"object","additionalProperties":false,"properties":properties})
            }
            Self::Count => json!({"type":"integer","minimum":0,"maximum":100_000}),
        }
    }

    /// Check a raw value against the schema's bounds before the command reads it.
    pub(crate) fn validate(self, value: &Value) -> Result<(), &'static str> {
        let fits = match self {
            Self::Harness | Self::Item | Self::Endpoint => reference(value),
            Self::Items => value.as_array().is_some_and(|items| (1..=MAX_ITEMS).contains(&items.len()) && items.iter().all(reference)),
            Self::PlugKind => matches!(value.as_str(), Some("connector" | "terminal")),
            Self::Cavities => {
                value.as_u64().is_some_and(|count| (1..=MAX_CAVITIES as u64).contains(&count))
                    || value.as_array().is_some_and(|names| {
                        (1..=MAX_CAVITIES).contains(&names.len())
                            && names.iter().all(|name| name.as_str().is_some_and(super::model::valid_designator))
                    })
            }
            Self::Labels => value.as_array().is_some_and(|labels| {
                labels.len() <= MAX_CAVITIES && labels.iter().all(|label| label.as_str().is_some_and(|text| text.chars().count() <= MAX_TEXT))
            }),
            Self::Text => value.as_str().is_some_and(|text| text.chars().count() <= MAX_TEXT),
            Self::Part => part_reference(value),
            Self::Gauge => super::edit::gauge(value).is_some(),
            Self::Fields => value.as_object().is_some_and(|fields| (1..=16).contains(&fields.len())),
            Self::Document => value.as_str().is_some_and(|text| !text.is_empty() && text.len() <= MAX_TEXT_BYTES),
            Self::Separator => matches!(value.as_str(), Some("," | "\t")),
            Self::Qty => super::edit::qty(value).is_some(),
            Self::ExportKind => value.as_str().is_some_and(|kind| EXPORT_KINDS.contains(&kind)),
            Self::OutputFormat => value.as_str().is_some_and(|format| EXPORT_FORMATS.contains(&format)),
            Self::Variant => value.is_null() || value.as_str().is_some_and(|text| text.chars().count() <= MAX_TEXT),
            Self::Footprint => reference(value),
            Self::PinMap => value.as_object().is_some_and(|map| (1..=MAX_CAVITIES).contains(&map.len()) && map.values().all(reference)),
            Self::GroupKind => matches!(value.as_str(), Some("cable" | "pair" | "shield")),
            Self::Micrometres => value.as_i64().is_some_and(|um| (0..=MAX_UM).contains(&um)),
            Self::Twist => value.as_u64().is_some_and(|twist| twist <= MAX_TWIST),
            Self::Contact => contact(value),
            Self::Point => {
                value.as_array().is_some_and(|point| point.len() == 2 && point.iter().all(|um| um.as_i64().is_some_and(|um| um.abs() <= MAX_UM)))
            }
            Self::Segments => value.as_array().is_some_and(|items| items.len() <= MAX_ITEMS && items.iter().all(reference)),
            Self::Permille => value.as_u64().is_some_and(|permille| permille <= 1000),
            Self::Covering => dress_object(value, &COVERING_FIELDS, &["start_um", "end_um"]),
            Self::Clip => dress_object(value, &CLIP_FIELDS, &["at_um"]),
            Self::Label => dress_object(value, &LABEL_FIELDS, &["text"]),
            Self::Omit => value.as_array().is_some_and(|items| items.len() <= MAX_ITEMS && items.iter().all(reference)),
            Self::Replace => {
                value.as_object().is_some_and(|map| map.len() <= MAX_ITEMS && map.iter().all(|(item, part)| reference(&json!(item)) && contact(part)))
            }
            Self::Date => value.as_str().is_some_and(super::release::valid_date),
            Self::Points => {
                value.as_array().is_some_and(|points| points.len() <= MAX_WAYPOINTS && points.iter().all(|point| Self::Point.validate(point).is_ok()))
            }
            Self::Signals => value.as_array().is_some_and(|items| {
                (1..=MAX_CAVITIES).contains(&items.len())
                    && items.iter().all(|item| item.as_str().is_some_and(|text| text.chars().count() <= MAX_TEXT))
            }),
            Self::InlineKind => matches!(value.as_str(), Some("diode" | "resistor")),
            Self::FrameKind => matches!(value.as_str(), Some("device" | "region")),
            Self::NoteText => value.as_str().is_some_and(|text| !text.trim().is_empty() && text.chars().count() <= super::wiring::MAX_NOTE),
            Self::Picture => value.as_str().is_some_and(|text| text.len() <= super::wiring::MAX_PICTURE),
            Self::CatalogKind => value.as_str().is_some_and(|kind| super::catalog::PartKind::parse(kind).is_some()),
            Self::CatalogFilter => catalog_filter(value),
            Self::Count => value.as_u64().is_some_and(|count| count <= 100_000),
        };
        if fits {
            return Ok(());
        }
        Err(match self {
            Self::Harness => "must be a harness UUID or name",
            Self::Item => "must be a plug, wire, segment or node UUID, designator or name",
            Self::Items => "must list 1-4096 plug or wire UUIDs or designators",
            Self::Endpoint => "must be a plug cavity such as X1:6, a one-cavity plug such as T1, a splice such as S1, or open",
            Self::PlugKind => "must be connector or terminal",
            Self::Cavities => "must be a cavity count 1-256 or a list of 1-256 cavity names (no spaces or colons)",
            Self::Labels => "must be a list of up to 256 labels of up to 200 characters",
            Self::Text => "must be a text of up to 200 characters",
            Self::Part => "must be a native part reference {library, id, revision}",
            Self::Gauge => "must be an AWG number 0-50, {\"awg\":N} or {\"mm2_milli\":N}",
            Self::Fields => "must be an object with 1-16 fields",
            Self::Document => "must be the file text, 1 byte to 1 MiB",
            Self::Separator => "must be , or a tab",
            Self::Qty => "must be a count 1-1000000, or populated, cavities or empty",
            Self::ExportKind => {
                "harness.unknown_output: must be bom, loading_tables, formboard, test_netlist, cut_list, labels, wiring_pdf, layout_pdf or formboard_data"
            }
            Self::OutputFormat => "must be csv, tsv, xlsx, html or pdf",
            Self::Variant => "must be a variant name of up to 200 characters, or null",
            Self::Footprint => "must be a board footprint reference such as J1, or its placement ID footprint-N",
            Self::PinMap => "must map 1-256 plug cavities to board pad numbers, such as {\"5\":\"1\"}",
            Self::GroupKind => "must be cable, pair or shield",
            Self::Micrometres => "must be a length in micrometres, 0 to 1000000000",
            Self::Twist => "must be a twist count per metre, 0 to 10000",
            Self::Contact => {
                "must be an object with a part reference and description, manufacturer or mpn texts of up to 200 characters; {} clears the contact"
            }
            Self::Point => "must be [x, y] in micrometres, each within 1000000000",
            Self::Segments => "must list up to 4096 segment UUIDs or node-name pairs such as N1-N2; [] unroutes",
            Self::Permille => "must be thousandths, 0 to 1000",
            Self::Covering => {
                "must be {start_um, end_um} with optional part, description, manufacturer, mpn, kind, inner_d_um and wall_um; lengths in micrometres"
            }
            Self::Clip => "must be {at_um} with optional part, description, manufacturer, mpn, designator, bundle_min_um and bundle_max_um",
            Self::Label => {
                "must be {text} with on (a wire or plug) or at_um (on the segment), and optional part, description, manufacturer, mpn and designator"
            }
            Self::Omit => "must list up to 4096 plug, wire, group, splice, clip, label or covering UUIDs or designators",
            Self::Replace => "must map item UUIDs or designators to {part?, description?, manufacturer?, mpn?}",
            Self::Date => "must be a date YYYY-MM-DD",
            Self::Points => "must list up to 64 points [x, y] in micrometres, each within 1000000000; [] clears them",
            Self::Signals => "must list 1-256 signal names of up to 200 characters",
            Self::InlineKind => "harness.unknown_kind: must be diode or resistor",
            Self::FrameKind => "harness.unknown_kind: must be device or region",
            Self::NoteText => "harness.invalid_note: must be a text of 1 to 2000 characters",
            Self::Picture => "harness.invalid_picture: must be a base64 PNG or JPEG of at most 512 KiB",
            Self::CatalogKind => "must be housing, contact, wire, covering, clip, label or accessory",
            Self::CatalogFilter => {
                "must be an object of cavities_min, cavities_max, pitch_um, gender, sealing, family, manufacturer, library, has_mate, has_options, show_obsolete"
            }
            Self::Count => "must be a whole number, 0 to 100000",
        })
    }
}

const HARNESS: Param =
    Param { name: "harness", required: true, summary: "Harness UUID from harness.list, or its name", kind: ParamKind::Harness(Parameter::Harness) };

/// A harness parameter of kind `kind`.
const fn param(name: &'static str, required: bool, summary: &'static str, kind: Parameter) -> Param {
    Param { name, required, summary, kind: ParamKind::Harness(kind) }
}

const PART: Param = param("part", false, "Native part reference {library, id, revision}, such as a harness-basics housing", Parameter::Part);
const DESCRIPTION: Param = param("description", false, "Description, up to 200 characters", Parameter::Text);
const MANUFACTURER: Param = param("manufacturer", false, "Manufacturer, up to 200 characters", Parameter::Text);
const MPN: Param = param("mpn", false, "Manufacturer part number, up to 200 characters", Parameter::Text);

/// Whether `id` is a harness command that only reads.
pub(crate) fn is_read(id: &str) -> bool {
    matches!(id, LIST | INSPECT | BOM | EXPORT | CHECK | TRACE | REVIEW_BOARDS | CROSS_SECTION | CAVITY_LOADS | CATALOG | MATING_PARTS)
}

/// The optional harness variant of a read.
const VARIANT: Param = param(
    "variant",
    false,
    "Harness variant name; absent or null is the full harness. An unknown name is refused with harness.unknown_variant",
    Parameter::Variant,
);

/// The optional harness variant of a wire-end edit.
const IN_VARIANT: Param = param(
    "variant",
    false,
    "Harness variant name: the wire ends move in this variant only, and a cavity is free when that variant has no wire on it. Absent or null edits the full harness",
    Parameter::Variant,
);

const OMIT: Param =
    param("omit", false, "Items the variant omits: plug, wire, group, splice, clip, label or covering UUIDs or designators", Parameter::Omit);
const REPLACE: Param =
    param("replace", false, "Parts the variant swaps: item UUID or designator to {part?, description?, manufacturer?, mpn?}", Parameter::Replace);

/// Commands are discoverable by GUI and MCP through the ordinary engine catalog.
/// The catalog pick parameters shared by `harness.add_plug` and `harness.plug_from_board`.
const OPTION: Param = param(
    "option",
    false,
    "With a catalog part: the MPN of its manufacturer part to order, whatever its case, spaces and dashes; a part with one takes it unasked",
    Parameter::Text,
);
const CONFIG: Param =
    param("config", false, "With a catalog part: the name of its configuration, which loads contacts, seals and accessories", Parameter::Text);
const ALLOW_OBSOLETE: Param = Param {
    name: "allow_obsolete",
    required: false,
    summary: "Take an obsolete part, to keep or repair an old design (default false)",
    kind: ParamKind::Flag,
};
/// The optional PPN column of the BOM.
const PPN: Param = Param {
    name: "ppn",
    required: false,
    summary: "Add a PPN column (the internal part number of each item) after MPN; default false keeps the seven columns",
    kind: ParamKind::Flag,
};

pub(crate) const COMMANDS: [Command; 44] = [
    Command {
        id: CREATE,
        title: "Create Harness",
        summary: "Create an empty wire harness in the project, at revision A, in one undo step. Names are 1-200 characters and unique in the project without regard to case. Returns the new harness ID in `harness`.",
        params: &[EXPECTED_REVISION, Param { name: "name", required: true, summary: "Harness name", kind: ParamKind::Text }],
    },
    Command {
        id: RENAME,
        title: "Rename Harness",
        summary: "Rename a harness in one undo step. Its ID and contents are unchanged.",
        params: &[EXPECTED_REVISION, HARNESS, Param { name: "name", required: true, summary: "New harness name", kind: ParamKind::Text }],
    },
    Command {
        id: DELETE,
        title: "Delete Harness",
        summary: "Delete a harness and everything in it, in one undo step.",
        params: &[EXPECTED_REVISION, HARNESS],
    },
    Command {
        id: LIST,
        title: "List Harnesses",
        summary: "List the project's harnesses with their ID, name, revision and item counts. Edits nothing.",
        params: &[],
    },
    Command {
        id: INSPECT,
        title: "Inspect Harness",
        summary: "Read one harness in full, as stored, except that each board mate reports the footprint's current reference and a wire with no net of its own reports the net of the mated pad it ends on. `shared_cavities` lists each cavity that holds more than one wire: endpoint (X1:1) and wires (designators). `lengths` lists each wire with a length: nominal_um, plus_um, minus_um, source (typed or path) and cut_um (nominal + slack at both ends + pair take-up). Edits nothing.",
        params: &[HARNESS, VARIANT],
    },
    Command {
        id: ADD_PLUG,
        title: "Add Harness Plug",
        summary: "Add a connector (designator X1, X2, ...) or a terminal (T1, T2, ...) with numbered cavities 1..N or named cavities, in one undo step. With a catalog `part` (a housing or contact from harness.catalog) and no `cavities`, the plug takes the part's cavity names and copies its description and the manufacturer, MPN and PPN of the chosen `option`, so the BOM stays right when the library is away; refusals name harness.unknown_part, harness.not_a_connector, harness.unknown_option, harness.unknown_config, harness.obsolete_part (unless allow_obsolete) and harness.conflicting_params (a `cavities` count other than the part's). Returns the new plug's `id` and `designator` in `plug`.",
        params: &[
            EXPECTED_REVISION,
            HARNESS,
            param("kind", true, "connector or terminal", Parameter::PlugKind),
            param("cavities", false, "Cavity count (default 1) or the cavity names in order", Parameter::Cavities),
            param("designator", false, "Designator; default the next free X<n> or T<n>", Parameter::Text),
            param("labels", false, "One signal label per cavity, in cavity order; blank for none", Parameter::Labels),
            PART,
            DESCRIPTION,
            MANUFACTURER,
            MPN,
            OPTION,
            CONFIG,
            ALLOW_OBSOLETE,
            param("position", false, "Where the plug stands on the wiring canvas, [x, y] in canvas micrometres", Parameter::Point),
        ],
    },
    Command {
        id: ADD_WIRE,
        title: "Add Harness Wire",
        summary: "Add one wire from a plug cavity to another, such as X1:6 to T1:1, in one undo step. An end may also be a splice (S1) or open, such as a spare wire; at most one end is open. A cavity takes several wires (a double crimp, a jumper, a daisy chain: one pin to many plugs with no splice), so an end on a cavity that holds a wire adds this wire there; harness.check warns with cavity_wires past what the terminal takes. A plugged cavity takes none; refusals name harness.unknown_cavity or harness.cavity_in_use (a plugged cavity). A wire spec part fills the gauge and outer diameter; description, manufacturer, mpn and a typed length_um set the rest in the same step, as set_item would. Returns the new wire's `id` and `designator` (W1, W2, ...) in `wire`.",
        params: &[
            EXPECTED_REVISION,
            HARNESS,
            param("from", true, "First end: plug cavity such as X1:6, splice such as S1, or open", Parameter::Endpoint),
            param("to", true, "Second end: plug cavity such as T1:1, splice such as S1, or open", Parameter::Endpoint),
            param("spec", false, "Wire spec part {library, id, revision}, such as harness-basics wire-txl-20", Parameter::Part),
            param("gauge", false, "Gauge when no spec is given: AWG number, {\"awg\":N} or {\"mm2_milli\":N}", Parameter::Gauge),
            param("color", false, "Insulation colour code such as BK or GN", Parameter::Text),
            param("stripe", false, "Stripe colour code over the insulation colour, such as WH; empty for none", Parameter::Text),
            param("net", false, "Net name the wire carries", Parameter::Text),
            param("designator", false, "Designator; default the next free W<n>", Parameter::Text),
            Param { name: "spare", required: false, summary: "A spare wire, default false", kind: ParamKind::Flag },
            DESCRIPTION,
            MANUFACTURER,
            MPN,
            param("length_um", false, "Typed nominal length in micrometres, until the wire is routed", Parameter::Micrometres),
        ],
    },
    Command {
        id: SET_ITEM,
        title: "Set Harness Item",
        summary: "Change fields of one plug, wire, cable (or pair or shield), splice, clip, label, inline part, segment or node in one undo step. A wire also takes from and to (one end moved to a cavity such as X1:6, a splice such as S1, or open; a cavity that holds another wire takes this one too, a plugged cavity is refused with harness.cavity_in_use, and a route that no longer joins the ends is dropped; with `variant` the end moves in that variant only, checked against the wires that variant has, and nothing else may be in fields). Cable, splice, clip and label fields: designator, description, manufacturer, mpn. A splice also takes position (where it stands on the wiring canvas, [x, y] in canvas micrometres; null hands it back to the canvas), a clip at_um (its point on its segment), a label text and, on a segment, at_um; a point past the segment is refused with harness.range_outside_segment. A shield also takes drain (its drain wire; null for none) and termination (a cavity such as X1:8, a splice, or open). A cable, pair or shield also takes members (the full list of its wires, and for a shield its groups too, with the rules of harness.group: harness.unknown_item, harness.pair_needs_two, harness.already_grouped). An inline part (diode or resistor) takes designator, value, description, manufacturer, mpn. Plug fields: designator, description, manufacturer, mpn, photo (static PNG as base64, up to 512 KiB encoded and 768 pixels per side; empty text removes the photo), part, option (the MPN of a manufacturer part of the plug's catalog part: copies its manufacturer, MPN and PPN), adopt_cavities (true with a catalog part: the plug takes the part's cavities; cavities of the same name keep their wires and labels, and a wired cavity the part lacks is refused with harness.cavity_in_use), allow_obsolete, labels, mates (only null: it unmates the plug; harness.mate makes a mate), position (as for a splice), terminal_kind (ring, spade, ferrule, quick_connect or loose; null clears; another is refused with harness.unknown_kind), config (a configuration of the plug's housing part, null clears; one the part does not offer is refused with harness.unknown_config). Wire fields: designator, color, stripe (a colour code, empty for none), net, gauge, spec, spare, description, manufacturer, mpn, od_um (outer diameter for the bundle, null clears), strip_um and slack_um ([from end, to end]), and for a wire not routed length_um (null clears), plus_um, minus_um (a routed wire is refused with harness.length_from_path). A covering UUID takes start_um, end_um, a catalog part and its optional manufacturer option (MPN), or manufacturer, description and mpn text. Segment (N1-N2) fields: length_um, plus_um, minus_um; the routed wires over it follow in the same step. Node fields: name, position. Lengths are micrometres; a bad one is refused with harness.invalid_length. Any other field is refused with harness.unknown_field.",
        params: &[
            EXPECTED_REVISION,
            HARNESS,
            param("item", true, "Plug, wire, cable, splice, clip, label or node UUID or designator, or a segment as N1-N2", Parameter::Item),
            param("fields", true, "Fields to change; null clears net, part or spec", Parameter::Fields),
            IN_VARIANT,
        ],
    },
    Command {
        id: DELETE_ITEMS,
        title: "Delete Harness Items",
        summary: "Delete plugs, wires, splices, groups, dress items, nodes and segments in one undo step. A plug with a wire on it is refused with harness.item_in_use unless the wire is deleted too. A splice joining exactly two wires merges them into one wire that keeps the first one's designator, with the summed length. A node with exactly two segments merges them into one segment of the summed length and tolerance, keeping the coverings, clips and labels in place and the node's position as a bend point. Deleting a segment, or a node with another count, unroutes the wires that ran on it.",
        params: &[
            EXPECTED_REVISION,
            HARNESS,
            param("items", true, "Plug, wire, splice, group, dress item, node or segment UUIDs, designators or names", Parameter::Items),
        ],
    },
    Command {
        id: ADD_ACCESSORY,
        title: "Add Harness Accessory",
        summary: "Add an item bought with a plug, such as a crimp contact, a seal or a heat shrink, in one undo step. The quantity is a count, or one per populated cavity, per cavity or per empty cavity.",
        params: &[
            EXPECTED_REVISION,
            HARNESS,
            param("plug", true, "Plug UUID or designator", Parameter::Item),
            param("description", true, "Description, up to 200 characters", Parameter::Text),
            MANUFACTURER,
            MPN,
            param("qty", true, "Count, or populated, cavities or empty for one per such cavity", Parameter::Qty),
            param("unit", true, "Unit, such as pcs or m", Parameter::Text),
        ],
    },
    Command {
        id: IMPORT_WIREVIZ,
        title: "Import WireViz Harness",
        summary: "Create a harness from a WireViz YAML document, in one undo step: connectors become plugs (style simple makes a terminal) with their additional components, cables become wires (a multicore cable that is not a bundle also becomes a cable group), and connections set the wire ends. Anchors, aliases and << merges resolve. Keys the harness does not keep, such as image or notes, are listed in `warnings` with their path and line; errors start with their reason and line, such as harness.import_unknown_designator: line 14. Returns the new harness ID in `harness`.",
        params: &[
            EXPECTED_REVISION,
            Param { name: "name", required: true, summary: "Name of the new harness", kind: ParamKind::Text },
            param("yaml", true, "The WireViz YAML text", Parameter::Document),
        ],
    },
    Command {
        id: IMPORT_FROMTO,
        title: "Import Harness From-To Table",
        summary: "Add the wires of a from-to table (CSV or TSV with a header row) to a harness, in one undo step. Columns by header: From and To (X1:6, or T1 for a one-cavity plug) and Gauge (20 AWG, 20 or 0.5 mm2) are required; Wire, Color and Length_mm are optional. Plugs the harness lacks are added. Errors start with their reason and line, such as harness.duplicate_designator: line 3.",
        params: &[
            EXPECTED_REVISION,
            HARNESS,
            param("text", true, "The table text", Parameter::Document),
            param("separator", false, "Column separator: , (default) or a tab", Parameter::Separator),
        ],
    },
    Command {
        id: BOM,
        title: "List Harness BOM",
        summary: "List the harness BOM, WireViz compatible, without editing. Columns: Id, Description, Qty, Unit, Designators, Manufacturer, MPN. Equal items group into one row, ordered by description, unit, manufacturer and MPN: plugs (Connector, <type>, <n> pins; a terminal has no pin count) count one each, accessories count their quantity or one per populated, any or empty cavity, and wires (Wire, <gauge>, <color>) sum their lengths in m: the set or routed length, else the layout path between the wire's ends, else 0. A shield over wires or pairs lists as Shield, <type> in m, as long as its longest wire; a shield over a cable is part of the cable row. Quantities have up to three decimals and no trailing zeros; designators join in natural order.",
        params: &[
            HARNESS,
            VARIANT,
            Param {
                name: "grouped",
                required: false,
                summary: "One row per group of equal items (default true); false lists one row per designator",
                kind: ParamKind::Flag,
            },
            PPN,
        ],
    },
    Command {
        id: PLUG_FROM_BOARD,
        title: "Add Harness Plug From Board",
        summary: "Add a connector copied from a board footprint, such as header J1, in one undo step: one cavity per pad, named by the pad number and labelled by the pad's net, mated with the footprint pad to pad. The mate keeps the placement ID, so a later reference rename shows in harness.inspect with no harness edit. Refusals name harness.no_board or harness.unknown_footprint. With a catalog housing `part` the plug is that housing instead: its cavities, each cavity on the pad of its own name and labelled by that pad's net, pads with no cavity (retention tabs) left out; the housing must name the header's MPN as a mate, else harness.not_a_mate. Returns the new plug's `id` and `designator` in `plug`.",
        params: &[
            EXPECTED_REVISION,
            HARNESS,
            param("footprint", true, "Board footprint reference such as J1, or its placement ID footprint-N", Parameter::Footprint),
            param("designator", false, "Designator; default the next free X<n>", Parameter::Text),
            PART,
            OPTION,
            CONFIG,
            ALLOW_OBSOLETE,
        ],
    },
    Command {
        id: MATE,
        title: "Mate Harness Plug",
        summary: "Mate a plug with a board footprint in one undo step. Without a pin map, a plug whose housing part names the header's MPN as a mate maps each cavity to the pad of its own name; any other plug needs one cavity per pad, matched in order, else the refusal is harness.pin_map_mismatch. A pin map names the pad each mapped cavity meets; refusals name harness.unknown_cavity or harness.unknown_pad. harness.inspect then reports the footprint's current reference, and a wire with no net of its own takes the net of the mated pad it ends on.",
        params: &[
            EXPECTED_REVISION,
            HARNESS,
            param("plug", true, "Plug UUID or designator", Parameter::Item),
            param("footprint", true, "Board footprint reference such as J1, or its placement ID footprint-N", Parameter::Footprint),
            param("pin_map", false, "Cavity to pad map such as {\"5\":\"1\"}; default cavity n meets pad n in order", Parameter::PinMap),
        ],
    },
    Command {
        id: EXPORT,
        title: "Export Harness Output",
        summary: "Return one harness output as a file, without editing. bom: the harness.bom table (csv RFC 4180 with CRLF, tsv in the WireViz BOM layout, xlsx or html). loading_tables: one row per plug cavity (Plug, Cavity, Label, Wire, Gauge, Color, Contact, Seal, To) as csv, tsv, xlsx or html, or a pdf with one page per plug. formboard: a pdf at 1:1 scale on A3 landscape panels, with crop and join marks, a 100 mm scale bar and a title block on every page; segments lie straight at their nominal length (unrouted wires at their own length), turned and shifted so the fewest panels hold the drawing, and only panels with harness content print; each panel is named by row letter and column number (B3) with a key map, a cutline marks each plug end (CUT X1) and each segment label gives its minimum bend radius (R min: the largest of its coverings' part bend radius and 10 bundle diameters). test_netlist: csv of Net, Endpoint rows, then From, To continuity pairs per net. cut_list: Wire, Spec, Gauge, Color, Cut_mm, Strip_A_mm, Strip_B_mm, Contact_A, Contact_B, Qty in machine order (spec, colour, length), lengths rounded up to the mm, as csv, tsv, xlsx or html. wire_list: Wire, From, To, Gauge, Color, Length_mm, Net, one row per wire in designator order, as csv, tsv, xlsx or html; harness.import_fromto reads it back. labels: a pdf sheet with one label per label item. wiring_pdf: the Wiring view on A3 landscape with a zone border, notes and a title block from the release record (Status released or draft, Rev, Date, SHA-256 digest when released), then per-plug connection tables (Cavity, Label, Wire, Gauge, Color, Contact, Seal, To). layout_pdf: the Layout view on the same sheet, segments as bundles named with their set length and, when drawn at another length, (drawn N mm, not to scale). formboard_data: csv of the formboard geometry (kind, name, x1_mm, y1_mm, x2_mm, y2_mm, length_mm, bend_radius_mm, note) for board, panel, segment, node, plug, cutline, clip and label rows, in millimetres from the lower left of the panel grid. Files are named <harness>-<kind>.<format> (wiring_pdf and layout_pdf as <harness>-wiring.pdf and <harness>-layout.pdf) and are deterministic. A format the kind does not take is refused with harness.unsupported_format. Returns the file name, its encoding (utf-8 text, or base64 for xlsx and pdf), its contents and, for a pdf, its page count; the caller writes the file.",
        params: &[
            HARNESS,
            param(
                "kind",
                true,
                "Output kind: bom, loading_tables, formboard, test_netlist, cut_list, labels, wiring_pdf, layout_pdf, formboard_data or wire_list",
                Parameter::ExportKind,
            ),
            param("format", true, "csv, tsv, xlsx, html or pdf, as the kind takes", Parameter::OutputFormat),
            VARIANT,
            Param {
                name: "grouped",
                required: false,
                summary: "For bom: one row per group of equal items (default true); false lists one row per designator",
                kind: ParamKind::Flag,
            },
            PPN,
        ],
    },
    Command {
        id: GROUP,
        title: "Group Harness Wires",
        summary: "Group wires in one undo step: a multicore cable (C1, ...) bought as one item with a jacket, a twisted pair (P1, ...) of exactly two wires, or a shield (SH1, ...) over wires and groups with an optional drain wire and termination. A wire is in at most one cable and one pair and an item under at most one shield; refusals name harness.already_grouped, harness.pair_needs_two or harness.unknown_item. The BOM lists a cable as one Cable, <n> x <gauge> row (shielded when a shield covers it) of its longest member's length, and its members list no rows of their own. Returns the new group's `id` and `designator` in `group`.",
        params: &[
            EXPECTED_REVISION,
            HARNESS,
            param("kind", true, "cable, pair or shield", Parameter::GroupKind),
            param("members", true, "Wire designators or UUIDs; a shield also takes groups such as C1", Parameter::Items),
            param("designator", false, "Designator; default the next free C<n>, P<n> or SH<n>", Parameter::Text),
            param("jacket_od_um", false, "Cable jacket outer diameter in micrometres, default 0 (unknown)", Parameter::Micrometres),
            param("twist_per_m", false, "Pair twists per metre, default 0 (unknown)", Parameter::Twist),
            param(
                "take_up_permille",
                false,
                "Pair take-up: extra wire length in thousandths, such as 30 for 3 %; adds to the cut length",
                Parameter::Permille,
            ),
            param("drain", false, "Shield drain wire designator or UUID", Parameter::Item),
            param("termination", false, "Where the shield terminates: plug cavity such as X1:8, splice, or open (default)", Parameter::Endpoint),
            PART,
            DESCRIPTION,
            MANUFACTURER,
            MPN,
        ],
    },
    Command {
        id: ADD_SPLICE,
        title: "Add Harness Splice",
        summary: "Join two or more wires in a new splice (S1, ...) in one undo step. Each wire joins at its open end (the to end first), or at its to end when both ends are taken. Fewer than two different wires is refused with harness.splice_needs_two. harness.add_wire then takes the splice as an end. Returns the new splice's `id` and `designator` in `splice`.",
        params: &[
            EXPECTED_REVISION,
            HARNESS,
            param("wires", true, "Wire designators or UUIDs to join", Parameter::Items),
            param("designator", false, "Designator; default the next free S<n>", Parameter::Text),
            PART,
            DESCRIPTION,
            MANUFACTURER,
            MPN,
        ],
    },
    Command {
        id: SET_CAVITY,
        title: "Set Harness Cavity",
        summary: "Change one plug cavity in one undo step: seal an empty cavity with a cavity plug, or set or clear the contact crimped into it. A cavity that holds a wire is refused with harness.cavity_in_use, and a plugged cavity takes no wire. The BOM lists one cavity plug per plugged cavity only when the plug's housing part names one in harness-basics:cavity-plug, and one contact per cavity that has one.",
        params: &[
            EXPECTED_REVISION,
            HARNESS,
            param("plug", true, "Plug UUID or designator", Parameter::Item),
            param("cavity", true, "Cavity name such as 3", Parameter::Text),
            Param {
                name: "plugged",
                required: false,
                summary: "Seal the cavity with a cavity plug (true) or unseal it (false)",
                kind: ParamKind::Flag,
            },
            param(
                "contact",
                false,
                "Contact {part, description, manufacturer, mpn}; a harness-basics contact part gives harness.check its wire and seal ranges; {} clears it",
                Parameter::Contact,
            ),
            Param {
                name: "nc",
                required: false,
                summary: "Mark the cavity not connected (true) or clear the mark (false); harness.check flags a wire on it with nc_cavity_wired",
                kind: ParamKind::Flag,
            },
        ],
    },
    Command {
        id: ADD_NODE,
        title: "Add Harness Node",
        summary: "Add a node of the harness layout in one undo step: a breakout point, or the node where a plug or a splice sits (one node each; else harness.node_in_use). The position is where the layout drawing shows it; only segment lengths are true lengths. Returns the new node's `id` and `designator` (N1, N2, ...) in `node`.",
        params: &[
            EXPECTED_REVISION,
            HARNESS,
            param("position", true, "Drawing position [x, y] in micrometres", Parameter::Point),
            param("at", false, "Plug or splice designator or UUID that sits at the node", Parameter::Item),
            param("name", false, "Node name; default the next free N<n>", Parameter::Text),
        ],
    },
    Command {
        id: ADD_SEGMENT,
        title: "Add Harness Segment",
        summary: "Join two nodes with a bundle segment of nominal length and tolerance, in one undo step. A harness is a tree: a segment from a node to itself, or between nodes already joined, is refused with harness.topology_cycle. Returns the new segment's `id` and `designator` (N1-N2) in `segment`.",
        params: &[
            EXPECTED_REVISION,
            HARNESS,
            param("from", true, "Node name or UUID", Parameter::Item),
            param("to", true, "Node name or UUID", Parameter::Item),
            param("length_um", true, "Nominal length in micrometres", Parameter::Micrometres),
            param("plus_um", false, "Plus tolerance in micrometres, default 0", Parameter::Micrometres),
            param("minus_um", false, "Minus tolerance in micrometres, default 0", Parameter::Micrometres),
            Param {
                name: "route",
                required: false,
                summary: "Also route, on their tree path, every unrouted wire whose end nodes the new segment joins",
                kind: ParamKind::Flag,
            },
        ],
    },
    Command {
        id: ROUTE_WIRE,
        title: "Route Harness Wire",
        summary: "Route a wire along segments in one undo step: its length becomes the sum of their lengths and tolerances (source path) and follows later segment edits. Without segments the route is the one tree path between the nodes at the wire's ends. The path may be given from either end; refusals name harness.path_gap (segments that do not join end to end) or harness.path_ends (a path that misses a wire end, or an end with no node). An empty list unroutes the wire and keeps its last length as typed. harness.inspect lists each wire's length and cut length (path + slack at both ends + pair take-up) in `lengths`.",
        params: &[
            EXPECTED_REVISION,
            HARNESS,
            param("wire", true, "Wire designator or UUID", Parameter::Item),
            param("segments", false, "Segments in path order, as N1-N2 or UUIDs; absent routes on the tree path, [] unroutes", Parameter::Segments),
        ],
    },
    Command {
        id: DRESS,
        title: "Dress Harness",
        summary: "Add one covering, clip or label in one undo step; give exactly one of them. A covering (sleeve, tube, tape) runs from start_um to end_um along the segment, measured from its first node; a clip (K1, ...) sits at at_um on the segment; a label (L1, ...) is on a wire or plug (`on`) or at at_um on the segment. A range or point off the segment is refused with harness.range_outside_segment. A harness-basics covering, clip or label part gives the description, the covering's kind, inner diameter and wall, and the clip's bundle range; a covering with no wall takes its kind's typical wall, and an unknown kind is refused with harness.unknown_kind. harness.inspect lists each segment's bundle diameter (1.155 * sqrt(sum d^2) of its routed wires) and each covering's fill in `segments`; the BOM lists coverings in metres, clips and labels in pieces. Returns the new item's `id` and `designator` in `covering`, `clip` or `label`.",
        params: &[
            EXPECTED_REVISION,
            HARNESS,
            param("segment", false, "Segment as N1-N2 or its UUID; needed for a covering, a clip and a label placed with at_um", Parameter::Item),
            param(
                "covering",
                false,
                "Covering {start_um, end_um, part?, description?, manufacturer?, mpn?, kind? (heat_shrink, tape, corrugated, spiral, tubing, braid, other), inner_d_um?, wall_um?}",
                Parameter::Covering,
            ),
            param(
                "clip",
                false,
                "Clip {at_um, part?, description?, manufacturer?, mpn?, designator?, bundle_min_um?, bundle_max_um?}",
                Parameter::Clip,
            ),
            param(
                "label",
                false,
                "Label {text, on? (wire or plug), at_um?, part?, description?, manufacturer?, mpn?, designator?}",
                Parameter::Label,
            ),
        ],
    },
    Command {
        id: CHECK,
        title: "Check Harness",
        summary: "Run the harness check rules without editing and list the findings. Errors: open_end (a wire that is not a spare ends on nothing), missing_mate (a mated plug's footprint left the board), pin_map (a mated cavity maps to a pad the footprint lacks), duplicate_id (items or nodes share a designator), net_mismatch (a wire joins mated cavities on different board nets), obsolete_part (a plug's catalog part is obsolete; a deprecated one is a warning). Warnings: unresolved_part (a plug's part is in no loaded library), not_a_mate (a housing that names its mating headers is mated with another header), contact_range (wire cross-section outside the cavity contact's range; the wires of one cavity add up), cavity_wires (a cavity holds more wires than its terminal's max_wires, or more than 2 when none is stated), seal_range (wire outer diameter outside the seal's range), covering_fill (fill over 1 or under 0.3), clip_size (bundle outside the clip's range), empty_cavity (an unwired, unplugged cavity on a sealed housing). Info: pair_split (a twisted pair's wires run on different segments), bend_radius (a covering's minimum bend radius is larger than a node turn leaves room for). Each finding has code, severity, message, items (UUIDs), designators and location (X1:6, W1, K1, N2-N4 or N2); findings sort by severity, location, code and message. Returns rules, counts per severity and findings.",
        params: &[HARNESS, VARIANT],
    },
    Command {
        id: TRACE,
        title: "Follow Harness Signal",
        summary: "Walk a signal through the harness and across its mated boards without editing. Start from exactly one of net (a board net on a mated pad), endpoint (a cavity such as X2:3, or a splice) or wire. The walk goes net -> mated pad -> cavity -> wires and splices -> far cavity -> its pad and net, then on to every other mated pad of that net, depth first, each stop once. Returns hops in walk order, each {kind: net|pad|cavity|wire|splice, designator (A, J1:1, X1:1, W1, S1), id (plug, wire or splice UUID, footprint-N:pad for a pad, null for a net), parent (index of the hop it came from, null for the start)}. A net that no mated pad carries gives no hops. Refusals name harness.trace_start (no start, several, or an open end), harness.unknown_item or harness.unknown_cavity.",
        params: &[
            HARNESS,
            param("net", false, "Board net name to start from, such as A", Parameter::Text),
            param("endpoint", false, "Cavity such as X2:3, or a splice such as S1, to start from", Parameter::Endpoint),
            param("wire", false, "Wire UUID or designator to start from", Parameter::Item),
        ],
    },
    Command {
        id: REVIEW_BOARDS,
        title: "Review Harness Board Changes",
        summary: "List what changed on the mated board headers since the plugs were made, without editing: pad_added (a header pad no cavity maps to; location X1, detail J1:5 <net>, net), pad_removed (a mapped pad the header lost, its cavity empty; location X1:7, detail J1:7), pad_removed_wired (the same with a wire on the cavity; sync keeps it) and net_renamed (a cavity label that differs from its pad's net; location X1:2, detail B->B2, from, to). Each change has kind, plug (UUID), location, detail, pad and cavity when mapped; changes sort by plug, kind and pad. A plug whose footprint left the board is skipped (harness.check reports missing_mate). Returns changes.",
        params: &[HARNESS],
    },
    Command {
        id: SYNC_BOARDS,
        title: "Sync Harness With Boards",
        summary: "Apply the harness.review_boards changes in one undo step: a renamed net relabels its cavity, an added pad gets a cavity named by its pad number (labelled by its net, mapped in the pin map; skipped when that name is taken), and a removed pad's empty cavity leaves the plug and the pin map. A wired cavity is never deleted: it stays as pad_removed_wired and harness.check keeps flagging its pin_map. A sync with nothing to change publishes nothing.",
        params: &[EXPECTED_REVISION, HARNESS],
    },
    Command {
        id: ADD_VARIANT,
        title: "Add Harness Variant",
        summary: "Add a variant of the harness in one undo step: a build that omits items and swaps parts. Reads with `variant` (harness.inspect, harness.bom, harness.export, harness.check) see the variant: omitted items leave, a wire end on an omitted plug or splice is open, groups lose omitted members, and a replaced item takes the variant's part. Names are 1-200 characters, unique in the harness without regard to case (else harness.duplicate_variant). An unknown item is refused with harness.unknown_item.",
        params: &[EXPECTED_REVISION, HARNESS, param("name", true, "Variant name", Parameter::Text), OMIT, REPLACE],
    },
    Command {
        id: SET_VARIANT,
        title: "Change Harness Variant",
        summary: "Rename a variant, replace its omit list or its replace map, or delete it, in one undo step. A given omit or replace replaces the variant's whole set. An unknown variant is refused with harness.unknown_variant.",
        params: &[
            EXPECTED_REVISION,
            HARNESS,
            param("variant", true, "Variant UUID or name", Parameter::Item),
            param("name", false, "New variant name", Parameter::Text),
            OMIT,
            REPLACE,
            Param { name: "delete", required: false, summary: "Delete the variant", kind: ParamKind::Flag },
        ],
    },
    Command {
        id: RELEASE,
        title: "Release Harness Revision",
        summary: "Release the harness's current revision in one undo step: append {revision, digest, date, note} to its releases and move it to the next revision letter (A..Z, then AA). The digest is the SHA-256 of the stored harness document without its releases. Refused with harness.release_blocked, naming the error codes, while harness.check reports an error on the full harness or on any variant. Returns `release` and `files`: the full output set of the released revision (bom tsv, loading_tables pdf, formboard pdf, test_netlist csv, cut_list csv, labels pdf, wiring_pdf pdf, layout_pdf pdf), named <harness>-rev-<revision>-<kind>.<format>, the formboard title block reading Rev <revision> - released <date> and every drawing sheet carrying the release digest; the caller writes them.",
        params: &[
            EXPECTED_REVISION,
            HARNESS,
            param("note", false, "Release note, up to 200 characters", Parameter::Text),
            param("date", false, "Release date YYYY-MM-DD; default today (UTC)", Parameter::Date),
        ],
    },
    Command {
        id: SPLIT_SEGMENT,
        title: "Split Harness Segment",
        summary: "Add a branch point on a segment in one undo step: a new node at at_um from the segment's first node splits it in two. The first part keeps the segment's ID, the lengths are at_um and the rest, and the tolerances split in proportion. Coverings, clips and labels stay where they are, and routed wires run on both parts. A point at either end or past it is refused with harness.range_outside_segment. Returns the new node's `id` and `designator` in `node`.",
        params: &[
            EXPECTED_REVISION,
            HARNESS,
            param("segment", true, "Segment as N1-N2 or its UUID", Parameter::Item),
            param("at_um", true, "Where to split, in micrometres from the segment's first node", Parameter::Micrometres),
            param("position", false, "Drawing position [x, y] of the new node in micrometres; default on the drawn segment", Parameter::Point),
            param("name", false, "Name of the new node; default the next free N<number>", Parameter::Text),
        ],
    },
    Command {
        id: MOVE_CONNECTIONS,
        title: "Move Harness Connections",
        summary: "Move every wire end on one cavity to another cavity or to a splice (such as S1), in one undo step. A routed wire whose path no longer joins its ends is unrouted and keeps its length as typed. A target cavity with a wire on it takes these too; a plugged target is refused with harness.cavity_in_use; an unknown cavity with harness.unknown_cavity. A source with no wire changes nothing. With `variant` only the wire ends that variant has there move, in that variant only.",
        params: &[
            EXPECTED_REVISION,
            HARNESS,
            param("from", true, "Cavity the wires leave, such as X1:6", Parameter::Endpoint),
            param("to", true, "Cavity the wires move to, such as X1:3, or a splice such as S1", Parameter::Endpoint),
            IN_VARIANT,
        ],
    },
    Command {
        id: SET_WAYPOINTS,
        title: "Set Harness Waypoints",
        summary: "Set the bend points of a wire on the wiring canvas or of a segment on the layout, in one undo step. Points replace the item's list; [] clears it. Segment points are drawing micrometres; wire points are canvas micrometres (one point of the canvas per millimetre). Bend points change only the drawing, never a length.",
        params: &[
            EXPECTED_REVISION,
            HARNESS,
            param("item", true, "Wire UUID or designator, or a segment as N1-N2 or its UUID", Parameter::Item),
            param("points", true, "Bend points [[x, y], ...] in micrometres, up to 64", Parameter::Points),
        ],
    },
    Command {
        id: FIT_SEGMENT,
        title: "Fit Harness Segment",
        summary: "Make one segment drawn at its set length on the layout, in one undo step: the nodes on its far (to) side move along its last drawn piece, with the bend points of the segments among them, so the drawn length equals the nominal length. Bend points of the segment that leave no room are dropped. A segment already at its length changes nothing. An unknown segment is refused with harness.unknown_item.",
        params: &[EXPECTED_REVISION, HARNESS, param("segment", true, "Segment as N1-N2 or its UUID", Parameter::Item)],
    },
    Command {
        id: AUTO_LAYOUT,
        title: "Auto Layout Harness",
        summary: "Build the layout from the wiring in one undo step: a node for every plug and splice that has none, a segment for every pair of them that a wire joins, and every unrouted wire routed on its tree path. New nodes stand in three columns below the nodes already there: left connectors, splices, then terminals and right connectors. A segment is as long as the longest wire of its pair, with that wire's tolerance, or 300 mm when none has a length; a routed wire then takes its length from the path. Pairs with the most wires are joined first, and a pair that would close a loop gets no segment: its wires take the tree path. Nodes, segments and routes already there stay. A layout that lacks nothing changes nothing.",
        params: &[EXPECTED_REVISION, HARNESS],
    },
    Command {
        id: SPLIT_WIRE,
        title: "Split Harness Wire",
        summary: "Put a new splice on one wire in one undo step. The wire keeps its from end and now ends at the splice; a new wire of the same gauge, colour, spec and net runs from the splice to the old to end and is in no cable, pair or shield. Each half takes half the length and tolerance as a typed length, and both are unrouted. Deleting the splice joins the halves again. An unknown wire is refused with harness.unknown_item. Returns the new wire's `id` and `designator` in `wire`.",
        params: &[
            EXPECTED_REVISION,
            HARNESS,
            param("wire", true, "Wire UUID or designator", Parameter::Item),
            param("designator", false, "Designator of the new wire; default the next free W<number>", Parameter::Text),
        ],
    },
    Command {
        id: CROSS_SECTION,
        title: "Harness Cross Section",
        summary: "Read the cross section of one segment without editing: its routed wires packed as circles in a round bundle, largest first, each touching two others as close to the middle as it fits (seven equal wires make the hexagon, three diameters across). Returns segment, id, count (wires), diameter_um (the packed bundle), bundle_um (the 1.155 * sqrt(sum d^2) estimate the dress checks use), wires [{id, designator, color, stripe, od_um, conductor_um, at_um [x, y] about the bundle centre}], coverings [{id, kind, description, mpn, inner_d_um, fill, limits [min, max], ok}] (ok: fill 0.3 to 1; null when the inner diameter is unknown) and clips [{id, designator, range_um, ok}] (ok: the bundle within the clip's range; null when it has none). An unknown segment is refused with harness.unknown_item.",
        params: &[HARNESS, param("segment", true, "Segment as N1-N2 or its UUID", Parameter::Item), VARIANT],
    },
    Command {
        id: SET_SIGNALS,
        title: "Set Harness Signals",
        summary: "Fill the signal names (cavity labels) of consecutive cavities of one plug from a pasted column, in one undo step: one name per line of `text` (a tab ends a cell, so a spreadsheet column pastes as is) or per item of `signals`, from cavity `start` (default the first) on; the shell cavity is skipped. A blank line clears that label. More names than cavities left is refused with harness.invalid_cavities; a plug in a locked frame with harness.frame_locked. harness.inspect lists each cavity's signal in `signals`: its own label, or the label of its net carried over wires and splices (propagated: true), which stops at a wire with a diode or resistor inline.",
        params: &[
            EXPECTED_REVISION,
            HARNESS,
            param("plug", true, "Plug UUID or designator", Parameter::Item),
            param("start", false, "First cavity to fill, such as 3; default the first cavity", Parameter::Text),
            param("signals", false, "Signal names in cavity order", Parameter::Signals),
            param("text", false, "Pasted text, one signal name per line", Parameter::Document),
        ],
    },
    Command {
        id: ADD_INLINE,
        title: "Add Harness Inline Part",
        summary: "Put a diode (D1, ...) or a resistor (R1, ...) inline on a wire, in one undo step. The wiring canvas draws it as a small symbol on the wire with its ID box above. It breaks the wire's net: a signal does not propagate past it and harness.check does not flag net_mismatch on that wire. The BOM lists one `Diode, <value>` or `Resistor, <value>` row per part. Returns the new part's `id` and `designator` in `inline`. Delete it with harness.delete_items.",
        params: &[
            EXPECTED_REVISION,
            HARNESS,
            param("wire", true, "Wire designator or UUID", Parameter::Item),
            param("kind", true, "diode or resistor", Parameter::InlineKind),
            param("value", false, "Value such as 1N4148 or 120R", Parameter::Text),
            param("designator", false, "Designator; default the next free D<n> or R<n>", Parameter::Text),
            PART,
            DESCRIPTION,
            MANUFACTURER,
            MPN,
        ],
    },
    Command {
        id: ADD_NOTE,
        title: "Add Harness Note",
        summary: "Put a note (NT1, ...) on the wiring canvas in one undo step, with an optional picture (base64 PNG or JPEG, at most 512 KiB; else harness.invalid_picture). harness.set_item changes its text, position or picture; harness.delete_items removes it. Returns the new note's `id` and `designator` in `note`.",
        params: &[
            EXPECTED_REVISION,
            HARNESS,
            param("text", true, "Note text, 1 to 2000 characters", Parameter::NoteText),
            param("position", true, "Top-left corner [x, y] in canvas micrometres (1000 per point)", Parameter::Point),
            param("picture", false, "Picture as base64 PNG or JPEG", Parameter::Picture),
            param("designator", false, "Designator; default the next free NT<n>", Parameter::Text),
        ],
    },
    Command {
        id: FRAME,
        title: "Frame Harness Plugs",
        summary: "Add a named frame (F1, ...) around plugs on the wiring canvas, or change one given `frame`, in one undo step. A device frame is a box the plugs belong to; with a part it lists one `Device, <description>` row in the BOM. A region frame names a place. A plug sits in one frame at most (harness.already_framed). A collapsed frame draws its header only; a locked one refuses edits of its plugs with harness.frame_locked. With `footprint` a device frame stands for a board footprint: harness.review_boards reports frame_renamed when the footprint's reference changes, and harness.sync_boards renames the frame with it. Returns the new frame's `id` and `designator` in `frame`.",
        params: &[
            EXPECTED_REVISION,
            HARNESS,
            param("frame", false, "Frame designator or UUID to change; absent adds a frame", Parameter::Item),
            param("name", false, "Frame name; default its designator", Parameter::Text),
            param("kind", false, "device or region; default region", Parameter::FrameKind),
            param("members", false, "Plug designators or UUIDs inside the frame; replaces the list", Parameter::Items),
            Param { name: "collapsed", required: false, summary: "Draw the header only (true) or the whole frame (false)", kind: ParamKind::Flag },
            Param {
                name: "locked",
                required: false,
                summary: "Refuse edits of the frame's plugs (true) or allow them (false)",
                kind: ParamKind::Flag,
            },
            param("footprint", false, "Board footprint the device stands for, such as J1", Parameter::Footprint),
            param("designator", false, "Designator; default the next free F<n>", Parameter::Text),
            PART,
            DESCRIPTION,
            MANUFACTURER,
            MPN,
        ],
    },
    Command {
        id: CAVITY_LOADS,
        title: "Harness Cavity Loads",
        summary: "Read what each plug loads from its housing part's configuration without editing. A configuration is a named list of typed accessories (lock, dust_cover, boot, backshell, mount, heat_shrink, contact, plug, seal) kept next to the part in its library; contacts, seals and cavity plugs load per cavity by the first rule that matches (connected or not, cavity size, wire cross-section range, wire outer diameter range), the other kinds once per plug. A contact set with harness.set_cavity or a cavity plugged by hand wins and reads auto false. Returns plugs [{plug, designator, config, configurations (the names the part offers), accessories [{kind, item, qty, auto}], cavities [{cavity, wire, color, loads [{kind, item, qty, auto}]}], drawing (the plug's mating face: {outline_um, cavities [{name, at_um, d_um, size}]} in micrometres), source (where the face comes from: part for the part's own drawing; else footprint for a plug mated to a board header, each mapped pad a cavity, the courtyard the outline, mirrored to the mating side; else grid, made from the plug's cavities)}]. An unknown plug is refused with harness.unknown_item.",
        params: &[HARNESS, param("plug", false, "Only this plug, by designator or UUID", Parameter::Item), VARIANT],
    },
    Command {
        id: CATALOG,
        title: "Harness Catalog",
        summary: "List the harness parts of the loaded libraries without editing; it needs no open project. A connector is a native part of the harness-basics housing or contact category, a wire spec one of the harness-wire category, each with manufacturer part records for its orderable options. Without `kind` it lists housings and contacts. `query` matches every word in the name, description, keywords, family, library, manufacturer, MPN, PPN, mating MPNs and the rows-by-columns form such as 2x4; a query that is exactly an MPN or PPN (case, spaces and dashes ignored) lists only the parts that have it. `filter` keys join with and: cavities_min, cavities_max, pitch_um, gender (pin or socket), sealing (sealed or unsealed), family, manufacturer, library, has_mate, has_options, show_obsolete (obsolete parts are hidden by default). Returns total and rows [{part {library, id, revision}, kind, name, description, library, family, cavities, rows, pitch_um, gender, sealing, options [{manufacturer, mpn, ppn, datasheet}], configurations, mates (mating header MPNs), lifecycle (draft, released, deprecated, obsolete or null)}], sorted by library, family, cavity count and name; a wire row has gauge_awg, cross_section_milli, od_um and insulation instead of the cavity fields. Every row has price; a housing or contact row also has contacts (terminal MPNs that fit), stud_size and cross_section_min_milli / cross_section_max_milli; a covering row covering_kind, inner_d_max_um and wall_um; a clip or label row bundle_min_um, bundle_max_um and max_characters; an accessory row (a seal, a boot) accessory_kind. With `part` it returns that one record in `part`, with `face` {outline_um, cavities [{name, at_um, d_um}], source}: the part's own drawing (source part) or a grid made from its cavity count, rows and pitch (source grid). Refusals name harness.unknown_part and harness.not_a_connector.",
        params: &[
            param("query", false, "Search words, or an exact MPN or PPN", Parameter::Text),
            param("kind", false, "housing, contact, wire, covering, clip, label or accessory; default housings and contacts", Parameter::CatalogKind),
            param("filter", false, "Filter object; every given key must hold", Parameter::CatalogFilter),
            PART,
            param("limit", false, "Most rows to return, default 200, at most 1000", Parameter::Count),
            param("offset", false, "Rows to skip, default 0", Parameter::Count),
        ],
    },
    Command {
        id: MATING_PARTS,
        title: "Harness Mating Parts",
        summary: "List what mates with a housing or a board header without editing. A housing names its mating board headers by MPN in its harness-basics:mates field; only such a named link makes a pair, never a family, a count or a pitch. Give one of: `part` (a housing) or `plug` with `harness` (a plug of a housing part): returns of housing and mates [{mpn, match, pin_map, footprints [{board, footprint, reference}]}], the headers it names with the board footprints that are that header (a footprint is known by its value); `footprint` (a board footprint such as J1) or `mpn`: returns of header, the mpn and mates, the catalog rows of the housings that name it. The pin map of a link is same: cavity N meets pad N. An empty list means no link. Refusals name harness.unknown_part, harness.not_a_connector, harness.unknown_item and harness.unknown_footprint.",
        params: &[
            param("harness", false, "Harness UUID or name; needed with plug", Parameter::Harness),
            param("plug", false, "A plug of a housing part, by designator or UUID", Parameter::Item),
            param("footprint", false, "Board footprint reference such as J1, or its placement ID footprint-N", Parameter::Footprint),
            PART,
            param("mpn", false, "A board header MPN", Parameter::Text),
        ],
    },
];
