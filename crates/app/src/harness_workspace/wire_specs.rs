//! Libraries > Components: a person's own harness components, a tab per kind: connectors,
//! terminals, seals, coverings, clips, labels and wires. A part is a native part of its harness
//! category (plus a manufacturer part record, with the PPN and the datasheet link, when it names
//! a maker) in the writable library `harness-parts`, a folder in the user data folder that this
//! window makes on the first save. Save and Delete run the live commands `app.component_save`
//! and `app.component_delete` (`app.wire_spec_save` and `app.wire_spec_delete` are the wire kind
//! of them); the list is `harness.catalog` of the kind, so it shows the bundled parts too (read
//! only: Duplicate makes an own copy). An edit publishes the next revision and keeps the older
//! file (`<id>.r<N>.json`), so an item that took the part before still resolves it. A photo and a
//! local datasheet file of an own part are files beside its records: `media/<id>.png` and
//! `datasheets/<id>.<ext>`.
use crate::{Dialog, PcbApp};
use pcbcraft_chrome::{controls, properties, shell};
use pcbcraft_engine::harness::{commands::CATALOG, library};
use serde_json::{Value, json};
use std::collections::BTreeMap;
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};

/// The library source and library ID of own harness parts.
pub(crate) const SOURCE: &str = "harness-parts";
#[cfg(not(target_arch = "wasm32"))]
const MANIFEST: &str = r#"{"format":"pcbcraft-library/1","id":"harness-parts","name":"My harness parts","license":"MIT OR Apache-2.0"}"#;
/// The gauges the dropdown offers, in AWG; `mm2` takes the cross-section field instead.
const GAUGES: [&str; 12] = ["10", "12", "14", "16", "18", "20", "22", "24", "26", "28", "30", "32"];

/// How a component field reads in the form and goes into the command.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Unit {
    Text,
    Whole,
    /// A decimal the command takes in thousandths: millimetres as micrometres, mm² as 0.001 mm².
    Thousandths,
    Choice(&'static [&'static str]),
}

/// One field of a component kind: the command parameter (and catalog row field), the label, the unit.
type Field = (&'static str, &'static str, Unit);

/// The component tabs before Wires: the catalog kind, the title and the fields of the kind.
const COMPONENTS: [(&str, &str, &[Field]); 6] = [
    (
        "housing",
        "Connectors",
        &[
            ("family", "Family", Unit::Text),
            ("cavities", "Cavities", Unit::Whole),
            ("rows", "Rows", Unit::Whole),
            ("pitch_um", "Pitch (mm)", Unit::Thousandths),
            ("gender", "Gender", Unit::Choice(&["pin", "socket"])),
            ("sealing", "Sealing", Unit::Choice(&["unsealed", "sealed"])),
            ("mates", "Mating parts", Unit::Text),
            ("contacts", "Terminals", Unit::Text),
        ],
    ),
    (
        "contact",
        "Terminals",
        &[
            ("family", "Family", Unit::Text),
            ("stud_size", "Stud size", Unit::Text),
            ("cross_section_min_milli", "Wire from (mm²)", Unit::Thousandths),
            ("cross_section_max_milli", "Wire to (mm²)", Unit::Thousandths),
            ("max_wires", "Wires in one crimp", Unit::Whole),
        ],
    ),
    ("accessory", "Seals", &[("accessory_kind", "Kind", Unit::Choice(&["seal", "backshell", "boot", "strain-relief", "other"]))]),
    (
        "covering",
        "Coverings",
        &[
            ("covering_kind", "Kind", Unit::Choice(&["heat-shrink", "tape", "corrugated", "spiral", "tubing", "braid", "other"])),
            ("inner_d_max_um", "Inner Ø (mm)", Unit::Thousandths),
            ("wall_um", "Wall (mm)", Unit::Thousandths),
        ],
    ),
    ("clip", "Clips", &[("bundle_min_um", "Bundle from (mm)", Unit::Thousandths), ("bundle_max_um", "Bundle to (mm)", Unit::Thousandths)]),
    ("label", "Labels", &[("max_characters", "Characters", Unit::Whole), ("bundle_max_um", "Bundle to (mm)", Unit::Thousandths)]),
];

/// The fields of component kind `kind`; none for a wire spec.
fn fields(kind: &str) -> &'static [Field] {
    COMPONENTS.iter().find(|(name, ..)| *name == kind).map_or(&[], |(.., fields)| fields)
}

/// One wire spec as `harness.catalog` lists it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Spec {
    pub(crate) part: Value,
    pub(crate) name: String,
    row: Value,
}

impl Spec {
    /// `library/id`, the key of the spec in a dropdown and in a row handle.
    pub(crate) fn key(&self) -> String {
        format!("{}/{}", self.part["library"].as_str().unwrap_or_default(), self.part["id"].as_str().unwrap_or_default())
    }

    /// The manufacturer choices for this native part, including their MPN.
    pub(super) fn options(&self) -> &[Value] {
        self.row["options"].as_array().map(Vec::as_slice).unwrap_or_default()
    }

    /// Whether the Components window may change or delete it.
    fn own(&self) -> bool {
        self.part["library"] == SOURCE
    }
}

/// Every wire spec of the loaded libraries, own ones first, then by name.
pub(crate) fn specs(session: &mut pcbcraft_engine::Session) -> Vec<Spec> {
    catalog_specs(session, "wire")
}

/// The parts of one harness catalog category for the selection in Properties.
pub(super) fn catalog_specs(session: &mut pcbcraft_engine::Session, kind: &str) -> Vec<Spec> {
    let reply = session.execute(CATALOG, &json!({"kind":kind,"limit":1000})).unwrap_or_default();
    let mut specs: Vec<Spec> = reply["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|row| Spec { part: row["part"].clone(), name: row["name"].as_str().unwrap_or_default().to_owned(), row: row.clone() })
        .collect();
    specs.sort_by_key(|spec| (!spec.own(), spec.name.to_lowercase()));
    specs
}

/// The typed fields of the form.
#[derive(Clone, Debug, Default, PartialEq)]
struct Draft {
    /// The own spec being changed; `None` for a new one.
    id: Option<String>,
    name: String,
    /// An AWG number of [`GAUGES`], or `mm2`.
    gauge: String,
    /// Square millimetres.
    area: String,
    /// Millimetres.
    od: String,
    insulation: String,
    temperature: String,
    colors: Vec<String>,
    price: String,
    manufacturer: String,
    mpn: String,
    description: String,
    /// `wire`, or the component kind of [`COMPONENTS`].
    kind: String,
    ppn: String,
    /// An http or https link.
    datasheet: String,
    /// A local file to copy beside the records at Save.
    datasheet_file: String,
    /// A PNG or JPEG to copy beside the records at Save.
    photo_file: String,
    /// The fields of the component kind, by command parameter.
    fields: BTreeMap<&'static str, String>,
}

/// A decimal with at most three places as thousandths: `1.1` is 1100.
fn thousandths(text: &str) -> Option<i64> {
    let value: f64 = text.trim().replace(',', ".").parse().ok()?;
    (value.is_finite() && (0.0..1.0e9).contains(&value)).then(|| (value * 1000.0).round() as i64)
}

/// Thousandths as a decimal with no trailing zeros: 1100 is `1.1`.
fn decimal(thousandths: i64) -> String {
    let text = format!("{}.{:03}", thousandths / 1000, thousandths % 1000);
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

impl Draft {
    /// A new part of `kind`, a wire with the commonest gauge chosen.
    fn blank(kind: &str) -> Self {
        Self { gauge: "22".into(), kind: kind.to_owned(), ..Self::default() }
    }

    /// The form of the component `spec` of `kind`.
    fn of_component(spec: &Spec, kind: &str) -> Self {
        let row = &spec.row;
        let option = &row["options"][0];
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let read = |(name, _, unit): &Field| {
            let value = &row[*name];
            let shown = match unit {
                Unit::Thousandths => value.as_i64().map(decimal).unwrap_or_default(),
                Unit::Whole => value.as_i64().map(|whole| whole.to_string()).unwrap_or_default(),
                // A list field, such as the mating parts, reads back as its comma separated text.
                _ => value.as_array().map_or_else(|| text(value), |list| list.iter().map(text).collect::<Vec<_>>().join(", ")),
            };
            (*name, shown)
        };
        Self {
            id: spec.own().then(|| text(&spec.part["id"])),
            name: spec.name.clone(),
            price: text(&row["price"]),
            manufacturer: text(&option["manufacturer"]),
            mpn: text(&option["mpn"]),
            ppn: text(&option["ppn"]),
            datasheet: text(&option["datasheet"]),
            description: text(&row["description"]),
            fields: fields(kind).iter().map(read).filter(|(_, shown)| !shown.is_empty()).collect(),
            ..Self::blank(kind)
        }
    }

    /// The parameters of `app.component_save`, or which field does not read.
    fn component_params(&self) -> Result<Value, String> {
        let mut params = json!({"kind": self.kind, "name": self.name.trim()});
        if let Some(id) = &self.id {
            params["id"] = json!(id);
        }
        let common = [
            ("price", &self.price),
            ("manufacturer", &self.manufacturer),
            ("mpn", &self.mpn),
            ("ppn", &self.ppn),
            ("datasheet", &self.datasheet),
            ("datasheet_file", &self.datasheet_file),
            ("photo_file", &self.photo_file),
            ("description", &self.description),
        ];
        for (name, text) in common {
            if !text.trim().is_empty() {
                params[name] = json!(text.trim());
            }
        }
        for (name, label, unit) in fields(&self.kind) {
            let text = self.fields.get(name).map(|text| text.trim()).unwrap_or_default();
            if text.is_empty() {
                continue;
            }
            params[*name] = match unit {
                Unit::Whole => json!(text.parse::<i64>().map_err(|_| format!("{label} is a whole number."))?),
                Unit::Thousandths => json!(thousandths(text).ok_or_else(|| format!("{label} is a number, such as 2.54."))?),
                _ => json!(text),
            };
        }
        Ok(params)
    }

    /// The form of `spec`; an own spec keeps its ID, so Save publishes its next revision.
    fn of(spec: &Spec) -> Self {
        if spec.row["kind"] != "wire" {
            return Self::of_component(spec, spec.row["kind"].as_str().unwrap_or_default());
        }
        let row = &spec.row;
        let text = |field: &str| row[field].as_str().unwrap_or_default().to_owned();
        let option = &row["options"][0];
        Self {
            id: spec.own().then(|| spec.part["id"].as_str().unwrap_or_default().to_owned()),
            name: spec.name.clone(),
            gauge: row["gauge_awg"].as_i64().map_or_else(|| "mm2".to_owned(), |awg| awg.to_string()),
            area: row["cross_section_milli"].as_i64().map(decimal).unwrap_or_default(),
            od: row["od_um"].as_i64().map(decimal).unwrap_or_default(),
            insulation: text("insulation"),
            temperature: row["temperature_c"].as_i64().map(|degrees| degrees.to_string()).unwrap_or_default(),
            colors: row["colors"].as_array().into_iter().flatten().filter_map(|code| code.as_str().map(str::to_owned)).collect(),
            price: text("price_per_m"),
            manufacturer: option["manufacturer"].as_str().unwrap_or_default().to_owned(),
            mpn: option["mpn"].as_str().unwrap_or_default().to_owned(),
            ppn: option["ppn"].as_str().unwrap_or_default().to_owned(),
            datasheet: option["datasheet"].as_str().unwrap_or_default().to_owned(),
            description: text("description"),
            ..Self::blank("wire")
        }
    }

    /// The parameters of `app.wire_spec_save`, or which field does not read.
    fn params(&self) -> Result<Value, String> {
        if self.kind != "wire" {
            return self.component_params();
        }
        let mut params = json!({"kind": "wire", "name": self.name.trim()});
        let mut set = |name: &str, value: Value| params[name] = value;
        if let Some(id) = &self.id {
            set("id", json!(id));
        }
        if self.gauge != "mm2" {
            set("gauge_awg", json!(self.gauge.parse::<i64>().map_err(|_| "Choose a gauge.")?));
        }
        if !self.area.trim().is_empty() {
            set("cross_section_milli", json!(thousandths(&self.area).ok_or("Type the cross-section in mm², such as 0.14.")?));
        } else if self.gauge == "mm2" {
            return Err("Type the cross-section in mm², such as 0.5.".into());
        }
        if !self.od.trim().is_empty() {
            set("od_um", json!(thousandths(&self.od).ok_or("Type the outer diameter in mm, such as 1.1.")?));
        }
        if !self.temperature.trim().is_empty() {
            set("temperature_c", json!(self.temperature.trim().parse::<i64>().map_err(|_| "Type the temperature in whole degrees C.")?));
        }
        if !self.insulation.is_empty() {
            set("insulation", json!(self.insulation));
        }
        if !self.colors.is_empty() {
            set("colors", json!(self.colors.join(",")));
        }
        let texts = [
            ("price_per_m", &self.price),
            ("manufacturer", &self.manufacturer),
            ("mpn", &self.mpn),
            ("ppn", &self.ppn),
            ("datasheet", &self.datasheet),
            ("datasheet_file", &self.datasheet_file),
            ("photo_file", &self.photo_file),
            ("description", &self.description),
        ];
        for (name, text) in texts {
            if !text.trim().is_empty() {
                set(name, json!(text.trim()));
            }
        }
        Ok(params)
    }
}

/// The Components window: the chosen kind's tab, the chosen row, the form and the last refusal.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Window {
    selected: Option<String>,
    draft: Draft,
    error: Option<String>,
    /// Delete was pressed once; the next press deletes.
    armed: bool,
}

impl Window {
    /// The window on the connectors, with a new one in the form.
    pub(crate) fn components() -> Self {
        Self::of(COMPONENTS[0].0)
    }

    /// The window on the list of `kind`, with a new part in the form.
    fn of(kind: &str) -> Self {
        Self { selected: None, draft: Draft::blank(kind), error: None, armed: false }
    }

    /// The window title: wires are one kind of component.
    pub(crate) fn title(&self) -> &'static str {
        "Components"
    }
}

/// A spec ID is lowercase letters, digits and dashes, so it is a safe file name.
#[cfg(not(target_arch = "wasm32"))]
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// Makes the library records of one own part: (source, id, revision, form) to (path, text) pairs.
#[cfg(not(target_arch = "wasm32"))]
type BuildRecords = fn(&str, &str, u32, &Value) -> Result<Vec<(String, String)>, String>;

/// The revision the record file at `path` states; `None` when there is no such file.
#[cfg(not(target_arch = "wasm32"))]
fn revision(path: &Path) -> Option<u32> {
    let record: Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    record["revision"].as_u64().and_then(|revision| u32::try_from(revision).ok())
}

/// The record files of spec `id` under `root`: every revision of the part and of its option.
#[cfg(not(target_arch = "wasm32"))]
fn files(root: &Path, id: &str) -> Vec<PathBuf> {
    let of = |folder: &str, stem: String| {
        let prefix = format!("{stem}.r");
        std::fs::read_dir(root.join(folder)).into_iter().flatten().flatten().map(|entry| entry.path()).filter(move |path| {
            let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
            let older = name.strip_prefix(&prefix).and_then(|rest| rest.strip_suffix(".json")).is_some_and(|n| n.parse::<u32>().is_ok());
            name == format!("{stem}.json") || older
        })
    };
    of("parts", id.to_owned()).chain(of("manufacturer-parts", format!("{id}-option"))).collect()
}

/// The category the own part record `id` under `root` is of; `None` when there is no such part.
#[cfg(not(target_arch = "wasm32"))]
fn category(root: &Path, id: &str) -> Option<String> {
    let record: Value = serde_json::from_str(&std::fs::read_to_string(root.join("parts").join(format!("{id}.json"))).ok()?).ok()?;
    record["category"]["definition"]["id"].as_str().map(str::to_owned)
}

/// The photo and the datasheet file kept beside the records of own component `id`.
#[cfg(not(target_arch = "wasm32"))]
fn attached(root: &Path, id: &str) -> Vec<PathBuf> {
    let named = |folder: &str| {
        std::fs::read_dir(root.join(folder))
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.file_stem().and_then(|stem| stem.to_str()) == Some(id))
    };
    named("media").chain(named("datasheets")).collect()
}

/// A local datasheet file: its lowercase extension and its bytes.
#[cfg(not(target_arch = "wasm32"))]
fn read_datasheet(path: &Path) -> Result<(String, Vec<u8>), String> {
    const MAX_FILE: u64 = 64 * 1024 * 1024;
    let extension = path.extension().and_then(|extension| extension.to_str()).unwrap_or_default().to_lowercase();
    if !["pdf", "png", "jpg", "jpeg"].contains(&extension.as_str()) {
        return Err("A datasheet file is a PDF, PNG or JPEG.".into());
    }
    let metadata = std::fs::metadata(path).map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    if !metadata.is_file() || metadata.len() > MAX_FILE {
        return Err("A datasheet file is at most 64 MiB.".into());
    }
    std::fs::read(path).map(|bytes| (extension, bytes)).map_err(|error| format!("Could not read {}: {error}", path.display()))
}

/// The texture of the PNG at `path`, decoded once per file change and kept in egui memory.
fn photo(ctx: &egui::Context, path: &std::path::Path) -> Option<egui::TextureHandle> {
    let changed = std::fs::metadata(path).ok()?.modified().ok()?;
    let key = egui::Id::unique(("harness_component_photo", path, changed));
    if let Some(texture) = ctx.data(|data| data.get_temp::<egui::TextureHandle>(key)) {
        return Some(texture);
    }
    let image = image::load_from_memory_with_format(&std::fs::read(path).ok()?, image::ImageFormat::Png).ok()?.to_rgba8();
    let pixels = egui::ColorImage::from_rgba_unmultiplied([image.width() as usize, image.height() as usize], image.as_raw());
    let texture = ctx.load_texture(format!("harness-component-{}", path.display()), pixels, egui::TextureOptions::LINEAR);
    ctx.data_mut(|data| data.insert_temp(key, texture.clone()));
    Some(texture)
}

impl PcbApp {
    /// The folder of the `harness-parts` library: where it is registered, else in the user data folder.
    #[cfg(not(target_arch = "wasm32"))]
    fn wire_spec_root(&self) -> Result<PathBuf, String> {
        if let Some(registered) = self.library_sources.registered.iter().find(|registered| registered.source == SOURCE) {
            return Ok(PathBuf::from(&registered.path));
        }
        let home =
            self.library_sources.harness_parts_root.clone().or_else(|| Some(pcbcraft_storage::recovery::data_dir()?.join("libraries").join(SOURCE)));
        home.ok_or_else(|| "PCBCraft found no user data folder for your wire specs.".to_owned())
    }

    /// `app.wire_spec_save`: write an own wire spec and load it. With `id` it publishes the next
    /// revision of that spec; without, a new spec named after `name`. A refused form or a record
    /// the catalog does not read leaves the library as it was.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn wire_spec_save(&mut self, _params: &Value) -> Result<Value, String> {
        Err("Own wire specs need the desktop app.".into())
    }

    /// `app.wire_spec_delete` in the browser: there is no library folder to change.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn wire_spec_delete(&mut self, _params: &Value) -> Result<(), String> {
        Err("Own wire specs need the desktop app.".into())
    }

    /// `app.component_save` in the browser.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn component_save(&mut self, _params: &Value) -> Result<Value, String> {
        Err("Own components need the desktop app.".into())
    }

    /// `app.component_delete` in the browser.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn component_delete(&mut self, _params: &Value) -> Result<(), String> {
        Err("Own components need the desktop app.".into())
    }

    /// The desktop `app.wire_spec_save`: `app.component_save` of the wire kind.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn wire_spec_save(&mut self, params: &Value) -> Result<Value, String> {
        let mut form = params.clone();
        form["kind"] = json!("wire");
        self.component_save(&form)
    }

    /// `app.component_save`: write an own connector, terminal, seal, covering, clip, label or wire
    /// spec and load it. `photo_file` (a PNG or JPEG) and `datasheet_file` (a PDF, PNG or JPEG)
    /// are copied beside the records.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn component_save(&mut self, params: &Value) -> Result<Value, String> {
        use base64::Engine as _;
        use pcbcraft_engine::harness::catalog::PartKind;
        let kind = params["kind"].as_str().and_then(PartKind::parse);
        let kind = kind.ok_or("Choose what the component is: housing, contact, accessory, covering, clip, label or wire.")?;
        // Read both files before any record is written, so a refused file changes nothing.
        let file = |name: &str| params[name].as_str().filter(|path| !path.is_empty()).map(Path::new);
        let picture = file("photo_file")
            .map(|path| {
                let png = super::photo_file::read_photo(path)?;
                base64::engine::general_purpose::STANDARD.decode(png).map_err(|error| error.to_string())
            })
            .transpose()?;
        let datasheet = file("datasheet_file").map(read_datasheet).transpose()?;
        let part = if kind == PartKind::Wire {
            let mut form = params.clone();
            // The live command takes the colours as one text, `RD,BK`; the record builder takes a list.
            if let Some(text) = params["colors"].as_str() {
                form["colors"] = json!(text.split(',').map(str::trim).filter(|code| !code.is_empty()).collect::<Vec<_>>());
            }
            self.own_part_save(&form, "wire", kind.category(), "wire spec", library::wire_spec_documents, |app, part| {
                let reference = serde_json::from_value(part.clone()).map_err(|error| error.to_string())?;
                library::wire_spec(app.session.libraries(), &reference).map(|_| ())
            })?
        } else {
            self.own_part_save(params, kind.name(), kind.category(), "component", library::component_documents, |app, part| {
                let listed =
                    app.session.execute(CATALOG, &json!({"kind":kind.name(),"query":part["id"],"limit":1000})).map_err(|error| error.to_string())?;
                let found = listed["rows"].as_array().is_some_and(|rows| rows.iter().any(|row| row["part"] == *part));
                found.then_some(()).ok_or_else(|| "The library did not load the component.".to_owned())
            })?
        };
        let (root, id) = (self.wire_spec_root()?, part["id"].as_str().unwrap_or_default().to_owned());
        let keep = |folder: &str, extension: &str, bytes: &[u8]| -> Result<(), String> {
            let folder = root.join(folder);
            std::fs::create_dir_all(&folder).map_err(|error| format!("Could not make {}: {error}", folder.display()))?;
            // One file per component: a new datasheet replaces the old one of another type.
            for older in attached(&root, &id).into_iter().filter(|path| path.parent() == Some(folder.as_path())) {
                let _ = std::fs::remove_file(older);
            }
            let path = folder.join(format!("{id}.{extension}"));
            std::fs::write(&path, bytes).map_err(|error| format!("Could not write {}: {error}", path.display()))
        };
        if let Some(png) = picture {
            keep("media", "png", &png)?;
        }
        if let Some((extension, bytes)) = datasheet {
            keep("datasheets", &extension, &bytes)?;
        }
        Ok(part)
    }

    /// Write the own part the form `form` describes and load it: the shared work of
    /// `app.wire_spec_save` and `app.component_save`. `prefix` starts a new ID, `category` is the
    /// one an `id` to change must be of, `build` makes the records and `check` says whether the
    /// loaded library reads the part.
    #[cfg(not(target_arch = "wasm32"))]
    fn own_part_save(
        &mut self,
        form: &Value,
        prefix: &str,
        category_id: &str,
        noun: &str,
        build: BuildRecords,
        check: impl Fn(&mut Self, &Value) -> Result<(), String>,
    ) -> Result<Value, String> {
        if self.library_sources.busy() || self.library_mutation_busy() {
            return Err("Finish the current library operation first.".into());
        }
        let root = self.wire_spec_root()?;
        let (id, next) = match form["id"].as_str() {
            Some(id) => {
                let known = valid_id(id) && category(&root, id).as_deref() == Some(category_id);
                let current = if known { revision(&root.join("parts").join(format!("{id}.json"))) } else { None };
                (id.to_owned(), current.ok_or_else(|| format!("There is no own {noun} {id}."))? + 1)
            }
            None => {
                let name = form["name"].as_str().unwrap_or_default().to_lowercase();
                let mut slug: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
                slug = slug.split('-').filter(|word| !word.is_empty()).collect::<Vec<_>>().join("-");
                slug.truncate(48);
                // A cut at a word break leaves a trailing "-", which the library refuses in an id.
                slug.truncate(slug.trim_end_matches('-').len());
                let base = format!("{prefix}-{}", if slug.is_empty() { "spec" } else { &slug });
                let free = |id: &String| files(&root, id).is_empty();
                (std::iter::once(base.clone()).chain((2..).map(|n| format!("{base}-{n}"))).find(free).unwrap_or(base), 1)
            }
        };
        let documents = build(SOURCE, &id, next, form)?;
        if !root.join("library.json").is_file() {
            if let Some(parent) = root.parent() {
                std::fs::create_dir_all(parent).map_err(|error| format!("Could not make {}: {error}", parent.display()))?;
            }
            pcbcraft_storage::library::publishing::create(&root, MANIFEST)?;
        }
        // The newest revision is `<id>.json`; the one it replaces moves to `<id>.r<revision>.json`
        // (an ID has no dot, so that name is never another spec's).
        let mut moved = Vec::new();
        for (folder, stem) in [("parts", id.clone()), ("manufacturer-parts", format!("{id}-option"))] {
            let current = root.join(folder).join(format!("{stem}.json"));
            if current.is_file() {
                let older = current.with_file_name(format!("{stem}.r{}.json", next - 1));
                std::fs::rename(&current, &older).map_err(|error| format!("Could not keep the older revision: {error}"))?;
                moved.push((older, current));
            }
        }
        let written: Vec<PathBuf> = documents.iter().map(|(path, _)| root.join(path)).collect();
        let write = || -> Result<(), String> {
            for (path, text) in &documents {
                let path = root.join(path);
                std::fs::create_dir_all(path.parent().unwrap_or(&root)).map_err(|error| error.to_string())?;
                std::fs::write(&path, text).map_err(|error| format!("Could not write {}: {error}", path.display()))?;
            }
            Ok(())
        };
        let part = json!({"library":SOURCE,"id":id,"revision":next});
        let mut loaded = write().and_then(|()| self.library_sources.adopt_folder(&mut self.session, SOURCE, &root));
        if loaded.is_ok() {
            loaded = check(self, &part);
        }
        if let Err(error) = loaded {
            // Put the library back as it was, so a refused spec leaves no half-written record.
            for path in &written {
                let _ = std::fs::remove_file(path);
            }
            for (older, current) in moved {
                let _ = std::fs::rename(older, current);
            }
            let _ = self.library_sources.adopt_folder(&mut self.session, SOURCE, &root);
            return Err(error);
        }
        Ok(part)
    }

    /// `app.wire_spec_delete`: remove every revision of the own wire spec `id` and reload the
    /// library. A wire that took the spec keeps the gauge, diameter, maker and MPN it copied.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn wire_spec_delete(&mut self, params: &Value) -> Result<(), String> {
        self.own_part_delete(params, Some(true), "wire spec")
    }

    /// `app.component_delete`: remove every revision of the own component `id` (a wire spec is
    /// one), its photo and its datasheet file, and reload the library. An item that took the part
    /// keeps what it copied.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn component_delete(&mut self, params: &Value) -> Result<(), String> {
        self.own_part_delete(params, None, "component")
    }

    /// Delete the own part `id`: only a wire spec when `wire` is `Some(true)`, any own part when `None`.
    #[cfg(not(target_arch = "wasm32"))]
    fn own_part_delete(&mut self, params: &Value, wire: Option<bool>, noun: &str) -> Result<(), String> {
        if self.library_sources.busy() || self.library_mutation_busy() {
            return Err("Finish the current library operation first.".into());
        }
        let root = self.wire_spec_root()?;
        let id = params["id"].as_str().filter(|id| valid_id(id)).unwrap_or_default();
        let found = files(&root, id);
        if id.is_empty()
            || found.is_empty()
            || category(&root, id).is_some_and(|category| wire.is_some_and(|wire| (category == "harness-wire") != wire))
        {
            return Err(format!("There is no own {noun} {}.", params["id"].as_str().unwrap_or_default()));
        }
        for path in found.into_iter().chain(attached(&root, id)) {
            std::fs::remove_file(&path).map_err(|error| format!("Could not delete {}: {error}", path.display()))?;
        }
        self.library_sources.adopt_folder(&mut self.session, SOURCE, &root)
    }

    /// The Components window: a tab per kind (connectors, terminals, seals, coverings, clips,
    /// labels and wires, `dialog:harness_wire_specs:kind:<kind>`), the list of the chosen kind
    /// with Add, Duplicate and Delete on the left, the form of the chosen part on the right, Save
    /// and Close under them.
    pub(crate) fn wire_specs_dialog(&mut self, ctx: &egui::Context, mut window: Box<Window>) {
        let kind = window.draft.kind.clone();
        let specs = catalog_specs(&mut self.session, &kind);
        let chosen = window.selected.as_ref().and_then(|key| specs.iter().find(|spec| spec.key() == *key)).cloned();
        // A bundled spec only reads; an own spec, or a new one, takes edits.
        let editable = chosen.as_ref().is_none_or(Spec::own);
        #[cfg(not(target_arch = "wasm32"))]
        let files = match (&chosen, self.wire_spec_root()) {
            (Some(spec), Ok(root)) if spec.own() => attached(&root, spec.part["id"].as_str().unwrap_or_default()),
            _ => Vec::new(),
        };
        #[cfg(target_arch = "wasm32")]
        let files: Vec<std::path::PathBuf> = Vec::new();
        let (mut save, mut delete, mut close) = (false, false, false);
        let mut show = kind.clone();
        let t = pcbcraft_chrome::Tokens::get();
        // Save and Close stay in the footer, in view however long the list and the form are.
        let body = |ui: &mut egui::Ui, window: &mut Box<Window>| {
            ui.horizontal_wrapped(|ui| {
                for (tab, title) in COMPONENTS.iter().map(|(kind, title, _)| (*kind, *title)).chain([("wire", "Wires")]) {
                    let response = ui.selectable_label(show == tab, title);
                    pcbcraft_chrome::automation::publish(ui, &response, format!("dialog:harness_wire_specs:kind:{tab}"));
                    if response.clicked() {
                        show = tab.to_owned();
                    }
                }
            });
            ui.separator();
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(300.);
                    ui.horizontal(|ui| {
                        if controls::named_button(ui, true, "Add", crate::dialog_target!("harness_wire_specs", "add")).clicked() {
                            **window = Window::of(&kind);
                        }
                        if controls::named_button(ui, chosen.is_some(), "Duplicate", crate::dialog_target!("harness_wire_specs", "duplicate"))
                            .clicked()
                            && let Some(spec) = &chosen
                        {
                            let copy = Draft { id: None, name: format!("{} copy", spec.name), ..Draft::of(spec) };
                            **window = Window { selected: None, draft: copy, error: None, armed: false };
                        }
                        let own = chosen.as_ref().is_some_and(Spec::own);
                        let label = if window.armed { "Confirm delete" } else { "Delete" };
                        if controls::named_button(ui, own, label, crate::dialog_target!("harness_wire_specs", "delete")).clicked() {
                            delete = window.armed;
                            window.armed = !window.armed;
                        }
                    });
                    egui::ScrollArea::vertical().id_salt("harness_wire_specs_list").max_height(420.).show(ui, |ui| {
                        for spec in &specs {
                            let key = spec.key();
                            let detail = match (spec.row["gauge_awg"].as_i64(), spec.row["cross_section_milli"].as_i64()) {
                                (Some(awg), _) => format!("{awg} AWG"),
                                (None, Some(area)) => format!("{} mm²", decimal(area)),
                                _ => spec.row["options"][0]["mpn"].as_str().unwrap_or_default().to_owned(),
                            };
                            let place = if spec.own() { "own" } else { spec.part["library"].as_str().unwrap_or_default() };
                            let text =
                                [spec.name.as_str(), &detail, place].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("  ·  ");
                            let row = ui.selectable_label(window.selected.as_deref() == Some(key.as_str()), text);
                            pcbcraft_chrome::automation::publish(ui, &row, format!("dialog:harness_wire_specs:row:{key}"));
                            if row.clicked() {
                                **window = Window { selected: Some(key), draft: Draft::of(spec), error: None, armed: false };
                            }
                        }
                    });
                });
                ui.separator();
                ui.vertical(|ui| {
                    // The label column fits the longest label, so no label is cut.
                    ui.add_enabled_ui(editable, |ui| properties::label_column(ui, 160.0, |ui| component_form(ui, &mut window.draft, &files)));
                    if !editable {
                        let what = if kind == "wire" { "spec" } else { "part" };
                        ui.label(egui::RichText::new(format!("A bundled {what} only reads. Duplicate it to make your own.")).color(t.text_dim));
                    }
                });
            });
        };
        let footer = |ui: &mut egui::Ui, window: &mut Box<Window>| {
            if let Some(error) = &window.error {
                let label = ui.label(shell::error(error.clone()));
                pcbcraft_chrome::automation::publish(ui, &label, crate::dialog_target!("harness_wire_specs", "error"));
            }
            ui.horizontal(|ui| {
                save = controls::named_button(ui, editable, "Save", crate::dialog_target!("harness_wire_specs", "save")).clicked();
                close = controls::named_button(ui, true, "Close", crate::dialog_target!("harness_wire_specs", "close")).clicked();
            });
        };
        let title = window.title();
        let closing = shell::form_dialog_width(ctx, "harness_wire_specs", title, 860., &mut window, body, footer);
        if show != kind {
            *window = Window::of(&show);
        }
        if save {
            let saved = window.draft.params().and_then(|params| self.component_save(&params));
            match saved {
                Ok(part) => {
                    let key = format!("{SOURCE}/{}", part["id"].as_str().unwrap_or_default());
                    let saved = specs_after(&mut self.session, &kind, &key);
                    *window = Window { selected: Some(key), draft: saved.unwrap_or_else(|| window.draft.clone()), error: None, armed: false };
                }
                Err(error) => window.error = Some(error),
            }
        }
        if delete && let Some(spec) = &chosen {
            let id = json!({"id": spec.part["id"]});
            match self.component_delete(&id) {
                Ok(()) => *window = Window::of(&kind),
                Err(error) => window.error = Some(error),
            }
        }
        if !close && !closing {
            self.dialog = Dialog::HarnessWireSpecs(window);
        }
    }
}

/// The form of the spec `key` as the catalog now lists it, after a save.
fn specs_after(session: &mut pcbcraft_engine::Session, kind: &str, key: &str) -> Option<Draft> {
    catalog_specs(session, kind).iter().find(|spec| spec.key() == key).map(Draft::of)
}

/// The fields only a wire has.
fn wire_fields(ui: &mut egui::Ui, draft: &mut Draft) {
    let handle = |field: &str| format!("dialog:harness_wire_specs:{field}");
    let mut gauges: Vec<(&str, String)> = GAUGES.iter().map(|awg| (*awg, format!("{awg} AWG"))).collect();
    gauges.push(("mm2", "mm² (by cross-section)".to_owned()));
    properties::named_choice(ui, "Gauge", "harness_wire_specs_gauge", &mut draft.gauge, &gauges, &handle("gauge"));
    properties::named_text(ui, "Area (mm²)", &mut draft.area, handle("area"));
    properties::named_text(ui, "OD (mm)", &mut draft.od, handle("od"));
    let mut insulations = vec![("", "Not set".to_owned())];
    insulations.extend(library::INSULATIONS.iter().map(|name| (*name, name.to_uppercase())));
    properties::named_choice(ui, "Insulation", "harness_wire_specs_insulation", &mut draft.insulation, &insulations, &handle("insulation"));
    properties::named_text(ui, "Max °C", &mut draft.temperature, handle("temperature"));
    properties::field(ui, "Colors", |ui| {
        ui.horizontal_wrapped(|ui| {
            for (code, name) in super::colors::WIRE_COLORS {
                let on = draft.colors.iter().any(|color| color == code);
                let swatch = controls::swatch_button(ui, true, &format!("{name} ({code})"), super::canvas::wire_color(code));
                if on {
                    ui.painter().rect_stroke(
                        swatch.rect.shrink(1.0),
                        4.0,
                        egui::Stroke::new(2.0, pcbcraft_chrome::Tokens::get().accent),
                        egui::StrokeKind::Inside,
                    );
                }
                pcbcraft_chrome::automation::publish(ui, &swatch, handle(&format!("color:{code}")));
                if swatch.on_hover_text(format!("{name} ({code})")).clicked() {
                    if on {
                        draft.colors.retain(|color| color != code);
                    } else {
                        draft.colors.push(code.to_owned());
                    }
                }
            }
        });
    });
}

/// The fields of one component (a wire is one), and the photo and datasheet file kept with it (`files`).
fn component_form(ui: &mut egui::Ui, draft: &mut Draft, files: &[std::path::PathBuf]) {
    let handle = |field: &str| format!("dialog:harness_wire_specs:{field}");
    properties::named_text(ui, "Name", &mut draft.name, handle("name"));
    properties::named_text(ui, "Manufacturer", &mut draft.manufacturer, handle("manufacturer"));
    properties::named_text(ui, "MPN", &mut draft.mpn, handle("mpn"));
    properties::named_text(ui, "PPN", &mut draft.ppn, handle("ppn"));
    properties::named_text(ui, "Description", &mut draft.description, handle("description"));
    if draft.kind == "wire" {
        wire_fields(ui, draft);
    }
    for (name, label, unit) in fields(&draft.kind.clone()) {
        let value = draft.fields.entry(name).or_default();
        if let Unit::Choice(choices) = unit {
            let mut options = vec![("", "Not set".to_owned())];
            options.extend(choices.iter().map(|choice| (*choice, (*choice).to_owned())));
            properties::named_choice(ui, label, &format!("harness_wire_specs_{name}"), value, &options, &handle(name));
        } else {
            properties::named_text(ui, label, value, handle(name));
        }
    }
    let price = if draft.kind == "wire" { "Price per m" } else { "Price" };
    properties::named_text(ui, price, &mut draft.price, handle("price"));
    properties::named_text(ui, "Datasheet link", &mut draft.datasheet, handle("datasheet"));
    // A file to attach at Save: typed, or chosen on the desktop.
    let file = |ui: &mut egui::Ui, label: &str, path: &mut String, field: &str, types: &[&str]| {
        properties::named_text(ui, label, path, handle(field));
        #[cfg(not(target_arch = "wasm32"))]
        if controls::named_button(ui, true, &format!("Choose {}…", label.to_lowercase()), handle(&format!("{field}:choose"))).clicked()
            && let Some(chosen) = rfd::FileDialog::new().set_title(label).add_filter(label, types).pick_file()
        {
            *path = chosen.display().to_string();
        }
        #[cfg(target_arch = "wasm32")]
        let _ = types;
    };
    file(ui, "Datasheet file", &mut draft.datasheet_file, "datasheet_file", &["pdf", "png", "jpg", "jpeg"]);
    file(ui, "Photo file", &mut draft.photo_file, "photo_file", &["png", "jpg", "jpeg"]);
    for path in files {
        let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        if path.parent().and_then(|folder| folder.file_name()).is_some_and(|folder| folder == "media") {
            if let Some(texture) = photo(ui.ctx(), path) {
                let size = texture.size_vec2();
                let image = ui.add(egui::Image::new((texture.id(), size * (160.0 / size.max_elem()).min(1.0))));
                pcbcraft_chrome::automation::publish(ui, &image, handle("photo"));
            }
        } else {
            ui.horizontal(|ui| {
                ui.label(format!("Datasheet: {name}"));
                if controls::named_button(ui, true, "Open datasheet", handle("datasheet_file:open")).clicked() {
                    let shown = path.display().to_string().replace('\\', "/");
                    ui.ctx().open_url(egui::OpenUrl::new_tab(format!("file:///{}", shown.trim_start_matches('/'))));
                }
            });
        }
    }
}
