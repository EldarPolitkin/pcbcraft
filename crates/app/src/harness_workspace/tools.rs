//! Harness single-key tools and the audit table of the Harness ribbon. A key and its ribbon button
//! run one [`PcbApp::harness_tool`] action, so both reach the same engine command.
use super::{ADD_PLUG, ADD_SPLICE, ANALYZE_TAB, GROUP, LAYOUT_TAB, NEW_PLUG_CAVITIES, PLUG_FROM_BOARD, ROUTE_WIRE, SET_ITEM, Tool};
use crate::keymap::{
    self, HARNESS_CABLE, HARNESS_CHECK, HARNESS_CLIP, HARNESS_COVERING, HARNESS_LABEL, HARNESS_MEASURE, HARNESS_NODE, HARNESS_PAIR, HARNESS_PLUG,
    HARNESS_ROUTE, HARNESS_SEGMENT, HARNESS_SELECT, HARNESS_SPLICE, HARNESS_TERMINAL, HARNESS_TRACE, HARNESS_VIEW_DASH, HARNESS_VIEW_FIT,
    HARNESS_VIEW_IDS, HARNESS_VIEW_INLINE, HARNESS_VIEW_NET, HARNESS_VIEW_PARTS, HARNESS_VIEW_SCALE, HARNESS_VIEW_WARNINGS, HARNESS_WIRE,
};
use crate::parts_browser::harness_scope::{HarnessPick, Kind};
use crate::{PcbApp, ViewId};
use serde_json::json;
use uuid::Uuid;

/// The editable Harness key actions in dispatch order: the shifted chords first, because an
/// unshifted binding also matches a shifted key.
const KEYS: [&str; 23] = [
    HARNESS_PAIR,
    HARNESS_TRACE,
    HARNESS_VIEW_SCALE,
    HARNESS_PLUG,
    HARNESS_TERMINAL,
    HARNESS_WIRE,
    HARNESS_CABLE,
    HARNESS_SPLICE,
    HARNESS_NODE,
    HARNESS_SEGMENT,
    HARNESS_ROUTE,
    HARNESS_COVERING,
    HARNESS_CLIP,
    HARNESS_LABEL,
    HARNESS_MEASURE,
    HARNESS_CHECK,
    HARNESS_VIEW_FIT,
    HARNESS_VIEW_NET,
    HARNESS_VIEW_DASH,
    HARNESS_VIEW_PARTS,
    HARNESS_VIEW_IDS,
    HARNESS_VIEW_WARNINGS,
    HARNESS_VIEW_INLINE,
];

impl PcbApp {
    /// Run the Harness key pressed in the active pane, unless a field, a dialog or a popup owns the
    /// keyboard. Escape returns to the Select tool; with Select already on it clears the selection.
    pub(super) fn harness_shortcuts(&mut self, ctx: &egui::Context) {
        if self.home
            || !matches!(self.dialog, crate::Dialog::None)
            || self.files.busy()
            || self.project_action_pending()
            || !ctx.input(|input| input.focused)
            || ctx.egui_wants_keyboard_input()
            || egui::Popup::is_any_open(ctx)
            || self.parts.is_modal()
        {
            return;
        }
        let id = self.views.active.id();
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.harness_tool(id, HARNESS_SELECT);
            return;
        }
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Delete)) {
            self.delete_harness_selection(id);
            return;
        }
        let ignore = keymap::inactive_outside(keymap::Scope::Harness);
        if let Some(action) = KEYS.into_iter().find(|action| self.keymap.consume_ignoring(ctx, action, &ignore)) {
            self.harness_tool(id, action);
        }
    }

    /// Run a confirmed Parts Catalog pick on the active pane's harness, one undo step: a new plug
    /// (`harness.add_plug`), the mated plug of a board header (`harness.plug_from_board`) or a
    /// part change of a plug (`harness.set_item`, which keeps every wired cavity or is refused).
    pub(crate) fn harness_catalog_pick(&mut self, pick: HarnessPick) {
        let id = self.views.active.id();
        let mut params = json!({});
        if let Some(part) = &pick.part {
            params["part"] = part.clone();
            if !pick.option.is_empty() {
                params["option"] = json!(pick.option);
            }
            if !pick.config.is_empty() {
                params["config"] = json!(pick.config);
            }
        }
        match (pick.replace, pick.footprint) {
            (Some(plug), _) => {
                params["adopt_cavities"] = json!(true);
                self.harness_command(id, SET_ITEM, json!({"item":plug,"fields":params}));
            }
            (None, Some(footprint)) => {
                params["footprint"] = json!(footprint);
                self.harness_command(id, PLUG_FROM_BOARD, params);
            }
            (None, None) => {
                params["kind"] = json!(if pick.kind == Kind::Housing { "connector" } else { "terminal" });
                if pick.part.is_none() && pick.kind == Kind::Housing {
                    params["cavities"] = json!(NEW_PLUG_CAVITIES);
                }
                self.harness_command(id, ADD_PLUG, params);
            }
        }
    }

    /// The wires among pane `id`'s selection.
    fn harness_wires(&self, id: ViewId) -> Vec<Uuid> {
        let Some(state) = self.views.view(id).and_then(|view| view.harness.as_ref()) else { return Vec::new() };
        let shown = state.harness.and_then(|harness| self.session.project()?.harness(harness));
        state.chosen().into_iter().filter(|item| shown.is_some_and(|harness| harness.wires.iter().any(|wire| wire.id == *item))).collect()
    }

    /// Run one Harness key action on pane `id`, as its key or ribbon button does: a tool becomes
    /// the pointer tool (pressed again it returns to Select) on the tab that shows it, and an edit
    /// runs its `harness.*` command on the selection as one undo step.
    pub(super) fn harness_tool(&mut self, id: ViewId, action: &str) {
        let wires = self.harness_wires(id);
        let Some(state) = self.views.view_mut(id).and_then(|view| view.harness.as_mut()) else { return };
        let selected_wire = state.selection.filter(|item| wires.contains(item));
        if state.view.flip(action) {
            return;
        }
        if action == HARNESS_VIEW_FIT {
            // Fit drops the zoom to a check finding, so the whole harness shows again.
            (state.finding, state.focus) = (None, Vec::new());
            state.navigate = Some(super::camera::Navigate::Fit);
            return;
        }
        if action == HARNESS_SELECT && state.tool == Tool::Select {
            (state.selection, state.section, state.pending) = (None, None, None);
            state.marked.clear();
            return;
        }
        let tool = match action {
            HARNESS_SELECT => Some((Tool::Select, None)),
            HARNESS_WIRE => Some((Tool::Wire, Some(0))),
            HARNESS_NODE => Some((Tool::Node, Some(LAYOUT_TAB))),
            HARNESS_SEGMENT => Some((Tool::Segment, Some(LAYOUT_TAB))),
            HARNESS_COVERING => Some((Tool::Covering, Some(LAYOUT_TAB))),
            HARNESS_CLIP => Some((Tool::Clip, Some(LAYOUT_TAB))),
            HARNESS_LABEL => Some((Tool::Label, Some(LAYOUT_TAB))),
            HARNESS_TRACE => Some((Tool::Trace, Some(ANALYZE_TAB))),
            _ => None,
        };
        if let Some((tool, tab)) = tool {
            // Select and Wire are set; the other tools toggle, as their ribbon buttons do.
            let toggles = !matches!(tool, Tool::Select | Tool::Wire);
            state.tool = if toggles && state.tool == tool { Tool::Select } else { tool };
            state.pending = None;
            if tool == Tool::Trace {
                state.trace.clear();
            }
            // A tool opens the tab that shows it; the Wire and layout tools open their page too.
            if let Some(tab) = tab {
                state.show_tab(tab);
            }
            return;
        }
        match action {
            HARNESS_MEASURE => {
                if selected_wire.is_some() {
                    self.properties_open = true;
                    state.props_collapsed = false;
                } else {
                    self.message = Some("Select a wire to measure.".to_owned());
                }
            }
            HARNESS_CHECK => {
                state.tab = ANALYZE_TAB;
                self.run_harness_check(id);
            }
            // Plug and Terminal open the Parts Catalog in Harness scope; its first row is the generic one.
            HARNESS_PLUG => self.parts.open_harness(Kind::Housing, None, None),
            HARNESS_TERMINAL => self.parts.open_harness(Kind::Contact, None, None),
            HARNESS_CABLE => self.harness_command(id, GROUP, json!({"kind":"cable","members":wires})),
            HARNESS_PAIR => self.harness_command(id, GROUP, json!({"kind":"pair","members":wires})),
            HARNESS_SPLICE => self.harness_command(id, ADD_SPLICE, json!({"wires":wires})),
            HARNESS_ROUTE => {
                if let Some(wire) = selected_wire {
                    self.harness_command(id, ROUTE_WIRE, json!({"wire":wire}));
                }
            }
            _ => {}
        }
    }
}

/// The audit table of the Harness ribbon, read by the MCP coverage test.
#[cfg(test)]
pub(crate) mod ribbon {
    use crate::keymap::{
        self, HARNESS_CABLE, HARNESS_CHECK, HARNESS_CLIP, HARNESS_COVERING, HARNESS_LABEL, HARNESS_NODE, HARNESS_PAIR, HARNESS_PLUG, HARNESS_ROUTE,
        HARNESS_SEGMENT, HARNESS_SELECT, HARNESS_SPLICE, HARNESS_TERMINAL, HARNESS_TRACE, HARNESS_WIRE,
    };
    use pcbcraft_engine::harness::commands::{
        ADD_INLINE, ADD_NOTE, ADD_VARIANT, AUTO_LAYOUT, CREATE, DELETE_ITEMS, EXPORT, FRAME, GROUP, IMPORT_FROMTO, IMPORT_WIREVIZ, INSPECT,
        PLUG_FROM_BOARD, RELEASE, REVIEW_BOARDS, SET_ITEM, SET_WAYPOINTS,
    };

    /// Every Harness ribbon handle and what it runs: a `harness.*` engine command, a window command,
    /// or a Harness key action (which [`PcbApp::harness_tool`] turns into its command). The MCP
    /// coverage audit checks that each handle the ribbon shows is listed here and names one that exists.
    pub(crate) const RIBBON: &[(&str, &str)] = &[
        ("toolbar:Harness:New harness", CREATE),
        ("toolbar:Harness:Cable", HARNESS_CABLE),
        ("toolbar:Harness:Twisted pair", HARNESS_PAIR),
        ("toolbar:Harness:Shield", GROUP),
        ("toolbar:Place:Plug", HARNESS_PLUG),
        ("toolbar:Place:Terminal", HARNESS_TERMINAL),
        ("toolbar:Place:Plug from board", PLUG_FROM_BOARD),
        ("toolbar:Connect:Select", HARNESS_SELECT),
        ("toolbar:Connect:Wire", HARNESS_WIRE),
        ("toolbar:Connect:Delete", DELETE_ITEMS),
        ("toolbar:Connect:Splice", HARNESS_SPLICE),
        ("toolbar:Modify:Spare", SET_ITEM),
        ("toolbar:Inline:Diode", ADD_INLINE),
        ("toolbar:Inline:Resistor", ADD_INLINE),
        ("toolbar:Inline:Note", ADD_NOTE),
        ("toolbar:Inline:Frame", FRAME),
        ("toolbar:Topology:Node", HARNESS_NODE),
        ("toolbar:Topology:Segment", HARNESS_SEGMENT),
        ("toolbar:Topology:Route", HARNESS_ROUTE),
        ("toolbar:Topology:Tidy", SET_WAYPOINTS),
        ("toolbar:Topology:Auto layout", AUTO_LAYOUT),
        ("toolbar:Dress:Covering", HARNESS_COVERING),
        ("toolbar:Dress:Clip", HARNESS_CLIP),
        ("toolbar:Dress:Label", HARNESS_LABEL),
        ("toolbar:Check:Run check", HARNESS_CHECK),
        ("toolbar:Check:Trace", HARNESS_TRACE),
        ("toolbar:Check:Board changes", REVIEW_BOARDS),
        ("toolbar:Fit:Fit", INSPECT),
        ("toolbar:Drawings:Wiring", EXPORT),
        ("toolbar:Drawings:Layout", EXPORT),
        ("toolbar:Drawings:Formboard", EXPORT),
        ("toolbar:Drawings:Labels", EXPORT),
        ("toolbar:Data:BOM", EXPORT),
        ("toolbar:Data:Wire list", EXPORT),
        ("toolbar:Data:Loading tables", EXPORT),
        ("toolbar:Data:Test netlist", EXPORT),
        ("toolbar:Data:Cut list", EXPORT),
        ("toolbar:Data:Formboard data", EXPORT),
        ("toolbar:Release:Release revision", RELEASE),
        ("toolbar:Import:WireViz", IMPORT_WIREVIZ),
        ("toolbar:Import:From-to sheet", IMPORT_FROMTO),
        ("toolbar:Libraries:Components", "app.component_save"),
        ("toolbar:Display:Grid", "app.set_preferences"),
        ("toolbar:Display:Dot grid", "app.set_preferences"),
        ("toolbar:Display:Line grid", "app.set_preferences"),
        ("toolbar:Display:Snap to grid", "app.set_preferences"),
        ("toolbar:Connector images:Pin faces", super::super::section::VIEW_PICTURES),
        ("toolbar:Connector images:Photos", super::super::section::VIEW_PHOTOS),
        ("toolbar:Panels:Browser", "window.set_panel"),
        ("toolbar:Panels:Properties", "window.set_panel"),
        ("toolbar:Variant:New variant", ADD_VARIANT),
        ("toolbar:Layout:Split", "view.split"),
        ("toolbar:Layout:Detach", "view.detach"),
        ("toolbar:Layout:Dock", "view.dock"),
        ("toolbar:Layout:New window", "view.open_window"),
        ("toolbar:search", keymap::FILE_COMMAND_SEARCH),
        ("toolbar:workspace", "app.set_workspace"),
    ];

    /// The command or key action a Harness ribbon handle runs.
    pub(crate) fn action(handle: &str) -> Option<&'static str> {
        RIBBON.iter().find(|(name, _)| *name == handle).map(|&(_, action)| action)
    }
}
