//! The Harness workspace: a project-scoped service pane for wire harnesses. Every action runs an
//! engine `harness.*` command, so the GUI and MCP share one revision check and one undo history.
use crate::{Dialog, PcbApp, ViewId, editor_windows};
use pcbcraft_chrome::workspace::{self, Placement, RibbonTool, ToolIcon};
use pcbcraft_engine::harness::commands::CREATE;
use serde_json::json;
use uuid::Uuid;

/// The Harness workspace's ribbon tabs, in order.
pub(super) const TABS: [&str; 5] = ["Capture", "Layout", "Analyze", "Outputs", "View"];
const VIEW_TAB: usize = 4;

/// One pane's harness presentation: the harness it shows and its ribbon tab.
#[derive(Clone, Debug, Default)]
pub(super) struct State {
    harness: Option<Uuid>,
    tab: usize,
}

impl State {
    /// Duplicate the presentation for a split or a new window.
    pub(super) fn fork(&self) -> Self {
        self.clone()
    }

    /// The harness this pane shows, for `app.inspect_editor`.
    pub(super) fn inspect(&self) -> serde_json::Value {
        json!({"harness": self.harness})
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
        let previous = std::mem::replace(&mut self.integrated_titlebar, integrated);
        self.app_bar(ui, enabled);
        self.integrated_titlebar = previous;
        let area = ui
            .add_enabled_ui(enabled, |ui| {
                self.harness_ribbon(ui);
                let name = self.session.project().map_or("No project open", |project| project.name.as_str());
                pcbcraft_chrome::shell::status_bar(
                    ui,
                    |ui| {
                        ui.scope(|ui| {
                            ui.set_max_width(ui.available_width() * 0.4);
                            ui.label(pcbcraft_chrome::shell::dim(name));
                        });
                        pcbcraft_chrome::shell::status_message(ui, self.message.as_deref(), self.file_notice.as_deref());
                    },
                    |_| {},
                );
                let area = ui.available_rect_before_wrap();
                self.editor_workspace(ui, area);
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

    /// The Harness ribbon: Capture holds New harness; View holds the pane layout tools. Layout,
    /// Analyze and Outputs have no tools yet.
    fn harness_ribbon(&mut self, ui: &mut egui::Ui) {
        let entries = self.workspace_entries();
        let search = self.command_search_shortcut();
        let id = self.views.active.id();
        let docked = self.views.host == self.views.main;
        let can_create = self.session.project().is_some() && self.session.available(CREATE);
        let Some(state) = self.views.active.harness.as_mut() else { return };
        let mut tab = state.tab;
        let capture = [tool(ToolIcon::Shared("plus"), "New harness", "Create an empty harness in the project", can_create)];
        let layout = [
            tool(ToolIcon::SplitView, "Split", "Split Harness workspace", true),
            tool(ToolIcon::EditorWindow, if docked { "Detach" } else { "Dock" }, "Detach or dock Harness pane", !crate::IN_BROWSER),
            tool(ToolIcon::EditorWindow, "New window", "Open Harness in a new window", !crate::IN_BROWSER),
        ];
        let (mut capture_action, mut layout_action) = (None, None);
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
                }
                if shown == VIEW_TAB {
                    layout_action = workspace::ribbon_group(ui, "Layout", &layout);
                }
            },
        );
        state.tab = tab;
        if capture_action == Some(0) {
            self.new_harness(id);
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

    /// Paint one Harness pane: the project's harnesses, or the empty-state introduction when it has none.
    pub(crate) fn harness_pane(&mut self, ui: &mut egui::Ui, id: ViewId) {
        ui.painter().rect_filled(ui.max_rect(), 0, pcbcraft_chrome::Tokens::get().backdrop);
        let mut rows: Vec<(Uuid, String)> =
            self.session.project().map(|project| project.harnesses().map(|harness| (harness.id, harness.name.clone())).collect()).unwrap_or_default();
        rows.sort_by_cached_key(|(_, name)| name.to_lowercase());
        let Some(selected) = self.views.view(id).and_then(|view| view.harness.as_ref()).map(|state| state.harness) else { return };
        let mut clicked = None;
        let mut action = pcbcraft_chrome::empty_state::Action::None;
        let enabled = self.session.available(CREATE);
        ui.scope_builder(egui::UiBuilder::new().id_salt(("harness_pane", id.0)).max_rect(ui.max_rect().shrink(16.0)), |ui| {
            if rows.is_empty() {
                action = pcbcraft_chrome::empty_state::show(
                    ui,
                    "Start a wire harness",
                    "This project has no harness yet. A harness connects the project's boards with cables, kept beside the schematic and the boards.",
                    ["New harness", "Open schematic"],
                    &["Add a plug for each board connector", "Draw the wires between plug pins", "Check the harness and export its drawings"],
                    enabled,
                );
                return;
            }
            ui.label(pcbcraft_chrome::shell::dim(format!("Harnesses ({})", rows.len())));
            for (harness, name) in &rows {
                if ui.selectable_label(selected == Some(*harness), name).clicked() {
                    clicked = Some(*harness);
                }
            }
        });
        match action {
            pcbcraft_chrome::empty_state::Action::Primary if enabled => self.new_harness(id),
            pcbcraft_chrome::empty_state::Action::Secondary => {
                self.message = self.enter_workspace(ui.ctx(), "schematic", Placement::Here).err();
            }
            _ => {}
        }
        if let Some(harness) = clicked
            && let Some(state) = self.views.view_mut(id).and_then(|view| view.harness.as_mut())
        {
            state.harness = Some(harness);
        }
    }
}

fn tool<'a>(icon: ToolIcon, label: &'a str, description: &'static str, enabled: bool) -> RibbonTool<'a> {
    RibbonTool { icon, label, description, shortcut: "", enabled, active: false, menu_check: None }
}
