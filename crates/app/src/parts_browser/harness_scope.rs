//! The Parts Catalog in Harness scope: the same window, search field, library list, Filters menu,
//! parts list, preview pane and Place button, over the connector parts `harness.catalog` lists.
//! Those parts have no symbol, so the rows come from the engine catalog reply and the preview
//! draws the mating face. The first row is the generic plug, which needs no part.
use super::*;
use pcbcraft_engine::harness::catalog as engine;
use serde_json::{Value, json};

/// What the catalog lists for the Harness workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Connector housings, for the Plug tool.
    Housing,
    /// Crimp contacts and terminals, for the Terminal tool.
    Contact,
}

impl Kind {
    /// The `kind` value of `harness.catalog`.
    fn name(self) -> &'static str {
        if self == Self::Housing { "housing" } else { "contact" }
    }
    /// The name and the cavity count of the generic row.
    fn generic(self) -> (&'static str, &'static str) {
        if self == Self::Housing { ("Generic plug", "4") } else { ("Generic terminal", "1") }
    }
}

/// What a confirmed Harness pick asks the host to run.
#[derive(Clone, Debug)]
pub(crate) struct HarnessPick {
    pub(crate) kind: Kind,
    /// The catalog part as `{library, id, revision}`; none for the generic row.
    pub(crate) part: Option<Value>,
    /// The MPN of the chosen manufacturer part, or empty.
    pub(crate) option: String,
    /// The chosen part configuration, or empty.
    pub(crate) config: String,
    /// The board header the plug mates: the pick runs `harness.plug_from_board`.
    pub(crate) footprint: Option<String>,
    /// The plug whose part changes: the pick runs `harness.set_item`.
    pub(crate) replace: Option<uuid::Uuid>,
}

/// The Filters menu choices of the Harness scope; each maps to one `harness.catalog` filter key.
#[derive(Clone, Debug, Default, PartialEq)]
struct Filters {
    cavities_min: Option<u64>,
    cavities_max: Option<u64>,
    gender: Option<&'static str>,
    sealing: Option<&'static str>,
    family: Option<String>,
    has_options: bool,
    has_mate: bool,
    show_obsolete: bool,
}

/// The state of an open Harness-scope catalog.
#[derive(Debug)]
pub(super) struct Scope {
    kind: Kind,
    footprint: Option<String>,
    replace: Option<uuid::Uuid>,
    filters: Filters,
    /// The chosen row's part; none is the generic row.
    chosen: Option<Value>,
    option: String,
    config: String,
    /// The Schematic catalog's search text, put back when this scope closes.
    pub(super) saved_query: String,
    /// The engine rows of the last query, for as long as the libraries and the query stay.
    cache: Option<(Arc<()>, String, Arc<Vec<Value>>)>,
    /// How many parts of the other kind the same query finds, for the category list.
    other: usize,
}

impl Scope {
    /// A scope with no filter and the generic row chosen.
    pub(super) fn new(kind: Kind, footprint: Option<String>, replace: Option<uuid::Uuid>, saved_query: String) -> Self {
        Self {
            kind,
            footprint,
            replace,
            filters: Filters::default(),
            chosen: None,
            option: String::new(),
            config: String::new(),
            saved_query,
            cache: None,
            other: 0,
        }
    }

    /// Whether the generic row shows: not when the pick must be a part (a mate or a part change).
    fn generic(&self) -> bool {
        self.footprint.is_none() && self.replace.is_none()
    }

    /// The `harness.catalog` rows for `query` over every library, cached per catalog generation.
    /// With a board header, only the housings whose mating link names it.
    fn rows(&mut self, query: &str, libraries: &library::sources::Catalog, project: Option<&pcbcraft_engine::Project>) -> Arc<Vec<Value>> {
        let f = &self.filters;
        let params = json!({"query":query,"kind":self.kind.name(),"limit":1000,"filter":{
            "cavities_min":f.cavities_min,"cavities_max":f.cavities_max,"gender":f.gender,"sealing":f.sealing,"family":f.family,
            "has_options":f.has_options,"has_mate":f.has_mate,"show_obsolete":f.show_obsolete}});
        let key = format!("{params}{:?}", self.footprint);
        if let Some((identity, cached, rows)) = &self.cache
            && Arc::ptr_eq(identity, &libraries.cache_identity())
            && *cached == key
        {
            return rows.clone();
        }
        let mut rows = engine::reply(libraries, &params).ok().and_then(|reply| reply["rows"].as_array().cloned()).unwrap_or_default();
        if let Some(footprint) = &self.footprint {
            let mates = engine::mating(libraries, project, &json!({"footprint":footprint})).ok();
            let named: Vec<&Value> =
                mates.iter().flat_map(|reply| reply["mates"].as_array().into_iter().flatten()).map(|mate| &mate["part"]).collect();
            rows.retain(|row| named.contains(&&row["part"]));
        }
        let other = if self.kind == Kind::Housing { Kind::Contact } else { Kind::Housing };
        let mut counted = params.clone();
        (counted["kind"], counted["limit"]) = (json!(other.name()), json!(0));
        self.other = engine::reply(libraries, &counted).ok().and_then(|reply| reply["total"].as_u64()).map_or(0, |total| total as usize);
        let rows = Arc::new(rows);
        self.cache = Some((libraries.cache_identity(), key, rows.clone()));
        rows
    }

    /// Choose `row` (none: the generic row) with its first manufacturer part and configuration.
    fn choose(&mut self, row: Option<&Value>) {
        let first = |key: &str, field: Option<&str>| {
            let item = row.and_then(|row| row[key].as_array()).and_then(|items| items.first());
            item.and_then(|item| field.map_or(item.as_str(), |field| item[field].as_str())).unwrap_or_default().to_owned()
        };
        (self.option, self.config) = (first("options", Some("mpn")), first("configurations", None));
        self.chosen = row.map(|row| row["part"].clone());
    }

    /// The Filters menu: one row of choices per `harness.catalog` filter key.
    fn filters_menu(&mut self, ui: &mut Ui, families: &[String]) {
        use pcbcraft_chrome::{automation::publish, controls};
        let button = controls::button(ui, "Filters…");
        publish(ui, &button, "catalog:filters");
        egui::Popup::menu(&button).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            let f = &mut self.filters;
            let counts = [2, 4, 6, 8, 12].map(|count| (count, count.to_string()));
            choice_row(ui, "Cavities, at least", "cavities_min", &mut f.cavities_min, &counts);
            choice_row(ui, "Cavities, at most", "cavities_max", &mut f.cavities_max, &counts);
            choice_row(ui, "Gender", "gender", &mut f.gender, &[("pin", "Pin".to_owned()), ("socket", "Socket".to_owned())]);
            choice_row(ui, "Sealing", "sealing", &mut f.sealing, &[("sealed", "Sealed".to_owned()), ("unsealed", "Unsealed".to_owned())]);
            let names: Vec<(String, String)> = families.iter().map(|family| (family.clone(), family.clone())).collect();
            choice_row(ui, "Family", "family", &mut f.family, &names);
            ui.separator();
            controls::named_checkbox(ui, &mut f.has_options, "Has manufacturer parts", "catalog:filters:has_manufacturer_parts");
            controls::named_checkbox(ui, &mut f.has_mate, "Has mating header", "catalog:filters:has_mate");
            controls::named_checkbox(ui, &mut f.show_obsolete, "Show obsolete", "catalog:filters:show_obsolete");
        });
    }

    /// The preview pane: the chosen part's mating face with its cavity names, the manufacturer
    /// part and configuration choices, and its facts.
    fn preview(&mut self, ui: &mut Ui, libraries: &library::sources::Catalog, rows: &[&Value], sources: &Value) {
        let Some(row) = self.chosen.as_ref().and_then(|part| rows.iter().find(|row| row["part"] == *part)).copied() else {
            if self.generic() {
                let (name, cavities) = self.kind.generic();
                chrome::title(ui, name);
                ui.label(format!("Cavities: {cavities}. No part: pick one later with Change part in Properties."));
            }
            return;
        };
        let text = |key: &str| row[key].as_str().unwrap_or_default().to_owned();
        properties::label_column(ui, ui.available_width() / 2., |ui| {
            chrome::title(ui, &text("name"));
            let record = engine::reply(libraries, &json!({"part":row["part"]})).ok();
            if let Some(face) = record.as_ref().map(|record| &record["part"]["face"]).filter(|face| face.is_object()) {
                ui.label("Mating face");
                let height = (ui.available_height() - 260.).clamp(96., 220.);
                let (rect, _) = properties::geometry_preview_sized(ui, "Mating face preview", false, height);
                paint_face(ui, rect, face);
            }
            egui::ScrollArea::vertical().id_salt("catalog_harness_preview").auto_shrink([false, false]).show(ui, |ui| {
                let options: Vec<(String, String)> = row["options"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|option| {
                        let mpn = option["mpn"].as_str().unwrap_or_default().to_owned();
                        (mpn.clone(), format!("{} {mpn}", option["manufacturer"].as_str().unwrap_or_default()))
                    })
                    .collect();
                if !options.is_empty() {
                    let shown: Vec<(&str, String)> = options.iter().map(|(key, name)| (key.as_str(), name.clone())).collect();
                    properties::named_choice(
                        ui,
                        "Manufacturer part",
                        ui.scope_id().with("catalog_harness_option"),
                        &mut self.option,
                        &shown,
                        "catalog:option",
                    );
                }
                let configurations: Vec<&str> = row["configurations"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                if !configurations.is_empty() {
                    let mut shown: Vec<(&str, String)> = vec![("", "None".to_owned())];
                    shown.extend(configurations.iter().map(|name| (*name, (*name).to_owned())));
                    properties::named_choice(
                        ui,
                        "Configuration",
                        ui.scope_id().with("catalog_harness_config"),
                        &mut self.config,
                        &shown,
                        "catalog:config",
                    );
                }
                let option = row["options"].as_array().into_iter().flatten().find(|option| option["mpn"] == self.option.as_str());
                let mut fact = |label: &str, value: String| {
                    if !value.is_empty() {
                        properties::field(ui, label, |ui| ui.label(value));
                    }
                };
                if self.kind == Kind::Housing {
                    fact("Cavities", format!("{} in {} row(s)", row["cavities"], row["rows"]));
                    fact("Pitch", pitch(row));
                }
                fact("Family", text("family"));
                fact("Gender", text("gender"));
                fact("Sealing", text("sealing"));
                let mates: Vec<&str> = row["mates"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                fact("Mating headers", mates.join(", "));
                fact("Lifecycle", text("lifecycle"));
                fact("PPN", option.and_then(|option| option["ppn"].as_str()).unwrap_or_default().to_owned());
                if let Some(link) = option.and_then(|option| option["datasheet"].as_str()).filter(|link| !link.is_empty()) {
                    properties::field(ui, "Datasheet", |ui| ui.hyperlink_to("Open", link));
                }
                ui.label(text("description"));
                properties::section(ui, "Source");
                ui.label(format!("{} · r{}", collection_name(&Collection::Library(text("library")), sources), row["part"]["revision"]));
            });
        });
    }
}

/// The pitch of a catalog row in millimetres, empty when it states none.
fn pitch(row: &Value) -> String {
    row["pitch_um"].as_i64().map(|um| format!("{:.2} mm", um as f64 / 1000.0)).unwrap_or_default()
}

/// One Filters row: `label`, Any, then each option; a click sets `value`. Options publish
/// `catalog:filters:{key}:{option}` and Any publishes `catalog:filters:{key}:any`.
fn choice_row<T: Clone + PartialEq + std::fmt::Display>(ui: &mut Ui, label: &str, key: &str, value: &mut Option<T>, options: &[(T, String)]) {
    use pcbcraft_chrome::automation::publish;
    ui.horizontal(|ui| {
        ui.label(label);
        let any = ui.selectable_label(value.is_none(), "Any");
        publish(ui, &any, format!("catalog:filters:{key}:any"));
        if any.clicked() {
            *value = None;
        }
        for (option, name) in options {
            let response = ui.selectable_label(value.as_ref() == Some(option), name);
            publish(ui, &response, format!("catalog:filters:{key}:{option}"));
            if response.clicked() {
                *value = Some(option.clone());
            }
        }
    });
}

/// Draw a mating face (`outline_um` and `cavities` of a `harness.catalog` part record) to scale
/// inside `rect`: the housing outline and a numbered circle per cavity, published as
/// `catalog:face:{cavity}`.
fn paint_face(ui: &Ui, rect: Rect, face: &Value) {
    let t = pcbcraft_chrome::Tokens::get();
    let point = |value: &Value| [value[0].as_i64().unwrap_or(0) as f32, value[1].as_i64().unwrap_or(0) as f32];
    let outline: Vec<[f32; 2]> = face["outline_um"].as_array().into_iter().flatten().map(point).collect();
    let (Some(low_x), Some(low_y)) = (outline.iter().map(|p| p[0]).reduce(f32::min), outline.iter().map(|p| p[1]).reduce(f32::min)) else { return };
    let (width, height) = (outline.iter().map(|p| p[0]).fold(low_x, f32::max) - low_x, outline.iter().map(|p| p[1]).fold(low_y, f32::max) - low_y);
    // The cavity names sit under the circles, so the drawing keeps a text line free below.
    let room = egui::vec2(rect.width(), (rect.height() - 14.).max(1.));
    let scale = (room.x / width.max(1.)).min(room.y / height.max(1.));
    let origin = rect.center_top() + egui::vec2(-width * scale / 2., (room.y - height * scale) / 2.);
    let at = |p: [f32; 2]| origin + egui::vec2((p[0] - low_x) * scale, (p[1] - low_y) * scale);
    let painter = ui.painter_at(rect.expand(2.));
    painter.add(egui::Shape::closed_line(outline.iter().map(|p| at(*p)).collect(), egui::Stroke::new(1.5, t.text_dim)));
    let small = egui::FontId::proportional(t.font_small);
    for cavity in face["cavities"].as_array().into_iter().flatten() {
        let name = cavity["name"].as_str().unwrap_or_default();
        let center = at(point(&cavity["at_um"]));
        let radius = (cavity["d_um"].as_i64().unwrap_or(0) as f32 * scale / 2.).max(3.);
        painter.circle(center, radius, t.canvas, egui::Stroke::new(1., t.text_dim));
        let inside = radius >= 8.;
        let (anchor, place) =
            if inside { (egui::Align2::CENTER_CENTER, center) } else { (egui::Align2::CENTER_TOP, center + egui::vec2(0., radius + 1.)) };
        painter.text(place, anchor, name, small.clone(), t.text);
        let pin = ui.interact(
            Rect::from_center_size(center, egui::Vec2::splat(radius * 2.)),
            ui.scope_id().with(("catalog_face", name)),
            egui::Sense::hover(),
        );
        pcbcraft_chrome::automation::publish(ui, &pin, format!("catalog:face:{name}"));
    }
}

impl PartsBrowser {
    /// Open the catalog in Harness scope: housings for the Plug tool or contacts for the Terminal
    /// tool. With `footprint` it lists only the housings that mate that board header; with
    /// `replace` the pick changes that plug's part. The Schematic search text is kept aside.
    pub(crate) fn open_harness(&mut self, kind: Kind, footprint: Option<String>, replace: Option<uuid::Uuid>) {
        let saved = match self.harness.take() {
            Some(scope) => scope.saved_query,
            None => std::mem::take(&mut self.query),
        };
        self.query.clear();
        self.harness = Some(Scope::new(kind, footprint, replace, saved));
        self.collection = Collection::All;
        self.open = true;
        self.focus = true;
        self.source = None;
    }

    /// Show the Harness-scope catalog, if it is open, and return the confirmed pick.
    pub(crate) fn show_harness(
        &mut self,
        ui: &Ui,
        libraries: &library::sources::Catalog,
        project: Option<&pcbcraft_engine::Project>,
    ) -> Option<Pick> {
        if !self.open {
            return None;
        }
        let mut scope = self.harness.take()?;
        let query = self.query.trim().to_owned();
        let all = scope.rows(&query, libraries, project);
        let sources = libraries.inspect();
        let rows: Vec<&Value> = all
            .iter()
            .filter(|row| match &self.collection {
                Collection::All => true,
                Collection::Library(id) => row["library"] == id.as_str(),
            })
            .collect();
        if scope.chosen.as_ref().is_some_and(|part| !rows.iter().any(|row| row["part"] == *part)) {
            scope.choose(None);
        }
        if scope.chosen.is_none() && !scope.generic() {
            scope.choose(rows.first().copied());
        }
        let mut families: Vec<String> =
            all.iter().filter_map(|row| row["family"].as_str()).filter(|family| !family.is_empty()).map(str::to_owned).collect();
        families.sort();
        families.dedup();
        if let Some(family) = scope.filters.family.clone().filter(|family| !families.contains(family)) {
            families.push(family);
        }
        self.focus_ids.clear();
        let enabled = scope.chosen.is_some() || scope.generic();
        let primary = if scope.replace.is_some() { "Replace" } else { "Place" };
        // The generic row first, then the catalog rows.
        let items: Vec<Option<&Value>> = scope.generic().then_some(None).into_iter().chain(rows.iter().map(|row| Some(*row))).collect();
        let (mut confirm, mut clicked) = (false, None);
        let action = chrome::parts_form_with(ui.ctx(), enabled, ui.is_enabled(), None, primary, |ui| {
            chrome::toolbar(ui, 1, |ui| {
                ui.horizontal(|ui| {
                    let width = (ui.available_width() - 80.).max(140.);
                    let size = egui::vec2(width, pcbcraft_chrome::Tokens::get().control_height);
                    ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Center), |ui| self.search(ui));
                    scope.filters_menu(ui, &families);
                });
            });
            let mut side_width = std::mem::take(&mut self.side_width);
            let mut preview_width = std::mem::take(&mut self.preview_width);
            chrome::panes(ui, &mut side_width, &mut preview_width, |ui, region| match region {
                chrome::Region::Libraries => {
                    pcbcraft_chrome::library_sources::heading(ui, "Categories", 2);
                    for (kind, name) in [(Kind::Housing, "Connector housing"), (Kind::Contact, "Crimp contact or terminal")] {
                        let count = if kind == scope.kind { rows.len() } else { scope.other };
                        let response = pcbcraft_chrome::library_sources::row(ui, scope.kind == kind, name, count);
                        pcbcraft_chrome::automation::publish(ui, &response, format!("catalog:category:{}", kind.name()));
                        // A mate or a part change keeps its kind.
                        if response.clicked() && scope.generic() && scope.kind != kind {
                            scope = Scope::new(kind, None, None, std::mem::take(&mut scope.saved_query));
                        }
                    }
                    pcbcraft_chrome::library_sources::heading(ui, "Libraries", collections(&sources).len());
                    pcbcraft_chrome::library_sources::list(ui, "catalog_libraries", |ui| {
                        for (collection, name) in collections(&sources) {
                            let count = match &collection {
                                Collection::All => all.len(),
                                Collection::Library(id) => all.iter().filter(|row| row["library"] == id.as_str()).count(),
                            };
                            let response = pcbcraft_chrome::library_sources::row(ui, self.collection == collection, &name, count);
                            pcbcraft_chrome::automation::publish(ui, &response, format!("catalog:library:{}", collection.key()));
                            if response.clicked() {
                                self.collection = collection;
                            }
                        }
                    });
                }
                chrome::Region::Results => {
                    pcbcraft_chrome::library_sources::heading(ui, "Parts", items.len());
                    let headers = [("Part", 3.), ("Cavities", 0.8), ("Pitch", 0.9), ("Family", 1.5), ("Library source", 1.5)];
                    chrome::part_table(ui, "catalog_harness_parts", &headers, &items, None, |ui, table, item| {
                        let selected = item.map(|row| &row["part"]) == scope.chosen.as_ref();
                        let (response, handle) = match item {
                            None => {
                                let (name, cavities) = scope.kind.generic();
                                (chrome::table_row(ui, table, &[name, cavities, "", "", ""], name, selected), "catalog:item:generic".to_owned())
                            }
                            Some(row) => {
                                let text = |key: &str| row[key].as_str().unwrap_or_default();
                                let cavities = row["cavities"].to_string();
                                let cells = [text("name"), cavities.as_str(), &pitch(row), text("family"), text("library")];
                                let part = &row["part"];
                                let key = Key::Part(
                                    text("library").to_owned(),
                                    part["id"].as_str().unwrap_or_default().to_owned(),
                                    part["revision"].as_u64().unwrap_or(1) as u32,
                                );
                                (
                                    chrome::table_row(ui, table, &cells, text("name"), selected).on_hover_text(text("description")),
                                    key.automation_handle(),
                                )
                            }
                        };
                        pcbcraft_chrome::automation::publish(ui, &response, handle);
                        if response.clicked() || response.double_clicked() {
                            clicked = Some(item.cloned());
                        }
                        confirm |= response.double_clicked();
                    });
                }
                chrome::Region::Preview => scope.preview(ui, libraries, &rows, &sources),
            });
            self.side_width = side_width;
            self.preview_width = preview_width;
            confirm |= ui.is_enabled() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !egui::Popup::is_any_open(ui.ctx());
        });
        if let Some(row) = clicked {
            scope.choose(row.as_ref());
        }
        let pick = HarnessPick {
            kind: scope.kind,
            part: scope.chosen.clone(),
            option: scope.option.clone(),
            config: scope.config.clone(),
            footprint: scope.footprint.clone(),
            replace: scope.replace,
        };
        self.harness = Some(scope);
        if !ui.is_enabled() {
            return None;
        }
        if action.close {
            self.close(ui.ctx());
            return None;
        }
        if action.libraries {
            self.close(ui.ctx());
            return Some(Pick::Libraries);
        }
        if (action.primary || confirm) && enabled {
            self.close(ui.ctx());
            return Some(Pick::Harness(pick));
        }
        None
    }
}
