//! The harness catalog: connectors and wire specs are ordinary native parts of the
//! `harness-basics` housing, contact and harness-wire categories, in any loaded library, with
//! manufacturer part records for their orderable options. `harness.catalog` lists and filters
//! them; a part with no drawing gets a mating face made from its cavity count, rows and pitch;
//! a housing names its mating board headers by MPN in one field, and the reverse lookup is built
//! from those fields. Nothing here guesses a mate from a family, a count or a pitch.
use super::{
    config::{Drawing, FaceCavity, harness_part},
    edit::refuse,
    library::metres_to_um,
    model::{ItemPart, Um},
};
use crate::{
    CommandError, Project,
    library::{
        parts::{ManufacturerPart, Reference, Value},
        sources::{Catalog, Key, Kind, ResolvedPart, lifecycle::Disposition, lifecycle::Policy},
    },
    netlist::DefinitionRef,
};
use serde_json::{Value as Json, json};
use std::sync::Arc;

/// The library that owns the harness categories.
const BASICS: &str = "harness-basics";
/// The housing cavity count field.
pub const CAVITY_COUNT: &str = "harness-basics:cavity-count";
/// The housing row count field (1 when absent).
pub const ROWS: &str = "harness-basics:rows";
/// The cavity pitch field, a length in metres.
pub const PITCH: &str = "pcbcraft:pitch";
/// The connector family field, such as `Micro-Fit 3.0`.
pub const FAMILY: &str = "harness-basics:family";
/// The contact gender of the housing: `pin` or `socket`.
pub const GENDER: &str = "harness-basics:gender";
/// `sealed` or `unsealed`.
pub const SEALING: &str = "harness-basics:sealing";
/// The MPNs of the board headers a housing mates with, comma separated.
pub const MATES: &str = "harness-basics:mates";
/// The internal part number (PPN) of an orderable option, a manufacturer part specification.
pub const PPN: &str = "harness-basics:ppn";
/// The price of one piece, a plain decimal number.
pub const PRICE: &str = "harness-basics:price";
/// The MPNs of the terminals that fit a housing, comma separated.
pub const CONTACTS: &str = "harness-basics:contacts";
/// The stud size of a ring or spade terminal, such as `M4` or `5/16`.
pub const STUD_SIZE: &str = "harness-basics:stud-size";
/// The wire cross-section range of a contact, in thousandths of a square millimetre.
pub const CROSS_SECTION_MIN: &str = "harness-basics:cross-section-min";
pub const CROSS_SECTION_MAX: &str = "harness-basics:cross-section-max";
/// The most wires one contact takes in its crimp: 1, 2 for a double crimp, or more.
pub const MAX_WIRES: &str = "harness-basics:max-wires";
/// What a plug accessory is: `seal`, `backshell`, `boot`, `strain-relief` or `other`.
pub const ACCESSORY_KIND: &str = "harness-basics:accessory-kind";
/// The most characters a label takes.
pub const MAX_CHARACTERS: &str = "harness-basics:max-characters";
/// The pitch a generated face uses when the part states none.
pub(crate) const DEFAULT_PITCH_UM: Um = 2540;
/// The most rows `harness.catalog` returns in one reply.
const MAX_ROWS: usize = 1000;

/// What a catalog part is in a harness.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartKind {
    Housing,
    Contact,
    Wire,
    Covering,
    Clip,
    Label,
    /// A plug accessory: a seal, a backshell, a boot or a strain relief.
    Accessory,
}

impl PartKind {
    /// `housing`, `contact`, `wire`, `covering`, `clip`, `label` or `accessory`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Housing => "housing",
            Self::Contact => "contact",
            Self::Wire => "wire",
            Self::Covering => "covering",
            Self::Clip => "clip",
            Self::Label => "label",
            Self::Accessory => "accessory",
        }
    }

    /// The `harness-basics` category of the kind.
    pub fn category(self) -> &'static str {
        match self {
            Self::Wire => "harness-wire",
            other => other.name(),
        }
    }

    /// The kind `name` names.
    pub fn parse(name: &str) -> Option<Self> {
        [Self::Housing, Self::Contact, Self::Wire, Self::Covering, Self::Clip, Self::Label, Self::Accessory]
            .into_iter()
            .find(|kind| kind.name() == name)
    }
}

/// The harness kind of `part`, from its category; `None` for any other part.
pub fn kind(part: &ResolvedPart) -> Option<PartKind> {
    let category = part.category.as_ref().filter(|category| category.library == BASICS)?;
    match category.id.as_str() {
        "housing" => Some(PartKind::Housing),
        "contact" => Some(PartKind::Contact),
        "harness-wire" => Some(PartKind::Wire),
        "covering" => Some(PartKind::Covering),
        "clip" => Some(PartKind::Clip),
        "label" => Some(PartKind::Label),
        "accessory" => Some(PartKind::Accessory),
        _ => None,
    }
}

/// An MPN or part number as it compares: lowercase letters and digits only.
pub fn normal(text: &str) -> String {
    text.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect()
}

/// The library key of a harness part reference.
fn reference(part: &DefinitionRef) -> Reference {
    Reference { library: part.library.clone(), id: part.id.clone(), revision: part.revision }
}

/// The integer field `field` of `part`.
fn integer(part: &ResolvedPart, field: &str) -> Option<i64> {
    match part.definition.fixed_parameters.get(field) {
        Some(Value::Integer { value }) => Some(*value),
        _ => None,
    }
}

/// The text or choice field `field` of `part`, empty when absent.
pub(crate) fn text(part: &ResolvedPart, field: &str) -> String {
    match part.definition.fixed_parameters.get(field) {
        Some(Value::Text { value } | Value::Choice { value }) => value.clone(),
        _ => String::new(),
    }
}

/// The length field `field` of `part` in micrometres.
pub(crate) fn length_um(part: &ResolvedPart, field: &str) -> Option<Um> {
    match part.definition.fixed_parameters.get(field) {
        Some(Value::Quantity { value, unit }) if unit == "m" => metres_to_um(value),
        _ => None,
    }
}

/// How many cavities the part has: its count field, else its drawing, else one.
pub fn cavity_count(part: &ResolvedPart) -> usize {
    let drawn = || harness_part(&definition(part)).and_then(|sidecar| sidecar.drawing.as_ref()).map(|drawing| drawing.cavities.len());
    integer(part, CAVITY_COUNT).and_then(|count| usize::try_from(count).ok()).or_else(drawn).unwrap_or(1).clamp(1, super::model::MAX_CAVITIES)
}

/// The harness reference of a resolved part.
fn definition(part: &ResolvedPart) -> DefinitionRef {
    DefinitionRef { library: part.definition.library.clone(), id: part.definition.id.clone(), revision: part.definition.revision }
}

/// Where a mating face comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaceSource {
    /// The part's own drawing.
    Part,
    /// The mated board footprint: pads and courtyard, mirrored to the mating side.
    Footprint,
    /// Made from the cavity count, rows and pitch.
    Grid,
}

impl FaceSource {
    /// `part`, `footprint` or `grid`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Part => "part",
            Self::Footprint => "footprint",
            Self::Grid => "grid",
        }
    }
}

/// A grid face of `count` cavities in `rows` rows at `pitch_um`: cavity 1 top left, numbered
/// along the first row and then the next, in a rectangle with one cut corner for the key.
pub fn grid(count: usize, rows: usize, pitch_um: Um) -> Drawing {
    let rows = rows.clamp(1, count.max(1));
    let columns = count.div_ceil(rows).max(1);
    let (margin, diameter) = (pitch_um * 3 / 5, pitch_um * 11 / 20);
    let at = |index: usize| [margin + (index % columns) as Um * pitch_um, margin + (index / columns) as Um * pitch_um];
    let (width, height) = (2 * margin + (columns as Um - 1) * pitch_um, 2 * margin + (rows as Um - 1) * pitch_um);
    let cut = margin / 2;
    Drawing {
        outline_um: vec![[0, 0], [width, 0], [width, height], [cut, height], [0, height - cut]],
        cavities: (0..count)
            .map(|index| FaceCavity { name: (index + 1).to_string(), at_um: at(index), d_um: diameter, size: String::new() })
            .collect(),
    }
}

/// The mating face of `part`: its own drawing, else a grid from its count, rows and pitch.
pub fn face(part: &ResolvedPart) -> (Drawing, FaceSource) {
    if let Some(drawing) = harness_part(&definition(part)).and_then(|sidecar| sidecar.drawing.clone()) {
        return (drawing, FaceSource::Part);
    }
    let rows = integer(part, ROWS).and_then(|rows| usize::try_from(rows).ok()).unwrap_or(1);
    (grid(cavity_count(part), rows, length_um(part, PITCH).filter(|pitch| *pitch > 0).unwrap_or(DEFAULT_PITCH_UM)), FaceSource::Grid)
}

/// The cavity names of `part`, in order: its drawing's, else 1 to the cavity count.
pub fn cavity_names(part: &ResolvedPart) -> Vec<String> {
    match kind(part) {
        Some(PartKind::Housing) => face(part).0.cavities.into_iter().map(|cavity| cavity.name).collect(),
        _ => vec!["1".into()],
    }
}

/// The orderable options of `part`, by MPN.
pub fn options(libraries: &Catalog, part: &ResolvedPart) -> Vec<Arc<ManufacturerPart>> {
    let mut options = libraries.manufacturers_for(&part.definition.reference());
    options.sort_by(|a, b| a.mpn.cmp(&b.mpn).then_with(|| a.id.cmp(&b.id)));
    options
}

/// The internal part number an orderable option states, empty for none.
pub fn ppn(option: &ManufacturerPart) -> String {
    match option.specifications.get(PPN) {
        Some(Value::Text { value }) => value.clone(),
        _ => String::new(),
    }
}

/// The mating header MPNs a housing names, in the order written.
pub fn mates(part: &ResolvedPart) -> Vec<String> {
    text(part, MATES).split(',').map(str::trim).filter(|mpn| !mpn.is_empty()).map(str::to_owned).collect()
}

/// Whether `part` names `mpn` as a mating header.
pub fn names_mate(part: &ResolvedPart, mpn: &str) -> bool {
    let wanted = normal(mpn);
    !wanted.is_empty() && mates(part).iter().any(|mate| normal(mate) == wanted)
}

/// The lifecycle state of `part` under the standard policy: its newest assertion in the loaded
/// libraries, `None` when no library asserts one.
pub fn lifecycle(libraries: &Catalog, part: &ResolvedPart) -> Option<Disposition> {
    let reference = part.definition.reference();
    let key = Key { library: reference.library, kind: Kind::Part, id: reference.id, revision: reference.revision };
    libraries.lifecycle_state(&key).and_then(|state| Policy::standard().disposition(state))
}

/// The lowercase name of a lifecycle state.
fn disposition_name(state: Disposition) -> &'static str {
    match state {
        Disposition::Draft => "draft",
        Disposition::Released => "released",
        Disposition::Deprecated => "deprecated",
        Disposition::Obsolete => "obsolete",
    }
}

/// The catalog part `part` names, with the refusals of a pick: `harness.unknown_part` when it
/// does not resolve and `harness.not_a_connector` when it is no housing or contact.
pub(crate) fn connector<'a>(libraries: &'a Catalog, part: &DefinitionRef) -> Result<&'a ResolvedPart, CommandError> {
    let resolved = libraries.resolve_part(&reference(part)).map_err(|reason| {
        refuse("harness.unknown_part", format!("Part {}/{} r{} does not resolve: {reason}", part.library, part.id, part.revision))
    })?;
    match kind(resolved) {
        Some(PartKind::Housing | PartKind::Contact) => Ok(resolved),
        _ => Err(refuse("harness.not_a_connector", format!("{} is not a connector housing or a terminal.", resolved.definition.name))),
    }
}

/// What a pick of a catalog part gives a plug: its cavity names and its sourcing record.
pub(crate) struct Picked {
    pub(crate) cavities: Vec<String>,
    pub(crate) item: ItemPart,
}

/// Pick `part` for a plug with the optional `option` (an MPN) and `config` of `params`: the
/// part's cavity names and an item that copies its description, manufacturer, MPN and PPN, so
/// the BOM stays right when the library is away. A part with one option takes it unasked.
pub(crate) fn pick(libraries: &Catalog, part: &DefinitionRef, params: &Json) -> Result<Picked, CommandError> {
    let resolved = connector(libraries, part)?;
    let name = &resolved.definition.name;
    if lifecycle(libraries, resolved) == Some(Disposition::Obsolete) && params["allow_obsolete"] != true {
        return Err(refuse("harness.obsolete_part", format!("{name} is obsolete; pick another part, or pass allow_obsolete to keep an old design.")));
    }
    let offered = options(libraries, resolved);
    let option = match params["option"].as_str().map(normal).filter(|wanted| !wanted.is_empty()) {
        Some(wanted) => Some(offered.iter().find(|option| normal(&option.mpn) == wanted).ok_or_else(|| {
            let known: Vec<&str> = offered.iter().map(|option| option.mpn.as_str()).collect();
            let known = if known.is_empty() { "none".to_owned() } else { known.join(", ") };
            refuse(
                "harness.unknown_option",
                format!("{name} has no manufacturer part {}; it has {known}.", params["option"].as_str().unwrap_or_default()),
            )
        })?),
        None => offered.first().filter(|_| offered.len() == 1),
    };
    let config = params["config"].as_str().unwrap_or_default().to_owned();
    let configurations: Vec<&str> =
        harness_part(part).map(|sidecar| sidecar.configurations.iter().map(|config| config.name.as_str()).collect()).unwrap_or_default();
    if !config.is_empty() && !configurations.contains(&config.as_str()) {
        let names = if configurations.is_empty() { "none".to_owned() } else { configurations.join(", ") };
        return Err(refuse("harness.unknown_config", format!("{name} has no configuration {config}; it offers {names}.")));
    }
    let item = ItemPart {
        part: Some(part.clone()),
        description: resolved.definition.description.clone().unwrap_or_else(|| name.clone()),
        manufacturer: option.map(|option| option.manufacturer.clone()).unwrap_or_default(),
        mpn: option.map(|option| option.mpn.clone()).unwrap_or_default(),
        ppn: option.map(|option| ppn(option)).unwrap_or_default(),
        config,
    };
    Ok(Picked { cavities: cavity_names(resolved), item })
}

/// One catalog row of `part`.
fn row(libraries: &Catalog, part: &ResolvedPart, kind: PartKind) -> Json {
    let definition = &part.definition;
    let options: Vec<Json> = options(libraries, part)
        .iter()
        .map(|option| json!({"manufacturer":option.manufacturer,"mpn":option.mpn,"ppn":ppn(option),"datasheet":option.datasheet}))
        .collect();
    let mut row = json!({
        "part": {"library":definition.library,"id":definition.id,"revision":definition.revision},
        "kind": kind.name(),
        "name": definition.name,
        "description": definition.description.clone().unwrap_or_default(),
        "library": definition.library,
        "family": text(part, FAMILY),
        "price": text(part, PRICE),
        "options": options,
        "lifecycle": lifecycle(libraries, part).map(disposition_name),
    });
    match kind {
        PartKind::Housing | PartKind::Contact => {
            let configurations: Vec<&str> = harness_part(&self::definition(part))
                .map(|sidecar| sidecar.configurations.iter().map(|config| config.name.as_str()).collect())
                .unwrap_or_default();
            row["cavities"] = json!(cavity_count(part));
            row["rows"] = json!(integer(part, ROWS).unwrap_or(1));
            row["pitch_um"] = json!(length_um(part, PITCH));
            row["gender"] = json!(text(part, GENDER));
            row["sealing"] = json!(text(part, SEALING));
            row["configurations"] = json!(configurations);
            row["mates"] = json!(mates(part));
            row["contacts"] = json!(text(part, CONTACTS).split(',').map(str::trim).filter(|mpn| !mpn.is_empty()).collect::<Vec<_>>());
            row["stud_size"] = json!(text(part, STUD_SIZE));
            row["cross_section_min_milli"] = json!(integer(part, CROSS_SECTION_MIN));
            row["cross_section_max_milli"] = json!(integer(part, CROSS_SECTION_MAX));
            row["max_wires"] = json!(integer(part, MAX_WIRES));
        }
        PartKind::Covering => {
            row["covering_kind"] = json!(text(part, super::library::COVERING_KIND));
            row["inner_d_max_um"] = json!(length_um(part, super::library::INNER_DIAMETER_MAX));
            row["wall_um"] = json!(length_um(part, super::library::WALL));
        }
        PartKind::Clip | PartKind::Label => {
            row["bundle_min_um"] = json!(length_um(part, super::library::BUNDLE_MIN));
            row["bundle_max_um"] = json!(length_um(part, super::library::BUNDLE_MAX));
            row["max_characters"] = json!(integer(part, MAX_CHARACTERS));
        }
        PartKind::Accessory => {
            row["accessory_kind"] = json!(text(part, ACCESSORY_KIND));
        }
        PartKind::Wire => {
            for (name, value) in super::library::wire_fields(part) {
                row[name] = value;
            }
        }
    }
    row
}

/// The text a query's words are looked for in: names, family, library, options and the row and
/// column form (`2x4`), lowercase.
fn haystack(libraries: &Catalog, part: &ResolvedPart) -> String {
    let definition = &part.definition;
    let mut text = format!("{} {} {} {} {}", definition.name, definition.id, definition.library, definition.search_text(), self::text(part, FAMILY));
    if kind(part) == Some(PartKind::Housing) {
        let (count, rows) = (cavity_count(part), integer(part, ROWS).and_then(|rows| usize::try_from(rows).ok()).unwrap_or(1).max(1));
        text.push_str(&format!(" {rows}x{} {count} cavities {count} circuits {count} way {count} pin", count.div_ceil(rows)));
        text.push(' ');
        text.push_str(&self::text(part, SEALING));
        text.push(' ');
        text.push_str(&mates(part).join(" "));
        text.push(' ');
        text.push_str(&self::text(part, CONTACTS));
    }
    for option in options(libraries, part) {
        text.push_str(&format!(" {} {} {}", option.manufacturer, option.mpn, ppn(&option)));
    }
    text.to_lowercase()
}

/// Whether `part` passes the `filter` object of `harness.catalog`; every given key must hold.
fn passes(libraries: &Catalog, part: &ResolvedPart, filter: &Json) -> bool {
    let count = cavity_count(part) as u64;
    let same = |key: &str, value: &str| filter[key].as_str().is_none_or(|wanted| wanted.is_empty() || wanted.eq_ignore_ascii_case(value));
    let offered = options(libraries, part);
    filter["cavities_min"].as_u64().is_none_or(|low| count >= low)
        && filter["cavities_max"].as_u64().is_none_or(|high| count <= high)
        && filter["pitch_um"].as_i64().is_none_or(|pitch| length_um(part, PITCH) == Some(pitch))
        && same("gender", &text(part, GENDER))
        && same("sealing", &text(part, SEALING))
        && same("family", &text(part, FAMILY))
        && same("library", &part.definition.library)
        && filter["manufacturer"]
            .as_str()
            .is_none_or(|wanted| wanted.is_empty() || offered.iter().any(|option| option.manufacturer.eq_ignore_ascii_case(wanted)))
        && filter["has_mate"].as_bool().is_none_or(|wanted| !wanted || !mates(part).is_empty())
        && filter["has_options"].as_bool().is_none_or(|wanted| !wanted || !offered.is_empty())
        && (filter["show_obsolete"] == true || lifecycle(libraries, part) != Some(Disposition::Obsolete))
}

/// Every catalog part of the loaded libraries with its kind, newest revision of each.
pub fn parts(libraries: &Catalog) -> Vec<(&ResolvedPart, PartKind)> {
    libraries
        .search("", Some(Kind::Part))
        .into_iter()
        .filter_map(|(_, item)| libraries.resolve_part(&item.part()?.reference()).ok())
        .filter_map(|part| Some((part, kind(part)?)))
        .collect()
}

/// The `harness.catalog` reply body: with `part` that one record with its mating face, else the
/// rows that match `kind`, `filter` and `query`, sorted by library, family, size and name.
pub fn reply(libraries: &Catalog, params: &Json) -> Result<Json, CommandError> {
    if let Some(wanted) = params.get("part").filter(|part| !part.is_null()) {
        let wanted: DefinitionRef = serde_json::from_value(wanted.clone()).map_err(|error| CommandError::InvalidParams(error.to_string()))?;
        let resolved = libraries.resolve_part(&reference(&wanted)).map_err(|reason| {
            refuse("harness.unknown_part", format!("Part {}/{} r{} does not resolve: {reason}", wanted.library, wanted.id, wanted.revision))
        })?;
        let kind = kind(resolved).ok_or_else(|| refuse("harness.not_a_connector", format!("{} is not a harness part.", resolved.definition.name)))?;
        let mut record = row(libraries, resolved, kind);
        if matches!(kind, PartKind::Housing | PartKind::Contact) {
            let (drawing, source) = face(resolved);
            record["face"] = json!({"outline_um":drawing.outline_um,"cavities":drawing.cavities,"source":source.name()});
        }
        return Ok(json!({"part":record}));
    }
    let wanted_kind = params["kind"].as_str();
    let filter = &params["filter"];
    let query = params["query"].as_str().unwrap_or_default().trim().to_lowercase();
    let mut found: Vec<(&ResolvedPart, PartKind)> = parts(libraries)
        .into_iter()
        .filter(|(_, kind)| wanted_kind.map_or(matches!(kind, PartKind::Housing | PartKind::Contact), |wanted| wanted == kind.name()))
        .filter(|(part, _)| passes(libraries, part, filter))
        .collect();
    // An exact MPN or part number wins over words, whatever its case, spaces and dashes.
    let exact = normal(&query);
    let numbered = |part: &ResolvedPart| options(libraries, part).iter().any(|option| normal(&option.mpn) == exact || normal(&ppn(option)) == exact);
    if !exact.is_empty() && found.iter().any(|(part, _)| numbered(part)) {
        found.retain(|(part, _)| numbered(part));
    } else {
        found.retain(|(part, _)| {
            let text = haystack(libraries, part);
            query.split_whitespace().all(|word| text.contains(word))
        });
    }
    found.sort_by_cached_key(|(part, _)| (part.definition.library.clone(), text(part, FAMILY), cavity_count(part), part.definition.name.clone()));
    let total = found.len();
    let offset = params["offset"].as_u64().map_or(0, |offset| usize::try_from(offset).unwrap_or(usize::MAX));
    let limit = params["limit"].as_u64().map_or(200, |limit| usize::try_from(limit).unwrap_or(MAX_ROWS)).min(MAX_ROWS);
    let rows: Vec<Json> = found.into_iter().skip(offset).take(limit).map(|(part, kind)| row(libraries, part, kind)).collect();
    Ok(json!({"total":total,"rows":rows}))
}

/// The MPN a board footprint is known by: its value.
// shortcut: the footprint value is the MPN; read the component's manufacturer part first when board parts carry one.
fn footprint_mpn(view: &crate::board::view::FootprintView<'_>) -> String {
    // A value such as `B4B-XH-A(LF)(SN)` names the header `B4B-XH-A`.
    view.value.split('(').next().unwrap_or_default().trim().to_owned()
}

/// Every board footprint whose MPN is `mpn`, as `{board, footprint, reference}`.
fn footprints(project: Option<&Project>, mpn: &str) -> Vec<Json> {
    let wanted = normal(mpn);
    let Some(project) = project else { return Vec::new() };
    project
        .boards()
        .flat_map(|board| board.footprints().collect::<Vec<_>>())
        .filter(|view| !wanted.is_empty() && normal(&footprint_mpn(view)) == wanted)
        .map(|view| json!({"board":view.board,"footprint":view.id,"reference":view.reference}))
        .collect()
}

/// The housings whose mating field names `mpn`, as catalog rows with `match: "mpn"`.
pub(crate) fn housings(libraries: &Catalog, mpn: &str) -> Vec<Json> {
    let mut found: Vec<&ResolvedPart> =
        parts(libraries).into_iter().filter(|(part, kind)| *kind == PartKind::Housing && names_mate(part, mpn)).map(|(part, _)| part).collect();
    found.sort_by_cached_key(|part| (part.definition.library.clone(), part.definition.name.clone()));
    found
        .into_iter()
        .map(|part| {
            let mut mate = row(libraries, part, PartKind::Housing);
            mate["match"] = json!("mpn");
            mate["pin_map"] = json!("same");
            mate
        })
        .collect()
}

/// The MPN of the board footprint `reference` names, for the mating lookups.
pub(crate) fn header_mpn(project: &Project, footprint: &str) -> Option<String> {
    let board = project.boards().next()?;
    let view = board.footprint(footprint).or_else(|| board.footprints().find(|view| view.reference.eq_ignore_ascii_case(footprint)))?;
    Some(footprint_mpn(&view))
}

/// The `harness.mating_parts` reply body. From a housing `part` or a `plug` of one: the headers
/// it names, each with the board footprints that are that header. From a `footprint` or an
/// `mpn`: the housings that name it.
pub fn mating(libraries: &Catalog, project: Option<&Project>, params: &Json) -> Result<Json, CommandError> {
    let from_part = |part: &DefinitionRef| -> Result<Json, CommandError> {
        let resolved = connector(libraries, part)?;
        let mates: Vec<Json> =
            mates(resolved).iter().map(|mpn| json!({"mpn":mpn,"match":"mpn","pin_map":"same","footprints":footprints(project, mpn)})).collect();
        Ok(json!({"of":"housing","mates":mates}))
    };
    if let Some(plug) = params["plug"].as_str() {
        let project = project.ok_or_else(|| CommandError::InvalidParams("Open a project first.".into()))?;
        let harness = project
            .harnesses()
            .find(|harness| {
                params["harness"].as_str().is_some_and(|wanted| harness.id.to_string() == wanted || harness.name.eq_ignore_ascii_case(wanted))
            })
            .ok_or_else(|| CommandError::InvalidParams("Unknown harness.".into()))?;
        let plug = harness.plug(plug).ok_or_else(|| refuse("harness.unknown_item", format!("No plug {plug} in this harness.")))?;
        return match &plug.item.part {
            Some(part) => from_part(part),
            None => Ok(json!({"of":"housing","mates":[]})),
        };
    }
    if let Some(part) = params.get("part").filter(|part| !part.is_null()) {
        let part: DefinitionRef = serde_json::from_value(part.clone()).map_err(|error| CommandError::InvalidParams(error.to_string()))?;
        return from_part(&part);
    }
    let mpn = match (params["footprint"].as_str(), params["mpn"].as_str()) {
        (Some(footprint), _) => {
            let project = project.ok_or_else(|| CommandError::InvalidParams("Open a project first.".into()))?;
            header_mpn(project, footprint).ok_or_else(|| refuse("harness.unknown_footprint", format!("The board has no footprint {footprint}.")))?
        }
        (None, Some(mpn)) => mpn.to_owned(),
        (None, None) => return Err(CommandError::InvalidParams("Give one of plug, footprint, part or mpn.".into())),
    };
    Ok(json!({"of":"header","mpn":mpn,"mates":housings(libraries, &mpn)}))
}
