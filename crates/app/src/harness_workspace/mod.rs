//! The Harness workspace: a project-scoped service pane for wire harnesses. Every action runs an
//! engine `harness.*` command, so the GUI and MCP share one revision check and one undo history.
mod board_pick;
mod browser;
mod camera;
pub(crate) mod canvas;
mod check_pane;
mod colors;
pub(crate) mod dialogs;
pub(crate) mod face;
pub(crate) mod layout;
mod menus;
mod outputs;
pub(crate) use outputs::{formats as output_formats, tables as output_tables, title as output_title};
#[cfg(not(target_arch = "wasm32"))]
mod photo_file;
mod props;
mod section;

/// Is this a view action that the Harness panes dispatch without an editor command or shortcut?
#[cfg(test)]
pub(crate) fn is_view_toggle(action: &str) -> bool {
    section::Toggles::default().flip(action)
}
mod style;
mod tables;
pub(crate) mod tools;
pub(crate) mod wire_specs;

use crate::{Dialog, PcbApp, ViewId, editor_windows, keymap};
use pcbcraft_chrome::workspace::{self, Placement, RibbonTool, ToolIcon};
use pcbcraft_engine::harness::commands::{
    ADD_INLINE, ADD_NODE, ADD_NOTE, ADD_PLUG, ADD_SEGMENT, ADD_SPLICE, ADD_VARIANT, ADD_WIRE, AUTO_LAYOUT, CAVITY_LOADS, CHECK, CREATE,
    CROSS_SECTION, DELETE, DELETE_ITEMS, DRESS, EXPORT, FIT_SEGMENT, FRAME, GROUP, MATE, MOVE_CONNECTIONS, PLUG_FROM_BOARD, RENAME, ROUTE_WIRE,
    SET_CAVITY, SET_ITEM, SET_SIGNALS, SET_WAYPOINTS, SPLIT_SEGMENT, TRACE,
};
use pcbcraft_engine::harness::{Harness, model::End};
use serde_json::json;
use uuid::Uuid;

/// The gauge and colour a wire drawn with the Wire tool starts with; the table edits them after.
const NEW_WIRE: (u8, &str) = (20, "BK");
/// The height of the Wires card around its rows (title, column heads, frame) and of one row.
const WIRES_CARD: f32 = 88.0;
const WIRES_ROW: f32 = 26.0;
/// The height of the Wires card docked at the bottom with its rows folded away: its title row.
const WIRES_FOLDED: f32 = 40.0;
/// The cavity count of a connector placed with the Plug tool.
const NEW_PLUG_CAVITIES: u64 = 4;
/// The harness-basics parts the Covering, Clip and Label tools add.
const DRESS_PARTS: [&str; 3] = ["sleeve-braid-10", "clip-fir-tree-8-12", "label-sleeve-6"];

/// What a click on the canvas or the table asks for.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Action {
    /// Select a plug or wire, or clear the selection.
    Select(Option<Uuid>),
    /// Add an item to the selection, or take it out (a Ctrl or Shift click on a table row or on
    /// the canvas).
    Toggle(Uuid),
    /// Plug (true) or unplug (false) a cavity, by its `X1:6` endpoint.
    PlugCavity(String, bool),
    /// A cavity was clicked, by its `X1:6` endpoint.
    Cavity(String),
    /// A layout node was clicked, by its name.
    Node(String),
    /// The layout background was clicked, at this drawing position in micrometres.
    Layout([i64; 2]),
    /// A segment was clicked, by its `N1-N2` name, this fraction along it from its first node, at
    /// this drawing position.
    Segment(String, f32, [i64; 2]),
    /// A drag ran along a segment, by its name, between these fractions of it.
    Range(String, f32, f32),
    /// Move a covering along its segment, preserving its length.
    MoveCovering(Uuid, i64, i64),
    /// A check finding was clicked, by its index in the report: select and zoom to its items.
    Finding(usize),
    /// A drag from one cavity to another, by their `X1:6` endpoints: add a wire between them.
    Connect(String, String),
    /// A Ctrl-drag from one cavity to another: move every wire end on the first to the second.
    MoveConnections(String, String),
    /// A drag from one layout node to another, by their names, with the drawn distance in
    /// micrometres: add a segment and route the wires it joins.
    Join(String, String, i64),
    /// A right click on a segment, by its name, this fraction along it, at this drawing position:
    /// split it with a new node.
    Split(String, f32, [i64; 2]),
    /// New bend points of a wire or a segment, by its UUID.
    Waypoints(Uuid, Vec<[i64; 2]>),
    /// Pin the cross-section card of a segment beside its bundle, by its UUID.
    Pin(Uuid),
    /// Remove a pinned cross-section card, by its segment's UUID.
    Unpin(Uuid),
    /// The wiring canvas background was clicked, at this canvas position in micrometres.
    Canvas([i64; 2]),
    /// Set the card fields of a plug (rotation, card width, shell), by its UUID.
    PlugFields(Uuid, serde_json::Value),
    /// Mark a cavity not connected (true) or clear the mark, by its `X1:6` endpoint.
    CavityNc(String, bool),
    /// Ctrl+V of a signal column on a cavity, by its `X1:6` endpoint, with the pasted text.
    Paste(String, String),
    /// Set a frame's collapsed or locked flag, by its designator.
    FrameFields(String, serde_json::Value),
    /// A note, a plug card, a splice (canvas position) or a layout node (drawing position) was
    /// dragged to this position in micrometres, by its UUID.
    Moved(Uuid, [i64; 2]),
    /// The Fit button of a segment drawn off its length, by its UUID: move its far end to match.
    FitSegment(Uuid),
    /// A menu row: run this `harness.*` command with these parameters, as one undo step.
    Command(&'static str, serde_json::Value),
    /// A menu row: select this item and open the Properties card on it, with the keyboard in the
    /// named field (none when empty).
    Edit(Uuid, &'static str),
    /// A menu row: select these items.
    SelectMany(Vec<Uuid>),
    /// The Mate with header row of a plug's menu, by its UUID: list the board's connectors to pick from.
    MatePick(Uuid),
    /// A menu row: select this wire and light every wire on its net.
    Highlight(Uuid),
    /// A plug or splice with no node was clicked on the layout, by its designator and UUID, at
    /// this drawing position: the Node tool drops a node on it there.
    Unplaced(String, Uuid, [i64; 2]),
}

/// The pointer tool of the canvas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Tool {
    #[default]
    Select,
    /// Click a cavity, then another, to add a wire.
    Wire,
    /// Click the layout to add a node there.
    Node,
    /// Click a node, then another, to join them with a segment of the typed length.
    Segment,
    /// Drag along a segment to cover that range with a braided sleeve.
    Covering,
    /// Click a segment to put a clip there.
    Clip,
    /// Click a segment to put a label with the typed text there.
    Label,
    /// Click a cavity or a wire to trace its signal through the harness and the mated boards.
    Trace,
    /// Click a wire to put a diode on it.
    Diode,
    /// Click a wire to put a resistor on it.
    Resistor,
    /// Click the wiring canvas to put a note there.
    Note,
}

/// The Harness workspace's ribbon tabs, in order.
pub(crate) const TABS: [&str; 7] = ["Capture", "Layout", "Analyze", "Outputs", "Import", "Libraries", "View"];
const LAYOUT_TAB: usize = 1;
const ANALYZE_TAB: usize = 2;
const OUTPUTS_TAB: usize = 3;
const IMPORT_TAB: usize = 4;
const LIBRARIES_TAB: usize = 5;
const VIEW_TAB: usize = 6;
/// The ribbon icon of each [`outputs::OUTPUTS`] button, in its order.
const OUTPUT_ICONS: [&str; 10] =
    ["wiring", "layout", "formboard", "labels", "wires-table", "wire-list", "loading-table", "test-netlist", "cut-list", "formboard-data"];

/// One pane's harness presentation: the harness it shows and its ribbon tab.
#[derive(Clone, Debug, Default)]
pub(super) struct State {
    harness: Option<Uuid>,
    tab: usize,
    /// Whether the pane shows the Layout page and not the Capture page. The Capture and Layout
    /// tabs, a layout tool and Fit set it; any other tab keeps the page the user is on.
    layout: bool,
    tool: Tool,
    /// The first end of the wire being drawn, such as `X1:6`.
    pending: Option<String>,
    /// The plug or wire selected on the canvas and in the table.
    selection: Option<Uuid>,
    /// More wires selected with Ctrl or Shift in the table, for the group and splice tools.
    marked: Vec<Uuid>,
    /// The `harness.export` kind whose preview the pane shows instead of the canvas and the table.
    output: Option<&'static str>,
    /// The page of that preview the pane shows, from 0.
    output_page: usize,
    /// Whether the pane lists the board's connectors for Plug from board.
    board_pick: bool,
    /// The plug the pane lists the board's connectors for, to mate it with one.
    mate_pick: Option<Uuid>,
    /// The length, plus and minus tolerance in mm the Segment tool gives a new segment, as typed.
    segment_mm: [String; 3],
    /// The text the Label tool gives a new label, as typed.
    label_text: String,
    /// Whether the Properties card had a Tool section at the last paint: a tool that starts to
    /// ask for input opens the card once, and the user may close it after that.
    tool_asked: bool,
    /// Whether the Analyze tab shows the Fit table beside the layout.
    fit: bool,
    /// The last `harness.check` report, shown under the canvas on the Analyze tab.
    check: Option<serde_json::Value>,
    /// The check finding clicked, and the items the canvas zooms to for it.
    finding: Option<usize>,
    focus: Vec<Uuid>,
    /// The hops of the last `harness.follow_signal` of the Trace tool, highlighted on the canvas.
    trace: Vec<serde_json::Value>,
    /// The variant the pane shows, checks and exports; `None` is the full harness.
    variant: Option<String>,
    /// Whether the wiring canvas squares the selected wire's bend points on its next paint.
    tidy: bool,
    /// The view toggles of the canvases.
    view: section::Toggles,
    /// The active cross-section: a floating card, or the pinned card to bring to the front.
    section: Option<Uuid>,
    /// The segments whose cross-section cards are pinned beside their bundles on the layout.
    pinned: Vec<Uuid>,
    /// The read-only replies the pane paints from, kept per revision.
    cache: Cache,
    /// The camera of the wiring canvas, then of the layout canvas.
    camera: [camera::Camera; 2],
    /// The part of the canvas each of the two drawings is framed in.
    frame: [Option<camera::Frame>; 2],
    /// A camera move to apply on the next paint.
    navigate: Option<camera::Navigate>,
    /// The Browser card: folded branches and the search text.
    browser: browser::State,
    /// The Properties card: the fields being typed, and whether the card is folded.
    props: props::Draft,
    props_collapsed: bool,
    /// Whether the Wires card (the from-to table) is folded to its title row.
    table_collapsed: bool,
    /// Where the pane last put the Wires card by itself. While the card is still there, it
    /// follows the pane size and the wire count; a drag, a resize or a dock makes it the user's.
    wires_auto: Option<workspace::panels::PanelState>,
    /// The harnesses whose Layout view this pane has opened: a first open on an empty layout
    /// builds it from the wiring, once.
    laid_out: Vec<Uuid>,
    /// The pointer's position on the canvas in micrometres, and the points between grid points
    /// there, as last painted: the status bar shows them.
    pointer_um: Option<[i64; 2]>,
    grid_step: f32,
}

/// The replies of the read-only commands the pane paints from (cavity loads, cross sections, the
/// output preview), kept while the project revision, the harness and the variant stay the same.
// shortcut: a library reload that keeps the revision keeps the old loads until the next edit; key on the library state too if that shows.
#[derive(Clone, Debug, Default)]
pub(super) struct Cache {
    key: Option<(u64, Uuid, Option<String>)>,
    replies: std::collections::BTreeMap<String, Result<serde_json::Value, String>>,
}

impl Cache {
    /// The reply named `name` for `key`, running `run` only when it is not kept yet.
    pub(super) fn get(
        &mut self,
        key: (u64, Uuid, Option<String>),
        name: String,
        run: impl FnOnce() -> Result<serde_json::Value, String>,
    ) -> Result<serde_json::Value, String> {
        if self.key.as_ref() != Some(&key) {
            self.key = Some(key);
            self.replies.clear();
        }
        self.replies.entry(name).or_insert_with(run).clone()
    }
}

impl State {
    /// Duplicate the presentation for a split or a new window.
    pub(super) fn fork(&self) -> Self {
        self.clone()
    }

    /// The harness this pane shows, for `app.inspect_editor`.
    pub(super) fn inspect(&self) -> serde_json::Value {
        let tool = match self.tool {
            Tool::Select => "select",
            Tool::Wire => "wire",
            Tool::Node => "node",
            Tool::Segment => "segment",
            Tool::Covering => "covering",
            Tool::Clip => "clip",
            Tool::Label => "label",
            Tool::Trace => "trace",
            Tool::Diode => "diode",
            Tool::Resistor => "resistor",
            Tool::Note => "note",
        };
        let trace: Vec<_> = self.trace.iter().map(|hop| hop["designator"].clone()).collect();
        json!({"harness": self.harness, "tool": tool, "pending": self.pending, "selection": self.selection, "marked": self.marked, "page": if self.layout { "layout" } else { "capture" }, "bom": self.output == Some("bom"), "output": self.output, "output_page": self.output.map(|_| self.output_page), "output_format": self.output.map(|_| "pdf"), "board_pick": self.board_pick, "fit": self.fit, "check": self.check.as_ref().map(|report| report["counts"].clone()), "finding": self.finding, "focus": self.focus, "trace": trace, "variant": self.variant, "view": self.view.inspect(), "section": self.section, "pinned": self.pinned, "table_collapsed": self.table_collapsed, "camera": self.camera[usize::from(self.laying_out())].inspect()})
    }

    /// Whether the pane shows the layout canvas (the Layout page) and not the wiring canvas.
    fn laying_out(&self) -> bool {
        self.layout
    }

    /// Show ribbon tab `tab`. The Capture and Layout tabs open their page; any other tab keeps
    /// the page the user is on.
    fn show_tab(&mut self, tab: usize) {
        self.tab = tab;
        match tab {
            0 => self.layout = false,
            LAYOUT_TAB => self.layout = true,
            _ => {}
        }
    }

    /// Show `variant` of the harness (`None` for the full harness) with nothing selected.
    fn show_variant(&mut self, variant: Option<String>) {
        (self.variant, self.selection, self.pending, self.check, self.finding, self.section) = (variant, None, None, None, None, None);
        self.marked.clear();
        self.focus.clear();
    }

    /// Every selected item: the selection, then the marked wires.
    fn chosen(&self) -> Vec<Uuid> {
        self.selection.into_iter().chain(self.marked.iter().copied()).collect()
    }
}

/// The first `Harness N` name that no harness in the project uses, without regard to case.
fn next_name(project: &pcbcraft_engine::Project) -> String {
    let taken: std::collections::BTreeSet<_> = project.harnesses().map(|harness| harness.name.to_lowercase()).collect();
    (1..).map(|n| format!("Harness {n}")).find(|name| !taken.contains(&name.to_lowercase())).unwrap_or_default()
}

impl PcbApp {
    /// Place a Harness pane through the same workspace choices as Manufacturing. It needs an open project.
    pub(super) fn place_harness(&mut self, ctx: &egui::Context, placement: Placement) -> Result<(), String> {
        if self.session.project().is_none() {
            return Err("Open or create a project to use this workspace.".into());
        }
        let source = self.views.active.id();
        let (id, host) = match placement {
            Placement::Here => (source, self.views.host),
            Placement::Beside => (self.views.open_beside(source).ok_or("Could not create a Harness pane.")?, self.views.host),
            Placement::Window if !crate::IN_BROWSER => {
                let host = self.views.open_window(source).ok_or("Could not create a Harness window.")?;
                (self.views.hosts[&host].focused, host)
            }
            Placement::Window => return Err("Native windows are unavailable in the browser.".into()),
        };
        let view = self.views.view_mut(id).ok_or("Harness pane is unavailable.")?;
        view.release_input();
        view.definition = None;
        view.library = None;
        view.render = None;
        view.manufacturing = None;
        view.harness.get_or_insert_with(State::default);
        self.library_editors.focus(None)?;
        self.home = false;
        if host == self.views.host {
            self.activate_editor(ctx, id);
        }
        ctx.send_viewport_cmd_to(editor_windows::viewport(host), egui::ViewportCommand::Focus);
        self.repaint_editors(ctx);
        Ok(())
    }

    /// Run `harness.create` at the current revision with the next free name, as one undo step,
    /// and show the new harness in pane `id`. A refusal shows in the status bar.
    pub(super) fn new_harness(&mut self, id: ViewId) {
        let Some(project) = self.session.project() else { return };
        let name = next_name(project);
        let before: Vec<_> = project.harnesses().map(|harness| harness.id).collect();
        let params = json!({"name": name, "expected_revision": self.session.revision()});
        if self.run_project_command(CREATE, &params, None).is_some() {
            return;
        }
        let created = self.session.project().and_then(|project| project.harnesses().map(|harness| harness.id).find(|id| !before.contains(id)));
        if let Some(state) = self.views.view_mut(id).and_then(|view| view.harness.as_mut()) {
            state.harness = created;
        }
    }

    /// Paint the focused Harness pane with the standard shell: app bar, ribbon, status bar and panes.
    pub(super) fn harness_frame(&mut self, ui: &mut egui::Ui, integrated: bool) -> egui::Rect {
        let ctx = ui.ctx().clone();
        let enabled = matches!(self.dialog, Dialog::None) && !self.files.busy() && !self.project_action_pending();
        if enabled {
            self.harness_shortcuts(&ctx);
            // The generic `shortcuts` never runs here, so the application chords run on their own.
            if ctx.input(|input| input.focused) && !ctx.egui_wants_keyboard_input() && !egui::Popup::is_any_open(&ctx) {
                self.application_shortcuts(&ctx);
            }
        }
        let previous = std::mem::replace(&mut self.integrated_titlebar, integrated);
        self.app_bar(ui, enabled);
        self.integrated_titlebar = previous;
        let area = ui
            .add_enabled_ui(enabled, |ui| {
                self.harness_ribbon(ui);
                let name = self.session.project().map_or("No project open", |project| project.name.as_str());
                // The Schematic status bar's right end, on the Harness grid and camera. A harness
                // is dimensioned in millimetres, so the readouts are too, whatever the board unit.
                let unit = pcbcraft_chrome::units::Unit::Mm;
                let (mut spacing, mut snap) = (self.preferences.harness_grid_nm, self.preferences.harness_grid_snap);
                let style =
                    if self.preferences.harness_grid_visible { self.preferences.harness_grid_style } else { pcbcraft_chrome::grid::Style::Off };
                let state = self.views.active.harness.as_ref();
                let shown = state.map(|state| (state.camera[usize::from(state.laying_out())].zoom, state.pointer_um));
                let every = state.and_then(|state| pcbcraft_chrome::grid::shown_every(state.grid_step)).unwrap_or(1);
                pcbcraft_chrome::shell::status_bar(
                    ui,
                    |ui| {
                        ui.scope(|ui| {
                            ui.set_max_width(ui.available_width() * 0.4);
                            ui.label(pcbcraft_chrome::shell::dim(name));
                        });
                        // What a drag from the cavity under the pointer does, while nothing else is said.
                        let hint = ui.data(|data| data.get_temp::<String>(canvas::hint_id()));
                        let notice = if self.message.is_none() { hint.or_else(|| self.file_notice.clone()) } else { self.file_notice.clone() };
                        pcbcraft_chrome::shell::status_message(ui, self.message.as_deref(), notice.as_deref());
                    },
                    |ui| {
                        // Right to left, as on the Schematic: unit, grid, zoom, pointer.
                        ui.label(pcbcraft_chrome::shell::dim(unit.symbol()));
                        pcbcraft_chrome::grid::spacing_menu(
                            ui,
                            &mut spacing,
                            &mut snap,
                            &crate::preferences::HARNESS_GRID_PRESETS_NM,
                            crate::preferences::HARNESS_GRID_DEFAULT_NM,
                            every,
                            unit,
                            style,
                        );
                        if let Some((zoom, pointer)) = shown {
                            ui.label(pcbcraft_chrome::shell::dim(format!("{:.0} %", zoom * 100.0)))
                                .on_hover_text("Canvas zoom; 100 % shows the whole harness");
                            if let Some([x, y]) = pointer {
                                let readout = |um: i64| pcbcraft_chrome::units::readout(um * 1000, unit);
                                ui.label(pcbcraft_chrome::shell::dim(format!("X {}  Y {}", readout(x), readout(y))))
                                    .on_hover_text("Pointer position on the canvas");
                            }
                        }
                        #[cfg(not(target_arch = "wasm32"))]
                        if self.live_control.is_some() {
                            ui.label(pcbcraft_chrome::shell::dim("Local MCP enabled"));
                        }
                    },
                );
                (self.preferences.harness_grid_nm, self.preferences.harness_grid_snap) = (spacing, snap);
                let area = ui.available_rect_before_wrap();
                self.editor_workspace(ui, area);
                // The Parts Catalog in Harness scope: Plug, Terminal, a mated board header and Change part.
                match self.parts.show_harness(ui, self.session.libraries(), self.session.project()) {
                    Some(crate::parts_browser::Pick::Harness(pick)) => self.harness_catalog_pick(pick),
                    Some(crate::parts_browser::Pick::Libraries) => self.open_library_workspace(ui.ctx()),
                    _ => {}
                }
                #[cfg(not(target_arch = "wasm32"))]
                if self.views.host == self.views.main {
                    self.host_assistant(&ctx, Some(area), enabled, self.session.project().is_some());
                }
                area
            })
            .inner;
        let dialog_host = self.dialog_host();
        if self.views.host == dialog_host {
            self.project_dialogs(&ctx);
        }
        area
    }

    /// The Harness ribbon: Capture holds New harness, Cable, Twisted pair and Shield (on the
    /// selected wires), Place with Plug, Terminal and Plug from board (which lists the board's
    /// connectors), Connect with Splice, and Modify with Spare; Outputs holds Drawings (Formboard,
    /// Labels) and Data (BOM, Loading tables, Test netlist, Cut list), each a preview with Export;
    /// Import holds the WireViz and from-to sheet imports; View holds the grid (Display), the
    /// Browser and Properties panels and the pane layout tools. Each tool draws its own icon. Layout holds Topology with Node,
    /// Segment and Route (the selected wire on its tree path), and Dress with Covering, Clip and
    /// Label. Analyze holds Check with Run check, Trace (click a cavity or wire to highlight its
    /// signal path) and Board changes (the review dialog), and Fit, the bundle diameter table.
    fn harness_ribbon(&mut self, ui: &mut egui::Ui) {
        let entries = self.workspace_entries();
        let search = self.command_search_shortcut();
        let id = self.views.active.id();
        let docked = self.views.host == self.views.main;
        let can_create = self.session.project().is_some() && self.session.available(CREATE);
        let can_edit = can_create && self.views.active.harness.as_ref().is_some_and(|state| state.harness.is_some());
        let has_board = self.session.project().is_some_and(|project| project.board_target().is_some());
        let shown = self.views.active.harness.as_ref().and_then(|state| state.harness).and_then(|id| self.session.project()?.harness(id).cloned());
        let Some(state) = self.views.active.harness.as_mut() else { return };
        let wires: Vec<Uuid> =
            state.chosen().into_iter().filter(|id| shown.as_ref().is_some_and(|harness| harness.wires.iter().any(|wire| wire.id == *id))).collect();
        let mut tab = state.tab;
        let capture = [
            tool(ToolIcon::Harness("new-harness"), "New harness", "Create an empty harness in the project", can_create),
            tool(
                ToolIcon::Harness("cable"),
                "Cable",
                "Group the selected wires into a multicore cable (Ctrl-click rows to select)",
                can_edit && !wires.is_empty(),
            ),
            tool(ToolIcon::Harness("twisted-pair"), "Twisted pair", "Twist the two selected wires into a pair", can_edit && wires.len() == 2),
            tool(ToolIcon::Harness("shield"), "Shield", "Put a shield over the selected wires", can_edit && !wires.is_empty()),
        ];
        let imports = [
            tool(
                ToolIcon::Harness("import-wireviz"),
                "WireViz",
                "Create a harness from a WireViz YAML file",
                can_create && self.harness_import.is_none(),
            ),
            tool(
                ToolIcon::Harness("import-fromto"),
                "From-to sheet",
                "Add the wires of a CSV or TSV from-to table to this harness",
                can_edit && self.harness_import.is_none(),
            ),
        ];
        let mut place = [
            tool(ToolIcon::Harness("plug"), "Plug", "Pick a connector in the Parts Catalog and add it to the harness", can_edit),
            tool(ToolIcon::Harness("terminal"), "Terminal", "Pick a terminal in the Parts Catalog and add it to the harness", can_edit),
            tool(
                ToolIcon::Harness("plug-from-board"),
                "Plug from board",
                "Add a plug copied from a board connector, mated with it",
                can_edit && has_board,
            ),
        ];
        place[2].active = state.board_pick;
        let mut connect = [
            tool(ToolIcon::Select, "Select", "Select plugs and wires", can_edit),
            tool(ToolIcon::Harness("wire"), "Wire", "Click a cavity, then another, to add a wire", can_edit),
            tool(
                ToolIcon::Delete,
                "Delete",
                "Delete the selection: plugs, wires, nodes or segments (Delete key); a two-way node or a splice of two wires merges its halves",
                can_edit && state.selection.is_some(),
            ),
            tool(ToolIcon::Harness("splice"), "Splice", "Join the selected wires in a splice", can_edit && wires.len() >= 2),
        ];
        let framed: Vec<Uuid> = state
            .chosen()
            .into_iter()
            .filter(|item| shown.as_ref().is_some_and(|harness| harness.plugs.iter().any(|plug| plug.id == *item)))
            .collect();
        let mut inline = [
            tool(ToolIcon::Harness("diode"), "Diode", "Click a wire to put a diode on it; it stops the signal there", can_edit),
            tool(ToolIcon::Harness("resistor"), "Resistor", "Click a wire to put a resistor on it; it stops the signal there", can_edit),
            tool(ToolIcon::Harness("note"), "Note", "Click the wiring canvas to put a note there", can_edit),
            tool(
                ToolIcon::Harness("frame"),
                "Frame",
                "Box the selected plugs in a named frame (Ctrl-click to select several)",
                can_edit && !framed.is_empty(),
            ),
        ];
        for (index, mode) in [Tool::Diode, Tool::Resistor, Tool::Note].into_iter().enumerate() {
            inline[index].active = state.tool == mode;
        }
        let spare = shown.as_ref().and_then(|harness| harness.wires.iter().find(|wire| Some(wire.id) == state.selection)).map(|wire| wire.spare);
        let mut modify =
            [tool(ToolIcon::Harness("spare"), "Spare", "Mark the selected wire as a spare, or clear the mark", can_edit && spare.is_some())];
        modify[0].active = spare == Some(true);
        let mut products: Vec<_> = outputs::OUTPUTS
            .iter()
            .zip(OUTPUT_ICONS)
            .map(|(&(_, label, description, _), icon)| tool(ToolIcon::Harness(icon), label, description, can_edit))
            .collect();
        for (product, output) in products.iter_mut().zip(outputs::OUTPUTS) {
            product.active = state.output == Some(output.0);
        }
        let (drawings, data) = products.split_at(outputs::DRAWINGS);
        connect[0].active = state.tool == Tool::Select;
        connect[1].active = state.tool == Tool::Wire;
        let selected_wire = shown.as_ref().is_some_and(|harness| harness.wires.iter().any(|wire| Some(wire.id) == state.selection));
        let mut topology = [
            tool(ToolIcon::Harness("node"), "Node", "Click the layout to add a node", can_edit),
            tool(ToolIcon::Harness("segment"), "Segment", "Click a node, then another, to join them with a segment of the typed length", can_edit),
            tool(ToolIcon::Harness("route"), "Route", "Route the selected wire on the segments between its end nodes", can_edit && selected_wire),
            tool(
                ToolIcon::Harness("tidy"),
                "Tidy",
                "Square the bend points of the selected segment, or of the selected wire on the wiring canvas",
                can_edit
                    && (selected_wire
                        || shown.as_ref().is_some_and(|harness| harness.segments.iter().any(|segment| Some(segment.id) == state.selection))),
            ),
            tool(
                ToolIcon::Harness("auto-layout"),
                "Auto layout",
                "Place a node at every plug and splice that has none, join each wired pair with a segment and route the wires",
                can_edit,
            ),
        ];
        topology[0].active = state.tool == Tool::Node;
        topology[1].active = state.tool == Tool::Segment;
        let mut dress = [
            tool(ToolIcon::Harness("covering"), "Covering", "Drag along a segment to cover that range with a braided sleeve", can_edit),
            tool(ToolIcon::Harness("clip"), "Clip", "Click a segment to put a fir-tree clip there", can_edit),
            tool(ToolIcon::Harness("label"), "Label", "Click a segment to put a label with the typed text there", can_edit),
        ];
        for (index, mode) in [Tool::Covering, Tool::Clip, Tool::Label].into_iter().enumerate() {
            dress[index].active = state.tool == mode;
        }
        let mut check = [
            tool(ToolIcon::Harness("check"), "Run check", "Run the harness check rules and list the findings under the canvas", can_edit),
            tool(ToolIcon::Harness("trace"), "Trace", "Click a cavity or a wire to highlight its signal path here and on the board", can_edit),
            tool(
                ToolIcon::Harness("board-changes"),
                "Board changes",
                "Review what changed on the mated board headers and apply it",
                can_edit && has_board,
            ),
        ];
        check[1].active = state.tool == Tool::Trace;
        let mut fit = [tool(ToolIcon::Harness("fit"), "Fit", "Show the bundle diameter of each segment and the fill of each covering", can_edit)];
        fit[0].active = state.fit;
        let release =
            [tool(ToolIcon::Harness("release"), "Release revision", "Check the harness and release its revision with the full output set", can_edit)];
        let variant = [tool(ToolIcon::Harness("variant"), "New variant", "Add a variant of the harness that omits the selected items", can_edit)];
        let libraries = [tool(
            ToolIcon::Harness("components"),
            "Components",
            "Add, change, duplicate and delete your own connectors, terminals, seals, coverings, clips, labels and wires",
            !crate::IN_BROWSER,
        )];
        let layout = [
            tool(ToolIcon::SplitView, "Split", "Split Harness workspace", true),
            tool(ToolIcon::EditorWindow, if docked { "Detach" } else { "Dock" }, "Detach or dock Harness pane", !crate::IN_BROWSER),
            tool(ToolIcon::EditorWindow, "New window", "Open Harness in a new window", !crate::IN_BROWSER),
        ];
        // The grid and the panels, as the Schematic's View tab has them.
        let checked = |icon, label, description, active| RibbonTool {
            icon,
            label,
            description,
            shortcut: "",
            enabled: true,
            active,
            menu_check: Some(pcbcraft_chrome::menu::CheckKind::Toggle),
        };
        let lines = self.preferences.harness_grid_style == pcbcraft_chrome::grid::Style::Lines;
        let grid = [checked(ToolIcon::Grid, "Grid", "Show the canvas grid", self.preferences.harness_grid_visible)];
        let grid_menu = [
            checked(ToolIcon::Grid, "Dot grid", "Draw the grid as dots", !lines),
            checked(ToolIcon::Grid, "Line grid", "Draw the grid as lines", lines),
            checked(ToolIcon::Grid, "Snap to grid", "Put a new node and a new or moved note on the grid", self.preferences.harness_grid_snap),
        ];
        let connector_images = [
            checked(ToolIcon::Harness("view-pictures"), "Pin faces", "Show generated connector faces with pin numbers", state.view.pictures),
            checked(ToolIcon::Harness("view-photos"), "Photos", "Show photographs attached to connectors", state.view.photos),
        ];
        let mut connector_image_action = None;
        let panels = [
            checked(ToolIcon::Browser, "Browser", "Toggle Browser", self.browser.open),
            checked(ToolIcon::Settings, "Properties", "Toggle Properties", self.properties_open),
        ];
        let (mut display_action, mut panels_action, mut import_action) = (None, None, None);
        let (mut capture_action, mut layout_action, mut place_action, mut connect_action, mut data_action) = (None, None, None, None, None);
        let (mut drawings_action, mut release_action, mut variant_action) = (None, None, None);
        let (mut inline_action, mut libraries_action) = (None, None);
        // The build shown, beside New variant, while the harness has a variant.
        let variants: Vec<String> = shown.iter().flat_map(|harness| harness.variants.iter().map(|variant| variant.name.clone())).collect();
        let variant_shown = state.variant.clone().filter(|variant| variants.contains(variant));
        let mut picked_variant = None;
        let (mut modify_action, mut topology_action, mut dress_action, mut fit_action, mut check_action) = (None, None, None, None, None);
        let response = workspace::ribbon(
            ui,
            "Harness",
            &TABS,
            &mut tab,
            workspace::Workspaces { entries: &entries, search: Some(&search), ..crate::WORKSPACES },
            &[],
            |ui, shown| {
                if shown == 0 {
                    capture_action = workspace::ribbon_group(ui, "Harness", &capture);
                    place_action = workspace::ribbon_group(ui, "Place", &place);
                    connect_action = workspace::ribbon_group(ui, "Connect", &connect);
                    modify_action = workspace::ribbon_group(ui, "Modify", &modify);
                    inline_action = workspace::ribbon_group(ui, "Inline", &inline);
                }
                if shown == LAYOUT_TAB {
                    topology_action = workspace::ribbon_group(ui, "Topology", &topology);
                    dress_action = workspace::ribbon_group(ui, "Dress", &dress);
                }
                if shown == ANALYZE_TAB {
                    check_action = workspace::ribbon_group(ui, "Check", &check);
                    fit_action = workspace::ribbon_group(ui, "Fit", &fit);
                }
                if shown == OUTPUTS_TAB {
                    drawings_action = workspace::ribbon_group(ui, "Drawings", drawings);
                    data_action = workspace::ribbon_group(ui, "Data", data).map(|index| index + outputs::DRAWINGS);
                    release_action = workspace::ribbon_group(ui, "Release", &release);
                }
                if shown == IMPORT_TAB {
                    import_action = workspace::ribbon_group(ui, "Import", &imports);
                }
                if shown == LIBRARIES_TAB {
                    libraries_action = workspace::ribbon_group(ui, "Libraries", &libraries);
                }
                if shown == VIEW_TAB {
                    display_action = workspace::ribbon_group_with_menu(ui, "Display", &grid, &grid_menu);
                    connector_image_action = workspace::ribbon_group(ui, "Connector images", &connector_images);
                    panels_action = workspace::ribbon_group(ui, "Panels", &panels);
                    variant_action = workspace::ribbon_group(ui, "Variant", &variant);
                    if !variants.is_empty() {
                        workspace::ribbon_control(ui, "Shown", 168.0, |ui| picked_variant = variant_choice(ui, &variants, variant_shown.as_deref()));
                    }
                    layout_action = workspace::ribbon_group(ui, "Layout", &layout);
                }
            },
        );
        if let Some(action) = connector_image_action {
            state.view.flip(if action == 0 { section::VIEW_PICTURES } else { section::VIEW_PHOTOS });
        }
        if tab != state.tab {
            state.show_tab(tab);
        }
        if let Some(choice) = picked_variant {
            state.show_variant(choice);
        }
        if place_action == Some(2) {
            state.board_pick = !state.board_pick;
            state.mate_pick = None;
        }
        // A data output opens in the BOM window the Schematic uses; a drawing previews in the pane.
        let mut data_window = None;
        if let Some(index) = drawings_action.or(data_action) {
            let kind = outputs::OUTPUTS[index.min(outputs::OUTPUTS.len() - 1)].0;
            if index >= outputs::DRAWINGS {
                data_window = state.harness.map(|harness| (harness, state.variant.clone(), kind));
            } else {
                state.output = if state.output == Some(kind) { None } else { Some(kind) };
                state.output_page = 0;
            }
        }
        if fit_action == Some(0) {
            state.fit = !state.fit;
            // The fit of each bundle is drawn on the layout.
            state.layout |= state.fit;
        }
        // A button with a key runs the key's action, so both reach the same command.
        let pick = |index: Option<usize>, actions: &[Option<&'static str>]| index.and_then(|index| actions.get(index).copied().flatten());
        let keyed = [
            pick(capture_action, &[None, Some(keymap::HARNESS_CABLE), Some(keymap::HARNESS_PAIR)]),
            pick(place_action, &[Some(keymap::HARNESS_PLUG), Some(keymap::HARNESS_TERMINAL)]),
            pick(connect_action, &[Some(keymap::HARNESS_SELECT), Some(keymap::HARNESS_WIRE), None, Some(keymap::HARNESS_SPLICE)]),
            pick(topology_action, &[Some(keymap::HARNESS_NODE), Some(keymap::HARNESS_SEGMENT), Some(keymap::HARNESS_ROUTE)]),
            pick(dress_action, &[Some(keymap::HARNESS_COVERING), Some(keymap::HARNESS_CLIP), Some(keymap::HARNESS_LABEL)]),
            pick(check_action, &[Some(keymap::HARNESS_CHECK), Some(keymap::HARNESS_TRACE)]),
        ];
        for action in keyed.into_iter().flatten() {
            self.harness_tool(id, action);
        }
        if let Some((harness, variant, kind)) = data_window {
            self.dialog = crate::Dialog::Bom(Box::new(crate::assembly_export::Table::for_harness_output(harness, variant, kind)));
        }
        if libraries_action == Some(0) {
            self.dialog = crate::Dialog::HarnessWireSpecs(Box::new(wire_specs::Window::components()));
        }
        match capture_action {
            Some(0) => self.new_harness(id),
            Some(3) => self.harness_command(id, GROUP, json!({"kind":"shield","members":wires})),
            _ => {}
        }
        match import_action {
            Some(0) => self.message = self.start_harness_import(ui.ctx(), id, dialogs::Import::WireViz).err(),
            Some(1) => self.message = self.start_harness_import(ui.ctx(), id, dialogs::Import::FromTo).err(),
            _ => {}
        }
        match display_action {
            Some(0) => self.preferences.harness_grid_visible = !self.preferences.harness_grid_visible,
            Some(1) => self.preferences.harness_grid_style = pcbcraft_chrome::grid::Style::Dots,
            Some(2) => self.preferences.harness_grid_style = pcbcraft_chrome::grid::Style::Lines,
            Some(3) => self.preferences.harness_grid_snap = !self.preferences.harness_grid_snap,
            _ => {}
        }
        match panels_action {
            Some(0) => self.browser.open = !self.browser.open,
            Some(1) => self.properties_open = !self.properties_open,
            _ => {}
        }
        if modify_action == Some(0)
            && let Some((wire, spare)) = self.views.active.harness.as_ref().and_then(|state| state.selection).zip(spare)
        {
            self.harness_command(id, SET_ITEM, json!({"item":wire,"fields":{"spare":!spare}}));
        }
        if connect_action == Some(2) {
            self.delete_harness_selection(id);
        }
        match inline_action {
            Some(3) => self.harness_command(id, FRAME, json!({"members":framed,"kind":"region"})),
            Some(index) => {
                let mode = [Tool::Diode, Tool::Resistor, Tool::Note][index.min(2)];
                if let Some(state) = self.views.view_mut(id).and_then(|view| view.harness.as_mut()) {
                    state.tool = if state.tool == mode { Tool::Select } else { mode };
                    state.pending = None;
                }
            }
            None => {}
        }
        if topology_action == Some(3) {
            self.tidy_harness_selection(id);
        }
        if topology_action == Some(4) {
            self.harness_command(id, AUTO_LAYOUT, json!({}));
        }
        if check_action == Some(2) {
            self.dialog = Dialog::HarnessBoardChanges(Box::new(dialogs::BoardChanges::new(id)));
        }
        if release_action == Some(0) {
            self.dialog = Dialog::HarnessRelease(Box::new(dialogs::Release::new(id)));
        }
        if variant_action == Some(0) {
            self.new_harness_variant(id);
        }
        if let Some(action) = layout_action {
            match action {
                0 => self.split_editors(ui.ctx(), !self.views.is_split()),
                1 => self.toggle_editor_window(ui.ctx()),
                _ => self.queue_view_action(ui.ctx(), id, crate::editor_windows::ViewAction::OpenWindow),
            }
        }
        if response.search {
            self.open_command_search(ui.ctx());
        }
        if let Some(pick) = response.workspace {
            self.pick_workspace(ui.ctx(), pick);
        }
    }

    /// Run a harness item command on pane `id`'s harness at the current revision, as one undo
    /// step. A refusal shows in the status bar.
    fn harness_command(&mut self, id: ViewId, command: &str, mut params: serde_json::Value) {
        let Some(state) = self.views.view(id).and_then(|view| view.harness.as_ref()) else { return };
        let Some(harness) = state.harness else { return };
        // A wire end moved while a variant is shown is that variant's own: the other builds keep theirs.
        let ends = params["fields"].as_object().is_some_and(|fields| !fields.is_empty() && fields.keys().all(|name| name == "from" || name == "to"));
        if let Some(variant) = &state.variant
            && (command == MOVE_CONNECTIONS || command == SET_ITEM && ends)
        {
            params["variant"] = json!(variant);
        }
        let moved_in = params["variant"].as_str().map(str::to_owned);
        let own = |app: &Self| {
            let found = app.session.project().and_then(|project| project.harness(harness));
            found.zip(moved_in.as_deref()).and_then(|(found, name)| found.variant(name)).map(|variant| variant.ends.clone()).unwrap_or_default()
        };
        let before = own(self);
        params["harness"] = json!(harness);
        params["expected_revision"] = json!(self.session.revision());
        if let Some(error) = self.run_project_command(command, &params, None) {
            self.message = Some(plain(&error.to_string()));
        } else if let Some(name) = &moved_in
            && let Some(full) = self.session.project().and_then(|project| project.harness(harness))
        {
            // Say whose move it was: the full harness and the other variants keep their ends.
            let after = own(self);
            let wire = full.wires.iter().find(|wire| before.get(&wire.id) != after.get(&wire.id));
            self.file_notice = wire.map(|wire| match after.get(&wire.id) {
                Some(_) => format!(
                    "{} moved in {name} only. The full harness keeps it on {} - {}.",
                    wire.designator,
                    full.end_text(&wire.from),
                    full.end_text(&wire.to)
                ),
                None => format!("{} is back where the full harness has it.", wire.designator),
            });
        } else if matches!(command, ADD_WIRE | SET_ITEM | MOVE_CONNECTIONS)
            && let Some(full) = self.session.project().and_then(|project| project.harness(harness))
        {
            // A wire that joined a cavity which holds another: say how many it holds now.
            let named = |name: &str| params[name].as_str().or_else(|| params["fields"][name].as_str());
            let joined = full.shared_cavities().into_iter().find(|(endpoint, _)| [named("from"), named("to")].contains(&Some(endpoint.as_str())));
            if let Some((endpoint, wires)) = joined {
                self.file_notice = Some(format!("{endpoint} holds {} wires ({}), with no splice.", wires.len(), wires.join(", ")));
            }
        }
    }

    /// Run `harness.mate` on pane `id`'s harness: mate plug `plug` with the board header
    /// `footprint`, one undo step. A null `pin_map` asks for the 1:1 map; when the cavity and pad
    /// counts differ that is refused, and the Properties card then shows the pin map to fill, 1:1
    /// by position, with its Mate button. A refusal shows in plain words in the status bar.
    pub(super) fn harness_mate(&mut self, id: ViewId, plug: &str, footprint: &str, pin_map: serde_json::Value) {
        let Some(harness) = self.views.view(id).and_then(|view| view.harness.as_ref()).and_then(|state| state.harness) else { return };
        let mut params = json!({"harness":harness,"plug":plug,"footprint":footprint,"expected_revision":self.session.revision()});
        if !pin_map.is_null() {
            params["pin_map"] = pin_map.clone();
        }
        let refusal = self.run_project_command(MATE, &params, None).map(|error| error.to_string());
        let found = self.session.project().and_then(|project| {
            let plug = project.harness(harness)?.plug(plug)?;
            let pads = board_pick::connectors(project).into_iter().find(|header| header.reference == footprint)?.pads;
            Some((
                plug.id,
                plug.cavities.iter().zip(pads).map(|(cavity, (pad, _))| (cavity.name.clone(), pad)).collect::<std::collections::BTreeMap<_, _>>(),
            ))
        });
        let mismatch = refusal.as_ref().is_some_and(|error| error.starts_with("harness.pin_map_mismatch"));
        if let Some(state) = self.views.view_mut(id).and_then(|view| view.harness.as_mut()) {
            match (&refusal, found) {
                (None, _) => state.props.pending_mate(None),
                (Some(_), Some((plug, map))) if mismatch && pin_map.is_null() => {
                    state.props.pending_mate(Some(props::PendingMate { plug, footprint: footprint.to_owned(), map }));
                    (state.selection, state.props_collapsed) = (Some(plug), false);
                    state.marked.clear();
                    self.properties_open = true;
                }
                _ => {}
            }
        }
        if let Some(error) = refusal {
            self.message = Some(plain(&error));
        }
    }

    /// Run `harness.add_variant` on pane `id`'s harness: the next free `Variant N`, omitting the
    /// selected items, as one undo step; the pane then shows it. A refusal shows in the status bar.
    fn new_harness_variant(&mut self, id: ViewId) {
        let Some(state) = self.views.view(id).and_then(|view| view.harness.as_ref()) else { return };
        let Some(harness) = state.harness.and_then(|harness| self.session.project()?.harness(harness)) else { return };
        let taken: std::collections::BTreeSet<String> = harness.variants.iter().map(|variant| variant.name.to_lowercase()).collect();
        let name = (1..).map(|n| format!("Variant {n}")).find(|name| !taken.contains(&name.to_lowercase())).unwrap_or_default();
        let omit = state.chosen();
        self.harness_command(id, ADD_VARIANT, json!({"name": name, "omit": omit}));
        if self.message.is_none()
            && let Some(state) = self.views.view_mut(id).and_then(|view| view.harness.as_mut())
        {
            (state.variant, state.selection, state.check) = (Some(name), None, None);
            state.marked.clear();
        }
    }

    /// Run `harness.check` on pane `id`'s harness and keep the report for the check pane. It only
    /// reads; a refusal shows in the status bar.
    fn run_harness_check(&mut self, id: ViewId) {
        let Some(state) = self.views.view(id).and_then(|view| view.harness.as_ref()) else { return };
        let Some(harness) = state.harness else { return };
        match self.session.execute(CHECK, &json!({"harness": harness, "variant": state.variant})) {
            Ok(report) => {
                if let Some(state) = self.views.view_mut(id).and_then(|view| view.harness.as_mut()) {
                    (state.check, state.finding, state.focus) = (Some(report), None, Vec::new());
                }
            }
            Err(error) => self.message = Some(error.to_string()),
        }
    }

    /// Run `harness.follow_signal` on pane `id`'s harness from each of `starts` (`{"endpoint":..}`
    /// or `{"wire":..}`; a layout bundle gives one start per wire in it), keep the hops for the
    /// canvases, and cross-probe the board pads the trace passes: those pads and their net light
    /// in the Board views and their pins in the Schematic views. It only reads; a refusal shows in
    /// the status bar.
    fn run_harness_trace(&mut self, id: ViewId, starts: Vec<serde_json::Value>) {
        let Some(harness) = self.views.view(id).and_then(|view| view.harness.as_ref()).and_then(|state| state.harness) else { return };
        // Each stop shows once; a hop's parent index is exact for one start only.
        let mut hops: Vec<serde_json::Value> = Vec::new();
        for mut start in starts {
            start["harness"] = json!(harness);
            match self.session.execute(TRACE, &start) {
                Ok(reply) => {
                    for hop in reply["hops"].as_array().into_iter().flatten() {
                        if !hops.iter().any(|seen| seen["kind"] == hop["kind"] && seen["designator"] == hop["designator"]) {
                            hops.push(hop.clone());
                        }
                    }
                }
                Err(error) => {
                    self.message = Some(plain(&error.to_string()));
                    return;
                }
            }
        }
        let pads: Vec<String> = hops.iter().filter(|hop| hop["kind"] == "pad").filter_map(|hop| hop["id"].as_str().map(str::to_owned)).collect();
        if let Some(state) = self.views.view_mut(id).and_then(|view| view.harness.as_mut()) {
            state.trace = hops;
        }
        self.views.probe_harness_trace(&pads, &self.session, self.preferences.selection_follow);
    }

    /// Save pane `id`'s shown harness output in the chosen format: the `harness.export` file goes
    /// to the shared output save. A refusal shows in the status bar.
    fn export_harness_output(&mut self, ctx: &egui::Context, id: ViewId) {
        let Some(state) = self.views.view(id).and_then(|view| view.harness.as_ref()) else { return };
        let (Some(harness), Some(kind)) = (state.harness, state.output) else { return };
        let params = json!({"harness": harness, "kind": kind, "format": "pdf", "variant": state.variant});
        if let Err(error) = self.save_harness_export(ctx, &params) {
            self.message = Some(error);
        }
    }

    /// Run `harness.export` with `params` and hand its file to the shared output save.
    pub(crate) fn save_harness_export(&mut self, ctx: &egui::Context, params: &serde_json::Value) -> Result<(), String> {
        self.session.execute(EXPORT, params).map_err(|error| error.to_string()).and_then(|reply| {
            let file = &reply["file"];
            let name = file["name"].as_str().unwrap_or("harness-bom").to_owned();
            let contents = file["contents"].as_str().unwrap_or_default();
            let bytes = if file["encoding"] == "base64" {
                use base64::Engine as _;
                base64::engine::general_purpose::STANDARD.decode(contents).map_err(|error| error.to_string())?
            } else {
                contents.as_bytes().to_vec()
            };
            let directory = self.files.project_directory(&self.session).map(std::path::Path::to_owned);
            self.file_notice = None;
            self.fabrication_exports.start_file(ctx, crate::board_outputs::Kind::Bom, name, bytes, directory)
        })
    }

    /// The designators of the items selected on the active Harness pane, for the BOM window's rows.
    pub(crate) fn harness_selection(&self, harness: Uuid) -> Vec<String> {
        let chosen = self.views.active.harness.as_ref().filter(|state| state.harness == Some(harness)).map(State::chosen).unwrap_or_default();
        let Some(found) = self.session.project().and_then(|project| project.harness(harness)) else { return Vec::new() };
        let segments = found.segments.iter().map(|segment| (segment.id, found.segment_name(segment)));
        found
            .designated()
            .map(|(id, designator)| (id, designator.to_owned()))
            .chain(segments)
            .filter(|(id, _)| chosen.contains(id))
            .map(|(_, name)| name)
            .collect()
    }

    /// Select on the active Harness pane the items a BOM row lists (`T1, T2, X1`, or a segment
    /// such as `N1-N2` for a covering): the first is the selection, the rest are marked.
    pub(crate) fn select_harness_items(&mut self, harness: Uuid, designators: &str) {
        let Some(found) = self.session.project().and_then(|project| project.harness(harness)) else { return };
        let mut items: Vec<Uuid> = designators
            .split(',')
            .map(str::trim)
            .filter_map(|name| {
                found
                    .designated()
                    .find(|(_, designator)| designator.eq_ignore_ascii_case(name))
                    .map(|(id, _)| id)
                    .or_else(|| found.segment(name).map(|segment| segment.id))
            })
            .collect();
        let id = self.views.active.id();
        let Some(state) = self.views.view_mut(id).and_then(|view| view.harness.as_mut()).filter(|state| state.harness == Some(harness)) else {
            return;
        };
        if items.is_empty() {
            return;
        }
        state.selection = Some(items.remove(0));
        state.marked = items;
    }

    /// Delete the plug or wires selected in pane `id` with `harness.delete_items`.
    fn delete_harness_selection(&mut self, id: ViewId) {
        let Some(state) = self.views.view_mut(id).and_then(|view| view.harness.as_mut()) else { return };
        let items = state.chosen();
        (state.selection, state.marked) = (None, Vec::new());
        if !items.is_empty() {
            self.harness_command(id, DELETE_ITEMS, json!({"items":items}));
        }
    }

    /// Square the bend points of the selected segment of pane `id` with one `harness.set_waypoints`;
    /// a selected wire is squared by the wiring canvas, which knows where its cavities are drawn.
    fn tidy_harness_selection(&mut self, id: ViewId) {
        let shown = self.views.view(id).and_then(|view| view.harness.as_ref()).and_then(|state| state.harness);
        let Some(harness) = shown.and_then(|harness| self.session.project()?.harness(harness).cloned()) else { return };
        let Some(state) = self.views.view_mut(id).and_then(|view| view.harness.as_mut()) else { return };
        let Some(segment) = harness.segments.iter().find(|segment| Some(segment.id) == state.selection) else {
            state.tidy = true;
            return;
        };
        let position = |node: Uuid| harness.nodes.iter().find(|item| item.id == node).map_or([0, 0], |item| item.position);
        let points = pcbcraft_engine::harness::geometry::orthogonal(position(segment.from), position(segment.to), &segment.waypoints);
        self.harness_command(id, SET_WAYPOINTS, json!({"item":segment.id,"points":points}));
    }

    /// Act on a canvas or table click in pane `id`: select, pick a wire end, or set a colour.
    fn harness_action(&mut self, id: ViewId, action: Action) {
        let shown = self.views.view(id).and_then(|view| view.harness.as_ref()).and_then(|state| state.harness);
        let shown = shown.and_then(|harness| self.session.project()?.harness(harness).cloned());
        // A new node or note lands on the grid while snapping is on.
        let step = (self.preferences.harness_grid_nm / 1000).max(1);
        let snapping = self.preferences.harness_grid_snap;
        let snap = |at: [i64; 2]| if snapping { at.map(|um| (um as f64 / step as f64).round() as i64 * step) } else { at };
        let Some(state) = self.views.view_mut(id).and_then(|view| view.harness.as_mut()) else { return };
        if matches!(action, Action::Select(None) | Action::Layout(_) | Action::Canvas(_)) {
            (state.finding, state.focus, state.section) = (None, Vec::new(), None);
        }
        match action {
            Action::Finding(index) => {
                let items: Vec<Uuid> = state
                    .check
                    .as_ref()
                    .and_then(|report| report["findings"].get(index))
                    .and_then(|finding| finding["items"].as_array())
                    .into_iter()
                    .flatten()
                    .filter_map(|item| item.as_str().and_then(|text| Uuid::parse_str(text).ok()))
                    .collect();
                // Select the first wire or plug of the finding; the canvas zooms to all of its items.
                let selectable = |item: &Uuid| {
                    shown
                        .as_ref()
                        .is_some_and(|harness| harness.wires.iter().any(|wire| wire.id == *item) || harness.plugs.iter().any(|plug| plug.id == *item))
                };
                (state.selection, state.marked) = (items.iter().copied().find(selectable), Vec::new());
                (state.finding, state.focus) = (Some(index), items);
            }
            Action::Select(Some(item))
                if state.tool == Tool::Trace && shown.as_ref().is_some_and(|harness| harness.wires.iter().any(|wire| wire.id == item)) =>
            {
                self.run_harness_trace(id, vec![json!({"wire":item})]);
            }
            Action::Select(Some(item))
                if matches!(state.tool, Tool::Diode | Tool::Resistor)
                    && shown.as_ref().is_some_and(|harness| harness.wires.iter().any(|wire| wire.id == item)) =>
            {
                let kind = if state.tool == Tool::Diode { "diode" } else { "resistor" };
                self.harness_command(id, ADD_INLINE, json!({"wire":item,"kind":kind}));
            }
            Action::Select(item) => {
                (state.selection, state.marked) = (item, Vec::new());
                if shown.as_ref().is_some_and(|h| h.segments.iter().flat_map(|s| &s.coverings).any(|c| Some(c.id) == item)) {
                    state.props_collapsed = false;
                    state.section = None;
                    self.properties_open = true;
                } else if state.laying_out()
                    && !state.pinned.is_empty()
                    && let Some(wire) = shown.as_ref().and_then(|harness| harness.wires.iter().find(|wire| Some(wire.id) == item))
                    && !state.section.is_some_and(|section| wire.path.contains(&section))
                    && let Some(segment) = state.pinned.iter().rev().find(|segment| wire.path.contains(segment))
                {
                    // A wire can span several pinned bundles. Keep its active section when possible.
                    state.section = Some(*segment);
                }
            }
            Action::Canvas(position) if state.tool == Tool::Note => {
                self.harness_command(id, ADD_NOTE, json!({"text":"Note","position":snap(position)}));
            }
            Action::Canvas(_) => (state.selection, state.marked) = (None, Vec::new()),
            Action::PlugFields(plug, fields) => self.harness_command(id, SET_ITEM, json!({"item":plug,"fields":fields})),
            Action::CavityNc(endpoint, nc) => {
                let Some((plug, cavity)) = endpoint.rsplit_once(':') else { return };
                self.harness_command(id, SET_CAVITY, json!({"plug":plug,"cavity":cavity,"nc":nc}));
            }
            Action::Paste(endpoint, text) => {
                let Some((plug, cavity)) = endpoint.rsplit_once(':') else { return };
                self.harness_command(id, SET_SIGNALS, json!({"plug":plug,"start":cavity,"text":text}));
            }
            Action::FrameFields(frame, fields) => {
                let mut params = fields;
                params["frame"] = json!(frame);
                self.harness_command(id, FRAME, params);
            }
            Action::Moved(item, position) => self.harness_command(id, SET_ITEM, json!({"item":item,"fields":{"position":snap(position)}})),
            Action::Toggle(item) if state.selection.is_none() => state.selection = Some(item),
            Action::Toggle(item) if state.selection == Some(item) => state.selection = (!state.marked.is_empty()).then(|| state.marked.remove(0)),
            Action::Toggle(item) => match state.marked.iter().position(|marked| *marked == item) {
                Some(index) => _ = state.marked.remove(index),
                None => state.marked.push(item),
            },
            Action::PlugCavity(endpoint, plugged) => {
                let Some((plug, cavity)) = endpoint.rsplit_once(':') else { return };
                let params = json!({"plug":plug,"cavity":cavity,"plugged":plugged});
                self.harness_command(id, SET_CAVITY, params);
            }
            Action::Cavity(endpoint) if state.tool == Tool::Wire => match state.pending.take() {
                None => state.pending = Some(endpoint),
                Some(from) if from == endpoint => {}
                Some(from) => {
                    let (gauge, color) = NEW_WIRE;
                    self.harness_command(id, ADD_WIRE, json!({"from":from,"to":endpoint,"gauge":gauge,"color":color}));
                }
            },
            Action::Cavity(endpoint) if state.tool == Tool::Trace => self.run_harness_trace(id, vec![json!({"endpoint":endpoint})]),
            Action::Cavity(endpoint) => {
                if let Some(harness) = &shown
                    && let Some((designator, name)) = endpoint.rsplit_once(':')
                    && let Some(plug) = harness.plug(designator)
                {
                    // A cavity with several wires: each click picks the next one.
                    let on: Vec<Uuid> = harness.wires_on(plug.id, name).map(|wire| wire.id).collect();
                    let at = on.iter().position(|id| state.selection == Some(*id)).map_or(0, |at| (at + 1) % on.len().max(1));
                    state.selection = Some(on.get(at).copied().unwrap_or(plug.id));
                    state.marked.clear();
                }
            }
            Action::Connect(from, to) => {
                let (gauge, color) = NEW_WIRE;
                self.harness_command(id, ADD_WIRE, json!({"from":from,"to":to,"gauge":gauge,"color":color}));
            }
            Action::MoveConnections(from, to) => self.harness_command(id, MOVE_CONNECTIONS, json!({"from":from,"to":to})),
            Action::Join(from, to, drawn_um) => {
                // Only the active Segment tool overrides drawn distance with its visible fields.
                let mut typed = if state.tool == Tool::Segment { state.segment_mm.clone() } else { Default::default() };
                if typed[0].trim().is_empty() {
                    typed[0] = format!("{}", (drawn_um as f64 / 1000.0).round().max(1.0));
                }
                match segment_um(&typed) {
                    Ok([length, plus, minus]) => {
                        let params = json!({"from":from,"to":to,"length_um":length,"plus_um":plus,"minus_um":minus,"route":true});
                        self.harness_command(id, ADD_SEGMENT, params);
                    }
                    Err(error) => self.message = Some(error),
                }
            }
            Action::Split(segment, fraction, position) => {
                let Some(at_um) = self.segment_point(id, &segment, fraction) else { return };
                self.harness_command(id, SPLIT_SEGMENT, json!({"segment":segment,"at_um":at_um,"position":position}));
            }
            Action::Waypoints(item, points) => self.harness_command(id, SET_WAYPOINTS, json!({"item":item,"points":points})),
            Action::FitSegment(segment) => self.harness_command(id, FIT_SEGMENT, json!({"segment":segment})),
            Action::Command(command, params) => self.harness_command(id, command, params),
            Action::Edit(item, field) => {
                (state.selection, state.marked) = (Some(item), Vec::new());
                state.props_collapsed = false;
                state.props.focus((!field.is_empty()).then_some(field));
                self.properties_open = true;
            }
            Action::SelectMany(items) => (state.selection, state.marked) = (items.first().copied(), items.iter().skip(1).copied().collect()),
            Action::MatePick(plug) => (state.mate_pick, state.board_pick) = (Some(plug), false),
            Action::Highlight(wire) => {
                (state.selection, state.marked) = (Some(wire), Vec::new());
                state.view.net = true;
            }
            Action::Unplaced(reference, _, position) if state.tool == Tool::Node => {
                self.harness_command(id, ADD_NODE, json!({"position":snap(position),"at":reference}));
            }
            Action::Unplaced(_, item, _) => (state.selection, state.marked) = (Some(item), Vec::new()),
            Action::Layout(position) if state.tool == Tool::Node => self.harness_command(id, ADD_NODE, json!({"position":snap(position)})),
            Action::Layout(_) => (state.selection, state.marked) = (None, Vec::new()),
            Action::Node(node) if state.tool == Tool::Segment => match state.pending.take() {
                None => state.pending = Some(node),
                Some(from) if from == node => {}
                Some(from) => match segment_um(&state.segment_mm) {
                    Ok([length, plus, minus]) => {
                        let params = json!({"from":from,"to":node,"length_um":length,"plus_um":plus,"minus_um":minus});
                        self.harness_command(id, ADD_SEGMENT, params);
                    }
                    Err(error) => self.message = Some(error),
                },
            },
            // The Trace tool on the layout: a node traces the wires that end on its plug or splice.
            Action::Node(node) if state.tool == Tool::Trace => {
                use pcbcraft_engine::harness::model::NodeAt;
                let at = shown.as_ref().and_then(|harness| harness.node(&node)).and_then(|node| node.at);
                let ends_on = |end: &End| match (end, at) {
                    (End::Cavity { plug, .. }, Some(NodeAt::Plug(at))) => *plug == at,
                    (End::Splice { splice }, Some(NodeAt::Splice(at))) => *splice == at,
                    _ => false,
                };
                let wires = shown.iter().flat_map(|harness| &harness.wires).filter(|wire| ends_on(&wire.from) || ends_on(&wire.to));
                let starts = wires.map(|wire| json!({"wire":wire.id})).collect();
                self.run_harness_trace(id, starts);
            }
            // A node click selects the plug or splice there, which lights its wires on the layout.
            Action::Node(node) => {
                let at = shown.as_ref().and_then(|harness| harness.node(&node)).and_then(|node| node.at);
                (state.selection, state.marked) = match at {
                    Some(pcbcraft_engine::harness::model::NodeAt::Plug(id) | pcbcraft_engine::harness::model::NodeAt::Splice(id)) => {
                        (Some(id), Vec::new())
                    }
                    // A bare node selects itself, for Delete.
                    _ => (shown.as_ref().and_then(|harness| harness.node(&node)).map(|node| node.id), Vec::new()),
                };
            }
            Action::Segment(segment, fraction, _) if matches!(state.tool, Tool::Clip | Tool::Label) => {
                let Some(at_um) = self.segment_point(id, &segment, fraction) else { return };
                let Some(state) = self.views.view(id).and_then(|view| view.harness.as_ref()) else { return };
                let params = if state.tool == Tool::Clip {
                    json!({"segment":segment,"clip":{"part":dress_part(1),"at_um":at_um}})
                } else {
                    // No text typed yet: the label says Label, and the Properties card edits it.
                    let text = if state.label_text.trim().is_empty() { "Label" } else { state.label_text.trim() };
                    json!({"segment":segment,"label":{"part":dress_part(2),"text":text,"at_um":at_um}})
                };
                self.harness_command(id, DRESS, params);
            }
            Action::Segment(_, _, position) if state.tool == Tool::Node => self.harness_command(id, ADD_NODE, json!({"position":snap(position)})),
            // The Trace tool on the layout: a bundle traces the selected wire in it, else every wire in it.
            Action::Segment(segment, ..) if state.tool == Tool::Trace => {
                let segment = shown.as_ref().and_then(|harness| harness.segment(&segment)).map(|segment| segment.id);
                let inside: Vec<Uuid> = shown
                    .iter()
                    .flat_map(|harness| &harness.wires)
                    .filter(|wire| segment.is_some_and(|segment| wire.path.contains(&segment)))
                    .map(|wire| wire.id)
                    .collect();
                let picked: Vec<Uuid> = inside.iter().copied().filter(|wire| state.chosen().contains(wire)).collect();
                let starts = if picked.is_empty() { inside } else { picked }.into_iter().map(|wire| json!({"wire":wire})).collect();
                self.run_harness_trace(id, starts);
            }
            Action::Segment(segment, ..) => {
                (state.selection, state.marked) =
                    (shown.as_ref().and_then(|harness| harness.segment(&segment)).map(|segment| segment.id), Vec::new());
                state.section = state.selection;
            }
            Action::Pin(segment) => {
                if !state.pinned.contains(&segment) {
                    state.pinned.push(segment);
                }
                state.section = Some(segment);
            }
            Action::Unpin(segment) => {
                state.pinned.retain(|pinned| *pinned != segment);
                if state.section == Some(segment) {
                    state.section = None;
                }
            }
            Action::Range(segment, from, to) if state.tool == Tool::Covering => {
                let harness = state.harness;
                let (Some(start), Some(end)) = (self.segment_point(id, &segment, from.min(to)), self.segment_point(id, &segment, from.max(to)))
                else {
                    return;
                };
                if start < end {
                    let before = self.session.revision();
                    self.harness_command(id, DRESS, json!({"segment":segment,"covering":{"part":dress_part(0),"start_um":start,"end_um":end}}));
                    if self.session.revision() != before
                        && let Some(covering) =
                            harness.and_then(|h| self.session.project()?.harness(h)?.segment(&segment)?.coverings.last()).map(|c| c.id)
                        && let Some(state) = self.views.view_mut(id).and_then(|view| view.harness.as_mut())
                    {
                        state.selection = Some(covering);
                        state.marked.clear();
                        state.section = None;
                        state.tool = Tool::Select;
                        state.props_collapsed = false;
                        self.properties_open = true;
                    }
                }
            }
            Action::MoveCovering(item, start, end) => {
                state.selection = Some(item);
                state.marked.clear();
                state.section = None;
                state.props_collapsed = false;
                self.properties_open = true;
                self.harness_command(id, SET_ITEM, json!({"item":item,"fields":{"start_um":start,"end_um":end}}));
            }
            Action::Range(..) => {}
        }
    }

    /// The point `fraction` along segment `segment` of pane `id`'s harness, in micrometres from
    /// its first node, rounded to the millimetre.
    fn segment_point(&self, id: ViewId, segment: &str, fraction: f32) -> Option<i64> {
        let harness = self.views.view(id)?.harness.as_ref()?.harness?;
        let length = self.session.project()?.harness(harness)?.segment(segment)?.length.nominal_um;
        Some((((length as f64 * f64::from(fraction)) / 1000.0).round() as i64 * 1000).clamp(0, length))
    }

    /// Paint one Harness pane as the Schematic pane is laid out: the canvas fills the pane, the
    /// Browser card floats at its top left, the Properties card in its dock slot and the Wires
    /// card (the from-to table) at the bottom until it is dragged or docked. The Schematic
    /// navigation bar sits at the bottom of the canvas with the view toggles as icon buttons to
    /// its left. On Analyze a strip under the canvas holds the Fit table and the check results.
    /// The canvas is the wiring diagram, or the layout on the Layout tab; a bar at its top holds
    /// the active tool's inputs and any pending choice only while needed. An Outputs preview takes the canvas area; a
    /// project with no harness shows the empty-state introduction.
    pub(crate) fn harness_pane(&mut self, ui: &mut egui::Ui, id: ViewId) {
        self.poll_harness_import();
        let t = pcbcraft_chrome::Tokens::get();
        let pane = ui.max_rect();
        ui.painter().rect_filled(pane, 0, t.backdrop);
        let mut rows: Vec<(Uuid, String)> =
            self.session.project().map(|project| project.harnesses().map(|harness| (harness.id, harness.name.clone())).collect()).unwrap_or_default();
        rows.sort_by_cached_key(|(_, name)| name.to_lowercase());
        let (browser_open, navigation) = (self.browser.open, self.preferences.navigation);
        let grid_style = if self.preferences.harness_grid_visible { self.preferences.harness_grid_style } else { pcbcraft_chrome::grid::Style::Off };
        let grid_color = pcbcraft_chrome::grid::color(t.canvas_grid, self.preferences.grid_opacity_percent).unwrap_or(t.canvas_grid);
        let grid_mm = self.preferences.harness_grid_nm as f32 / 1_000_000.0;
        // The cards themselves, not a copy: a copy starts with no drag, so a card dragged by its
        // header would stop after one frame. They go back to the view after the paint.
        let Some(mut panels) = self.views.view_mut(id).filter(|view| view.harness.is_some()).map(|view| std::mem::take(&mut view.panels)) else {
            return;
        };
        panels[crate::workspace_panels::ROUTER].allow_bottom();
        let Some(state) = self.views.view_mut(id).and_then(|view| view.harness.as_mut()) else { return };
        // Show the first harness when none is chosen or the chosen one was deleted.
        if !rows.iter().any(|(harness, _)| Some(*harness) == state.harness) {
            state.harness = rows.first().map(|(harness, _)| *harness);
            (state.selection, state.section) = (None, None);
            state.pinned.clear();
            state.marked.clear();
            state.pending = None;
        }
        let variants: Vec<String> = state
            .harness
            .and_then(|harness| {
                self.session.project()?.harness(harness).map(|found| found.variants.iter().map(|variant| variant.name.clone()).collect())
            })
            .unwrap_or_default();
        // A deleted or renamed variant falls back to the full harness.
        if state.variant.as_ref().is_some_and(|variant| !variants.contains(variant)) {
            state.variant = None;
        }
        let variant = state.variant.clone();
        let (selected, pending, tool) = (state.harness, state.pending.clone(), state.tool);
        let tidy = std::mem::take(&mut state.tidy);
        let mut cache = std::mem::take(&mut state.cache);
        let mut browser = std::mem::take(&mut state.browser);
        let mut props_draft = std::mem::take(&mut state.props);
        let (mut cameras, navigate, props_collapsed) = (state.camera, state.navigate.take(), state.props_collapsed);
        let mut frames = state.frame;
        let (table_collapsed, mut fold_table) = (state.table_collapsed, false);
        // The Wires card starts floating at the bottom of the canvas; a drag or its menu docks it.
        let mut wires_auto = state.wires_auto;
        let wires_new = {
            let placed = panels[crate::workspace_panels::ROUTER].saved_state();
            placed.position == workspace::panels::Position::Floating && placed.at.is_none() || wires_auto == Some(placed)
        };
        // A tool that asks for input has its fields in the Properties card, never over the canvas.
        let tool_fields = state.laying_out() && matches!(state.tool, Tool::Segment | Tool::Label);
        let tool_asks = tool_fields || state.board_pick || state.mate_pick.is_some();
        if tool_asks && !state.tool_asked {
            // A card that opens over the drawing would hide the items the tool is used on: frame
            // the drawing again in what the card leaves clear.
            if !self.properties_open || state.props_collapsed {
                frames = [None; 2];
            }
            (self.properties_open, state.props_collapsed) = (true, false);
        }
        state.tool_asked = tool_asks;
        let properties_open = self.properties_open;
        let (selection, marked) = (state.selection, state.marked.len());
        let chosen = state.chosen();
        // The preview belongs to the Outputs tab; the other tabs keep the canvas.
        let output = state.output.filter(|_| state.tab == OUTPUTS_TAB);
        let mut output_page = state.output_page;
        let board_pick = state.board_pick;
        // The plug being mated, while it is still in the harness.
        let mate_pick = state.mate_pick;
        let fitting = state.tab == ANALYZE_TAB && state.fit;
        let mut laying_out = state.laying_out();
        let on_layout_tab = state.tab == LAYOUT_TAB;
        // The first time the Layout view opens on a harness, an empty layout is built from the wiring.
        let first_layout = on_layout_tab && state.harness.is_some_and(|harness| !state.laid_out.contains(&harness));
        let check = if state.tab == ANALYZE_TAB { state.check.clone() } else { None };
        let (finding, focus) = (state.finding, state.focus.clone());
        // shortcut: the trace is kept until the next click, so an edit in between can leave it stale; re-run it per revision if that confuses users.
        let traced: Vec<String> = if state.tool == Tool::Trace {
            state
                .trace
                .iter()
                .filter(|hop| matches!(hop["kind"].as_str(), Some("wire" | "cavity")))
                .filter_map(|hop| hop["designator"].as_str().map(str::to_owned))
                .collect()
        } else {
            Vec::new()
        };
        let warned: Vec<Uuid> = state
            .check
            .as_ref()
            .and_then(|report| report["findings"].as_array())
            .into_iter()
            .flatten()
            .filter_map(|finding| finding["items"].as_array())
            .flatten()
            .filter_map(|item| item.as_str().and_then(|text| Uuid::parse_str(text).ok()))
            .collect();
        let (view, section, pinned) = (state.view, state.section, state.pinned.clone());
        let mut finding_clicked = None;
        let mut segment_mm = state.segment_mm.clone();
        let mut label_text = state.label_text.clone();
        let shown = selected.and_then(|harness| self.session.project()?.inspected_harness(harness));
        let shown = match &variant {
            Some(name) => shown.and_then(|harness| harness.for_variant(name)),
            None => shown,
        };
        // A selected cable, pair or shield lights its wires on the canvas.
        let mut lit_items = chosen.clone();
        if let Some(group) = shown.as_ref().and_then(|harness| harness.groups.iter().find(|group| Some(group.id) == selection)) {
            lit_items.extend(group.members.iter().copied());
        }
        let overlay = section::Overlay {
            view,
            warned,
            lit: shown.as_ref().filter(|_| view.net).map(|harness| section::net_lit(harness, &chosen)).unwrap_or_default(),
            traced,
            loads: selected
                .filter(|_| shown.is_some())
                .and_then(|harness| {
                    let key = (self.session.revision(), harness, variant.clone());
                    cache
                        .get(key, "loads".to_owned(), || {
                            self.session.execute(CAVITY_LOADS, &json!({"harness": harness, "variant": variant})).map_err(|error| error.to_string())
                        })
                        .ok()
                })
                .and_then(|reply| serde_json::from_value(reply["plugs"].clone()).ok())
                .unwrap_or_default(),
            menu: format!("canvas_menu:{}:harness", id.0),
            wiring: tool == Tool::Wire,
        };
        let build_layout = first_layout
            && variant.is_none()
            && shown.as_ref().is_some_and(|harness| harness.nodes.is_empty() && !(harness.plugs.is_empty() && harness.splices.is_empty()));
        let mut cross_section = |segment: Uuid| {
            let harness = selected?;
            let key = (self.session.revision(), harness, variant.clone());
            let params = json!({"harness": harness, "segment": segment.to_string(), "variant": variant});
            cache.get(key, format!("section {segment}"), || self.session.execute(CROSS_SECTION, &params).map_err(|error| error.to_string())).ok()
        };
        let card = section.filter(|segment| !pinned.contains(segment)).and_then(&mut cross_section);
        let mut pinned_cards: Vec<(Uuid, serde_json::Value)> =
            pinned.iter().filter_map(|segment| cross_section(*segment).map(|reply| (*segment, reply))).collect();
        // Draw the active pinned card last so its controls win where cards overlap.
        pinned_cards.sort_by_key(|(segment, _)| Some(*segment) == section);
        let mut view_clicked = None;
        // The board's connectors: for Plug from board, for a mate, and for the mate rows of a plug's Properties.
        let plug_selected = properties_open && shown.as_ref().is_some_and(|harness| harness.plugs.iter().any(|plug| Some(plug.id) == selection));
        let connectors = if board_pick || mate_pick.is_some() || plug_selected {
            self.session.project().map(board_pick::connectors).unwrap_or_default()
        } else {
            Vec::new()
        };
        // The wire specs of the catalog, for the Type row of a wire's Properties.
        // shortcut: read each frame while a wire is selected (a few hundred parts); cache by library generation if a big catalog makes it slow.
        let wire_selected = properties_open && shown.as_ref().is_some_and(|harness| harness.wires.iter().any(|wire| Some(wire.id) == selection));
        let covering_selected = shown.as_ref().is_some_and(|h| h.segments.iter().flat_map(|s| &s.coverings).any(|c| Some(c.id) == selection));
        let wire_types = if wire_selected {
            wire_specs::specs(&mut self.session)
        } else if properties_open && covering_selected {
            wire_specs::catalog_specs(&mut self.session, "covering")
        } else {
            Vec::new()
        };
        let mut picked = None;
        let mut mate_picked = None;
        // The Outputs tab shows the chosen drawing in place of the canvas.
        let preview = selected.filter(|_| shown.is_some()).zip(output).map(|(harness, kind)| {
            let key = (self.session.revision(), harness, variant.clone());
            (kind, outputs::pages(ui.ctx(), &self.session, &key, kind))
        });
        let mut output_export = false;
        let mut clicked = None;
        let mut action = pcbcraft_chrome::empty_state::Action::None;
        let mut item_action = None;
        let (mut browser_pick, mut commit, mut props_toggle) = (None, None, false);
        let mut table_action = None;
        let (mut pointer_um, mut grid_step) = (None, 0.0);
        let enabled = self.session.available(CREATE);
        let keys = &self.keymap;
        ui.scope_builder(egui::UiBuilder::new().id_salt(("harness_pane", id.0)).max_rect(pane), |ui| {
            if rows.is_empty() {
                ui.scope_builder(egui::UiBuilder::new().max_rect(pane.shrink(16.0)), |ui| {
                    action = pcbcraft_chrome::empty_state::show(
                        ui,
                        "Start a wire harness",
                        "This project has no harness yet. A harness connects the project's boards with cables, kept beside the schematic and the boards.",
                        ["New harness", "Open schematic"],
                        &["Add a plug for each board connector", "Draw the wires between plug pins", "Check the harness and export its drawings"],
                        enabled,
                    );
                });
                return;
            }
            let Some(harness) = &shown else { return };
            // The strip under the canvas shows only on Analyze: the Fit table and the check results.
            let strip_height = if preview.is_some() || !(fitting || check.is_some()) {
                0.0
            } else {
                let rows = (66.0 + 28.0 * harness.segments.len() as f32).clamp(96.0, (pane.height() * 0.3).max(96.0));
                if check.is_some() { rows.max(pane.height() * 0.3) } else { rows }
            };
            let canvas_rect = egui::Rect::from_min_max(pane.min, egui::pos2(pane.right(), (pane.bottom() - strip_height).max(pane.top())));
            // The cards float over the canvas, as on the Schematic canvas.
            let browser_rect = if browser_open {
                let (rect, pick) = browser::show(ui, id, canvas_rect, &mut browser, &rows, Some(harness), variant.as_deref(), &chosen);
                browser_pick = pick;
                rect
            } else {
                egui::Rect::NOTHING
            };
            let wires_open = preview.is_none();
            let slots = crate::workspace_panels::areas(canvas_rect, browser_rect, &panels, [false, properties_open, false, wires_open], true);
            let properties_rect = if properties_open {
                let width = workspace::panels::card_width(canvas_rect, true);
                let slot = slots[crate::workspace_panels::PROPERTIES];
                let key = egui::Id::unique(("harness_properties", id.0));
                let (rect, toggle) = panels[crate::workspace_panels::PROPERTIES].show(ui, key, "Properties", canvas_rect, slot, props_collapsed, width, |ui| {
                    let mating = harness.plugs.iter().find(|plug| Some(plug.id) == mate_pick);
                    if tool_asks {
                        let section = ui.scope(|ui| {
                            pcbcraft_chrome::properties::section(ui, "Tool");
                            if tool_fields {
                                layout_fields(ui, tool, &mut segment_mm, &mut label_text);
                            }
                            if board_pick {
                                picked = board_pick::show(ui, &connectors, "Plug from board:", "harness.board_pick");
                            }
                            if let Some(plug) = mating {
                                let title = format!("Mate {} with:", plug.designator);
                                mate_picked =
                                    board_pick::show(ui, &connectors, &title, "harness.mate.header").map(|header| (plug.designator.clone(), header));
                            }
                        });
                        pcbcraft_chrome::automation::publish(ui, &section.response, "harness.properties.tool");
                        ui.separator();
                    }
                    commit = props::body(ui, (harness, variant.as_deref()), selection, marked, &mut props_draft, &connectors, &wire_types);
                });
                props_toggle = toggle;
                rect
            } else {
                egui::Rect::NOTHING
            };
            // The Wires card: the from-to table, floating at the bottom of the canvas until it is
            // dragged or docked, as the Properties card is.
            let wires_rect = if wires_open {
                use crate::workspace_panels::ROUTER;
                let width = (canvas_rect.width() * 0.5).clamp(360.0, 760.0).min(canvas_rect.width() - 24.0);
                if wires_new {
                    // As tall as its rows, up to this much of the canvas, flush with the bottom
                    // edge, between the Browser card and a Properties card docked at the right.
                    let most = (canvas_rect.height() * 0.3).max(WIRES_CARD + WIRES_ROW);
                    let height = (WIRES_CARD + WIRES_ROW * harness.wires.len() as f32).min(most);
                    let left = if browser_rect.is_positive() { browser_rect.right() + 8.0 } else { canvas_rect.left() + 8.0 };
                    let right = if properties_rect.is_positive() && properties_rect.left() > left + 360.0 { properties_rect.left() } else { canvas_rect.right() };
                    let width = width.min((right - 8.0 - left).max(360.0));
                    let at = [left - canvas_rect.left(), (canvas_rect.height() - height - 8.0).max(8.0)];
                    let placed =
                        workspace::panels::PanelState { position: workspace::panels::Position::Floating, at: Some(at), size: Some([width, height]) };
                    if panels[ROUTER].saved_state() != placed {
                        panels[ROUTER] = workspace::panels::Panel::from_state(placed);
                    }
                    wires_auto = Some(placed);
                }
                // Docked, the card takes its share of that edge at the table's width; at the bottom
                // it lies under the drawing, from the Browser card to a Properties card docked right.
                let slot = slots[ROUTER];
                let dock = match panels[ROUTER].position() {
                    workspace::panels::Position::Left => egui::Rect::from_min_max(slot.min, egui::pos2(slot.left() + width, slot.bottom())),
                    workspace::panels::Position::Bottom => {
                        let most = (canvas_rect.height() * 0.3).max(WIRES_CARD + WIRES_ROW);
                        let height = if table_collapsed { WIRES_FOLDED } else { (WIRES_CARD + WIRES_ROW * harness.wires.len() as f32).min(most) };
                        let top = (canvas_rect.bottom() - height).max(canvas_rect.top());
                        let beside = |card: egui::Rect| card.is_positive() && card.bottom() > top;
                        let left = if beside(browser_rect) { browser_rect.right() } else { canvas_rect.left() };
                        let docked_right = panels[crate::workspace_panels::PROPERTIES].position() == workspace::panels::Position::Right;
                        let right = if docked_right && beside(properties_rect) && properties_rect.left() > left + 360.0 {
                            properties_rect.left()
                        } else {
                            canvas_rect.right()
                        };
                        egui::Rect::from_min_max(egui::pos2(left, top), egui::pos2(right, canvas_rect.bottom()))
                    }
                    _ => egui::Rect::from_min_max(egui::pos2(slot.right() - width, slot.top()), slot.max),
                };
                let key = egui::Id::unique(("harness_wires", id.0));
                let mut picked = None;
                let (rect, toggle) = panels[ROUTER].show_in_slot(ui, key, "Wires", canvas_rect, dock, table_collapsed, |ui| {
                    picked = tables::show(ui, harness, variant.as_deref(), self.session.libraries(), &chosen);
                });
                (table_action, fold_table) = (picked, toggle);
                rect
            } else {
                egui::Rect::NOTHING
            };
            // The bars keep to the largest part of the canvas the docked cards leave clear, above
            // a Wires card that floats where the pane put it, as above a table strip. The drawing
            // is framed in that part when it is fitted, and the cards float over it after that.
            let wires_floating = panels[crate::workspace_panels::ROUTER].position() == workspace::panels::Position::Floating;
            let docked = if wires_floating { egui::Rect::NOTHING } else { wires_rect };
            // The Browser keeps its whole column, however many rows it lists: a Browser that
            // grows with the harness, or is folded, does not move the bars or a fitted drawing.
            let browser_column = if browser_rect.is_positive() {
                egui::Rect::from_min_max(canvas_rect.min, egui::pos2(browser_rect.right(), canvas_rect.bottom()))
            } else {
                egui::Rect::NOTHING
            };
            let mut content = workspace::catalog::uncovered(canvas_rect, &[browser_column, properties_rect, docked]);
            // Only where the pane put it: a card the user moved floats over the drawing, as the
            // other cards do, so the drawing does not reflow under a card that is being dragged.
            let auto_placed = wires_auto == Some(panels[crate::workspace_panels::ROUTER].saved_state());
            let wires_top = (auto_placed && wires_floating && wires_rect.is_positive()).then(|| wires_rect.top());
            if wires_top.is_some() && wires_rect.center().y > content.center().y && wires_rect.top() - content.top() > 120.0 {
                content.max.y = content.max.y.min(wires_rect.top());
            }
            if let Some((kind, pages)) = &preview {
                ui.painter().rect_filled(canvas_rect, 0, t.canvas);
                ui.scope_builder(egui::UiBuilder::new().id_salt("harness_preview").max_rect(content.shrink(12.0)), |ui| {
                    output_export = outputs::show(ui, kind, pages, &mut output_page);
                });
                return;
            }
            ui.painter().rect_filled(canvas_rect, 0, t.canvas);
            // The canvas has its own layer, which the camera zooms and pans; the bars and the
            // docked card have a layer above it, so their clicks win over the canvas under them.
            let pane_layer = ui.layer_id();
            let canvas_layer = egui::LayerId::new(pane_layer.order, ui.scope_id().with("harness_canvas_layer"));
            let overlay_layer = egui::LayerId::new(pane_layer.order, ui.scope_id().with("harness_overlay_layer"));
            ui.ctx().set_sublayer(pane_layer, canvas_layer);
            ui.ctx().set_sublayer(pane_layer, overlay_layer);
            // Each overlay piece is its own child: a child covers the canvas under all of its rect.
            let clip = canvas_rect.intersect(ui.clip_rect());
            let navigation_bar = pcbcraft_chrome::canvas_navigation::layout(content, true);
            // A clicked finding zooms the canvas to its items: the layout for segments and nodes,
            // the wiring diagram for plugs and wires.
            let zoom = check.as_ref().and_then(|_| zoomed(harness, &focus));
            if let Some((_, layout)) = &zoom {
                laying_out = *layout;
            }
            let harness = zoom.as_ref().map(|(zoomed, _)| zoomed).unwrap_or(harness);
            // The drawing keeps the frame it was fitted in: a card that opens, moves, docks or
            // folds floats over it and changes neither the view nor where an item shows. Fit
            // frames it again in what the cards leave clear.
            let frame = &mut frames[usize::from(laying_out)];
            if navigate == Some(camera::Navigate::Fit) {
                *frame = None;
            }
            let framed = camera::Frame::of(*frame, canvas_rect, wires_top, content);
            *frame = Some(framed);
            if framed.settling {
                ui.ctx().request_repaint();
            }
            let framed = framed.clear;
            let top = framed.top();
            let below = {
                let bar = pcbcraft_chrome::canvas_navigation::layout(framed, true).rect;
                if bar.is_positive() { bar.top() - 6.0 } else { framed.bottom() }
            };
            let drawing = egui::Rect::from_min_max(egui::pos2(framed.left(), top), egui::pos2(framed.right(), below.max(top + 40.0)));
            // A docked card that no corner of the layout holds clear moves the drawing right of it,
            // for as long as that card shows.
            let strip_key = ui.scope_id().with("harness_dock_strip");
            let strip = laying_out && card.is_some() && ui.data(|data| data.get_temp::<bool>(strip_key)).unwrap_or(false);
            let mut layout_rect = drawing;
            if strip {
                layout_rect.min.x = (drawing.left() + section::DOCK_STRIP).min(drawing.right() - 40.0);
            }
            let area = if laying_out { layout_rect } else { drawing };
            // The camera: the wheel and a pinch zoom about the pointer, the middle button pans.
            let camera = &mut cameras[usize::from(laying_out)];
            let hovered = ui.rect_contains_pointer(canvas_rect) && !egui::Popup::is_any_open(ui.ctx());
            let pointer = ui.input(|input| input.pointer.hover_pos()).filter(|_| hovered);
            if let Some(pointer) = pointer {
                let (wheel, panning, moved) = ui.input(|input| {
                    let wheel = crate::canvas_camera::wheel(&input.events, canvas_rect.height(), navigation);
                    (wheel, input.pointer.button_down(egui::PointerButton::Middle), input.pointer.delta())
                });
                if wheel.zoom + wheel.pinch != 0.0 {
                    camera.zoom_about(drawing, pointer, camera.zoom * (wheel.zoom + wheel.pinch).exp());
                }
                camera.pan += wheel.pan + if panning { moved } else { egui::Vec2::ZERO };
            }
            let ctx = ui.ctx().clone();
            let drawn = |item: Uuid| camera::drawn(&ctx, canvas_layer, item);
            match navigate {
                Some(camera::Navigate::Fit) => {
                    *camera = camera::Camera::default();
                    layout::refit(ui.ctx());
                }
                Some(camera::Navigate::Zoom(zoom)) => camera.set_zoom(zoom),
                Some(camera::Navigate::Selection) => {
                    if let Some(item) = selection.and_then(&drawn) {
                        camera.frame(drawing, item);
                    }
                }
                // At Fit the whole harness shows, so the row's item is in view already.
                Some(camera::Navigate::Reveal(item)) if !camera.fits() => {
                    if let Some(item) = drawn(item) {
                        camera.center_on(drawing, item.center());
                    }
                }
                Some(camera::Navigate::Reveal(_)) | None => {}
            }
            let to_global = camera.to_global(drawing);
            // The grid, under the canvas: one drawing millimetre is one point on the wiring canvas.
            let (origin, per_mm) = if laying_out { layout::grid(ui.ctx(), harness, area) } else { (area.min, 1.0) };
            grid_step = per_mm * grid_mm * camera.zoom;
            pcbcraft_chrome::grid::paint_style(&ui.painter().with_clip_rect(canvas_rect), canvas_rect, to_global * origin, grid_step, grid_color, grid_style);
            let shown_area = ui.interact(drawing, ui.scope_id().with("harness_canvas_view"), egui::Sense::hover());
            pcbcraft_chrome::automation::publish(ui, &shown_area, "harness.canvas.view");
            ui.ctx().set_transform_layer(canvas_layer, to_global);
            let mut canvas_ui = ui.new_child(egui::UiBuilder::new().layer_id(canvas_layer).max_rect(area).id_salt("harness_canvas_ui"));
            canvas_ui.set_clip_rect(to_global.inverse() * canvas_rect.intersect(ui.clip_rect()));
            let mut canvas_action = if laying_out {
                layout::show(&mut canvas_ui, harness, area, &lit_items, pending.as_deref(), &overlay, tool == Tool::Select)
            } else {
                canvas::show(&mut canvas_ui, harness, area, &lit_items, pending.as_deref(), &overlay, tidy)
            };
            if let Some(pointer) = pointer {
                let at = to_global.inverse() * pointer;
                pointer_um = Some(if laying_out { layout::drawing_at(ui.ctx(), harness, area, at) } else { canvas::to_um(area.min, at) });
            }
            // The docked card keeps clear of the drawn nodes, plugs and captions of the layout.
            let items: Vec<egui::Rect> = if laying_out { layout::items(ui).into_iter().map(|item| to_global * item).collect() } else { Vec::new() };
            // Only the anchor tracks the camera. Keeping the card on the overlay leaves its text
            // readable and its title and Unpin button reachable at every canvas zoom.
            if laying_out {
                for (segment, reply) in &pinned_cards {
                    if let Some((at, across)) = layout::anchor(ui.ctx(), harness, area, *segment) {
                        // Within the part of the canvas the cards leave clear, so no card hides it.
                        let natural = section::beside(content, reply, to_global * at, across);
                        let drag = ui.scope_id().with(("pinned_section_drag", segment));
                        let rect = section::placement(ui.ctx(), drag, natural, natural.min, content);
                        let mut card_ui = over_canvas(ui, overlay_layer, rect, clip, &format!("harness_pinned_{segment}"));
                        canvas_action = section::show_card(&mut card_ui, rect, reply, true, drag, Some(*segment) == section).or(canvas_action);
                    }
                }
            }
            if let Some(reply) = &card {
                let (rect, clear) = section::docked(drawing, reply, &items);
                if laying_out && !clear && !strip {
                    ui.data_mut(|data| data.insert_temp(strip_key, true));
                    ui.ctx().request_repaint();
                }
                let drag = ui.scope_id().with(("floating_section_drag", section));
                let rect = section::placement(ui.ctx(), drag, rect, drawing.min, drawing);
                let mut card_ui = over_canvas(ui, overlay_layer, rect, clip, "harness_docked");
                canvas_action = section::show_card(&mut card_ui, rect, reply, false, drag, false).or(canvas_action);
            } else {
                ui.data_mut(|data| data.remove::<bool>(strip_key));
            }
            // The view toggles: icon buttons in the bottom bar, beside the zoom buttons.
            let toggles_key = ui.scope_id().with("harness_view_bar_width");
            let toggles = {
                // The bar's width as it was last painted; the first paint takes the estimate.
                let mut size = section::toggles_size();
                size.x = ui.data(|data| data.get_temp::<f32>(toggles_key)).unwrap_or(size.x);
                // Right of the zoom buttons when there is room, else left of them.
                let bar = navigation_bar.rect;
                let (left, middle) = if !bar.is_positive() {
                    (content.right() - 8.0 - size.x, content.bottom() - 8.0 - size.y / 2.0)
                } else if bar.right() + 8.0 + size.x <= content.right() {
                    (bar.right() + 8.0, bar.center().y)
                } else if bar.left() - 8.0 - size.x >= content.left() {
                    (bar.left() - 8.0 - size.x, bar.center().y)
                } else {
                    // When both rows cannot fit side by side, leave the photo toggle and zoom controls accessible.
                    (content.center().x - size.x / 2.0, bar.top() - 6.0 - size.y / 2.0)
                };
                egui::Rect::from_min_size(egui::pos2(left.max(content.left()), middle - size.y / 2.0), size)
            };
            let (toggle, painted) = section::show_toggles(&mut over_canvas(ui, overlay_layer, toggles, clip, "harness_view_bar"), &view, keys);
            view_clicked = toggle;
            if (painted - toggles.width()).abs() > 0.5 {
                ui.data_mut(|data| data.insert_temp(toggles_key, painted));
                ui.ctx().request_repaint();
            }
            if let Some(line) = section::summary(harness, &chosen) {
                let beside = if navigation_bar.rect.is_positive() { navigation_bar.rect.left().min(toggles.left()) } else { toggles.left() };
                let right = beside - 8.0;
                let row = section::summary_row(egui::Rect::from_min_max(content.min, egui::pos2(right, content.bottom())));
                section::show_summary(&mut over_canvas(ui, overlay_layer, row, clip, "harness_summary"), row, &line);
            }
            // The Schematic's navigation bar, on the camera of this canvas.
            let name = if laying_out { "Harness layout canvas" } else { "Harness wiring canvas" };
            if let Some(command) = crate::editor_workspace::pane_navigation(ui, false, id, &navigation_bar, name, selection.is_some(), false) {
                use pcbcraft_chrome::canvas_navigation::Command;
                match command {
                    Command::ZoomIn => camera.set_zoom(camera.zoom * crate::canvas_camera::ZOOM_STEP),
                    Command::ZoomOut => camera.set_zoom(camera.zoom / crate::canvas_camera::ZOOM_STEP),
                    Command::Fit => {
                        *camera = camera::Camera::default();
                        frames[usize::from(laying_out)] = None;
                    }
                    Command::ZoomToSelection => {
                        if let Some(item) = selection.and_then(&drawn) {
                            camera.frame(drawing, item);
                        }
                    }
                }
                ui.ctx().request_repaint();
            }
            item_action = table_action.or(canvas_action);
            if strip_height <= 0.0 {
                return;
            }
            // The Analyze strip: the Fit table, with the check results beside it.
            let strip = egui::Rect::from_min_max(egui::pos2(pane.left(), canvas_rect.bottom()), pane.max);
            ui.painter().rect_filled(strip, 0, t.panel);
            ui.painter().hline(strip.x_range(), strip.top(), egui::Stroke::new(1.0, t.border));
            let mut table_rect = strip.shrink2(egui::vec2(12.0, 6.0));
            if let Some(report) = &check {
                let results = if fitting {
                    let split = table_rect.left() + table_rect.width() * 0.55;
                    let results = egui::Rect::from_min_max(egui::pos2(split + 12.0, table_rect.top()), table_rect.max);
                    table_rect.max.x = split;
                    results
                } else {
                    table_rect
                };
                let title = rows.iter().find(|(id, _)| Some(*id) == selected).map(|(_, name)| name.as_str()).unwrap_or_default();
                finding_clicked = ui
                    .scope_builder(egui::UiBuilder::new().id_salt("harness_check").max_rect(results), |ui| {
                        ui.set_clip_rect(results.intersect(ui.clip_rect()));
                        check_pane::show(ui, title, report, finding)
                    })
                    .inner;
            }
            if fitting {
                ui.scope_builder(egui::UiBuilder::new().id_salt("harness_table").max_rect(table_rect), |ui| {
                    ui.set_clip_rect(table_rect.intersect(ui.clip_rect()));
                    ui.label(pcbcraft_chrome::shell::dim(format!("Fit ({} segments)", harness.segments.len())));
                    tables::fit(ui, harness);
                });
            }
        });
        if let Some(view) = self.views.view_mut(id) {
            view.panels = panels;
        }
        if let Some(state) = self.views.view_mut(id).and_then(|view| view.harness.as_mut()) {
            state.cache = cache;
            state.segment_mm = segment_mm;
            state.label_text = label_text;
            state.browser = browser;
            state.props = props_draft;
            state.camera = cameras;
            state.frame = frames;
            state.props_collapsed ^= props_toggle;
            state.table_collapsed ^= fold_table;
            state.wires_auto = wires_auto;
            if first_layout && let Some(harness) = state.harness {
                state.laid_out.push(harness);
            }
            (state.pointer_um, state.grid_step) = (pointer_um, grid_step);
            if matches!(state.tool, Tool::Wire | Tool::Segment) && state.pending.is_some() && ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                state.pending = None;
            }
        }
        match action {
            pcbcraft_chrome::empty_state::Action::Primary if enabled => self.new_harness(id),
            pcbcraft_chrome::empty_state::Action::Secondary => {
                self.message = self.enter_workspace(ui.ctx(), "schematic", Placement::Here).err();
            }
            _ => {}
        }
        let mut selected_rows = None;
        // A harness menu row: Rename and Properties show the harness with nothing selected, which
        // is when the Properties card lists the harness itself.
        let mut edit_harness = None;
        match browser_pick {
            Some(browser::Pick::Harness(harness)) => clicked = Some(harness),
            // The same path as the ribbon's variant list.
            Some(browser::Pick::Variant(variant)) => {
                if let Some(state) = self.views.view_mut(id).and_then(|view| view.harness.as_mut()) {
                    state.show_variant(variant);
                }
            }
            Some(browser::Pick::Items(items, frame)) => selected_rows = Some((items, frame)),
            Some(browser::Pick::Edit(harness, rename)) => {
                clicked = (selected != Some(harness)).then_some(harness);
                edit_harness = Some(rename);
            }
            Some(browser::Pick::Menu(action)) => item_action = item_action.or(Some(action)),
            Some(browser::Pick::Delete(harness)) => {
                let params = json!({"harness": harness, "expected_revision": self.session.revision()});
                if let Some(error) = self.run_project_command(DELETE, &params, None) {
                    self.message = Some(error.to_string());
                }
            }
            None => {}
        }
        if let Some(harness) = clicked
            && let Some(state) = self.views.view_mut(id).and_then(|view| view.harness.as_mut())
        {
            (state.harness, state.selection, state.pending, state.section) = (Some(harness), None, None, None);
            (state.check, state.finding) = (None, None);
            state.marked.clear();
            state.pinned.clear();
            state.trace.clear();
            state.focus.clear();
            state.camera = Default::default();
        }
        // A Browser row selects its item (a net: its wires) and brings it into view; a double
        // click fills the view with it.
        if let Some((items, frame)) = selected_rows
            && let Some(state) = self.views.view_mut(id).and_then(|view| view.harness.as_mut())
        {
            if shown.as_ref().is_some_and(|h| h.segments.iter().flat_map(|s| &s.coverings).any(|c| Some(&c.id) == items.first())) {
                state.props_collapsed = false;
                self.properties_open = true;
            }
            (state.selection, state.marked) = (items.first().copied(), items.iter().skip(1).copied().collect());
            (state.finding, state.focus, state.section) = (None, Vec::new(), None);
            state.navigate = items.first().map(|item| if frame { camera::Navigate::Selection } else { camera::Navigate::Reveal(*item) });
            ui.ctx().request_repaint();
        }
        if let Some(rename) = edit_harness
            && let Some(state) = self.views.view_mut(id).and_then(|view| view.harness.as_mut())
        {
            (state.selection, state.props_collapsed) = (None, false);
            state.marked.clear();
            state.props.focus(rename.then_some("name"));
            self.properties_open = true;
        }
        match commit {
            Some(props::Commit::Rename(name)) => self.harness_command(id, RENAME, json!({"name": name})),
            Some(props::Commit::Set(item, fields)) => self.harness_command(id, SET_ITEM, json!({"item": item, "fields": fields})),
            Some(props::Commit::Mate(plug, footprint, pin_map)) => self.harness_mate(id, &plug, &footprint, pin_map),
            Some(props::Commit::ChoosePhoto(plug)) => {
                if let Some(harness) = selected {
                    self.message = self.start_harness_import(ui.ctx(), id, dialogs::Import::Photo { harness, plug }).err();
                }
            }
            Some(props::Commit::ChangePart(plug, terminal)) => {
                use crate::parts_browser::harness_scope::Kind;
                self.parts.open_harness(if terminal { Kind::Contact } else { Kind::Housing }, None, Some(plug));
            }
            Some(props::Commit::Refused(why)) => self.message = Some(why),
            None => {}
        }
        if let Some(action) = view_clicked {
            self.harness_tool(id, action);
        }
        if build_layout {
            self.harness_command(id, AUTO_LAYOUT, json!({}));
        }
        if let Some(mut item) = item_action.or(finding_clicked.map(Action::Finding)) {
            // Ctrl or Shift with the Select tool adds the clicked item to the selection, or takes
            // it out, on the canvases as in the table.
            let adding = tool == Tool::Select && ui.input(|input| input.modifiers.command || input.modifiers.ctrl || input.modifiers.shift);
            if adding {
                use pcbcraft_engine::harness::model::NodeAt;
                let harness = shown.as_ref();
                item = match item {
                    Action::Select(Some(picked)) => Action::Toggle(picked),
                    Action::Node(name) => match harness.and_then(|harness| harness.node(&name)) {
                        Some(node) => Action::Toggle(match node.at {
                            Some(NodeAt::Plug(at) | NodeAt::Splice(at)) => at,
                            _ => node.id,
                        }),
                        None => Action::Node(name),
                    },
                    Action::Segment(name, fraction, at) => match harness.and_then(|harness| harness.segment(&name)) {
                        Some(segment) => Action::Toggle(segment.id),
                        None => Action::Segment(name, fraction, at),
                    },
                    other => other,
                };
            }
            self.harness_action(id, item);
        }
        if let Some(reference) = picked {
            if let Some(state) = self.views.view_mut(id).and_then(|view| view.harness.as_mut()) {
                state.board_pick = false;
            }
            // A header that catalog housings name as their mate asks which housing; any other
            // header gets a plug copied from its pads.
            let mates = pcbcraft_engine::harness::catalog::mating(self.session.libraries(), self.session.project(), &json!({"footprint":reference}));
            if mates.is_ok_and(|reply| reply["mates"].as_array().is_some_and(|mates| !mates.is_empty())) {
                self.parts.open_harness(crate::parts_browser::harness_scope::Kind::Housing, Some(reference), None);
            } else {
                self.harness_command(id, PLUG_FROM_BOARD, json!({"footprint":reference}));
            }
        }
        if let Some((plug, header)) = mate_picked {
            if let Some(state) = self.views.view_mut(id).and_then(|view| view.harness.as_mut()) {
                state.mate_pick = None;
            }
            self.harness_mate(id, &plug, &header, serde_json::Value::Null);
        }
        if let Some(state) = self.views.view_mut(id).and_then(|view| view.harness.as_mut()) {
            state.output_page = output_page;
        }
        if output_export {
            self.export_harness_output(ui.ctx(), id);
        }
    }

    /// Run a camera or grid window command on Harness pane `id`: `view.fit`, `view.zoom`
    /// (`zoom_percent` of Fit), `view.zoom_to_selection` and `view.set_grid` (`spacing_nm`,
    /// `snap`). The camera moves on the next paint; the grid is a preference, as on the Schematic.
    pub(crate) fn harness_view_command(&mut self, id: ViewId, command: &str, params: &serde_json::Value) -> Result<(), String> {
        if command == "view.set_grid" {
            let (spacing, snap) = (params["spacing_nm"].as_i64(), params["snap"].as_bool());
            if spacing.is_none() && snap.is_none() {
                return Err("view.set_grid needs spacing_nm, snap or both".into());
            }
            if let Some(spacing) = spacing.filter(|spacing| pcbcraft_chrome::grid::SPACING_RANGE_NM.contains(spacing)) {
                self.preferences.harness_grid_nm = spacing;
            }
            if let Some(snap) = snap {
                self.preferences.harness_grid_snap = snap;
            }
            return Ok(());
        }
        let state = self.views.view_mut(id).and_then(|view| view.harness.as_mut()).ok_or("The addressed view closed")?;
        state.navigate = Some(match command {
            "view.fit" => camera::Navigate::Fit,
            "view.zoom" => camera::Navigate::Zoom(params["zoom_percent"].as_u64().unwrap_or(100) as f32 / 100.0),
            _ if state.selection.is_none() => return Err("Select a harness item first.".into()),
            _ => camera::Navigate::Selection,
        });
        Ok(())
    }
}

/// A harness refusal in plain words for the status bar: a mate refusal reads without its
/// `harness.<reason>:` code, and a count mismatch says what to do next. Any other error is kept.
fn plain(error: &str) -> String {
    match error.split_once(": ") {
        Some(("harness.pin_map_mismatch", text)) => {
            format!("{} Pick the pad of each cavity in Properties, then press Mate.", text.replace("; give a pin_map.", "."))
        }
        Some(("harness.unknown_cavity" | "harness.unknown_pad" | "harness.cavity_in_use", text)) => text.to_owned(),
        _ => error.to_owned(),
    }
}

/// A child of `ui` on the overlay layer for one piece drawn over the canvas (the bar, the docked
/// card, the summary line), clipped to `clip`. A child takes the pointer from the canvas between
/// its start `rect.min` and all it draws, so `rect` is the piece and no more.
fn over_canvas(ui: &mut egui::Ui, layer: egui::LayerId, rect: egui::Rect, clip: egui::Rect, salt: &str) -> egui::Ui {
    let mut child = ui.new_child(egui::UiBuilder::new().layer_id(layer).max_rect(rect).id_salt(salt));
    child.set_clip_rect(clip);
    child
}

/// The variant dropdown of the ribbon's View tab: Full harness, then each variant. Returns the
/// choice when it changes (`Some(None)` for the full harness).
fn variant_choice(ui: &mut egui::Ui, variants: &[String], shown: Option<&str>) -> Option<Option<String>> {
    let mut choice = None;
    let combo = pcbcraft_chrome::controls::Choice::from_id_salt("harness_variant").selected_text(shown.unwrap_or("Full harness")).show_ui(ui, |ui| {
        let full = ui.selectable_label(shown.is_none(), "Full harness");
        pcbcraft_chrome::automation::publish(ui, &full, "harness.variant:full");
        if full.clicked() && shown.is_some() {
            choice = Some(None);
        }
        for name in variants {
            let option = ui.selectable_label(shown == Some(name.as_str()), name);
            pcbcraft_chrome::automation::publish(ui, &option, format!("harness.variant.{name}"));
            if option.clicked() && shown != Some(name.as_str()) {
                choice = Some(Some(name.clone()));
            }
        }
    });
    combo.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, "Variant"));
    pcbcraft_chrome::automation::publish(ui, &combo.response, "harness.variant");
    choice
}

/// The part of `harness` a check finding's `focus` items zoom to, and whether it is the layout
/// (segments and nodes) rather than the wiring diagram (plugs and wires). `None` when nothing in
/// the focus can be shown.
fn zoomed(harness: &Harness, focus: &[Uuid]) -> Option<(Harness, bool)> {
    let mut zoomed = harness.clone();
    let segments: Vec<_> = harness.segments.iter().filter(|segment| focus.contains(&segment.id)).collect();
    let mut nodes: Vec<Uuid> = harness.nodes.iter().map(|node| node.id).filter(|node| focus.contains(node)).collect();
    nodes.extend(segments.iter().flat_map(|segment| [segment.from, segment.to]));
    if !nodes.is_empty() {
        zoomed.nodes.retain(|node| nodes.contains(&node.id));
        zoomed.segments.retain(|segment| nodes.contains(&segment.from) && nodes.contains(&segment.to));
        return Some((zoomed, true));
    }
    let plug = |end: &End| match end {
        End::Cavity { plug, .. } => Some(*plug),
        _ => None,
    };
    let mut plugs: Vec<Uuid> = harness.plugs.iter().map(|plug| plug.id).filter(|plug| focus.contains(plug)).collect();
    plugs.extend(harness.wires.iter().filter(|wire| focus.contains(&wire.id)).flat_map(|wire| [plug(&wire.from), plug(&wire.to)]).flatten());
    if plugs.is_empty() {
        return None;
    }
    zoomed.plugs.retain(|item| plugs.contains(&item.id));
    zoomed
        .wires
        .retain(|wire| focus.contains(&wire.id) || [&wire.from, &wire.to].into_iter().all(|end| plug(end).is_some_and(|id| plugs.contains(&id))));
    Some((zoomed, false))
}

/// The part reference of the Covering (0), Clip (1) or Label (2) tool's harness-basics part.
fn dress_part(index: usize) -> serde_json::Value {
    json!({"library":"harness-basics","id":DRESS_PARTS[index.min(2)],"revision":1})
}

/// The Segment tool's typed length, plus and minus tolerance in micrometres. Each field reads
/// sums and units (`40 + 30`, `1m 20cm`, `5' 3"`; a bare number is mm). The length must be
/// positive; an empty tolerance is zero.
fn segment_um(typed: &[String; 3]) -> Result<[i64; 3], String> {
    let mut um = [0; 3];
    for (index, (text, name)) in typed.iter().zip(["length", "plus tolerance", "minus tolerance"]).enumerate() {
        let text = text.trim();
        if text.is_empty() && index > 0 {
            continue;
        }
        um[index] = pcbcraft_engine::harness::units::parse_length_um(text).map_err(|error| format!("Segment {name}: {error}"))?;
        if index == 0 && um[index] <= 0 {
            return Err("The segment length must be more than 0.".into());
        }
    }
    Ok(um)
}

/// The rows of the active Layout tool in the Tool section of the Properties card. Values survive
/// switching away from a tool.
fn layout_fields(ui: &mut egui::Ui, tool: Tool, segment_mm: &mut [String; 3], label_text: &mut String) {
    use pcbcraft_chrome::properties;
    properties::label_column(ui, ui.available_width() / 2.0, |ui| match tool {
        Tool::Segment => {
            for (text, (label, handle)) in segment_mm.iter_mut().zip([("Length mm", "length"), ("Plus mm", "plus"), ("Minus mm", "minus")]) {
                properties::named_text(ui, label, text, format!("harness.layout.segment_{handle}"));
            }
        }
        Tool::Label => {
            properties::named_text(ui, "Label text", label_text, "harness.layout.label_text");
        }
        _ => {}
    });
}

fn tool<'a>(icon: ToolIcon, label: &'a str, description: &'static str, enabled: bool) -> RibbonTool<'a> {
    RibbonTool { icon, label, description, shortcut: "", enabled, active: false, menu_check: None }
}

#[cfg(test)]
mod cache_tests {
    use super::Cache;
    use serde_json::json;

    #[test]
    fn cache_runs_a_command_once_per_revision_harness_and_variant() {
        let harness = uuid::Uuid::from_u128(7);
        let mut cache = Cache::default();
        let mut runs = 0;
        let mut get = |cache: &mut Cache, revision: u64, variant: Option<&str>, name: &str| {
            cache.get((revision, harness, variant.map(str::to_owned)), name.to_owned(), || {
                runs += 1;
                Ok(json!(runs))
            })
        };
        assert_eq!(get(&mut cache, 1, None, "loads"), Ok(json!(1)));
        assert_eq!(get(&mut cache, 1, None, "loads"), Ok(json!(1)), "kept for the same revision");
        assert_eq!(get(&mut cache, 1, None, "section N1-N2"), Ok(json!(2)), "each command has its own reply");
        assert_eq!(get(&mut cache, 2, None, "loads"), Ok(json!(3)), "a new revision runs it again");
        assert_eq!(get(&mut cache, 2, Some("Short"), "loads"), Ok(json!(4)), "so does another variant");
        assert_eq!(get(&mut cache, 2, Some("Short"), "section N1-N2"), Ok(json!(5)), "older replies are dropped");
    }
}
