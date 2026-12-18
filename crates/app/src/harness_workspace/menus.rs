//! The right-click menus of the Harness canvases, drawn by the menu component the Schematic
//! canvas uses (`pcbcraft_chrome::menu`): the same rows, icons, text and group order (edit the
//! item, then what it joins, then selection, with Delete last). Every row runs a `harness.*`
//! command as one undo step, or changes only the pane (selection, Properties card, clipboard).
//! Rows publish `canvas_menu:<view>:harness:<kind>:<item>:<label>`; the plug and cavity rows keep
//! their older `harness.canvas.card_*`, `harness.canvas.cavity_nc` and `harness.canvas.plug_cavity`
//! names too.
use super::{Action, section::Overlay};
use egui::{Pos2, Response, Ui};
use pcbcraft_chrome::{
    menu::{self, MenuItem},
    workspace::ToolIcon,
};
use pcbcraft_engine::harness::{
    Harness,
    commands::{DELETE_ITEMS, GROUP, ROUTE_WIRE, SET_ITEM, SET_WAYPOINTS, SPLIT_WIRE},
    model::{Cavity, Clip, End, Gauge, Group, GroupKind, Inline, InlineKind, Node, Plug, SHELL, Segment, Splice, Wire},
};
use serde_json::json;

/// The gauges, colour codes and harness-basics wire types the Edit spec rows offer.
const GAUGES: [u8; 7] = [14, 16, 18, 20, 22, 24, 26];
/// The same gauges as the Properties dropdown lists them, and the metric cross-sections beside them.
pub(super) const GAUGE_KEYS: [&str; 7] = ["14", "16", "18", "20", "22", "24", "26"];
pub(super) const AREA_KEYS: [&str; 7] = ["0.22 mm2", "0.35 mm2", "0.5 mm2", "0.75 mm2", "1 mm2", "1.5 mm2", "2.5 mm2"];
pub(super) const WIRE_TYPES: [(&str, &str); 3] = [("GXL 18 AWG", "wire-gxl-18"), ("TXL 20 AWG", "wire-txl-20"), ("TXL 22 AWG", "wire-txl-22")];

/// Open the menu of one item on a right click on `response`. `kind` and `item` name it in the
/// row handles, such as `wire` and `W1`.
pub(super) fn on(response: &Response, overlay: &Overlay, kind: &str, item: &str, rows: impl FnOnce(&mut Ui) -> Option<Action>) -> Option<Action> {
    menu::named_context(response, format!("{}:{kind}:{item}", overlay.menu), rows).and_then(|shown| shown.inner)
}

/// Open the menu of the item under a right click on a canvas `background`: `hit` finds it at the
/// pointer and it is kept while its menu is open. A right click on nothing opens no menu.
pub(super) fn at_pointer<T: Clone + Send + Sync + 'static>(
    ui: &Ui,
    background: &Response,
    overlay: &Overlay,
    hit: impl FnOnce(Pos2) -> Option<T>,
    name: impl FnOnce(&T) -> String,
    rows: impl FnOnce(&mut Ui, &T) -> Option<Action>,
) -> Option<Action> {
    let key = background.id.with("harness_menu_target");
    let mut routed = None;
    if background.secondary_clicked() {
        match background.interact_pointer_pos().and_then(|at| hit(at).map(|target| (at, target))) {
            Some((at, target)) => {
                ui.data_mut(|data| data.insert_temp(key, target));
                routed = Some(at);
            }
            None => {
                ui.data_mut(|data| data.remove::<T>(key));
                return None;
            }
        }
    }
    let target = ui.data(|data| data.get_temp::<T>(key))?;
    menu::named_context_with_click(background, format!("{}:{}", overlay.menu, name(&target)), routed, |ui| rows(ui, &target))
        .and_then(|shown| shown.inner)
}

/// One row with its ribbon icon; true when it was clicked.
fn row(ui: &mut Ui, label: &str, icon: ToolIcon, enabled: bool) -> bool {
    MenuItem::new(label).tool_icon(icon).enabled(enabled).show(ui)
}

/// The Delete row, last in every menu, in the danger ink.
fn delete(ui: &mut Ui, label: &str, item: serde_json::Value) -> Option<Action> {
    MenuItem::new(label).tool_icon(ToolIcon::Delete).shortcut("Del").danger().show(ui).then(|| Action::Command(DELETE_ITEMS, json!({"items":[item]})))
}

/// The from-to row of a wire as tab-separated text, for Copy.
fn wire_text(harness: &Harness, wire: &Wire) -> String {
    let length = wire.length.as_ref().map(super::layout::with_tolerance).unwrap_or_default();
    [
        wire.designator.clone(),
        harness.end_text(&wire.from),
        harness.end_text(&wire.to),
        wire.gauge.to_string(),
        wire.color.clone(),
        length,
        wire.net.clone().unwrap_or_default(),
    ]
    .join("\t")
}

/// The rows of a wire's menu.
pub(super) fn wire(ui: &mut Ui, harness: &Harness, wire: &Wire) -> Option<Action> {
    let mut action = None;
    let set = |fields: serde_json::Value| Some(Action::Command(SET_ITEM, json!({"item":wire.id,"fields":fields})));
    let member_of = |wanted: fn(&GroupKind) -> bool| harness.groups.iter().any(|group| wanted(&group.kind) && group.members.contains(&wire.id));
    let paired = member_of(|kind| matches!(kind, GroupKind::Pair { .. }));
    if row(ui, "Properties", ToolIcon::Settings, true) {
        action = Some(Action::Edit(wire.id, ""));
    }
    MenuItem::new("Edit spec").tool_icon(ToolIcon::Harness("wire")).submenu(ui, |ui| {
        MenuItem::new("Gauge").submenu(ui, |ui| {
            for awg in GAUGES {
                if MenuItem::new(&format!("{awg} AWG")).choice(wire.gauge == Gauge::Awg(awg)).show(ui) {
                    action = set(json!({"gauge":awg}));
                }
            }
        });
        MenuItem::new("Color").submenu(ui, |ui| {
            for (code, name) in super::colors::WIRE_COLORS {
                if MenuItem::new(&format!("{name} ({code})")).choice(wire.color.eq_ignore_ascii_case(code)).show(ui) {
                    action = set(json!({"color":code}));
                }
            }
        });
        MenuItem::new("Type").submenu(ui, |ui| {
            let part = wire.spec.part.as_ref().map(|part| part.id.as_str());
            for (label, id) in WIRE_TYPES {
                if MenuItem::new(label).choice(part == Some(id)).show(ui) {
                    action = set(json!({"spec":{"library":"harness-basics","id":id,"revision":1}}));
                }
            }
            if MenuItem::new("No type").choice(part.is_none()).show(ui) {
                action = set(json!({"spec":null}));
            }
        });
    });
    if row(ui, "Rename", ToolIcon::Text, true) {
        action = Some(Action::Edit(wire.id, "designator"));
    }
    // A routed wire takes its length from its segments.
    if row(ui, "Set length/tolerance", ToolIcon::Measure, wire.path.is_empty()) {
        action = Some(Action::Edit(wire.id, "length"));
    }
    menu::separator(ui);
    let in_pairs: Vec<_> =
        harness.groups.iter().filter(|group| matches!(group.kind, GroupKind::Pair { .. })).flat_map(|group| &group.members).collect();
    let mates: Vec<&Wire> = harness.wires.iter().filter(|other| other.id != wire.id && !in_pairs.contains(&&other.id)).collect();
    MenuItem::new("Twist with...").tool_icon(ToolIcon::Harness("twisted-pair")).enabled(!paired && !mates.is_empty()).submenu(ui, |ui| {
        for other in mates {
            if MenuItem::new(&other.designator).show(ui) {
                action = Some(Action::Command(GROUP, json!({"kind":"pair","members":[wire.id, other.id]})));
            }
        }
    });
    MenuItem::new("Add to cable").tool_icon(ToolIcon::Harness("cable")).enabled(wire.group.is_none()).submenu(ui, |ui| {
        if MenuItem::new("New cable").show(ui) {
            action = Some(Action::Command(GROUP, json!({"kind":"cable","members":[wire.id]})));
        }
        for cable in harness.groups.iter().filter(|group| matches!(group.kind, GroupKind::Cable { .. })) {
            if MenuItem::new(&cable.designator).show(ui) {
                let members: Vec<_> = cable.members.iter().copied().chain([wire.id]).collect();
                action = Some(Action::Command(SET_ITEM, json!({"item":cable.id,"fields":{"members":members}})));
            }
        }
    });
    // A shielded wire offers to take its shield off; the wires under it stay.
    let shield = harness.groups.iter().find(|group| matches!(group.kind, GroupKind::Shield { .. }) && group.members.contains(&wire.id));
    match shield {
        Some(shield) => {
            if row(ui, "Remove shield", ToolIcon::Harness("shield"), true) {
                action = Some(Action::Command(DELETE_ITEMS, json!({"items":[shield.id]})));
            }
        }
        None => {
            if row(ui, "Add shield", ToolIcon::Harness("shield"), true) {
                action = Some(Action::Command(GROUP, json!({"kind":"shield","members":[wire.id]})));
            }
        }
    }
    if row(ui, "Split with splice", ToolIcon::Harness("splice"), true) {
        action = Some(Action::Command(SPLIT_WIRE, json!({"wire":wire.id})));
    }
    if row(ui, "Reroute", ToolIcon::Harness("route"), !harness.segments.is_empty()) {
        action = Some(Action::Command(ROUTE_WIRE, json!({"wire":wire.id})));
    }
    menu::separator(ui);
    if row(ui, "Highlight net", ToolIcon::Harness("trace"), true) {
        action = Some(Action::Highlight(wire.id));
    }
    if row(ui, "Select connected", ToolIcon::Select, true) {
        action = Some(Action::SelectMany(super::section::net_lit(harness, &[wire.id])));
    }
    if MenuItem::new("Copy").tool_icon(ToolIcon::Sheet).shortcut("Ctrl+C").show(ui) {
        ui.ctx().copy_text(wire_text(harness, wire));
    }
    menu::separator(ui);
    delete(ui, "Delete", json!(wire.id)).or(action)
}

/// The rows of a plug card's menu.
pub(super) fn plug(ui: &mut Ui, plug: &Plug, default_width: u32) -> Option<Action> {
    let mut action = None;
    if row(ui, "Properties", ToolIcon::Settings, true) {
        action = Some(Action::Edit(plug.id, ""));
    }
    if row(ui, "Rename", ToolIcon::Text, true) {
        action = Some(Action::Edit(plug.id, "designator"));
    }
    menu::separator(ui);
    let has_shell = plug.cavities.iter().any(|cavity| cavity.name == SHELL);
    let width = plug.card_width.unwrap_or(default_width);
    let card = [
        ("Rotate", ToolIcon::Rotate, "harness.canvas.card_rotate", json!({"rotation":(plug.rotation + 90) % 360})),
        ("Wider", ToolIcon::ZoomIn, "harness.canvas.card_wider", json!({"card_width":(width + 40).min(600)})),
        ("Narrower", ToolIcon::ZoomOut, "harness.canvas.card_narrower", json!({"card_width":width.saturating_sub(40).max(80)})),
        (if has_shell { "Remove shell" } else { "Add shell" }, ToolIcon::Harness("plug"), "harness.canvas.card_shell", json!({"shell":!has_shell})),
    ];
    for (label, icon, handle, fields) in card {
        let response = MenuItem::new(label).tool_icon(icon).show_response(ui);
        pcbcraft_chrome::automation::publish(ui, &response, handle);
        if response.clicked() {
            action = Some(Action::PlugFields(plug.id, fields));
        }
    }
    // The part's configurations: a pick loads its accessories, a second pick clears it.
    let configs = pcbcraft_engine::harness::config::configurations(plug);
    if !configs.is_empty() {
        menu::separator(ui);
    }
    for name in configs {
        let on = plug.item.config == name;
        let response = MenuItem::new(&format!("Configuration {name}")).toggle(on).show_response(ui);
        pcbcraft_chrome::automation::publish(ui, &response, format!("harness.canvas.card_config.{name}"));
        if response.clicked() {
            action = Some(Action::PlugFields(plug.id, json!({"config": if on { None } else { Some(name) }})));
        }
    }
    // A card dragged by hand goes back to its place in the column.
    if row(ui, "Auto place", ToolIcon::Harness("tidy"), plug.position.is_some()) {
        action = Some(Action::PlugFields(plug.id, json!({"position": null})));
    }
    menu::separator(ui);
    // The board header the plug mates with: pick one, edit its pin map in Properties, or unmate.
    if row(ui, "Mate with header...", ToolIcon::Harness("plug-from-board"), true) {
        action = Some(Action::MatePick(plug.id));
    }
    if row(ui, "Edit pin map", ToolIcon::Nets, plug.mates.is_some()) {
        action = Some(Action::Edit(plug.id, ""));
    }
    if row(ui, "Unmate", ToolIcon::Break, plug.mates.is_some()) {
        action = Some(Action::Command(SET_ITEM, json!({"item":plug.id,"fields":{"mates":null}})));
    }
    menu::separator(ui);
    delete(ui, "Delete", json!(plug.id)).or(action)
}

/// The rows of a cavity's menu; `endpoint` is the cavity as `X1:6`.
pub(super) fn cavity(ui: &mut Ui, cavity: &Cavity, endpoint: &str) -> Option<Action> {
    let mut action = None;
    let response = MenuItem::new("Not connected").toggle(cavity.nc).show_response(ui);
    pcbcraft_chrome::automation::publish(ui, &response, "harness.canvas.cavity_nc");
    if response.clicked() {
        action = Some(Action::CavityNc(endpoint.to_owned(), !cavity.nc));
    }
    let response = MenuItem::new(if cavity.plugged { "Unplug cavity" } else { "Plug cavity" }).tool_icon(ToolIcon::NoConnect).show_response(ui);
    pcbcraft_chrome::automation::publish(ui, &response, "harness.canvas.plug_cavity");
    if response.clicked() {
        action = Some(Action::PlugCavity(endpoint.to_owned(), !cavity.plugged));
    }
    action
}

/// The rows of a splice's menu.
pub(super) fn splice(ui: &mut Ui, harness: &Harness, splice: &Splice) -> Option<Action> {
    let mut action = None;
    if row(ui, "Properties", ToolIcon::Settings, true) {
        action = Some(Action::Edit(splice.id, ""));
    }
    if row(ui, "Rename", ToolIcon::Text, true) {
        action = Some(Action::Edit(splice.id, "designator"));
    }
    menu::separator(ui);
    if row(ui, "Select connected", ToolIcon::Select, true) {
        let at = End::Splice { splice: splice.id };
        action = Some(Action::SelectMany(harness.wires.iter().filter(|wire| wire.from == at || wire.to == at).map(|wire| wire.id).collect()));
    }
    menu::separator(ui);
    delete(ui, "Delete", json!(splice.id)).or(action)
}

/// `Diode` or `Resistor`.
pub(super) fn inline_kind(kind: InlineKind) -> &'static str {
    match kind {
        InlineKind::Diode => "Diode",
        InlineKind::Resistor => "Resistor",
    }
}

/// The rows of an inline part's menu, on the canvas and on its Browser row.
pub(super) fn inline(ui: &mut Ui, inline: &Inline) -> Option<Action> {
    let mut action = None;
    if row(ui, "Properties", ToolIcon::Settings, true) {
        action = Some(Action::Edit(inline.id, ""));
    }
    if row(ui, "Rename", ToolIcon::Text, true) {
        action = Some(Action::Edit(inline.id, "designator"));
    }
    menu::separator(ui);
    if row(ui, "Select wire", ToolIcon::Select, true) {
        action = Some(Action::Select(Some(inline.wire)));
    }
    menu::separator(ui);
    delete(ui, "Delete", json!(inline.id)).or(action)
}

/// The rows of a cable's, pair's or shield's menu.
pub(super) fn group(ui: &mut Ui, group: &Group) -> Option<Action> {
    let mut action = None;
    if row(ui, "Properties", ToolIcon::Settings, true) {
        action = Some(Action::Edit(group.id, ""));
    }
    if row(ui, "Rename", ToolIcon::Text, true) {
        action = Some(Action::Edit(group.id, "designator"));
    }
    menu::separator(ui);
    if row(ui, "Select wires", ToolIcon::Select, true) {
        action = Some(Action::SelectMany(group.members.clone()));
    }
    menu::separator(ui);
    // The wires stay; only the cable, pair or shield goes.
    let remove = if matches!(group.kind, GroupKind::Shield { .. }) { "Remove shield" } else { "Ungroup" };
    if MenuItem::new(remove).tool_icon(ToolIcon::Break).danger().show(ui) {
        action = Some(Action::Command(DELETE_ITEMS, json!({"items":[group.id]})));
    }
    action
}

/// The rows of a layout node's menu.
pub(super) fn node(ui: &mut Ui, node: &Node) -> Option<Action> {
    let mut action = None;
    if row(ui, "Properties", ToolIcon::Settings, true) {
        action = Some(Action::Edit(node.id, ""));
    }
    if row(ui, "Rename", ToolIcon::Text, true) {
        action = Some(Action::Edit(node.id, "name"));
    }
    menu::separator(ui);
    delete(ui, "Delete", json!(node.id)).or(action)
}

/// A right click on a layout segment: its name, the fraction along it, the drawn piece hit and
/// the drawing position of the pointer and of the point on the segment.
#[derive(Clone, Debug)]
pub(super) struct OnSegment {
    pub(super) name: String,
    pub(super) fraction: f32,
    pub(super) piece: usize,
    pub(super) pointer: [i64; 2],
    pub(super) on_line: [i64; 2],
}

/// The rows of a layout segment's menu.
pub(super) fn segment(ui: &mut Ui, harness: &Harness, segment: &Segment, at: &OnSegment) -> Option<Action> {
    let mut action = None;
    if row(ui, "Properties", ToolIcon::Settings, true) {
        action = Some(Action::Edit(segment.id, ""));
    }
    if row(ui, "Set length/tolerance", ToolIcon::Measure, true) {
        action = Some(Action::Edit(segment.id, "length"));
    }
    menu::separator(ui);
    if row(ui, "Split here", ToolIcon::Harness("node"), true) {
        action = Some(Action::Split(at.name.clone(), at.fraction, at.on_line));
    }
    if row(ui, "Add bend point", ToolIcon::Line, true) {
        let mut points = segment.waypoints.clone();
        points.insert(at.piece.min(points.len()), at.pointer);
        action = Some(Action::Waypoints(segment.id, points));
    }
    if row(ui, "Tidy", ToolIcon::Harness("tidy"), true) {
        let position = |node| harness.nodes.iter().find(|item| item.id == node).map_or([0, 0], |item| item.position);
        let points = pcbcraft_engine::harness::geometry::orthogonal(position(segment.from), position(segment.to), &segment.waypoints);
        action = Some(Action::Command(SET_WAYPOINTS, json!({"item":segment.id,"points":points})));
    }
    if row(ui, "Fit to length", ToolIcon::Harness("fit"), true) {
        action = Some(Action::FitSegment(segment.id));
    }
    menu::separator(ui);
    delete(ui, "Delete", json!(segment.id)).or(action)
}

/// The rows of a clip's menu.
pub(super) fn clip(ui: &mut Ui, clip: &Clip) -> Option<Action> {
    let mut action = None;
    if row(ui, "Properties", ToolIcon::Settings, true) {
        action = Some(Action::Edit(clip.id, ""));
    }
    if row(ui, "Rename", ToolIcon::Text, true) {
        action = Some(Action::Edit(clip.id, "designator"));
    }
    menu::separator(ui);
    delete(ui, "Delete", json!(clip.id)).or(action)
}
