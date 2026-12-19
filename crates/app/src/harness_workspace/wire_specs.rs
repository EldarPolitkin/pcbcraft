//! Libraries > Wire specs: a person's own wire specs. A spec is a native part of the harness wire
//! category (plus a manufacturer part record when it names a maker) in the writable library
//! `harness-parts`, a folder in the user data folder that this window makes on the first save.
//! Save and Delete run the live commands `app.wire_spec_save` and `app.wire_spec_delete`; the
//! list is `harness.catalog` with `kind: wire`, so it shows the bundled specs too (read only:
//! Duplicate makes an own copy). An edit publishes the next revision and keeps the older file (`<id>.r<N>.json`), so
//! a wire that took the spec before still resolves it.
use crate::{Dialog, PcbApp};
use pcbcraft_chrome::{controls, properties, shell};
use pcbcraft_engine::harness::{commands::CATALOG, library};
use serde_json::{Value, json};
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};

/// The library source and library ID of own harness parts.
pub(crate) const SOURCE: &str = "harness-parts";
#[cfg(not(target_arch = "wasm32"))]
const MANIFEST: &str = r#"{"format":"pcbcraft-library/1","id":"harness-parts","name":"My harness parts","license":"MIT OR Apache-2.0"}"#;
/// The gauges the dropdown offers, in AWG; `mm2` takes the cross-section field instead.
const GAUGES: [&str; 12] = ["10", "12", "14", "16", "18", "20", "22", "24", "26", "28", "30", "32"];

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

    /// Whether the Wire specs window may change or delete it.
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
    /// A new spec with the commonest gauge chosen.
    fn new() -> Self {
        Self { gauge: "22".into(), ..Self::default() }
    }

    /// The form of `spec`; an own spec keeps its ID, so Save publishes its next revision.
    fn of(spec: &Spec) -> Self {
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
            description: text("description"),
        }
    }

    /// The parameters of `app.wire_spec_save`, or which field does not read.
    fn params(&self) -> Result<Value, String> {
        let mut params = json!({"name": self.name.trim()});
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
        for (name, text) in
            [("price_per_m", &self.price), ("manufacturer", &self.manufacturer), ("mpn", &self.mpn), ("description", &self.description)]
        {
            if !text.trim().is_empty() {
                set(name, json!(text.trim()));
            }
        }
        Ok(params)
    }
}

/// The Wire specs window: the chosen row, the form and the last refusal.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Window {
    selected: Option<String>,
    draft: Draft,
    error: Option<String>,
    /// Delete was pressed once; the next press deletes.
    armed: bool,
}

impl Window {
    /// The window with a new spec in the form.
    pub(crate) fn new() -> Self {
        Self { selected: None, draft: Draft::new(), error: None, armed: false }
    }
}

/// A spec ID is lowercase letters, digits and dashes, so it is a safe file name.
#[cfg(not(target_arch = "wasm32"))]
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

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

    /// The desktop `app.wire_spec_save`.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn wire_spec_save(&mut self, params: &Value) -> Result<Value, String> {
        if self.library_sources.busy() || self.library_mutation_busy() {
            return Err("Finish the current library operation first.".into());
        }
        let root = self.wire_spec_root()?;
        let mut form = params.clone();
        // The live command takes the colours as one text, `RD,BK`; the record builder takes a list.
        if let Some(text) = params["colors"].as_str() {
            form["colors"] = json!(text.split(',').map(str::trim).filter(|code| !code.is_empty()).collect::<Vec<_>>());
        }
        let (id, next) = match params["id"].as_str() {
            Some(id) => {
                let current = Some(id).filter(|id| valid_id(id)).and_then(|id| revision(&root.join("parts").join(format!("{id}.json"))));
                (id.to_owned(), current.ok_or_else(|| format!("There is no own wire spec {id}."))? + 1)
            }
            None => {
                let name = form["name"].as_str().unwrap_or_default().to_lowercase();
                let mut slug: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
                slug = slug.split('-').filter(|word| !word.is_empty()).collect::<Vec<_>>().join("-");
                slug.truncate(48);
                let base = format!("wire-{}", if slug.is_empty() { "spec" } else { &slug });
                let free = |id: &String| files(&root, id).is_empty();
                (std::iter::once(base.clone()).chain((2..).map(|n| format!("{base}-{n}"))).find(free).unwrap_or(base), 1)
            }
        };
        let documents = library::wire_spec_documents(SOURCE, &id, next, &form)?;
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
        let loaded = write().and_then(|()| self.library_sources.adopt_folder(&mut self.session, SOURCE, &root)).and_then(|()| {
            let reference = serde_json::from_value(part.clone()).map_err(|error| error.to_string())?;
            library::wire_spec(self.session.libraries(), &reference).map(|_| ())
        });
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
        if self.library_sources.busy() || self.library_mutation_busy() {
            return Err("Finish the current library operation first.".into());
        }
        let root = self.wire_spec_root()?;
        let id = params["id"].as_str().filter(|id| valid_id(id)).unwrap_or_default();
        let found = files(&root, id);
        if id.is_empty() || found.is_empty() {
            return Err(format!("There is no own wire spec {}.", params["id"].as_str().unwrap_or_default()));
        }
        for path in found {
            std::fs::remove_file(&path).map_err(|error| format!("Could not delete {}: {error}", path.display()))?;
        }
        self.library_sources.adopt_folder(&mut self.session, SOURCE, &root)
    }

    /// The Wire specs window: the spec list with Add, Duplicate and Delete on the left, the form
    /// of the chosen spec on the right, Save and Close under them.
    pub(crate) fn wire_specs_dialog(&mut self, ctx: &egui::Context, mut window: Box<Window>) {
        let specs = specs(&mut self.session);
        let chosen = window.selected.as_ref().and_then(|key| specs.iter().find(|spec| spec.key() == *key)).cloned();
        // A bundled spec only reads; an own spec, or a new one, takes edits.
        let editable = chosen.as_ref().is_none_or(Spec::own);
        let (mut save, mut delete, mut close) = (false, false, false);
        let t = pcbcraft_chrome::Tokens::get();
        // Save and Close stay in the footer, in view however long the list and the form are.
        let body = |ui: &mut egui::Ui, window: &mut Box<Window>| {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(300.);
                    ui.horizontal(|ui| {
                        if controls::named_button(ui, true, "Add", crate::dialog_target!("harness_wire_specs", "add")).clicked() {
                            **window = Window::new();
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
                            let gauge = match (spec.row["gauge_awg"].as_i64(), spec.row["cross_section_milli"].as_i64()) {
                                (Some(awg), _) => format!("{awg} AWG"),
                                (None, Some(area)) => format!("{} mm²", decimal(area)),
                                _ => String::new(),
                            };
                            let place = if spec.own() { "own" } else { spec.part["library"].as_str().unwrap_or_default() };
                            let text = format!("{}  ·  {gauge}  ·  {place}", spec.name);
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
                    ui.add_enabled_ui(editable, |ui| form(ui, &mut window.draft));
                    if !editable {
                        ui.label(egui::RichText::new("A bundled spec only reads. Duplicate it to make your own.").color(t.text_dim));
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
        let closing = shell::form_dialog_width(ctx, "harness_wire_specs", "Wire specs", 860., &mut window, body, footer);
        if save {
            match window.draft.params().and_then(|params| self.wire_spec_save(&params)) {
                Ok(part) => {
                    let key = format!("{SOURCE}/{}", part["id"].as_str().unwrap_or_default());
                    let saved = specs_after(&mut self.session, &key);
                    *window = Window { selected: Some(key), draft: saved.unwrap_or_else(|| window.draft.clone()), error: None, armed: false };
                }
                Err(error) => window.error = Some(error),
            }
        }
        if delete && let Some(spec) = &chosen {
            match self.wire_spec_delete(&json!({"id": spec.part["id"]})) {
                Ok(()) => *window = Window::new(),
                Err(error) => window.error = Some(error),
            }
        }
        if !close && !closing {
            self.dialog = Dialog::HarnessWireSpecs(window);
        }
    }
}

/// The form of the spec `key` as the catalog now lists it, after a save.
fn specs_after(session: &mut pcbcraft_engine::Session, key: &str) -> Option<Draft> {
    specs(session).iter().find(|spec| spec.key() == key).map(Draft::of)
}

/// The fields of one spec.
fn form(ui: &mut egui::Ui, draft: &mut Draft) {
    let handle = |field: &str| format!("dialog:harness_wire_specs:{field}");
    properties::named_text(ui, "Name", &mut draft.name, handle("name"));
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
    properties::named_text(ui, "Price per m", &mut draft.price, handle("price"));
    properties::named_text(ui, "Maker", &mut draft.manufacturer, handle("manufacturer"));
    properties::named_text(ui, "MPN", &mut draft.mpn, handle("mpn"));
    properties::named_text(ui, "Description", &mut draft.description, handle("description"));
}
