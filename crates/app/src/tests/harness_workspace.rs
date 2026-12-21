//! The Harness workspace shell: picker order, mode and title, ribbon handles, and the New harness
//! button, which runs `harness.create` as one undo step through the shared session.
use super::{
    assembly_export::{command, live_click},
    *,
};
use pcbcraft_engine::harness::commands::LIST;

/// A project open in the Schematic workspace, with live control running as an MCP client sees it.
pub(super) fn project() -> Harness<'static, PcbApp> {
    let mut h = harness();
    h.state_mut().run("project.new", &json!({}));
    let ctx = h.ctx.clone();
    h.state_mut().live_control = Some(crate::live_control::LiveControl::start(&ctx).unwrap());
    h.state_mut().automation.observing = true;
    h.run();
    h
}

/// Enter the Harness workspace through the live `app.set_workspace` command.
pub(super) fn enter(h: &mut Harness<'_, PcbApp>) {
    command(h, "app.set_workspace", json!({"workspace":"harness"})).unwrap();
    h.run();
}

/// The number of harnesses `harness.list` reports.
fn harness_count(h: &mut Harness<'_, PcbApp>) -> usize {
    command(h, LIST, json!({})).unwrap()["harnesses"].as_array().unwrap().len()
}

#[test]
fn harness_workspace_is_listed_last() {
    // Last, so the rows existing users know keep their place in the picker.
    let entry = crate::WORKSPACES.entries.last().unwrap();
    assert_eq!(entry.id, "harness");
    assert_eq!((entry.title, entry.tabs), ("Harness", Some("Capture · Layout · Analyze · Outputs · Import · View")));
}

#[test]
fn set_workspace_harness_opens_mode_and_title() {
    let mut h = project();
    command(&mut h, "app.set_workspace", json!({"workspace":"harness"})).unwrap();
    // Step one frame at a time: `run` keeps only its last frame's output, and the title is sent once.
    let mut titles = Vec::new();
    for _ in 0..3 {
        h.step();
        if let Some(output) = h.output().viewport_output.get(&egui::ViewportId::ROOT) {
            titles.extend(output.commands.iter().filter_map(|command| match command {
                egui::ViewportCommand::Title(title) => Some(title.clone()),
                _ => None,
            }));
        }
    }
    assert_eq!(titles, ["Harness — PCBCraft"]);
    let id = h.state().views.active.id();
    assert!(h.state().views.active.harness.is_some());
    assert_eq!(h.state().workspace_key(), "harness");
    assert_eq!(h.state().view_title(id), "Harness");
    let inspected = crate::window_commands::inspect_editor(h.state()).to_string();
    assert!(inspected.contains(r#""workspace":"harness""#), "{inspected}");
}

#[test]
fn harness_ribbon_publishes_handles() {
    let mut h = project();
    enter(&mut h);
    let tabs = command(&mut h, "ui.handles", json!({"window":0,"prefix":"tab:"})).unwrap();
    let names: Vec<_> = tabs["handles"].as_array().unwrap().iter().filter_map(|item| item["name"].as_str()).collect();
    for tab in ["tab:Capture", "tab:Layout", "tab:Analyze", "tab:Outputs", "tab:Import", "tab:View"] {
        assert!(names.contains(&tab), "{tab} missing from {names:?}");
    }
    let tools = command(&mut h, "ui.handles", json!({"window":0,"prefix":"toolbar:Harness:"})).unwrap();
    assert!(
        tools["handles"].as_array().unwrap().iter().any(|item| item["name"] == "toolbar:Harness:New harness" && item["enabled"] == true),
        "{tools}"
    );
}

#[test]
fn new_harness_button_runs_engine_command() {
    let mut h = project();
    enter(&mut h);
    assert_eq!(harness_count(&mut h), 0);
    live_click(&mut h, "toolbar:Harness:New harness");
    assert_eq!(harness_count(&mut h), 1);
    let listed = command(&mut h, LIST, json!({})).unwrap();
    assert_eq!(listed["harnesses"][0]["name"], "Harness 1");
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!(harness_count(&mut h), 0);
}

#[test]
fn empty_state_creates_a_harness_or_opens_the_schematic() {
    let mut h = project();
    enter(&mut h);
    click(&mut h, "Open schematic");
    assert_eq!(h.state().workspace_key(), "schematic");
    enter(&mut h);
    h.get_all_by_label("New harness").last().unwrap().click();
    h.run();
    assert_eq!(harness_count(&mut h), 1);
}

/// A harness `Cable A` with X1 (8 cavities) and T1, built through live MCP, shown in the Harness workspace.
fn x1_t1() -> Harness<'static, PcbApp> {
    let mut h = project();
    enter(&mut h);
    let revision = h.state().session.revision();
    command(&mut h, "harness.create", json!({"name":"Cable A","expected_revision":revision})).unwrap();
    for params in [json!({"kind":"connector","cavities":8}), json!({"kind":"terminal"})] {
        let mut params = params;
        params["harness"] = json!("Cable A");
        params["expected_revision"] = json!(h.state().session.revision());
        command(&mut h, "harness.add_plug", params).unwrap();
    }
    h.run();
    h
}

/// The wires of `Cable A` as `harness.inspect` reports them.
fn wires(h: &mut Harness<'_, PcbApp>) -> Vec<Value> {
    command(h, "harness.inspect", json!({"harness":"Cable A"})).unwrap()["harness"]["wires"].as_array().cloned().unwrap_or_default()
}

#[test]
fn wire_tool_click_cavity_to_cavity_adds_wire() {
    let mut h = x1_t1();
    live_click(&mut h, "toolbar:Connect:Wire");
    live_click(&mut h, "harness.canvas.cavity.X1.6");
    let pending = crate::window_commands::inspect_editor(h.state()).to_string();
    assert!(pending.contains(r#""pending":"X1:6""#), "{pending}");
    live_click(&mut h, "harness.canvas.cavity.T1.1");
    let added = wires(&mut h);
    assert_eq!(added.len(), 1);
    assert_eq!((added[0]["designator"].as_str(), added[0]["color"].as_str(), &added[0]["gauge"]), (Some("W1"), Some("BK"), &json!({"awg":20})));
    assert_eq!(added[0]["from"]["cavity"]["cavity"], "6");
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert!(wires(&mut h).is_empty(), "one wire is one undo step");
}

/// Click the handle `name` after a paint: an edit before it moved the handles.
fn click_fresh(h: &mut Harness<'_, PcbApp>, name: &str) {
    h.run();
    command(h, "ui.inspect", Value::Null).unwrap();
    live_click(h, name);
}

#[test]
fn table_color_pick_is_one_undo_step() {
    let mut h = one_wire();
    assert!(h.query_by_label("W1 color Black").is_some(), "the cell reads the full colour name");
    click_fresh(&mut h, "harness.table.color.W1");
    live_click(&mut h, "harness.table.color.W1:base:WH");
    assert_eq!(wires(&mut h)[0]["color"], "WH");
    click_fresh(&mut h, "harness.table.color.W1");
    live_click(&mut h, "harness.table.color.W1:stripe:BU");
    assert_eq!(wires(&mut h)[0]["stripe"], "BU");
    h.run();
    assert!(h.query_by_label("W1 color White / Blue").is_some(), "base and stripe read as White / Blue");
    // The swatch is two tones: the stripe colour fills its lower right half.
    let (cell, blue) = (rect_of(&mut h, "harness.table.color.W1"), crate::harness_workspace::canvas::wire_color("BU"));
    let two_tone = h.output().shapes.iter().any(|shape| {
        matches!(&shape.shape, egui::Shape::Path(path) if path.fill == blue && path.points.len() == 3 && path.points.iter().all(|point| cell.contains(*point)))
    });
    assert!(two_tone, "the stripe half of the swatch is blue");
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert!(wires(&mut h)[0].get("stripe").is_none_or(|stripe| stripe == ""), "one pick is one undo step");
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!(wires(&mut h)[0]["color"], "BK");
    click_fresh(&mut h, "harness.table.color.W1");
    live_click(&mut h, "harness.table.color.W1:stripe:RD");
    click_fresh(&mut h, "harness.table.color.W1");
    live_click(&mut h, "harness.table.color.W1:stripe:none");
    assert!(wires(&mut h)[0].get("stripe").is_none_or(|stripe| stripe == ""), "No stripe clears it");
}

#[test]
fn wire_table_shows_wire_and_cable_types_and_aligns_colors() {
    let mut h = two_open_wires();
    h.set_size(egui::vec2(1600.0, 1000.0));
    let spec = json!({"library":"harness-basics","id":"wire-txl-20","revision":1});
    harness_edit(&mut h, "harness.set_item", json!({"item":"W1","fields":{"spec":spec,"color":"WH","stripe":"BU"}}));
    harness_edit(&mut h, "harness.set_item", json!({"item":"W2","fields":{"color":"RD"}}));
    harness_edit(&mut h, "harness.group", json!({"kind":"cable","members":["W1"],"description":"Screened cable"}));
    h.run();
    for label in ["Wire type", "Cable type", "Wire TXL 20 AWG", "Screened cable"] {
        assert!(h.query_by_label(label).is_some(), "missing table text {label}");
    }
    let long = rect_of(&mut h, "harness.table.color.W1");
    let short = rect_of(&mut h, "harness.table.color.W2");
    assert!(long.width() > short.width());
    assert!((long.left() - short.left()).abs() <= 1.0, "different color names must share the same left edge");
    let row = rect_of(&mut h, "harness.table.row.W1");
    assert!((row.center().y - long.center().y).abs() <= 1.0, "swatch and designator must share a row center");
}

#[test]
fn table_row_selects_the_wire_on_the_canvas() {
    let mut h = x1_t1();
    let revision = h.state().session.revision();
    command(&mut h, "harness.add_wire", json!({"harness":"Cable A","from":"X1:6","to":"T1:1","gauge":20,"color":"BK","expected_revision":revision}))
        .unwrap();
    h.run();
    let id = wires(&mut h)[0]["id"].as_str().unwrap().to_owned();
    live_click(&mut h, "harness.table.row.W1");
    let inspected = crate::window_commands::inspect_editor(h.state()).to_string();
    assert!(inspected.contains(&format!(r#""selection":"{id}""#)), "{inspected}");
    live_click(&mut h, "toolbar:Connect:Delete");
    assert!(wires(&mut h).is_empty());
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!(wires(&mut h).len(), 1);
}

/// The fixtures the engine import tests read, by file name.
pub(super) fn fixture(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../engine/tests/fixtures/harness").join(name)
}

#[test]
fn import_button_runs_import_wireviz_with_file_text() {
    let mut h = project();
    enter(&mut h);
    // Capture keeps the drawing tools; the imports have their own tab.
    assert!(handles(&mut h, "toolbar:Harness:Import").is_empty(), "Capture holds no import");
    live_click(&mut h, "tab:Import");
    let tools = command(&mut h, "ui.handles", json!({"window":0,"prefix":"toolbar:Import:"})).unwrap();
    let enabled: Vec<_> = tools["handles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| (item["name"].as_str().unwrap(), item["enabled"] == true))
        .filter(|(name, _)| !name.ends_with(":menu"))
        .collect();
    assert_eq!(enabled, [("toolbar:Import:WireViz", true), ("toolbar:Import:From-to sheet", false)], "{tools}");
    // The chooser answers with the fixture, as a person picking it would.
    let view = h.state().views.active.id();
    let picked = crate::harness_workspace::dialogs::read_import_file(&fixture("ant-lookalike.yml"));
    h.state_mut().harness_import =
        Some(crate::harness_workspace::dialogs::ImportJob::ready(view, crate::harness_workspace::dialogs::Import::WireViz, picked));
    h.run();
    let listed = command(&mut h, LIST, json!({})).unwrap();
    assert_eq!(listed["harnesses"][0]["name"], "ant-lookalike");
    assert_eq!((listed["harnesses"][0]["plugs"].as_u64(), listed["harnesses"][0]["wires"].as_u64()), (Some(3), Some(2)));
    let shown = crate::window_commands::inspect_editor(h.state()).to_string();
    assert!(shown.contains(&format!(r#""harness":"{}""#, listed["harnesses"][0]["id"].as_str().unwrap())), "{shown}");
    // From-to into the shown harness: a new terminal and wire.
    let csv = std::env::temp_dir().join(format!("harness-fromto-{}.csv", std::process::id()));
    std::fs::write(&csv, "Wire,From,To,Gauge,Color\nW3,X1:1,T3,20,RD\n").unwrap();
    let picked = crate::harness_workspace::dialogs::read_import_file(&csv);
    std::fs::remove_file(&csv).unwrap();
    h.state_mut().harness_import =
        Some(crate::harness_workspace::dialogs::ImportJob::ready(view, crate::harness_workspace::dialogs::Import::FromTo, picked));
    h.run();
    assert_eq!(command(&mut h, LIST, json!({})).unwrap()["harnesses"][0]["wires"], 3);
    command(&mut h, "edit.undo", json!({})).unwrap();
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!(harness_count(&mut h), 0, "each import is one undo step");
}

#[test]
fn photo_picker_attaches_to_original_plug_and_remove_is_undoable() {
    use crate::harness_workspace::dialogs::{Import, ImportJob};
    use base64::Engine as _;
    let mut h = x1_t1();
    h.set_size(egui::vec2(1500., 1400.));
    h.run();
    let view = h.state().views.active.id();
    let (harness, plug) = {
        let harness = h.state().session.project().unwrap().harnesses().next().unwrap();
        (harness.id, harness.plug("X1").unwrap().id)
    };
    live_click(&mut h, "tab:View");
    live_click(&mut h, "toolbar:Panels:Properties");
    live_click(&mut h, "tab:Capture");
    live_click(&mut h, &format!("browser:{}:plug:X1", view.0));
    assert!(!handles(&mut h, "harness.properties.photo.add").is_empty());
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(6, 4).write_to(&mut png, image::ImageFormat::Png).unwrap();
    let bytes = base64::engine::general_purpose::STANDARD.encode(png.into_inner());
    live_click(&mut h, &format!("browser:{}:plug:T1", view.0));
    h.state_mut().harness_import = Some(ImportJob::ready(view, Import::Photo { harness, plug }, Ok((String::new(), bytes.clone()))));
    h.run();
    let source = |h: &Harness<'_, PcbApp>| h.state().session.project().unwrap().harness(harness).unwrap().plug("X1").unwrap().photo.clone();
    assert_eq!(source(&h).as_deref(), Some(bytes.as_str()));
    assert!(!handles(&mut h, "harness.canvas.face.X1.photo").is_empty());
    live_click(&mut h, &format!("browser:{}:plug:X1", view.0));
    live_click(&mut h, "harness.properties.photo.remove");
    assert!(source(&h).is_none());
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!(source(&h).as_deref(), Some(bytes.as_str()));
}

/// The names of the handles under `prefix`, in paint order.
pub(super) fn handles(h: &mut Harness<'_, PcbApp>, prefix: &str) -> Vec<String> {
    let found = command(h, "ui.handles", json!({"window":0,"prefix":prefix})).unwrap();
    found["handles"].as_array().unwrap().iter().filter_map(|item| item["name"].as_str().map(str::to_owned)).collect()
}

#[test]
fn plug_from_board_list_shows_j1() {
    let mut h = harness();
    h.state_mut().run("project.new", &json!({"create_board":true}));
    let ctx = h.ctx.clone();
    h.state_mut().live_control = Some(crate::live_control::LiveControl::start(&ctx).unwrap());
    h.state_mut().automation.observing = true;
    h.run();
    let edit = |h: &mut Harness<'_, PcbApp>, id: &str, mut params: Value| {
        params["expected_revision"] = json!(h.state().session.revision());
        command(h, id, params).unwrap();
    };
    edit(&mut h, "schematic.place_symbol", json!({"definition":"header-4","x_nm":0,"y_nm":0}));
    edit(&mut h, "schematic.place_symbol", json!({"definition":"resistor","x_nm":20_000_000,"y_nm":0}));
    let symbols: Vec<_> = h.state().session.project().unwrap().symbols().iter().map(|symbol| symbol.id()).collect();
    edit(
        &mut h,
        "pcb.place_footprint",
        json!({"symbol":symbols[0],"definition":"header-1x04-254","mapping":{"1":"1","2":"2","3":"3","4":"4"},"x_nm":0,"y_nm":0}),
    );
    edit(
        &mut h,
        "pcb.place_footprint",
        json!({"symbol":symbols[1],"definition":"header-1x02-254","mapping":{"1":"1","2":"2"},"x_nm":20_000_000,"y_nm":0}),
    );
    let pins: Vec<_> = ["A", "B", "GND", "NC"].iter().enumerate().map(|(index, name)| json!({"pin":(index + 1).to_string(),"name":name})).collect();
    edit(&mut h, "schematic.label_pins", json!({"symbol":symbols[0],"pins":pins,"style":"local"}));
    enter(&mut h);
    edit(&mut h, "harness.create", json!({"name":"Cable A"}));
    h.run();
    live_click(&mut h, "toolbar:Place:Plug from board");
    // J1 is a connector; R1 has a header footprint but is not one.
    assert_eq!(handles(&mut h, "harness.board_pick."), ["harness.board_pick.J1"]);
    live_click(&mut h, "harness.board_pick.J1");
    let plug = command(&mut h, "harness.inspect", json!({"harness":"Cable A"})).unwrap()["harness"]["plugs"][0].clone();
    assert_eq!((plug["designator"].as_str(), plug["mates"]["reference"].as_str()), (Some("X1"), Some("J1")));
    assert_eq!(plug["cavities"][2]["label"], "GND");
    assert!(handles(&mut h, "harness.board_pick.").is_empty(), "a pick closes the list");
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert!(command(&mut h, "harness.inspect", json!({"harness":"Cable A"})).unwrap()["harness"].get("plugs").is_none());
}

/// `Cable A` with W1 X1:1-open and W2 X1:2-open, added through live MCP.
fn two_open_wires() -> Harness<'static, PcbApp> {
    let mut h = x1_t1();
    for from in ["X1:1", "X1:2"] {
        let revision = h.state().session.revision();
        command(&mut h, "harness.add_wire", json!({"harness":"Cable A","from":from,"to":"open","gauge":20,"expected_revision":revision})).unwrap();
    }
    h.run();
    h
}

/// Click W1's row, then Ctrl-click W2's row, so both wires are selected.
fn select_w1_w2(h: &mut Harness<'_, PcbApp>) {
    live_click(h, "harness.table.row.W1");
    command(h, "ui.click", json!({"window":0,"target":{"handle":"harness.table.row.W2"},"modifiers":{"command":true}})).unwrap();
    for _ in 0..8 {
        let ctx = h.ctx.clone();
        let mut raw = std::mem::take(h.input_mut());
        h.state_mut().automation_input(&ctx, &mut raw);
        *h.input_mut() = raw;
        h.step();
    }
    h.run();
    let shown = crate::window_commands::inspect_editor(h.state());
    let marked = shown.to_string();
    assert!(marked.contains(r#""marked":[""#), "W2 is marked: {marked}");
}

/// The harness `Cable A` as `harness.inspect` reports it.
pub(super) fn inspected(h: &mut Harness<'_, PcbApp>) -> Value {
    command(h, "harness.inspect", json!({"harness":"Cable A"})).unwrap()["harness"].clone()
}

#[test]
fn cable_button_groups_selected_rows() {
    let mut h = two_open_wires();
    select_w1_w2(&mut h);
    live_click(&mut h, "toolbar:Harness:Cable");
    let harness = inspected(&mut h);
    assert_eq!(harness["groups"][0]["designator"], "C1");
    assert_eq!(harness["groups"][0]["members"].as_array().unwrap().len(), 2);
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert!(inspected(&mut h).get("groups").is_none(), "one group is one undo step");
}

#[test]
fn splice_tool_on_two_wires_adds_s1() {
    let mut h = two_open_wires();
    select_w1_w2(&mut h);
    live_click(&mut h, "toolbar:Connect:Splice");
    let harness = inspected(&mut h);
    assert_eq!(harness["splices"][0]["designator"], "S1");
    let splice = harness["splices"][0]["id"].clone();
    for wire in harness["wires"].as_array().unwrap() {
        assert_eq!(wire["to"], json!({"splice":{"splice":splice}}), "{wire}");
    }
}

#[test]
fn spare_button_and_cavity_menu_edit_in_one_step() {
    let mut h = two_open_wires();
    live_click(&mut h, "harness.table.row.W1");
    live_click(&mut h, "toolbar:Modify:Spare");
    assert_eq!(inspected(&mut h)["wires"][0]["spare"], true);
    command(&mut h, "ui.click", json!({"window":0,"target":{"handle":"harness.canvas.cavity.X1.8"},"button":"right"})).unwrap();
    let ctx = h.ctx.clone();
    for _ in 0..32 {
        let mut raw = std::mem::take(h.input_mut());
        h.state_mut().automation_input(&ctx, &mut raw);
        *h.input_mut() = raw;
        h.step();
        if command(&mut h, "ui.inspect", Value::Null).unwrap()["operation"]["state"] != "pending" {
            break;
        }
    }
    h.run();
    let menu = command(&mut h, "ui.handles", json!({"window":0,"prefix":"harness.canvas.plug"})).unwrap();
    assert_eq!(menu["handles"].as_array().map(Vec::len), Some(1), "{menu}");
    live_click(&mut h, "harness.canvas.plug_cavity");
    let x1_8 = |h: &mut Harness<'_, PcbApp>| {
        let plugs = inspected(h)["plugs"].clone();
        plugs.as_array().unwrap().iter().find(|plug| plug["designator"] == "X1").unwrap()["cavities"][7].clone()
    };
    assert_eq!(x1_8(&mut h)["plugged"], true);
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert!(x1_8(&mut h).get("plugged").is_none(), "one plug is one undo step");
}

/// Run one revision-checked harness edit on `Cable A` through live MCP.
pub(super) fn harness_edit(h: &mut Harness<'_, PcbApp>, id: &str, mut params: Value) {
    params["harness"] = json!("Cable A");
    params["expected_revision"] = json!(h.state().session.revision());
    command(h, id, params.clone()).unwrap_or_else(|error| panic!("{id} {params}: {error}"));
}

/// `Cable A` with W1 X1:6-T1, node N1 at X1 and node N2 at T1, shown on the Layout tab.
fn two_nodes() -> Harness<'static, PcbApp> {
    let mut h = x1_t1();
    harness_edit(&mut h, "harness.add_wire", json!({"from":"X1:6","to":"T1","gauge":20}));
    harness_edit(&mut h, "harness.add_node", json!({"position":[0,0],"at":"X1"}));
    harness_edit(&mut h, "harness.add_node", json!({"position":[1_000_000,0],"at":"T1"}));
    h.run();
    live_click(&mut h, "tab:Layout");
    h
}

/// Type `text` into the text field labelled `label`, replacing what it held.
fn type_into(h: &mut Harness<'_, PcbApp>, label: &str, text: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label).click();
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run();
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label).type_text(text);
    h.run();
    h.key_press(egui::Key::Tab);
    h.run();
}

#[test]
fn segment_tool_with_typed_length() {
    let mut h = two_nodes();
    let idle_top = rect_of(&mut h, "harness.canvas.view").top();
    assert!(handles(&mut h, "harness.layout.segment_").is_empty());
    live_click(&mut h, "toolbar:Topology:Segment");
    assert!((rect_of(&mut h, "harness.canvas.view").top() - idle_top).abs() < 1.0, "the tool's fields take no canvas height");
    assert!(handles(&mut h, "harness.layout.label_text").is_empty());
    type_into(&mut h, "Length mm", "300");
    type_into(&mut h, "Plus mm", "5");
    type_into(&mut h, "Minus mm", "2");

    live_click(&mut h, "harness.layout.node.N1");
    let pending = crate::window_commands::inspect_editor(h.state()).to_string();
    assert!(pending.contains(r#""pending":"N1""#), "{pending}");
    live_click(&mut h, "harness.layout.node.N2");
    let segment = inspected(&mut h)["segments"][0].clone();
    assert_eq!(segment["length"], json!({"nominal_um":300_000,"plus_um":5_000,"minus_um":2_000,"source":"typed"}), "{segment}");
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert!(inspected(&mut h).get("segments").is_none(), "one segment is one undo step");
    h.run();
    // The Node tool adds a node where the layout is clicked.
    live_click(&mut h, "toolbar:Topology:Node");
    assert!(handles(&mut h, "harness.layout.segment_").is_empty(), "the fields close with their tool");
    assert!((rect_of(&mut h, "harness.canvas.view").top() - idle_top).abs() < 1.0);
    live_click(&mut h, "harness.layout.canvas");
    assert_eq!(inspected(&mut h)["nodes"].as_array().map(Vec::len), Some(3));
}

/// No input box is drawn over the canvas: the active tool's fields are a Tool section of the
/// Properties card and the variant dropdown is in the ribbon's View tab.
#[test]
fn tool_inputs_are_in_properties_and_the_variant_in_the_ribbon() {
    let mut h = two_nodes();
    h.set_size(egui::vec2(1400.0, 1100.0));
    h.run();
    live_click(&mut h, "tab:View");
    live_click(&mut h, "toolbar:Variant:New variant");
    let canvas = rect_of(&mut h, "harness.canvas.view");
    // The dropdown is in the ribbon, above the canvas, beside New variant.
    let (combo, button) = (rect_of(&mut h, "harness.variant"), rect_of(&mut h, "toolbar:Variant:New variant"));
    assert!(combo.bottom() <= canvas.top(), "the variant dropdown is in the ribbon: {combo:?} over {canvas:?}");
    assert!(combo.left() >= button.right() && combo.left() - button.right() < 80.0, "beside New variant: {combo:?} {button:?}");
    live_click(&mut h, "tab:Layout");
    live_click(&mut h, "toolbar:Topology:Segment");
    assert!(h.state().properties_open, "a tool with fields opens Properties");
    assert!(handles(&mut h, "harness.context_bar").is_empty(), "no box over the canvas");
    assert!((rect_of(&mut h, "harness.canvas.view").top() - canvas.top()).abs() < 1.0, "a tool reserves no canvas height");
    // The fields are in the Properties card, under its header.
    let (drag, collapse) = (rect_of(&mut h, "panel:Properties:drag"), rect_of(&mut h, "panel:Properties:collapse"));
    let inside = |h: &mut Harness<'_, PcbApp>, name: &str| {
        let field = rect_of(h, name);
        assert!(
            field.left() >= drag.left() && field.right() <= collapse.right() && field.top() >= drag.bottom(),
            "{name} {field:?} is in Properties"
        );
    };
    for field in ["length", "plus", "minus"] {
        inside(&mut h, &format!("harness.layout.segment_{field}"));
    }
    assert!(inside_tool_section(&mut h, "harness.layout.segment_length"));
    live_click(&mut h, "toolbar:Dress:Label");
    assert!(handles(&mut h, "harness.layout.segment_").is_empty());
    inside(&mut h, "harness.layout.label_text");
    // No field for a tool that has none, on either page.
    for tool in ["toolbar:Topology:Node", "toolbar:Dress:Clip", "toolbar:Dress:Covering"] {
        live_click(&mut h, tool);
        assert!(handles(&mut h, "harness.layout.segment_").is_empty() && handles(&mut h, "harness.layout.label_text").is_empty(), "{tool}");
        assert!(handles(&mut h, "harness.properties.tool").is_empty() && handles(&mut h, "harness.context_bar").is_empty(), "{tool}");
    }
    live_click(&mut h, "tab:Capture");
    assert!(handles(&mut h, "harness.context_bar").is_empty() && handles(&mut h, "harness.variant").is_empty(), "nothing over the Capture canvas");
}

/// Whether the handle `name` is inside the Tool section of the Properties card.
fn inside_tool_section(h: &mut Harness<'_, PcbApp>, name: &str) -> bool {
    rect_of(h, "harness.properties.tool").expand(1.0).contains_rect(rect_of(h, name))
}

#[test]
fn measure_shows_path_length_for_w1() {
    let mut h = two_nodes();
    // Settle the viewport before queueing live input: resizing cancels a pending key.
    h.set_size(egui::vec2(1400.0, 1100.0));
    h.run();
    harness_edit(&mut h, "harness.add_segment", json!({"from":"N1","to":"N2","length_um":1_200_000,"plus_um":5_000,"minus_um":2_000}));
    harness_edit(&mut h, "harness.set_item", json!({"item":"W1","fields":{"slack_um":[20_000,30_000]}}));
    h.run();
    live_click(&mut h, "harness.table.row.W1");
    live_click(&mut h, "toolbar:Topology:Route");
    let w1 = inspected(&mut h)["wires"][0].clone();
    assert_eq!(w1["length"]["source"], "path", "{w1}");
    h.run();
    assert_eq!(pane(&h)["selection"], w1["id"], "routing preserves the selected wire");
    command(&mut h, "ui.key", json!({"window":0,"key":"M"})).unwrap();
    pump(&mut h);
    let operation = command(&mut h, "ui.inspect", Value::Null).unwrap()["operation"].clone();
    assert_eq!(operation["state"], "completed", "{operation}");
    assert!(h.state().properties_open, "M opens the selected wire's Properties");
    h.get_by_label("Path of its segments");
    h.get_by_label("1250 mm");
    assert!(h.get_all_by_label("1200 mm +5/-2 mm").next().is_some());
    assert!(!handles(&mut h, "harness.properties.cut_length").is_empty());
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert!(inspected(&mut h)["wires"][0].get("path").is_none(), "one route is one undo step");
}

/// The centre of the handle `name` in window points.
fn center(h: &mut Harness<'_, PcbApp>, name: &str) -> (f64, f64) {
    let found = command(h, "ui.handles", json!({"window":0,"prefix":name})).unwrap();
    let target = found["handles"].as_array().unwrap().iter().find(|item| item["name"] == name).cloned().unwrap_or_else(|| panic!("{found}"));
    (target["x"].as_f64().unwrap(), target["y"].as_f64().unwrap())
}

/// `two_nodes` with segment N1-N2 1000 mm, W1 1.5 mm over the insulation routed on it.
fn routed_segment() -> Harness<'static, PcbApp> {
    let mut h = two_nodes();
    harness_edit(&mut h, "harness.add_segment", json!({"from":"N1","to":"N2","length_um":1_000_000}));
    harness_edit(&mut h, "harness.set_item", json!({"item":"W1","fields":{"od_um":1_500}}));
    harness_edit(&mut h, "harness.route_wire", json!({"wire":"W1"}));
    h.run();
    h
}

#[test]
fn covering_tool_drag_sets_range() {
    let mut h = routed_segment();
    live_click(&mut h, "toolbar:Dress:Covering");
    let ((x1, y1), (x2, y2)) = (center(&mut h, "harness.layout.node.N1"), center(&mut h, "harness.layout.node.N2"));
    let at = |fraction: f64| json!({"x":x1 + (x2 - x1) * fraction,"y":y1 + (y2 - y1) * fraction});
    command(&mut h, "ui.drag", json!({"window":0,"from":at(0.2),"to":at(0.8),"steps":8})).unwrap();
    let ctx = h.ctx.clone();
    for _ in 0..32 {
        let mut raw = std::mem::take(h.input_mut());
        h.state_mut().automation_input(&ctx, &mut raw);
        *h.input_mut() = raw;
        h.step();
        if command(&mut h, "ui.inspect", Value::Null).unwrap()["operation"]["state"] != "pending" {
            break;
        }
    }
    h.run();
    let covering = inspected(&mut h)["segments"][0]["coverings"][0].clone();
    let (start, end) = (covering["start_um"].as_i64().unwrap(), covering["end_um"].as_i64().unwrap());
    // The drag ran from 20 % to 80 % of the 1000 mm segment; screen rounding moves it a few mm.
    assert!((start - 200_000).abs() <= 5_000 && (end - 800_000).abs() <= 5_000, "{covering}");
    assert_eq!(covering["item"]["description"], "Braided sleeve, 10 mm");
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert!(inspected(&mut h)["segments"][0].get("coverings").is_none(), "one covering is one undo step");
}

#[test]
fn fit_table_shows_bundle_for_each_segment() {
    let mut h = routed_segment();
    live_click(&mut h, "tab:Analyze");
    live_click(&mut h, "toolbar:Fit:Fit");
    assert_eq!(handles(&mut h, "harness.fit.row."), ["harness.fit.row.N1-N2"]);
    // W1 alone: the bundle is its own 1.5 mm, and with no covering the dressed size is the same.
    assert_eq!(h.query_all_by_label("1.50 mm").count(), 2);
    // The Clip tool puts a clip where the segment is clicked.
    live_click(&mut h, "tab:Layout");
    live_click(&mut h, "toolbar:Dress:Clip");
    let ((x1, y1), (x2, y2)) = (center(&mut h, "harness.layout.node.N1"), center(&mut h, "harness.layout.node.N2"));
    command(&mut h, "ui.click", json!({"window":0,"target":{"x":x1 + (x2 - x1) * 0.25,"y":y1 + (y2 - y1) * 0.25}})).unwrap();
    for _ in 0..16 {
        let ctx = h.ctx.clone();
        let mut raw = std::mem::take(h.input_mut());
        h.state_mut().automation_input(&ctx, &mut raw);
        *h.input_mut() = raw;
        h.step();
    }
    h.run();
    let clip = inspected(&mut h)["clips"][0].clone();
    assert_eq!(clip["designator"], "K1", "{clip}");
    assert!((clip["at_um"].as_i64().unwrap() - 250_000).abs() <= 5_000, "{clip}");
}

/// `Cable A` with W1 from X1:6 to an open end, checked from Analyze > Check > Run check.
fn checked_open_end() -> Harness<'static, PcbApp> {
    let mut h = x1_t1();
    let revision = h.state().session.revision();
    command(&mut h, "harness.add_wire", json!({"harness":"Cable A","from":"X1:6","to":"open","gauge":20,"expected_revision":revision})).unwrap();
    h.run();
    live_click(&mut h, "tab:Analyze");
    live_click(&mut h, "toolbar:Check:Run check");
    h
}

#[test]
fn check_pane_lists_open_end_error() {
    let mut h = checked_open_end();
    assert_eq!(handles(&mut h, "harness.check.row."), ["harness.check.row.1"]);
    assert!(h.query_by_label_contains("1 error, 0 warnings, 0 info").is_some());
    assert!(h.query_by_label("Open end").is_some());
    assert!(h.query_by_label("W1 starts at X1:6 and ends nowhere.").is_some());
    let shown = crate::window_commands::inspect_editor(h.state()).to_string();
    assert!(shown.contains(r#""check":{"error":1,"info":0,"warning":0}"#), "{shown}");
}

#[test]
fn check_row_click_selects_wire() {
    let mut h = checked_open_end();
    let id = wires(&mut h)[0]["id"].as_str().unwrap().to_owned();
    live_click(&mut h, "harness.check.row.1");
    let shown = crate::window_commands::inspect_editor(h.state()).to_string();
    assert!(shown.contains(&format!(r#""selection":"{id}""#)), "{shown}");
    assert!(shown.contains(r#""finding":0"#), "{shown}");
    // The zoom shows only the finding's plug: X1 stays on the canvas, T1 leaves it.
    assert!(!handles(&mut h, "harness.canvas.cavity.X1.").is_empty());
    assert!(handles(&mut h, "harness.canvas.cavity.T1.").is_empty());
}

/// A board with header J1 (nets A, B, GND, NC) in a Board pane, the Harness pane beside it, and
/// harness `Cable A`; returns the Board pane.
fn board_beside_harness() -> (Harness<'static, PcbApp>, crate::ViewId) {
    let mut h = harness();
    h.state_mut().run("project.new", &json!({"create_board":true}));
    let ctx = h.ctx.clone();
    h.state_mut().live_control = Some(crate::live_control::LiveControl::start(&ctx).unwrap());
    h.state_mut().automation.observing = true;
    h.run();
    let edit = |h: &mut Harness<'_, PcbApp>, id: &str, mut params: Value| {
        params["expected_revision"] = json!(h.state().session.revision());
        command(h, id, params).unwrap();
    };
    edit(&mut h, "schematic.place_symbol", json!({"definition":"header-4","x_nm":0,"y_nm":0}));
    let symbol = h.state().session.project().unwrap().symbols()[0].id();
    let mapping = json!({"1":"1","2":"2","3":"3","4":"4"});
    edit(&mut h, "pcb.place_footprint", json!({"symbol":symbol,"definition":"header-1x04-254","mapping":mapping,"x_nm":0,"y_nm":0}));
    let pins: Vec<_> = ["A", "B", "GND", "NC"].iter().enumerate().map(|(index, name)| json!({"pin":(index + 1).to_string(),"name":name})).collect();
    edit(&mut h, "schematic.label_pins", json!({"symbol":symbol,"pins":pins,"style":"local"}));
    command(&mut h, "app.set_workspace", json!({"workspace":"board"})).unwrap();
    h.run();
    let board = h.state().views.active.id();
    command(&mut h, "app.set_workspace", json!({"workspace":"harness","placement":"beside"})).unwrap();
    h.run();
    edit(&mut h, "harness.create", json!({"name":"Cable A"}));
    h.run();
    (h, board)
}

#[test]
fn trace_tool_highlights_hops() {
    let (mut h, board) = board_beside_harness();
    harness_edit(&mut h, "harness.plug_from_board", json!({"footprint":"J1"}));
    harness_edit(&mut h, "harness.add_plug", json!({"kind":"terminal"}));
    harness_edit(&mut h, "harness.add_wire", json!({"from":"X1:1","to":"T1","gauge":20}));
    h.run();
    let revision = h.state().session.revision();
    live_click(&mut h, "tab:Analyze");
    live_click(&mut h, "toolbar:Check:Trace");
    live_click(&mut h, "harness.canvas.cavity.X1.1");
    let shown = crate::window_commands::inspect_editor(h.state()).to_string();
    assert!(shown.contains(r#""tool":"trace""#), "{shown}");
    assert!(shown.contains(r#""trace":["X1:1","J1:1","A","W1","T1:1"]"#), "{shown}");
    // The Board pane inspects the pad the trace passes, as a pad click does.
    assert_eq!(inspected_pads(&h, board), ["Pad J1.1"]);
    assert_eq!(h.state().session.revision(), revision, "a trace only reads");
}

#[test]
fn board_change_dialog_lists_three_changes() {
    let (mut h, _) = board_beside_harness();
    // X1 was made when J1 had 3 pins and pins 2 and 3 were net OLD.
    harness_edit(&mut h, "harness.add_plug", json!({"kind":"connector","cavities":["1","2","3"],"labels":["A","OLD","OLD"]}));
    harness_edit(&mut h, "harness.mate", json!({"plug":"X1","footprint":"J1","pin_map":{"1":"1","2":"2","3":"3"}}));
    h.run();
    live_click(&mut h, "tab:Analyze");
    live_click(&mut h, "toolbar:Check:Board changes");
    for text in ["OLD->B", "OLD->GND", "J1:4 NC"] {
        assert!(h.query_by_label(text).is_some(), "{text} missing");
    }
    assert_eq!(h.query_all_by_label("Net renamed").count(), 2);
    assert!(h.query_by_label("Pad added").is_some());
    let revision = h.state().session.revision();
    live_click(&mut h, "dialog:harness_board_changes:apply");
    assert!(handles(&mut h, "dialog:harness_board_changes:").is_empty(), "Apply closes the review");
    let labels = |h: &mut Harness<'_, PcbApp>| -> Vec<Value> {
        inspected(h)["plugs"][0]["cavities"].as_array().unwrap().iter().map(|cavity| cavity["label"].clone()).collect()
    };
    assert_eq!(labels(&mut h), [json!("A"), json!("B"), json!("GND"), json!("NC")]);
    assert_eq!(h.state().session.revision(), revision + 1, "one sync is one revision");
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!(labels(&mut h), [json!("A"), json!("OLD"), json!("OLD")], "one undo restores the plug");
}

/// Import the look-alike, open Outputs > `group` > `button`, check the preview shows, click its
/// Export, and compare the file handed to the save worker with the `harness.export` reply of
/// `kind` in the kind's default `format`.
fn output_button_writes_export(group: &str, button: &str, kind: &str, format: &str) {
    let mut h = project();
    enter(&mut h);
    let yaml = std::fs::read_to_string(fixture("ant-lookalike.yml")).unwrap();
    let revision = command(&mut h, LIST, json!({})).unwrap()["revision"].clone();
    command(&mut h, "harness.import_wireviz", json!({"name":"Lead","yaml":yaml,"expected_revision":revision})).unwrap();
    h.run();
    live_click(&mut h, "tab:Outputs");
    live_click(&mut h, &format!("toolbar:{group}:{button}"));
    h.run();
    assert!(handles(&mut h, &format!("harness.{kind}.preview")).contains(&format!("harness.{kind}.preview")));
    let shown = crate::window_commands::inspect_editor(h.state()).to_string();
    assert!(shown.contains(&format!(r#""output":"{kind}""#)), "{shown}");
    live_click(&mut h, &format!("harness.{kind}.export"));
    let (name, bytes) = h.state().fabrication_exports.captured_file.clone().expect("the file was handed to the save worker");
    let reply = command(&mut h, "harness.export", json!({"harness":"Lead","kind":kind,"format":format})).unwrap();
    assert_eq!(name, reply["file"]["name"].as_str().unwrap());
    let contents = reply["file"]["contents"].as_str().unwrap();
    let expected = if reply["file"]["encoding"] == "base64" {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.decode(contents).unwrap()
    } else {
        contents.as_bytes().to_vec()
    };
    assert_eq!(bytes, expected);
}

#[test]
fn outputs_formboard_button_writes_file_through_export() {
    output_button_writes_export("Drawings", "Formboard", "formboard", "pdf");
}

#[test]
fn outputs_labels_button_writes_file_through_export() {
    output_button_writes_export("Drawings", "Labels", "labels", "pdf");
}

/// Whether the control with handle `name` is enabled, as `ui.handles` reports it.
fn enabled(h: &mut Harness<'_, PcbApp>, name: &str) -> bool {
    let found = command(h, "ui.handles", json!({"window":0,"prefix":name})).unwrap();
    found["handles"].as_array().unwrap().iter().find(|item| item["name"] == name).map(|item| item["enabled"] == true).unwrap()
}

#[test]
fn variant_dropdown_hides_omitted_wire() {
    let mut h = two_open_wires();
    assert!(handles(&mut h, "harness.variant").is_empty(), "no dropdown without a variant");
    live_click(&mut h, "harness.table.row.W1");
    let revision = h.state().session.revision();
    live_click(&mut h, "tab:View");
    live_click(&mut h, "toolbar:Variant:New variant");
    assert_eq!(h.state().session.revision(), revision + 1, "a new variant is one revision");
    // The pane shows the new variant: W1 is omitted, W2 stays.
    assert_eq!(handles(&mut h, "harness.table.row."), ["harness.table.row.W2"]);
    live_click(&mut h, "harness.variant");
    assert_eq!(handles(&mut h, "harness.variant."), ["harness.variant.Variant 1"]);
    let shown = crate::window_commands::inspect_editor(h.state()).to_string();
    assert!(shown.contains(r#""variant":"Variant 1""#), "{shown}");
    let bom = command(&mut h, "harness.bom", json!({"harness":"Cable A","variant":"Variant 1"})).unwrap().to_string();
    assert!(!bom.contains("W1"), "{bom}");
    // One undo drops the variant: the pane falls back to the full harness.
    command(&mut h, "edit.undo", json!({})).unwrap();
    h.run();
    assert!(handles(&mut h, "harness.variant").is_empty());
    assert_eq!(handles(&mut h, "harness.table.row."), ["harness.table.row.W1", "harness.table.row.W2"]);
}

/// Show `variant` of the harness from the ribbon's View tab: `None` is the full harness.
fn show_variant(h: &mut Harness<'_, PcbApp>, variant: Option<&str>) {
    live_click(h, "tab:View");
    click_fresh(h, "harness.variant");
    click_fresh(h, &variant.map_or("harness.variant:full".to_owned(), |name| format!("harness.variant.{name}")));
    h.run();
    let shown = crate::window_commands::inspect_editor(h.state()).to_string();
    assert!(shown.contains(&format!(r#""variant":{}"#, json!(variant))), "{shown}");
}

/// Wire `name` of `Cable A` as `variant` (or the full harness) reads it.
fn wire_in(h: &mut Harness<'_, PcbApp>, name: &str, variant: Option<&str>) -> Value {
    let harness = command(h, "harness.inspect", json!({"harness":"Cable A","variant":variant})).unwrap()["harness"].clone();
    harness["wires"].as_array().unwrap().iter().find(|wire| wire["designator"] == name).cloned().unwrap_or(Value::Null)
}

/// `Cable A` with W1 X1:6-T1 and W2 X1:7-T2, `Variant 1` without W2 and `Variant 2` without W1.
fn two_variants() -> Harness<'static, PcbApp> {
    let mut h = x1_t1();
    harness_edit(&mut h, "harness.add_plug", json!({"kind":"terminal"}));
    harness_edit(&mut h, "harness.add_wire", json!({"from":"X1:6","to":"T1","gauge":20}));
    harness_edit(&mut h, "harness.add_wire", json!({"from":"X1:7","to":"T2","gauge":20}));
    harness_edit(&mut h, "harness.add_variant", json!({"name":"Variant 1","omit":["W2"]}));
    harness_edit(&mut h, "harness.add_variant", json!({"name":"Variant 2","omit":["W1"]}));
    h.run();
    h
}

#[test]
fn a_wire_moved_in_a_variant_is_there_after_a_variant_switch() {
    let mut h = two_variants();
    show_variant(&mut h, Some("Variant 1"));
    // A bend point: added by a double click on W1, then dragged. It is the drawing of every build.
    click_fresh(&mut h, "harness.canvas.wire.W1");
    let ((x1, y1), (x2, y2)) = (center(&mut h, "harness.canvas.end.W1.from"), center(&mut h, "harness.canvas.end.W1.to"));
    double_click(&mut h, ((x1 + x2) / 2.0, (y1 + y2) / 2.0));
    assert_eq!(wire_in(&mut h, "W1", Some("Variant 1"))["waypoints"].as_array().map(Vec::len), Some(1), "a double click adds a bend point");
    let revision = h.state().session.revision();
    let (x, y) = center(&mut h, "harness.canvas.bend.W1.0");
    drag(&mut h, (x, y), (x + 30.0, y + 60.0), json!({}));
    let bend = wire_in(&mut h, "W1", Some("Variant 1"))["waypoints"].clone();
    assert_eq!(h.state().session.revision(), revision + 1, "one bend move is one revision: {:?}", h.state().message);
    // The end handle: X1:7 holds W2 in the full harness and is free in Variant 1.
    let (from, to) = (center(&mut h, "harness.canvas.end.W1.from"), center(&mut h, "harness.canvas.cavity.X1.7"));
    drag(&mut h, from, to, json!({}));
    assert_eq!(wire_in(&mut h, "W1", Some("Variant 1"))["from"]["cavity"]["cavity"], "7", "{:?}", h.state().message);
    assert_eq!(h.state().session.revision(), revision + 2, "one end move is one revision");
    assert_eq!(wire_in(&mut h, "W1", None)["from"]["cavity"]["cavity"], "6", "the full harness keeps W1 on X1:6");
    // Full harness, Variant 2 and back: the move is still in Variant 1, the others are as they were.
    show_variant(&mut h, None);
    assert_eq!(handles(&mut h, "harness.table.row."), ["harness.table.row.W1", "harness.table.row.W2"]);
    assert_eq!(wire_in(&mut h, "W1", None)["waypoints"], bend, "the bend point is one drawing");
    show_variant(&mut h, Some("Variant 2"));
    assert_eq!(handles(&mut h, "harness.table.row."), ["harness.table.row.W2"]);
    assert_eq!(wire_in(&mut h, "W2", Some("Variant 2"))["from"]["cavity"]["cavity"], "7");
    show_variant(&mut h, Some("Variant 1"));
    let w1 = wire_in(&mut h, "W1", Some("Variant 1"));
    assert_eq!((&w1["from"]["cavity"]["cavity"], &w1["waypoints"]), (&json!("7"), &bend), "the moves are still in Variant 1");
    for variant in [None, Some("Variant 1"), Some("Variant 2")] {
        let report = command(&mut h, "harness.check", json!({"harness":"Cable A","variant":variant})).unwrap();
        assert_eq!(report["counts"]["error"], 0, "{variant:?}: {report}");
    }
    // A Ctrl-drag moves the cavity's wire of this build only.
    let (from, to) = (center(&mut h, "harness.canvas.cavity.X1.7"), center(&mut h, "harness.canvas.cavity.X1.3"));
    drag(&mut h, from, to, json!({"ctrl":true}));
    assert_eq!(wire_in(&mut h, "W1", Some("Variant 1"))["from"]["cavity"]["cavity"], "3", "{:?}", h.state().message);
    assert_eq!(
        (&wire_in(&mut h, "W1", None)["from"]["cavity"]["cavity"], &wire_in(&mut h, "W2", None)["from"]["cavity"]["cavity"]),
        (&json!("6"), &json!("7"))
    );
    // One undo step per move.
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!(wire_in(&mut h, "W1", Some("Variant 1"))["from"]["cavity"]["cavity"], "7");
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!(wire_in(&mut h, "W1", Some("Variant 1"))["from"]["cavity"]["cavity"], "6");
    assert_eq!(wire_in(&mut h, "W1", Some("Variant 1"))["waypoints"], bend, "the end move was its own step");
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_ne!(wire_in(&mut h, "W1", Some("Variant 1"))["waypoints"], bend, "the bend move was its own step");
    h.run();
    let shown = crate::window_commands::inspect_editor(h.state()).to_string();
    assert!(shown.contains(r#""variant":"Variant 1""#), "undo keeps the build shown: {shown}");
}

#[test]
fn browser_lists_the_variants_and_a_row_click_shows_the_build() {
    let mut plain = x1_t1();
    let view = plain.state().views.active.id().0;
    assert!(handles(&mut plain, &format!("browser:{view}:variant")).is_empty(), "no Variants branch without a variant");
    let mut h = two_variants();
    let view = h.state().views.active.id().0;
    let row = |name: &str| format!("browser:{view}:{name}");
    let lit = |h: &Harness<'_, PcbApp>| ["Full harness variant", "Variant Variant 1", "Variant Variant 2"].map(|name| row_selected(h, name));
    let rows = handles(&mut h, &row("variant"));
    for name in ["variants", "variant-full", "variant:Variant 1", "variant:Variant 2"] {
        assert!(rows.contains(&row(name)), "{name} missing from {rows:?}");
    }
    assert_eq!(lit(&h), [Some(true), Some(false), Some(false)], "the full harness is the build shown");
    // A row click shows that build: no edit, the canvas and the table drop the omitted wire.
    let revision = h.state().session.revision();
    live_click(&mut h, &row("variant:Variant 2"));
    h.run();
    assert_eq!(pane(&h)["variant"], "Variant 2");
    assert_eq!(h.state().session.revision(), revision, "showing a build is no edit");
    assert_eq!(handles(&mut h, "harness.table.row."), ["harness.table.row.W2"]);
    assert_eq!(handles(&mut h, "harness.canvas.wire."), ["harness.canvas.wire.W2"]);
    assert_eq!(lit(&h), [Some(false), Some(false), Some(true)]);
    // The ribbon list follows the Browser, and the Browser follows the ribbon list.
    live_click(&mut h, "tab:View");
    click_fresh(&mut h, "harness.variant");
    assert_eq!(row_selected(&h, "Variant 2"), Some(true), "the ribbon list shows the Browser's choice");
    click_fresh(&mut h, "harness.variant.Variant 1");
    h.run();
    assert_eq!(lit(&h), [Some(false), Some(true), Some(false)]);
    live_click(&mut h, &row("variant-full"));
    h.run();
    assert_eq!(pane(&h)["variant"], Value::Null);
    assert_eq!(handles(&mut h, "harness.table.row."), ["harness.table.row.W1", "harness.table.row.W2"]);
    assert_eq!(lit(&h), [Some(true), Some(false), Some(false)]);
    // The search field keeps the variants that match.
    type_into(&mut h, "Search harness", "variant 1");
    assert_eq!(handles(&mut h, &row("variant:")), [row("variant:Variant 1")]);
    assert!(handles(&mut h, &row("variant-full")).is_empty());
    type_into(&mut h, "Search harness", "full");
    assert!(handles(&mut h, &row("variant:")).is_empty());
    assert_eq!(handles(&mut h, &row("variant-full")), [row("variant-full")]);
}

#[test]
fn a_layout_bend_point_added_in_a_variant_is_there_in_every_build() {
    let mut h = two_wire_segment();
    harness_edit(&mut h, "harness.add_variant", json!({"name":"Variant 1","omit":["W2"]}));
    harness_edit(&mut h, "harness.set_item", json!({"item":"N2","fields":{"position":[1_000_000,300_000]}}));
    h.run();
    show_variant(&mut h, Some("Variant 1"));
    live_click(&mut h, "tab:Layout");
    let ((x1, y1), (x2, y2)) = (center(&mut h, "harness.layout.node.N1"), center(&mut h, "harness.layout.node.N2"));
    double_click(&mut h, (x1 + (x2 - x1) * 0.5, y1 + (y2 - y1) * 0.5));
    // The bend handle shows on the selected segment.
    command(&mut h, "ui.click", json!({"window":0,"target":{"x":x1 + (x2 - x1) * 0.3,"y":y1 + (y2 - y1) * 0.3}})).unwrap();
    pump(&mut h);
    let (x, y) = center(&mut h, "harness.layout.bend.N1-N2.0");
    drag(&mut h, (x, y), (x + 40.0, y - 50.0), json!({}));
    let bend = inspected(&mut h)["segments"][0]["waypoints"].clone();
    assert_eq!(bend.as_array().map(Vec::len), Some(1), "{bend}");
    show_variant(&mut h, None);
    show_variant(&mut h, Some("Variant 1"));
    let shown =
        command(&mut h, "harness.inspect", json!({"harness":"Cable A","variant":"Variant 1"})).unwrap()["harness"]["segments"][0]["waypoints"]
            .clone();
    assert_eq!(shown, bend, "the bend point is still in Variant 1");
    command(&mut h, "edit.undo", json!({})).unwrap();
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert!(inspected(&mut h)["segments"][0].get("waypoints").is_none(), "one undo step per bend edit");
}

/// What a hand does to move a wire (odoo#6163): it grabs the wire where it meets the cavity, or by
/// its body, or picks another end in Properties. `Variant 1` omits nothing, as a first variant does.
#[test]
fn a_wire_grabbed_at_its_cavity_or_by_its_body_moves_in_a_variant() {
    let mut h = x1_t1();
    harness_edit(&mut h, "harness.add_wire", json!({"from":"X1:6","to":"T1","gauge":20}));
    harness_edit(&mut h, "harness.add_variant", json!({"name":"Variant 1"}));
    // Tall enough for every field of a wire to show without scrolling the card.
    h.set_size(egui::vec2(1400.0, 1100.0));
    h.run();
    show_variant(&mut h, Some("Variant 1"));
    live_click(&mut h, "tab:Capture");
    let revision = h.state().session.revision();
    // The wire end grabbed at its cavity and dropped on a free cavity: the wire moves, no new wire.
    let (from, to) = (center(&mut h, "harness.canvas.cavity.X1.6"), center(&mut h, "harness.canvas.cavity.X1.3"));
    drag(&mut h, from, to, json!({}));
    assert_eq!(wire_in(&mut h, "W1", Some("Variant 1"))["from"]["cavity"]["cavity"], "3", "{:?}", h.state().message);
    assert_eq!((wires(&mut h).len(), h.state().session.revision()), (1, revision + 1), "one move, one revision, no second wire");
    assert_eq!(wire_in(&mut h, "W1", None)["from"]["cavity"]["cavity"], "6", "the full harness keeps W1 on X1:6");
    // The pane says whose move it was, and marks the end as the variant's own.
    let said = format!("{:?}", h.state().file_notice);
    assert!(said.contains("Variant 1") && said.contains("X1:6"), "{said}");
    h.run();
    assert_eq!(handles(&mut h, "harness.table.own."), ["harness.table.own.W1.from"]);
    // The wire grabbed by its body and dragged: a bend point there, the drawing of every build.
    click_fresh(&mut h, "harness.canvas.wire.W1");
    let ((x1, y1), (x2, y2)) = (center(&mut h, "harness.canvas.end.W1.from"), center(&mut h, "harness.canvas.end.W1.to"));
    let grab = (x1 + (x2 - x1) * 0.35, y1 + (y2 - y1) * 0.35);
    drag(&mut h, grab, (grab.0, grab.1 + 60.0), json!({}));
    assert_eq!(wire_in(&mut h, "W1", None)["waypoints"].as_array().map(Vec::len), Some(1), "{:?}", h.state().message);
    assert_eq!(h.state().session.revision(), revision + 2, "one body drag is one revision");
    // Properties: From lists the free cavities; a pick moves the end in this build.
    live_click(&mut h, "tab:View");
    live_click(&mut h, "toolbar:Panels:Properties");
    live_click(&mut h, "tab:Capture");
    click_fresh(&mut h, "harness.table.row.W1");
    click_fresh(&mut h, "harness.properties.from");
    live_click(&mut h, "harness.properties.from:X1:8");
    assert_eq!(wire_in(&mut h, "W1", Some("Variant 1"))["from"]["cavity"]["cavity"], "8", "{:?}", h.state().message);
    assert_eq!(wire_in(&mut h, "W1", None)["from"]["cavity"]["cavity"], "6");
    // Full harness and back: the end and the bend are still there; the full harness has no mark.
    show_variant(&mut h, None);
    assert!(handles(&mut h, "harness.table.own.").is_empty());
    show_variant(&mut h, Some("Variant 1"));
    let w1 = wire_in(&mut h, "W1", Some("Variant 1"));
    assert_eq!((&w1["from"]["cavity"]["cavity"], w1["waypoints"].as_array().map(Vec::len)), (&json!("8"), Some(1)));
    assert_eq!(handles(&mut h, "harness.table.own."), ["harness.table.own.W1.from"]);
}

/// Several wires on one cavity (odoo#6325): the Wire tool and an Alt drag add a wire to a cavity
/// that holds one, a plain drag still moves the wire ends there, Properties offers a held cavity,
/// and the cavity says how many wires it holds.
#[test]
fn a_cavity_takes_a_second_wire_by_the_wire_tool_an_alt_drag_and_properties() {
    let mut h = x1_t1();
    harness_edit(&mut h, "harness.add_plug", json!({"kind":"connector","cavities":3}));
    h.set_size(egui::vec2(1400.0, 1100.0));
    h.run();
    let on = |h: &mut Harness<'_, PcbApp>, cavity: &str| -> Vec<String> {
        let held = |wire: &Value| [&wire["from"], &wire["to"]].iter().any(|end| end["cavity"]["cavity"] == cavity);
        wires(h).iter().filter(|wire| held(wire)).map(|wire| wire["designator"].as_str().unwrap().to_owned()).collect()
    };
    // The Wire tool: the second wire from X1:6 is added, not refused.
    live_click(&mut h, "toolbar:Connect:Wire");
    for target in ["X1.6", "T1.1", "X1.6", "X2.1"] {
        click_fresh(&mut h, &format!("harness.canvas.cavity.{target}"));
    }
    assert_eq!(on(&mut h, "6"), ["W1", "W2"], "{:?}", h.state().message);
    let said = format!("{:?}", h.state().file_notice);
    assert!(said.contains("X1:6 holds 2 wires (W1, W2)"), "{said}");
    h.run();
    assert_eq!(handles(&mut h, "harness.canvas.count."), ["harness.canvas.count.X1.6"], "the cavity shows x2");
    // Select tool, Alt held: a drag from the held cavity adds a third wire.
    click_fresh(&mut h, "toolbar:Connect:Select");
    let revision = h.state().session.revision();
    let (from, to) = (center(&mut h, "harness.canvas.cavity.X1.6"), center(&mut h, "harness.canvas.cavity.X2.2"));
    drag(&mut h, from, to, json!({"alt":true}));
    assert_eq!(on(&mut h, "6"), ["W1", "W2", "W3"], "{:?}", h.state().message);
    assert_eq!(h.state().session.revision(), revision + 1, "one wire is one revision");
    // No key: the drag moves every wire end of the cavity, and adds nothing.
    let (from, to) = (center(&mut h, "harness.canvas.cavity.X1.6"), center(&mut h, "harness.canvas.cavity.X1.3"));
    drag(&mut h, from, to, json!({}));
    assert_eq!((on(&mut h, "3"), on(&mut h, "6").len(), wires(&mut h).len()), (vec!["W1".to_owned(), "W2".to_owned(), "W3".to_owned()], 0, 3));
    // A drag may drop on a cavity that holds a wire: the ends join it.
    harness_edit(&mut h, "harness.add_wire", json!({"from":"X1:8","to":"T1","gauge":20}));
    h.run();
    let (from, to) = (center(&mut h, "harness.canvas.cavity.X1.8"), center(&mut h, "harness.canvas.cavity.X1.3"));
    drag(&mut h, from, to, json!({}));
    assert_eq!(on(&mut h, "3").len(), 4, "{:?}", h.state().message);
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!((on(&mut h, "3").len(), on(&mut h, "8")), (3, vec!["W4".to_owned()]), "one drop is one undo step");
    // Properties: From offers the cavity that holds three wires; the pick adds W4 there.
    click_fresh(&mut h, "tab:View");
    click_fresh(&mut h, "toolbar:Panels:Properties");
    click_fresh(&mut h, "tab:Capture");
    click_fresh(&mut h, "harness.table.row.W4");
    click_fresh(&mut h, "harness.properties.from");
    live_click(&mut h, "harness.properties.from:X1:3");
    assert_eq!(on(&mut h, "3"), ["W1", "W2", "W3", "W4"], "{:?}", h.state().message);
    h.run();
    assert_eq!(handles(&mut h, "harness.canvas.count."), ["harness.canvas.count.X1.3"]);
}

#[test]
fn release_dialog_blocked_by_errors() {
    let mut h = x1_t1();
    harness_edit(&mut h, "harness.add_wire", json!({"from":"X1:6","to":"open","gauge":20}));
    h.run();
    live_click(&mut h, "tab:Outputs");
    live_click(&mut h, "toolbar:Release:Release revision");
    assert!(h.query_by_label_contains("Check: 1 error(s)").is_some());
    assert!(h.query_by_label("W1 starts at X1:6 and ends nowhere.").is_some());
    assert!(!enabled(&mut h, "dialog:harness_release:release"), "errors block the release");
    // The open dialog holds live commands: close it, wire the open end to T1 and open it again.
    live_click(&mut h, "dialog:harness_release:close");
    harness_edit(&mut h, "harness.delete_items", json!({"items":["W1"]}));
    harness_edit(&mut h, "harness.add_wire", json!({"from":"X1:6","to":"T1","gauge":20}));
    h.run();
    live_click(&mut h, "toolbar:Release:Release revision");
    assert!(h.query_by_label_contains("Check: no errors").is_some());
    let revision = h.state().session.revision();
    live_click(&mut h, "dialog:harness_release:release");
    assert!(handles(&mut h, "dialog:harness_release:").is_empty(), "Release closes the dialog");
    assert_eq!(h.state().session.revision(), revision + 1, "a release is one revision");
    let harness = inspected(&mut h);
    assert_eq!(harness["revision"], "B", "{harness}");
    assert_eq!(harness["releases"][0]["revision"], "A", "{harness}");
    let (name, bytes) = h.state().fabrication_exports.captured_file.clone().expect("the release was handed to the save worker");
    assert!(name.ends_with("-rev-A.zip"), "{name}");
    assert!(bytes.starts_with(b"PK"));
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!(inspected(&mut h)["revision"], "A", "one undo takes the release back");
}

#[test]
fn every_harness_ribbon_button_maps_to_a_command_or_tool() {
    let mut h = x1_t1();
    let engine: Vec<&str> = pcbcraft_engine::catalog().iter().map(|command| command.id).collect();
    let window: Vec<String> =
        crate::window_commands::window_catalog().iter().filter_map(|command| command["id"].as_str().map(str::to_owned)).collect();
    let (mut seen, mut unmapped) = (Vec::new(), Vec::new());
    for tab in crate::harness_workspace::TABS {
        live_click(&mut h, &format!("tab:{tab}"));
        // A group's `menu` button only lists that group's own buttons, which are checked one by one.
        // A narrow ribbon folds the last buttons into a group menu; they keep their names there.
        let listed = command(&mut h, "ui.handles", json!({"window":0,"prefix":"toolbar:"})).unwrap();
        let folded = listed["folded"].as_array().into_iter().flatten().filter_map(|item| item["name"].as_str().map(str::to_owned));
        let shown: Vec<String> = handles(&mut h, "toolbar:").into_iter().chain(folded).collect();
        for handle in shown.into_iter().filter(|handle| !handle.ends_with(":menu")) {
            match crate::harness_workspace::tools::ribbon::action(&handle) {
                Some(action) => assert!(
                    engine.contains(&action)
                        || window.iter().any(|id| id == action)
                        || crate::keymap::find_spec(action).is_some()
                        || crate::harness_workspace::is_view_toggle(action),
                    "{handle} maps to {action}, which is no command or key action"
                ),
                None => unmapped.push(format!("{tab}: {handle}")),
            }
            seen.push(handle);
        }
    }
    assert!(unmapped.is_empty(), "handles that map to nothing: {unmapped:?}");
    // Dock shows in place of Detach only in a detached window.
    for (handle, _) in crate::harness_workspace::tools::ribbon::RIBBON.iter().filter(|(handle, _)| *handle != "toolbar:Layout:Dock") {
        assert!(seen.iter().any(|shown| shown == handle), "{handle} is listed but not shown");
    }
}

#[test]
fn w_key_starts_wire_tool_in_harness_workspace() {
    let mut h = x1_t1();
    let tool = |h: &Harness<'_, PcbApp>| crate::window_commands::inspect_editor(h.state()).to_string();
    assert!(tool(&h).contains(r#""tool":"select""#), "{}", tool(&h));
    h.key_press(Key::W);
    h.run();
    assert!(tool(&h).contains(r#""tool":"wire""#), "{}", tool(&h));
    live_click(&mut h, "harness.canvas.cavity.X1.6");
    live_click(&mut h, "harness.canvas.cavity.T1.1");
    assert_eq!(wires(&mut h).len(), 1, "the W tool draws a wire with harness.add_wire");
    // P opens the Parts Catalog on its generic row; Enter places that plug.
    h.key_press(Key::P);
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(inspected(&mut h)["plugs"].as_array().unwrap().len(), 3, "P then Enter adds a plug");
    h.key_press(Key::F5);
    h.run();
    assert!(crate::window_commands::inspect_editor(h.state()).to_string().contains(r#""check":{"#), "F5 runs the check");
    h.key_press(Key::Escape);
    h.run();
    assert!(tool(&h).contains(r#""tool":"select""#), "Esc returns to Select");
    // In the Schematic workspace W draws a schematic wire, not a harness one.
    command(&mut h, "app.set_workspace", json!({"workspace":"schematic"})).unwrap();
    h.run();
    h.key_press(Key::P);
    h.run();
    let plugs = h.state().session.project().unwrap().harnesses().map(|harness| harness.plugs.len()).sum::<usize>();
    assert_eq!(plugs, 3, "P in the schematic adds no plug");
}

/// The application chords work in the Harness workspace as in every other one: Ctrl+Z and
/// Ctrl+Y / Ctrl+Shift+Z step the shared history, Ctrl+Comma opens Preferences, Ctrl+K command
/// search and Ctrl+S saves.
#[test]
fn application_shortcuts_work_in_harness_workspace() {
    let mut h = x1_t1();
    let plugs = |h: &mut Harness<'_, PcbApp>| inspected(h)["plugs"].as_array().unwrap().len();
    assert_eq!(plugs(&mut h), 2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(plugs(&mut h), 1, "Ctrl+Z undoes the last plug");
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Y);
    h.run();
    assert_eq!(plugs(&mut h), 2, "Ctrl+Y redoes it");
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z);
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::Z);
    h.run();
    assert_eq!(plugs(&mut h), 2, "Ctrl+Shift+Z redoes it");
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::Comma);
    h.run();
    assert!(matches!(h.state().dialog, Dialog::Preferences(_)), "Ctrl+Comma opens Preferences");
    h.state_mut().dialog = Dialog::None;
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::K);
    h.run();
    assert!(matches!(h.state().dialog, Dialog::CommandSearch(_)), "Ctrl+K opens command search");
    h.state_mut().dialog = Dialog::None;
    h.run();
    h.state_mut().files.use_stand_in();
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::S);
    h.run();
    assert!(h.state().files.stand_in_waiting(), "Ctrl+S saves");
}

/// An output preview belongs to the Outputs tab: Capture shows the canvas again, and Outputs
/// shows the same preview when it comes back.
#[test]
fn output_preview_shows_only_on_outputs_tab() {
    let mut h = x1_t1();
    live_click(&mut h, "tab:Outputs");
    live_click(&mut h, "toolbar:Drawings:Wiring");
    h.run();
    assert!(!handles(&mut h, "harness.wiring_pdf.preview.page.").is_empty(), "the wiring preview shows on Outputs");
    live_click(&mut h, "tab:Capture");
    h.run();
    assert!(handles(&mut h, "harness.wiring_pdf.preview").is_empty(), "Capture hides the preview");
    assert!(handles(&mut h, "harness.outputs.thumb.").is_empty(), "no small previews");
    assert!(!handles(&mut h, "harness.canvas.cavity.X1.").is_empty(), "Capture shows the canvas");
    live_click(&mut h, "tab:Outputs");
    h.run();
    assert!(!handles(&mut h, "harness.wiring_pdf.preview.page.").is_empty(), "Outputs shows the preview again");
}

/// The line segments painted on the layout canvas, with their stroke.
fn layout_lines(h: &Harness<'_, PcbApp>) -> Vec<([egui::Pos2; 2], egui::Stroke)> {
    h.output()
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::LineSegment { points, stroke } => Some((*points, *stroke)),
            _ => None,
        })
        .collect()
}

/// `two_nodes` with segment N1-N2 1000 mm and nothing routed on it.
fn empty_segment() -> Harness<'static, PcbApp> {
    let mut h = two_nodes();
    harness_edit(&mut h, "harness.add_segment", json!({"from":"N1","to":"N2","length_um":1_000_000}));
    h.run();
    h
}

/// The fit row of N1-N2 from `harness.inspect`.
fn n1_n2_fit(h: &mut Harness<'_, PcbApp>) -> Value {
    command(h, "harness.inspect", json!({"harness":"Cable A"})).unwrap()["segments"][0].clone()
}

#[test]
fn empty_segment_is_dashed() {
    let mut h = empty_segment();
    let ((x1, _), (x2, _)) = (center(&mut h, "harness.layout.node.N1"), center(&mut h, "harness.layout.node.N2"));
    let dashes = layout_lines(&h)
        .into_iter()
        .filter(|(points, stroke)| stroke.color == crate::harness_workspace::layout::EMPTY && points[0].x as f64 > x1 && (points[1].x as f64) < x2)
        .count();
    assert!(dashes >= 3, "an empty segment is drawn as dashes, found {dashes}");
}

/// `empty_segment` with W1 X1:6-T1 BK and W2 X1:7-open GN, both routed on N1-N2.
fn two_wire_segment() -> Harness<'static, PcbApp> {
    let mut h = empty_segment();
    harness_edit(&mut h, "harness.add_wire", json!({"from":"X1:7","to":"open","gauge":20}));
    harness_edit(&mut h, "harness.set_item", json!({"item":"W1","fields":{"color":"BK"}}));
    harness_edit(&mut h, "harness.set_item", json!({"item":"W2","fields":{"color":"GN"}}));
    harness_edit(&mut h, "harness.route_wire", json!({"wire":"W1"}));
    harness_edit(&mut h, "harness.route_wire", json!({"wire":"W2","segments":["N1-N2"]}));
    h.run();
    h
}

#[test]
fn two_wire_segment_shows_two_insulation_bands() {
    let mut h = two_wire_segment();
    let color = crate::harness_workspace::canvas::wire_color;
    let lines = layout_lines(&h);
    let band = |code: &str| lines.iter().find(|(_, stroke)| stroke.color == color(code)).copied().unwrap_or_else(|| panic!("no {code} band"));
    let (black, green) = (band("BK"), band("GN"));
    // Side by side: parallel, offset across the segment by half of both widths.
    let gap = (black.0[0].y - green.0[0].y).abs();
    assert!((gap - (black.1.width + green.1.width) / 2.0).abs() < 0.01, "bands {black:?} {green:?}");
    let bare = n1_n2_fit(&mut h)["bare_pt"].as_f64().unwrap() as f32;
    assert!((black.1.width + green.1.width - bare).abs() < 0.01, "the bands fill the bare bundle width {bare}");
}

#[test]
fn braided_segment_is_wider_than_bare_by_two_walls() {
    let mut h = two_wire_segment();
    let sleeve = json!({"library":"harness-basics","id":"sleeve-braid-10","revision":1});
    harness_edit(&mut h, "harness.dress", json!({"segment":"N1-N2","covering":{"part":sleeve,"start_um":200_000,"end_um":800_000}}));
    h.run();
    let fit = n1_n2_fit(&mut h);
    let (bare, drawn) = (fit["bare_pt"].as_f64().unwrap() as f32, fit["drawn_pt"].as_f64().unwrap() as f32);
    let braid = layout_lines(&h)
        .into_iter()
        .filter(|(_, stroke)| stroke.color == crate::harness_workspace::layout::covering_color(pcbcraft_engine::harness::model::CoveringKind::Braid))
        .map(|(_, stroke)| stroke.width)
        .fold(0.0, f32::max);
    assert!(drawn > bare && (braid - drawn).abs() < 0.01, "braid {braid} pt, drawn {drawn} pt, bare {bare} pt");
}

#[test]
fn selecting_a_plug_lights_its_wires_and_dims_the_rest() {
    let mut h = two_wire_segment();
    // T1 sits at N2 and carries W1 (BK) only.
    live_click(&mut h, "harness.layout.node.N2");
    let lines = layout_lines(&h);
    let color = crate::harness_workspace::canvas::wire_color;
    assert!(lines.iter().any(|(_, stroke)| stroke.color == color("BK")), "W1 is lit in its colour");
    assert!(!lines.iter().any(|(_, stroke)| stroke.color == color("GN")), "W2 is not lit");
    assert!(lines.iter().any(|(_, stroke)| stroke.color == color("GN").gamma_multiply(crate::harness_workspace::layout::DIM)), "W2 is dimmed");
}

/// Run one queued `ui.*` input over successive frames until it retires.
pub(super) fn pump(h: &mut Harness<'_, PcbApp>) {
    let ctx = h.ctx.clone();
    for _ in 0..64 {
        let mut raw = std::mem::take(h.input_mut());
        h.state_mut().automation_input(&ctx, &mut raw);
        *h.input_mut() = raw;
        h.step();
        if command(h, "ui.inspect", Value::Null).unwrap()["operation"]["state"] != "pending" {
            break;
        }
    }
    h.run();
}

/// Drag with the left button from `from` to `to` (window points), holding `modifiers`.
fn drag(h: &mut Harness<'_, PcbApp>, from: (f64, f64), to: (f64, f64), modifiers: Value) {
    let point = |(x, y): (f64, f64)| json!({"x":x,"y":y});
    command(h, "ui.drag", json!({"window":0,"from":point(from),"to":point(to),"steps":10,"modifiers":modifiers})).unwrap();
    pump(h);
}

/// Double-click at `at` (window points) in one frame.
fn double_click(h: &mut Harness<'_, PcbApp>, at: (f64, f64)) {
    let pos = egui::pos2(at.0 as f32, at.1 as f32);
    h.input_mut().events.push(egui::Event::PointerMoved(pos));
    h.run();
    for pressed in [true, false, true, false] {
        h.input_mut().events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.run();
}

#[test]
fn lit_wires_sit_inside_the_bundle() {
    let mut h = two_wire_segment();
    let (_, y) = center(&mut h, "harness.layout.node.N1");
    live_click(&mut h, "harness.layout.node.N2");
    let bare = n1_n2_fit(&mut h)["bare_pt"].as_f64().unwrap() as f32;
    let black = crate::harness_workspace::canvas::wire_color("BK");
    let lit: Vec<_> = layout_lines(&h).into_iter().filter(|(_, stroke)| stroke.color == black).collect();
    assert!(!lit.is_empty(), "W1 is lit");
    for (points, stroke) in lit {
        let offset = (points[0].y - y as f32).abs();
        assert!(offset + stroke.width / 2.0 <= bare / 2.0 + 0.01, "lit W1 runs inside the {bare} pt bundle: offset {offset}, width {}", stroke.width);
    }
}

#[test]
fn dragging_a_cavity_to_a_cavity_adds_a_wire() {
    let mut h = x1_t1();
    let (from, to) = (center(&mut h, "harness.canvas.cavity.X1.1"), center(&mut h, "harness.canvas.cavity.T1.1"));
    drag(&mut h, from, to, json!({}));
    let added = wires(&mut h);
    assert_eq!(added.len(), 1, "{added:?}");
    assert_eq!((added[0]["designator"].as_str(), &added[0]["from"]["cavity"]["cavity"]), (Some("W1"), &json!("1")));
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert!(wires(&mut h).is_empty(), "one wire is one undo step");
}

#[test]
fn ctrl_drag_moves_a_cavitys_wires() {
    let mut h = x1_t1();
    harness_edit(&mut h, "harness.add_wire", json!({"from":"X1:6","to":"T1","gauge":20}));
    h.run();
    let (from, to) = (center(&mut h, "harness.canvas.cavity.X1.6"), center(&mut h, "harness.canvas.cavity.X1.3"));
    drag(&mut h, from, to, json!({"ctrl":true}));
    assert_eq!(wires(&mut h)[0]["from"]["cavity"]["cavity"], "3");
    assert_eq!(wires(&mut h).len(), 1, "moved, not added");
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!(wires(&mut h)[0]["from"]["cavity"]["cavity"], "6", "one move is one undo step");
}

#[test]
fn dragging_a_node_to_a_node_adds_a_routed_segment() {
    let mut h = two_nodes();
    live_click(&mut h, "toolbar:Topology:Segment");
    type_into(&mut h, "Length mm", "111");
    live_click(&mut h, "toolbar:Topology:Segment");
    assert!(handles(&mut h, "harness.layout.segment_").is_empty(), "direct drag must use the drawn distance");
    let (from, to) = (center(&mut h, "harness.layout.node.N1"), center(&mut h, "harness.layout.node.N2"));
    drag(&mut h, from, to, json!({}));
    let shown = inspected(&mut h);
    assert_eq!(shown["segments"][0]["length"]["nominal_um"], 1_000_000, "the drawn distance: {shown}");
    assert_eq!(shown["wires"][0]["length"]["source"], "path", "W1 routes on the new segment");
    command(&mut h, "edit.undo", json!({})).unwrap();
    let shown = inspected(&mut h);
    assert!(shown.get("segments").is_none() && shown["wires"][0].get("path").is_none(), "one undo step: {shown}");
}

#[test]
fn typed_length_reads_units() {
    let mut h = two_nodes();
    live_click(&mut h, "toolbar:Topology:Segment");
    type_into(&mut h, "Length mm", "1m 20cm");
    live_click(&mut h, "harness.layout.node.N1");
    live_click(&mut h, "harness.layout.node.N2");
    assert_eq!(inspected(&mut h)["segments"][0]["length"]["nominal_um"], 1_200_000);
}

#[test]
fn right_click_splits_a_segment_and_delete_merges_it_back() {
    let mut h = empty_segment();
    let ((x1, y1), (x2, y2)) = (center(&mut h, "harness.layout.node.N1"), center(&mut h, "harness.layout.node.N2"));
    command(&mut h, "ui.click", json!({"window":0,"button":"right","target":{"x":x1 + (x2 - x1) * 0.4,"y":y1 + (y2 - y1) * 0.4}})).unwrap();
    pump(&mut h);
    // The right click opens the segment's menu; Split here puts the branch point under the pointer.
    let view = h.state().views.active.id().0;
    live_click(&mut h, &format!("canvas_menu:{view}:harness:segment:N1-N2:Split here"));
    let shown = inspected(&mut h);
    let lengths: Vec<_> = shown["segments"].as_array().unwrap().iter().map(|segment| segment["length"]["nominal_um"].as_i64().unwrap()).collect();
    assert_eq!(lengths.iter().sum::<i64>(), 1_000_000, "{shown}");
    assert_eq!(lengths.len(), 2, "{shown}");
    live_click(&mut h, "harness.layout.node.N3");
    command(&mut h, "ui.key", json!({"window":0,"key":"Delete"})).unwrap();
    pump(&mut h);
    let shown = inspected(&mut h);
    assert_eq!(shown["segments"].as_array().map(Vec::len), Some(1), "{shown}");
    assert_eq!(shown["segments"][0]["length"]["nominal_um"], 1_000_000);
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!(inspected(&mut h)["segments"].as_array().map(Vec::len), Some(2), "one merge is one undo step");
}

/// A double click by hand is two clicks in two frames: the first selects the segment (odoo#6163).
/// In the shipped app its cross-section card then moves the drawing under the pointer; this test
/// window does not move it, so the test only guards the two-frame path.
#[test]
fn a_double_click_made_of_two_clicks_bends_a_layout_segment() {
    let mut h = two_wire_segment();
    harness_edit(&mut h, "harness.set_item", json!({"item":"N2","fields":{"position":[1_000_000,300_000]}}));
    h.set_size(egui::vec2(1280.0, 800.0));
    h.run();
    live_click(&mut h, "tab:Layout");
    let ((x1, y1), (x2, y2)) = (center(&mut h, "harness.layout.node.N1"), center(&mut h, "harness.layout.node.N2"));
    let pos = egui::pos2((x1 + (x2 - x1) * 0.3) as f32, (y1 + (y2 - y1) * 0.3) as f32);
    h.input_mut().events.push(egui::Event::PointerMoved(pos));
    h.step();
    // A test frame is 0.25 s and a double click allows 0.3 s: press, then release and press, then release.
    let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    for events in [vec![button(true)], vec![button(false), button(true)], vec![button(false)]] {
        h.input_mut().events.extend(events);
        h.step();
    }
    pump(&mut h);
    let bends = inspected(&mut h)["segments"][0]["waypoints"].clone();
    assert_eq!(bends.as_array().map(Vec::len), Some(1), "{bends}: {:?}", h.state().message);
}

#[test]
fn double_click_adds_a_bend_point_and_tidy_squares_it() {
    let mut h = empty_segment();
    harness_edit(&mut h, "harness.set_item", json!({"item":"N2","fields":{"position":[1_000_000,300_000]}}));
    h.run();
    let ((x1, y1), (x2, y2)) = (center(&mut h, "harness.layout.node.N1"), center(&mut h, "harness.layout.node.N2"));
    double_click(&mut h, (x1 + (x2 - x1) * 0.5, y1 + (y2 - y1) * 0.5));
    let bends = inspected(&mut h)["segments"][0]["waypoints"].clone();
    assert_eq!(bends.as_array().map(Vec::len), Some(1), "{bends}");
    command(&mut h, "edit.undo", json!({})).unwrap();
    h.run();
    // Select the segment, then Tidy squares it: a step at the middle x.
    command(&mut h, "ui.click", json!({"window":0,"target":{"x":x1 + (x2 - x1) * 0.3,"y":y1 + (y2 - y1) * 0.3}})).unwrap();
    pump(&mut h);
    live_click(&mut h, "toolbar:Topology:Tidy");
    assert_eq!(inspected(&mut h)["segments"][0]["waypoints"], json!([[500_000, 0], [500_000, 300_000]]));
}

/// The look-alike lead as `Cable A` laid out with a short branch to X2 beside the branch point
/// N2 (as in the Batch 16 shots): N1-N2 300 mm, N2-N3 900 mm, N2-N4 5700 mm, N2-N5 250 mm, the
/// five X1-X2 wires and both lead wires routed, on the Layout tab.
pub(super) fn lookalike_layout() -> Harness<'static, PcbApp> {
    let mut h = project();
    // Room for the lead beside the Browser and above the table strip, as on a desktop window.
    h.set_size(egui::vec2(1400.0, 1000.0));
    enter(&mut h);
    let yaml = std::fs::read_to_string(fixture("ant-lookalike.yml")).unwrap();
    let revision = h.state().session.revision();
    command(&mut h, "harness.import_wireviz", json!({"name":"Cable A","yaml":yaml,"expected_revision":revision})).unwrap();
    harness_edit(&mut h, "harness.add_plug", json!({"kind":"connector","designator":"X2","cavities":8}));
    harness_edit(&mut h, "harness.add_node", json!({"position":[0,0],"at":"X1"}));
    harness_edit(&mut h, "harness.add_node", json!({"position":[400_000,0]}));
    for (position, at) in [([900_000, -250_000], "T1"), ([900_000, 250_000], "T2"), ([650_000, 0], "X2")] {
        harness_edit(&mut h, "harness.add_node", json!({"position":position,"at":at}));
    }
    for (from, to, length) in [("N1", "N2", 300_000), ("N2", "N3", 900_000), ("N2", "N4", 5_700_000), ("N2", "N5", 250_000)] {
        harness_edit(&mut h, "harness.add_segment", json!({"from":from,"to":to,"length_um":length,"plus_um":5_000,"minus_um":2_000}));
    }
    for (cavity, color) in ["1", "2", "3", "4", "5"].into_iter().zip(["RD", "BU", "YE", "WH", "VT"]) {
        harness_edit(&mut h, "harness.add_wire", json!({"from":format!("X1:{cavity}"),"to":format!("X2:{cavity}"),"gauge":20,"color":color}));
    }
    for wire in 1..=7 {
        harness_edit(&mut h, "harness.route_wire", json!({"wire":format!("W{wire}")}));
    }
    h.run();
    live_click(&mut h, "tab:Layout");
    h
}

/// The screen box of every segment name and length tag painted on the layout canvas, with its
/// text: the axis-aligned box around the (maybe turned) text.
fn segment_label_boxes(h: &mut Harness<'_, PcbApp>) -> Vec<(String, egui::Rect)> {
    let shown = inspected(h);
    let mut texts: Vec<String> = Vec::new();
    for segment in shown["segments"].as_array().unwrap() {
        let length: pcbcraft_engine::harness::model::Length = serde_json::from_value(segment["length"].clone()).unwrap();
        texts.push(crate::harness_workspace::layout::with_tolerance(&length));
    }
    let names = command(h, "harness.inspect", json!({"harness":"Cable A"})).unwrap()["segments"].clone();
    texts.extend(names.as_array().unwrap().iter().filter_map(|row| row["segment"].as_str().map(str::to_owned)));
    let canvas = command(h, "ui.handles", json!({"window":0,"prefix":"harness.layout.canvas"})).unwrap()["handles"][0]["rect"].clone();
    let at = |index: usize| canvas[index].as_f64().unwrap() as f32;
    let canvas = egui::Rect::from_min_size(egui::pos2(at(0), at(1)), egui::vec2(at(2), at(3)));
    h.output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) if texts.contains(&text.galley.text().to_owned()) && canvas.contains(text.pos) => {
                let size = text.galley.size();
                let turn = egui::emath::Rot2::from_angle(text.angle);
                let corners = [egui::vec2(0.0, 0.0), egui::vec2(size.x, 0.0), egui::vec2(0.0, size.y), size].map(|corner| text.pos + turn * corner);
                Some((text.galley.text().to_owned(), egui::Rect::from_points(&corners)))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn layout_segment_labels_do_not_overlap() {
    let mut h = lookalike_layout();
    let boxes = segment_label_boxes(&mut h);
    assert_eq!(boxes.len(), 8, "a name and a length tag per segment: {boxes:?}");
    for (index, (text, rect)) in boxes.iter().enumerate() {
        for (other, other_rect) in &boxes[index + 1..] {
            assert!(!rect.intersects(*other_rect), "`{text}` {rect:?} overlaps `{other}` {other_rect:?}");
        }
    }
}

#[test]
fn layout_length_tags_keep_clear_of_dress_labels() {
    let mut h = lookalike_layout();
    harness_edit(&mut h, "harness.dress", json!({"segment":"N1-N2","label":{"text":"LEAD-01","at_um":100_000}}));
    h.run();
    let boxes = segment_label_boxes(&mut h);
    let flag = h
        .output()
        .shapes
        .iter()
        .find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) if text.galley.text() == "L1 LEAD-01" => Some(egui::Rect::from_min_size(text.pos, text.galley.size())),
            _ => None,
        })
        .expect("the label flag is painted");
    for (text, rect) in &boxes {
        assert!(!rect.intersects(flag), "`{text}` {rect:?} overlaps the label `L1 LEAD-01` {flag:?}");
    }
}

/// Click segment N1-N2 of `two_wire_segment` 30 % along from N1, which selects it.
fn select_n1_n2(h: &mut Harness<'_, PcbApp>) {
    let ((x1, y1), (x2, y2)) = (center(h, "harness.layout.node.N1"), center(h, "harness.layout.node.N2"));
    command(h, "ui.click", json!({"window":0,"target":{"x":x1 + (x2 - x1) * 0.3,"y":y1 + (y2 - y1) * 0.3}})).unwrap();
    pump(h);
}

#[test]
fn section_card_circle_click_selects_the_wire_in_the_table() {
    let mut h = two_wire_segment();
    select_n1_n2(&mut h);
    assert_eq!(handles(&mut h, "harness.section.wire."), ["harness.section.wire.W1", "harness.section.wire.W2"]);
    h.get_by_label_contains("Cross section N1-N2");
    live_click(&mut h, "harness.section.wire.W2");
    let w2 = wires(&mut h)[1]["id"].as_str().unwrap().to_owned();
    let shown = crate::window_commands::inspect_editor(h.state()).to_string();
    assert!(shown.contains(&format!(r#""selection":"{w2}""#)), "{shown}");
    // The table shares the selection, and the card stays for the next pick.
    assert_eq!(handles(&mut h, "harness.section.wire.").len(), 2, "the card stays open");
    // Pinned, the card moves beside the bundle and stays when the selection clears.
    live_click(&mut h, "harness.section.pin");
    // Escape with the Select tool clears the selection.
    command(&mut h, "ui.key", json!({"window":0,"key":"Escape"})).unwrap();
    pump(&mut h);
    assert_eq!(
        handles(&mut h, "harness.section.pinned.N1-N2.wire."),
        ["harness.section.pinned.N1-N2.wire.W1", "harness.section.pinned.N1-N2.wire.W2"]
    );
    assert!(handles(&mut h, "harness.section.wire.").is_empty(), "the bottom card closes with the selection");
}

#[test]
fn section_card_dimensions_the_bundle_and_each_wire_and_says_what_is_wrong() {
    let mut h = two_wire_segment();
    let shrink = json!({"library":"harness-basics","id":"heat-shrink-12","revision":1});
    harness_edit(&mut h, "harness.dress", json!({"segment":"N1-N2","covering":{"part":shrink,"start_um":200_000,"end_um":800_000}}));
    harness_edit(
        &mut h,
        "harness.dress",
        json!({"segment":"N1-N2","clip":{"part":{"library":"harness-basics","id":"clip-fir-tree-8-12","revision":1},"at_um":500_000}}),
    );
    h.run();
    // The bare end of N1-N2: a click on the heat shrink picks the covering, not the segment.
    let ((x1, y1), (x2, y2)) = (center(&mut h, "harness.layout.node.N1"), center(&mut h, "harness.layout.node.N2"));
    command(&mut h, "ui.click", json!({"window":0,"target":{"x":x1 + (x2 - x1) * 0.1,"y":y1 + (y2 - y1) * 0.1}})).unwrap();
    pump(&mut h);
    let reply = command(&mut h, "harness.cross_section", json!({"harness":"Cable A","segment":"N1-N2"})).unwrap();
    // One dimension for the bundle and one per wire, each with its diameter.
    let mut dims = handles(&mut h, "harness.section.dim.");
    dims.sort();
    assert_eq!(dims, ["harness.section.dim.W1", "harness.section.dim.W2", "harness.section.dim.bundle"]);
    let mm = |um: &Value| format!("{:.1}", um.as_f64().unwrap() / 1000.0);
    h.get_by_label(&format!("Ø {}", mm(&reply["bundle_um"])));
    // The summary line states the same bundle diameter as the dimension and the verdict rows.
    h.get_by_label(&format!("Ø {} mm · 2 wires", mm(&reply["bundle_um"])));
    for wire in reply["wires"].as_array().unwrap() {
        h.get_by_label(&format!("{} Ø {}", wire["designator"].as_str().unwrap(), mm(&wire["od_um"])));
    }
    // The bundle dimension spans the dashed circle, under the wire circles.
    let (bundle, wire) = (rect_of(&mut h, "harness.section.dim.bundle"), rect_of(&mut h, "harness.section.wire.W1"));
    assert!(bundle.top() > wire.bottom(), "the bundle dimension {bundle:?} is under the circles {wire:?}");
    // Each row says the value, the limit and the verdict in plain words.
    let fill = reply["coverings"][0]["fill"].as_f64().unwrap() * 100.0;
    let bundle_mm = reply["bundle_um"].as_f64().unwrap() / 1000.0;
    h.get_by_label(&format!("Heat shrink: fill {fill:.0} %, needs 30-100 % (too loose)"));
    h.get_by_label(&format!(
        "Clip K1: holds 8-12 mm, bundle {} mm (too small)",
        format!("{bundle_mm:.1}").trim_end_matches('0').trim_end_matches('.')
    ));
    assert_eq!(handles(&mut h, "harness.section.row.").len(), 2, "one row per covering and clip");
    // Pinned, the card keeps its dimensions under its own names.
    live_click(&mut h, "harness.section.pin");
    assert_eq!(handles(&mut h, "harness.section.pinned.N1-N2.dim.").len(), 3);
}

#[test]
fn section_card_summary_states_the_bundle_diameter_of_the_dimension_when_the_packing_differs() {
    let mut h = two_wire_segment();
    for cavity in 1..=5 {
        harness_edit(&mut h, "harness.add_wire", json!({"from":format!("X1:{cavity}"),"to":"open","gauge":20}));
        harness_edit(&mut h, "harness.route_wire", json!({"wire":format!("W{}", cavity + 2),"segments":["N1-N2"]}));
    }
    h.run();
    select_n1_n2(&mut h);
    let reply = command(&mut h, "harness.cross_section", json!({"harness":"Cable A","segment":"N1-N2"})).unwrap();
    let mm = |key: &str| format!("{:.1}", reply[key].as_f64().unwrap() / 1000.0);
    assert_ne!(mm("bundle_um"), mm("diameter_um"), "seven wires pack wider than the estimate: {reply}");
    h.get_by_label(&format!("Ø {}", mm("bundle_um")));
    h.get_by_label(&format!("Ø {} mm · 7 wires", mm("bundle_um")));
}

#[test]
fn section_card_moves_and_pinned_segment_refocuses_without_a_duplicate() {
    let mut h = two_wire_segment();
    select_n1_n2(&mut h);
    let revision = h.state().session.revision();
    // Move the title toward the middle of the drawing so the drag stays inside its bounds.
    let move_card = |h: &mut Harness<'_, PcbApp>, handle: &str, card: &str| {
        let before = rect_of(h, card);
        let middle = rect_of(h, "harness.canvas.view").center();
        let delta = (middle - before.center()).normalized() * 35.0;
        let from = point_of(h, handle);
        let to = from + delta;
        held_drag(h, from, to, 10, |_, _, _| {});
        pointer(h, to, Some(false));
        pump(h);
        let after = rect_of(h, card);
        assert!((after.min - before.min - delta).length() < 4.0, "{handle}: {before:?} to {after:?}, requested {delta:?}");
        after
    };
    move_card(&mut h, "harness.section.drag", "harness.section.card");
    live_click(&mut h, "harness.section.pin");
    let moved = move_card(&mut h, "harness.section.pinned.N1-N2.drag", "harness.section.pinned.N1-N2.card");
    command(&mut h, "ui.key", json!({"window":0,"key":"Escape"})).unwrap();
    pump(&mut h);
    live_click(&mut h, "harness.table.row.W1");
    let state = pane_state(&crate::window_commands::inspect_editor(h.state()));
    assert_eq!(state["section"], state["pinned"][0], "selecting a wire focuses its pinned bundle");
    select_n1_n2(&mut h);
    assert!(handles(&mut h, "harness.section.card").is_empty(), "selecting a pinned bundle must reuse its card");
    assert_eq!(rect_of(&mut h, "harness.section.pinned.N1-N2.card"), moved, "focus preserves the pinned placement");
    live_click(&mut h, "harness.section.pinned.N1-N2.wire.W1");
    assert_eq!(pane_state(&crate::window_commands::inspect_editor(h.state()))["selection"], wires(&mut h)[0]["id"]);
    // Zooming scales the bundle but not its movable card or the card's drag distance.
    let view = h.state().views.active.id().0;
    for _ in 0..6 {
        live_click(&mut h, &format!("canvas_navigation:{view}:zoom_in"));
    }
    let zoomed = rect_of(&mut h, "harness.section.pinned.N1-N2.card");
    assert!((zoomed.size() - moved.size()).length() < 2.0, "the pinned card stays readable at high zoom");
    move_card(&mut h, "harness.section.pinned.N1-N2.drag", "harness.section.pinned.N1-N2.card");
    live_click(&mut h, "harness.section.unpin.N1-N2");
    assert!(handles(&mut h, "harness.section.pinned.").is_empty(), "Unpin closes the pinned card");
    assert!(handles(&mut h, "harness.section.card").is_empty(), "Unpin does not reopen the floating card");
    assert_eq!(h.state().session.revision(), revision);
}

#[test]
fn selection_summary_reads_the_selection() {
    let mut h = two_wire_segment();
    select_n1_n2(&mut h);
    h.get_by_label_contains("N1-N2 · 2 wires · 1.04 mm² · 1000 mm");
    live_click(&mut h, "harness.table.row.W1");
    h.get_by_label_contains("W1 · 20 AWG · 0.52 mm²");
    // An empty segment says no wire passes through it.
    let mut h = empty_segment();
    select_n1_n2(&mut h);
    h.get_by_label_contains("No wires pass through this segment");
}

/// The first Harness pane state in an `app.inspect_editor` reply.
fn pane_state(inspected: &Value) -> Value {
    match inspected {
        Value::Object(map) => match map.get("harness") {
            Some(state @ Value::Object(fields)) if fields.contains_key("tool") => state.clone(),
            _ => map.values().map(pane_state).find(|found| !found.is_null()).unwrap_or(Value::Null),
        },
        Value::Array(items) => items.iter().map(pane_state).find(|found| !found.is_null()).unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

#[test]
fn view_toggles_run_from_their_buttons_and_keys() {
    let mut h = two_wire_segment();
    assert_eq!(
        handles(&mut h, "harness.view."),
        [
            "harness.view.net",
            "harness.view.dash",
            "harness.view.parts",
            "harness.view.ids",
            "harness.view.warnings",
            "harness.view.inline",
            "harness.view.scale",
            "harness.view.cables",
            "harness.view.pictures",
            "harness.view.photos"
        ]
    );
    let view = |h: &mut Harness<'_, PcbApp>| pane_state(&crate::window_commands::inspect_editor(h.state()))["view"].clone();
    assert_eq!(
        view(&mut h),
        json!({"net":false,"dash":true,"parts":true,"ids":true,"warnings":true,"inline":true,"scale":false,"cables":true,"pictures":false,"photos":false})
    );
    live_click(&mut h, "harness.view.ids");
    assert_eq!(view(&mut h)["ids"], false);
    // The I key turns IDs back on; each toggle has its own key.
    command(&mut h, "ui.key", json!({"window":0,"key":"I"})).unwrap();
    pump(&mut h);
    assert_eq!(view(&mut h)["ids"], true);
    command(&mut h, "ui.key", json!({"window":0,"key":"H"})).unwrap();
    pump(&mut h);
    assert_eq!(view(&mut h)["net"], true);
    // Segment names hide with IDs off.
    live_click(&mut h, "harness.view.ids");
    assert!(segment_label_boxes(&mut h).iter().all(|(text, _)| text != "N1-N2"));
}

/// The screen rect of the handle `name`.
pub(super) fn rect_of(h: &mut Harness<'_, PcbApp>, name: &str) -> egui::Rect {
    let found = command(h, "ui.handles", json!({"window":0,"prefix":name})).unwrap();
    let target =
        found["handles"].as_array().unwrap().iter().find(|item| item["name"] == name).cloned().unwrap_or_else(|| panic!("no {name}: {found}"));
    let at = |index: usize| target["rect"][index].as_f64().unwrap() as f32;
    egui::Rect::from_min_size(egui::pos2(at(0), at(1)), egui::vec2(at(2), at(3)))
}

#[test]
fn section_card_docks_clear_of_the_drawn_harness() {
    let mut h = lookalike_layout();
    select_n1_n2(&mut h);
    let card = rect_of(&mut h, "harness.section.card");
    let items = handles(&mut h, "harness.layout.item.");
    assert_eq!(items.len(), 5, "a box per node with its plug and caption: {items:?}");
    for item in items {
        let rect = rect_of(&mut h, &item);
        assert!(!card.intersects(rect), "the card {card:?} covers {item} {rect:?}");
    }
}

/// `x1_t1` with W1 X1:6-T1 (BK with a WH stripe) and a layout segment it is not routed on.
fn unrouted_striped() -> Harness<'static, PcbApp> {
    let mut h = x1_t1();
    harness_edit(&mut h, "harness.add_wire", json!({"from":"X1:6","to":"T1","gauge":20,"color":"BK"}));
    harness_edit(&mut h, "harness.set_item", json!({"item":"W1","fields":{"stripe":"WH"}}));
    harness_edit(&mut h, "harness.add_node", json!({"position":[0,0],"at":"X1"}));
    harness_edit(&mut h, "harness.add_node", json!({"position":[1_000_000,0],"at":"T1"}));
    harness_edit(&mut h, "harness.add_segment", json!({"from":"N1","to":"N2","length_um":1_000_000}));
    h.run();
    h
}

#[test]
fn only_a_spare_wire_is_dashed_and_an_unrouted_wire_gets_a_marker() {
    let mut h = unrouted_striped();
    let color = crate::harness_workspace::canvas::wire_color;
    let count = |h: &Harness<'_, PcbApp>, code: &str| layout_lines(h).iter().filter(|(_, stroke)| stroke.color == color(code)).count();
    assert_eq!(count(&h, "BK"), 0, "unrouted W1 is a solid curve: dashes mean spare");
    assert!(count(&h, "WH") >= 3, "the stripe shows as dashes over the base colour");
    assert_eq!(handles(&mut h, "harness.canvas.unrouted."), ["harness.canvas.unrouted.W1"], "an unrouted wire has a marker");
    harness_edit(&mut h, "harness.set_item", json!({"item":"W1","fields":{"spare":true}}));
    h.run();
    assert!(count(&h, "BK") >= 3, "a spare wire is dashes in its base colour");
    harness_edit(&mut h, "harness.set_item", json!({"item":"W1","fields":{"spare":false}}));
    harness_edit(&mut h, "harness.route_wire", json!({"wire":"W1"}));
    h.run();
    assert_eq!(count(&h, "BK"), 0, "routed W1 is one solid curve");
    assert!(handles(&mut h, "harness.canvas.unrouted.").is_empty(), "a routed wire has no marker");
}

#[test]
fn paste_on_a_cavity_fills_the_signal_column_in_one_step() {
    let mut h = x1_t1();
    live_click(&mut h, "harness.canvas.cavity.X1.2");
    h.input_mut().events.push(egui::Event::Paste("CAN_H\nCAN_L\nGND\n".into()));
    h.run();
    h.run();
    let labels = |h: &mut Harness<'_, PcbApp>| {
        let shown = command(h, "harness.inspect", json!({"harness":"Cable A"})).unwrap();
        let x1 = shown["harness"]["plugs"].as_array().unwrap().iter().find(|plug| plug["designator"] == "X1").unwrap().clone();
        x1["cavities"].as_array().unwrap().iter().map(|cavity| cavity["label"].as_str().unwrap_or_default().to_owned()).collect::<Vec<_>>()
    };
    assert_eq!(labels(&mut h)[..5], ["", "CAN_H", "CAN_L", "GND", ""]);
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert!(labels(&mut h).iter().all(String::is_empty), "one paste is one undo step");
}

#[test]
fn frame_buttons_collapse_and_lock_the_frame() {
    let mut h = x1_t1();
    harness_edit(&mut h, "harness.frame", json!({"name":"Front","kind":"device","members":["X1"]}));
    h.run();
    let frame = |h: &mut Harness<'_, PcbApp>| command(h, "harness.inspect", json!({"harness":"Cable A"})).unwrap()["harness"]["frames"][0].clone();
    live_click(&mut h, "harness.canvas.frame.F1.collapse");
    assert_eq!(frame(&mut h)["collapsed"], true);
    assert!(handles(&mut h, "harness.canvas.cavity.X1.").is_empty(), "a collapsed frame hides its cards");
    live_click(&mut h, "harness.canvas.frame.F1.lock");
    assert_eq!(frame(&mut h)["locked"], true);
}

#[test]
fn inline_tools_put_a_diode_on_a_wire_and_a_note_on_the_canvas() {
    let mut h = x1_t1();
    harness_edit(&mut h, "harness.add_wire", json!({"from":"X1:6","to":"T1","gauge":20}));
    h.run();
    live_click(&mut h, "toolbar:Inline:Diode");
    live_click(&mut h, "harness.canvas.wire.W1");
    let shown = command(&mut h, "harness.inspect", json!({"harness":"Cable A"})).unwrap();
    assert_eq!(shown["harness"]["inlines"][0]["designator"], "D1", "{shown}");
    assert_eq!(handles(&mut h, "harness.canvas.inline."), ["harness.canvas.inline.D1"]);
    live_click(&mut h, "toolbar:Inline:Note");
    let (x, y) = center(&mut h, "harness.canvas.view");
    command(&mut h, "ui.click", json!({"window":0,"target":{"x":x,"y":y + 60.0}})).unwrap();
    pump(&mut h);
    let shown = command(&mut h, "harness.inspect", json!({"harness":"Cable A"})).unwrap();
    assert_eq!(shown["harness"]["notes"][0]["designator"], "NT1", "{shown}");
    assert_eq!(handles(&mut h, "harness.canvas.note."), ["harness.canvas.note.NT1"]);
}

/// Right-click `handle` and run frames until the context menu is open.
fn open_menu(h: &mut Harness<'_, PcbApp>, handle: &str) {
    // A click needs fresh geometry: an edit or an undo before it moved the handles.
    h.run();
    command(h, "ui.inspect", Value::Null).unwrap();
    command(h, "ui.click", json!({"window":0,"target":{"handle":handle},"button":"right"})).unwrap();
    let ctx = h.ctx.clone();
    for _ in 0..32 {
        let mut raw = std::mem::take(h.input_mut());
        h.state_mut().automation_input(&ctx, &mut raw);
        *h.input_mut() = raw;
        h.step();
        if command(h, "ui.inspect", Value::Null).unwrap()["operation"]["state"] != "pending" {
            break;
        }
    }
    h.run();
}

#[test]
fn card_and_cavity_menus_turn_the_card_and_mark_not_connected() {
    let mut h = x1_t1();
    let x1 = |h: &mut Harness<'_, PcbApp>| {
        let plugs = inspected(h)["plugs"].clone();
        plugs.as_array().unwrap().iter().find(|plug| plug["designator"] == "X1").unwrap().clone()
    };
    open_menu(&mut h, "harness.canvas.card.X1");
    live_click(&mut h, "harness.canvas.card_rotate");
    assert_eq!(x1(&mut h)["rotation"], 90);
    open_menu(&mut h, "harness.canvas.cavity.X1.3");
    live_click(&mut h, "harness.canvas.cavity_nc");
    assert_eq!(x1(&mut h)["cavities"][2]["nc"], true);
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert!(x1(&mut h)["cavities"][2].get("nc").is_none(), "one undo clears the mark");
}

/// The look-alike on the Capture tab with X2 wired to X1:1-5, signals on X1, a diode and a
/// resistor, ident bands on W1, and a sealed 4-way X3 (its `Sealed` configuration) wired with a
/// 20 AWG W8 and a 24 AWG W9 to X2.
fn lookalike_wiring() -> Harness<'static, PcbApp> {
    let mut h = lookalike_layout();
    let housing = json!({"library":"harness-basics","id":"housing-sealed-4","revision":1});
    harness_edit(&mut h, "harness.add_plug", json!({"kind":"connector","designator":"X3","cavities":4,"part":housing}));
    harness_edit(&mut h, "harness.add_wire", json!({"from":"X3:1","to":"X2:6","gauge":20,"color":"OG"}));
    harness_edit(&mut h, "harness.add_wire", json!({"from":"X3:2","to":"X2:7","gauge":24,"color":"GY"}));
    harness_edit(&mut h, "harness.set_item", json!({"item":"X3","fields":{"config":"Sealed"}}));
    harness_edit(&mut h, "harness.set_signals", json!({"plug":"X1","text":"CAN_H\nCAN_L\nGND\n+12V\nTX\n"}));
    harness_edit(&mut h, "harness.add_inline", json!({"wire":"W2","kind":"diode","value":"1N4148"}));
    harness_edit(&mut h, "harness.add_inline", json!({"wire":"W4","kind":"resistor","value":"120R"}));
    harness_edit(&mut h, "harness.set_item", json!({"item":"W1","fields":{"idents":["W1","W1"]}}));
    h.run();
    live_click(&mut h, "tab:Capture");
    h.run();
    h
}

/// The screen box of every text painted on the wiring canvas (not the table) whose text is a wire designator:
/// `(designator, monospace, rect)`; monospace text is an ident band, proportional a wire label.
fn wire_texts(h: &mut Harness<'_, PcbApp>) -> Vec<(String, bool, egui::Rect)> {
    let names: Vec<String> = wires(h).iter().filter_map(|wire| wire["designator"].as_str().map(str::to_owned)).collect();
    // The shown part of the canvas: the cards (the Wires table among them) lie outside it.
    let canvas = rect_of(h, "harness.canvas.view");
    h.output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) if names.contains(&text.galley.text().to_owned()) && canvas.contains(text.pos) => {
                let mono = text.galley.job.sections.first().is_some_and(|section| section.format.font_id.family == egui::FontFamily::Monospace);
                Some((text.galley.text().to_owned(), mono, egui::Rect::from_min_size(text.pos, text.galley.size())))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn wiring_wire_labels_do_not_overlap() {
    let mut h = lookalike_wiring();
    let texts = wire_texts(&mut h);
    let labels: Vec<_> = texts.iter().filter(|(_, mono, _)| !mono).collect();
    assert_eq!(labels.len(), 9, "a label per wire: {texts:?}");
    for (index, (text, _, rect)) in labels.iter().enumerate() {
        for (other, _, other_rect) in &labels[index + 1..] {
            assert!(!rect.intersects(*other_rect), "`{text}` {rect:?} overlaps `{other}` {other_rect:?}");
        }
        for (_, _, ident) in texts.iter().filter(|(_, mono, _)| *mono) {
            assert!(!rect.intersects(*ident), "`{text}` {rect:?} overlaps an ident band {ident:?}");
        }
    }
}

/// The filled circles painted inside `rect`, with their fill.
fn circles_in(h: &Harness<'_, PcbApp>, rect: egui::Rect) -> Vec<egui::Color32> {
    h.output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Circle(circle) if rect.contains(circle.center) => Some(circle.fill),
            _ => None,
        })
        .collect()
}

#[test]
fn part_pills_are_dashed_when_automatic_and_solid_by_hand() {
    let mut h = lookalike_wiring();
    let pills = handles(&mut h, "harness.canvas.pill.X3.");
    assert!(pills.contains(&"harness.canvas.pill.X3.auto.Cavity plug, generic sealed".to_owned()), "{pills:?}");
    let pill = rect_of(&mut h, "harness.canvas.pill.X3.auto.Cavity plug, generic sealed");
    let dashes = layout_lines(&h).iter().filter(|(points, _)| pill.expand(1.0).contains(points[0]) && pill.expand(1.0).contains(points[1])).count();
    assert!(dashes >= 4, "an automatic pill has a dashed border ({dashes} dashes)");
    // A hand-set contact shows a solid pill.
    let contact = json!({"part":{"library":"harness-basics","id":"contact-sealed-20","revision":1}});
    harness_edit(&mut h, "harness.set_cavity", json!({"plug":"X3","cavity":"2","contact":contact}));
    h.run();
    let hand: Vec<String> = handles(&mut h, "harness.canvas.pill.X3.hand.");
    assert_eq!(hand.len(), 1, "{hand:?}");
}

#[test]
fn card_menu_picks_a_configuration() {
    let mut h = lookalike_wiring();
    open_menu(&mut h, "harness.canvas.card.X3");
    live_click(&mut h, "harness.canvas.card_config.Sealed with boot");
    let plugs = inspected(&mut h)["plugs"].clone();
    let x3 = plugs.as_array().unwrap().iter().find(|plug| plug["designator"] == "X3").unwrap().clone();
    assert_eq!(x3["item"]["config"], "Sealed with boot");
}

#[test]
fn pinout_pin_lights_in_wire_color_on_selection() {
    let mut h = lookalike_wiring();
    // Tall enough for the Wires card to show every wire.
    h.set_size(egui::vec2(1400.0, 1700.0));
    h.run();
    assert!(handles(&mut h, "harness.pinout.").is_empty(), "no pinout without a selection");
    live_click(&mut h, "harness.table.row.W8");
    let pins = handles(&mut h, "harness.pinout.X3.");
    assert_eq!(pins, ["harness.pinout.X3.1", "harness.pinout.X3.2", "harness.pinout.X3.3", "harness.pinout.X3.4"]);
    let orange = crate::harness_workspace::canvas::wire_color("OG");
    let lit = rect_of(&mut h, "harness.pinout.X3.1");
    assert!(circles_in(&h, lit).contains(&orange), "the selected wire's pin fills in its colour");
    let other = rect_of(&mut h, "harness.pinout.X3.2");
    assert!(!circles_in(&h, other).contains(&crate::harness_workspace::canvas::wire_color("GY")), "an unselected pin stays unlit");
}

/// The number of cavities of plug `designator` of `Cable A`.
fn cavity_count(h: &mut Harness<'_, PcbApp>, designator: &str) -> usize {
    let plugs = inspected(h)["plugs"].clone();
    plugs.as_array().unwrap().iter().find(|plug| plug["designator"] == designator).unwrap()["cavities"].as_array().unwrap().len()
}

#[test]
fn pictures_toggle_draws_each_plug_face_on_its_card() {
    let mut h = lookalike_wiring();
    h.set_size(egui::vec2(1400.0, 1700.0));
    h.run();
    assert!(handles(&mut h, "harness.canvas.face.").is_empty(), "no picture until Pictures is on");
    live_click(&mut h, "harness.view.pictures");
    // X3 has a part drawing; X1 has no part, so its face is a grid of its own cavities.
    assert_eq!(handles(&mut h, "harness.canvas.face.X3.").len(), 4);
    let count = cavity_count(&mut h, "X1");
    assert_eq!(handles(&mut h, "harness.canvas.face.X1.").len(), count);
    live_click(&mut h, "harness.table.row.W8");
    let orange = crate::harness_workspace::canvas::wire_color("OG");
    let lit = rect_of(&mut h, "harness.canvas.face.X3.1");
    assert!(circles_in(&h, lit).contains(&orange), "the selected wire's cavity fills in its colour on the card");
    let other = rect_of(&mut h, "harness.canvas.face.X3.2");
    assert!(!circles_in(&h, other).contains(&crate::harness_workspace::canvas::wire_color("GY")), "an unselected cavity stays unlit");
    live_click(&mut h, "harness.view.pictures");
    assert!(handles(&mut h, "harness.canvas.face.").is_empty(), "the toggle takes the pictures away again");
}

#[test]
fn capture_photo_and_numbered_pins_survive_rotation_and_independent_toggles() {
    let mut h = four_wires();
    h.set_size(egui::vec2(1800.0, 1100.0));
    h.run();
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGOQqFoGAAHmATkwK1Q4AAAAAElFTkSuQmCC";
    harness_edit(&mut h, "harness.set_item", json!({"item":"X1","fields":{"photo":png,"rotation":90}}));
    h.run();
    live_click(&mut h, "harness.view.photos");
    let photo_target = "harness.canvas.face.X1.photo";
    let textures = tool_textures(&mut h, photo_target);
    assert!(textures.iter().any(|(key, images)| key == photo_target && !images.is_empty()), "the uploaded photo paints a texture");
    assert_eq!(handles(&mut h, "harness.canvas.face.X2.missing_photo").len(), 1);
    assert!(handles(&mut h, "harness.canvas.face.X1.5").is_empty(), "a photograph has no inferred pin positions");
    live_click(&mut h, "harness.view.pictures");
    let pin_target = "harness.canvas.face.X1.5";
    let photo = rect_of(&mut h, photo_target);
    let pin = rect_of(&mut h, pin_target);
    let cavity_row = rect_of(&mut h, "harness.canvas.cavity.X1.5");
    assert!(!photo.intersects(pin) && !photo.intersects(cavity_row), "rotated plug pictures must stay clear of its wiring row");
    live_click(&mut h, pin_target);
    assert_eq!(pane(&h)["selection"], wires(&mut h)[0]["id"], "the fifth cavity selects its connected wire");
    live_click(&mut h, "harness.view.photos");
    assert!(handles(&mut h, photo_target).is_empty());
    assert_eq!(handles(&mut h, pin_target).len(), 1);
}

#[test]
fn dense_generated_connector_face_paints_all_sixteen_numbers_without_overlap() {
    let mut h = project();
    h.set_size(egui::vec2(1500.0, 1200.0));
    enter(&mut h);
    let revision = h.state().session.revision();
    command(&mut h, "harness.create", json!({"name":"Cable A","expected_revision":revision})).unwrap();
    harness_edit(&mut h, "harness.add_plug", json!({"kind":"connector","cavities":16}));
    h.run();
    live_click(&mut h, "harness.view.pictures");

    let mut labels: Vec<egui::Rect> = Vec::new();
    for number in 1..=16 {
        let name = number.to_string();
        let pin = rect_of(&mut h, &format!("harness.canvas.face.X1.{name}"));
        let painted = h
            .output()
            .shapes
            .iter()
            .find_map(|clipped| {
                let egui::Shape::Text(text) = &clipped.shape else { return None };
                let bounds = egui::Rect::from_min_size(text.pos, text.galley.size());
                (text.galley.text() == name && pin.contains(bounds.center()) && clipped.clip_rect.contains_rect(bounds)).then_some(bounds)
            })
            .unwrap_or_else(|| panic!("missing or clipped cavity number {name}"));
        assert!(labels.iter().all(|previous| !previous.intersects(painted)), "overlapping cavity number {name}");
        labels.push(painted);
    }
}

#[test]
fn pinout_card_shows_for_a_plug_with_no_part_drawing() {
    let mut h = lookalike_wiring();
    h.set_size(egui::vec2(1400.0, 1700.0));
    h.run();
    live_click(&mut h, "harness.canvas.card.X1");
    let count = cavity_count(&mut h, "X1");
    assert_eq!(handles(&mut h, "harness.pinout.X1.").len(), count, "a plug with no part still shows its mating face");
}

#[test]
fn part_pill_text_fits_its_pill() {
    let mut h = lookalike_wiring();
    let pills = handles(&mut h, "harness.canvas.pill.");
    assert!(pills.len() >= 3, "{pills:?}");
    let texts: Vec<(egui::Pos2, f32)> = h
        .output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) if text.galley.text().contains(" x ") => Some((text.pos, text.galley.size().x)),
            _ => None,
        })
        .collect();
    for name in pills {
        let pill = rect_of(&mut h, &name);
        let inside: Vec<_> = texts.iter().filter(|(pos, _)| pill.contains(*pos)).collect();
        assert_eq!(inside.len(), 1, "{name}: one text in the pill");
        let (pos, width) = inside[0];
        assert!(pos.x + width <= pill.right() - 2.0, "{name}: the text runs {:.1} px past the pill", pos.x + width - pill.right());
    }
}

#[test]
fn outputs_wiring_button_writes_file_through_export() {
    output_button_writes_export("Drawings", "Wiring", "wiring_pdf", "pdf");
}

#[test]
fn outputs_layout_button_writes_file_through_export() {
    output_button_writes_export("Drawings", "Layout", "layout_pdf", "pdf");
}

#[test]
fn scale_view_hatches_off_scale_segments_and_fits_one() {
    let mut h = lookalike_layout();
    let amber = crate::harness_workspace::layout::OFF_SCALE;
    let hatched = |h: &Harness<'_, PcbApp>| layout_lines(h).iter().filter(|(_, stroke)| stroke.color == amber).count();
    assert!(handles(&mut h, "harness.layout.fit.").is_empty(), "no Fit buttons with the scale view off");
    assert_eq!(hatched(&h), 0);
    h.key_press_modifiers(egui::Modifiers::SHIFT, Key::S);
    pump(&mut h);
    assert_eq!(pane_state(&crate::window_commands::inspect_editor(h.state()))["view"]["scale"], true);
    assert_eq!(handles(&mut h, "harness.layout.fit."), ["harness.layout.fit.N1-N2", "harness.layout.fit.N2-N3", "harness.layout.fit.N2-N4"]);
    assert!(hatched(&h) > 0, "off-scale segments carry the warning hatch");
    live_click(&mut h, "harness.layout.fit.N2-N4");
    h.run();
    assert_eq!(handles(&mut h, "harness.layout.fit."), ["harness.layout.fit.N1-N2", "harness.layout.fit.N2-N3"]);
    command(&mut h, "edit.undo", json!({})).unwrap();
    h.run();
    assert_eq!(handles(&mut h, "harness.layout.fit.").len(), 3, "the fit is one undo step");
    live_click(&mut h, "harness.view.scale");
    assert!(handles(&mut h, "harness.layout.fit.").is_empty());
}

/// `x1_t1` with W1 X1:6-T1.
fn one_wire() -> Harness<'static, PcbApp> {
    let mut h = x1_t1();
    harness_edit(&mut h, "harness.add_wire", json!({"from":"X1:6","to":"T1","gauge":20,"color":"BK"}));
    h.run();
    h
}

/// The Harness pane's state in `app.inspect_editor`.
pub(super) fn pane(h: &Harness<'_, PcbApp>) -> Value {
    pane_state(&crate::window_commands::inspect_editor(h.state()))
}

/// Whether the Browser row with the accessible name `label` is drawn selected.
fn row_selected(h: &Harness<'_, PcbApp>, label: &str) -> Option<bool> {
    h.query_all_by_label(label).find_map(|node| node.accesskit_node().toggled()).map(|lit| lit == egui::accesskit::Toggled::True)
}

#[test]
fn browser_lists_the_harness_and_a_row_click_selects_and_frames_the_item() {
    let mut h = one_wire();
    let view = h.state().views.active.id().0;
    let rows = handles(&mut h, &format!("browser:{view}:"));
    for row in ["harness:Cable A", "plugs", "plug:X1", "plug:T1", "wires", "wire:W1", "collapse"] {
        assert!(rows.contains(&format!("browser:{view}:{row}")), "{row} missing from {rows:?}");
    }
    // A row click selects the item, and the canvas selection lights its row.
    live_click(&mut h, &format!("browser:{view}:wire:W1"));
    assert_eq!(pane(&h)["selection"], wires(&mut h)[0]["id"]);
    assert_eq!(row_selected(&h, "Wire W1"), Some(true));
    live_click(&mut h, "harness.canvas.card.X1");
    assert_eq!((row_selected(&h, "Plug X1"), row_selected(&h, "Wire W1")), (Some(true), Some(false)));
    // Zoomed in, a row click brings its item to the middle of the canvas.
    for _ in 0..3 {
        live_click(&mut h, &format!("canvas_navigation:{view}:zoom_in"));
    }
    live_click(&mut h, &format!("browser:{view}:plug:T1"));
    let (shown, card) = (rect_of(&mut h, "harness.canvas.view"), rect_of(&mut h, "harness.canvas.card.T1"));
    assert!((card.center().x - shown.center().x).abs() < 4.0 && shown.contains(card.center()), "T1 {card:?} is framed in {shown:?}");
    // The search field keeps the rows that match.
    type_into(&mut h, "Search harness", "t1");
    let rows = handles(&mut h, &format!("browser:{view}:plug:"));
    assert_eq!(rows, [format!("browser:{view}:plug:T1")]);
    // The header folds the card.
    live_click(&mut h, &format!("browser:{view}:collapse"));
    assert!(handles(&mut h, &format!("browser:{view}:plug:")).is_empty());
}

#[test]
fn properties_edit_the_selected_item_in_one_undo_step() {
    let mut h = one_wire();
    // Tall enough for every field of a wire to show without scrolling the card.
    h.set_size(egui::vec2(1400.0, 1100.0));
    h.run();
    let view = h.state().views.active.id().0;
    // The test app starts with the card closed; the shipped app opens it.
    assert!(handles(&mut h, "harness.properties.").is_empty());
    live_click(&mut h, "tab:View");
    live_click(&mut h, "toolbar:Panels:Properties");
    assert!(handles(&mut h, "panel:Properties:").contains(&"panel:Properties:drag".to_owned()), "the card opens");
    live_click(&mut h, &format!("browser:{view}:wire:W1"));
    for field in ["designator", "color", "gauge", "length", "plus", "minus"] {
        assert!(handles(&mut h, "harness.properties.").contains(&format!("harness.properties.{field}")), "wire field {field}");
    }
    // Fields with a known set are dropdowns.
    for field in ["stripe", "type"] {
        assert!(handles(&mut h, "harness.properties.").contains(&format!("harness.properties.{field}")), "wire field {field}");
    }
    for title in ["WIRE", "LENGTH (MM)", "NOTES"] {
        assert!(h.query_by_label(title).is_some(), "section {title}");
    }
    live_click(&mut h, "harness.properties.gauge");
    live_click(&mut h, "harness.properties.gauge:22");
    assert_eq!(wires(&mut h)[0]["gauge"], json!({"awg":22}));
    command(&mut h, "edit.undo", json!({})).unwrap();
    h.run();
    live_click(&mut h, "harness.properties.color");
    live_click(&mut h, "harness.properties.color:GN");
    assert_eq!(wires(&mut h)[0]["color"], "GN");
    type_into(&mut h, "Length", "650");
    assert_eq!(wires(&mut h)[0]["length"]["nominal_um"], 650_000);
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert!(wires(&mut h)[0]["length"].is_null(), "one field is one undo step");
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!(wires(&mut h)[0]["color"], "BK");
    // A plug: its description, through the same command.
    h.run();
    assert!(handles(&mut h, "harness.properties.").contains(&"harness.properties.net".to_owned()));
    live_click(&mut h, &format!("browser:{view}:plug:X1"));
    let x1 = pane(&h)["selection"].clone();
    let plug = |h: &mut Harness<'_, PcbApp>| inspected(h)["plugs"].as_array().unwrap().iter().find(|plug| plug["id"] == x1).cloned().unwrap();
    type_into(&mut h, "Description", "Main plug");
    assert_eq!(plug(&mut h)["item"]["description"], "Main plug");
    // A bad value is refused and the field falls back.
    type_into(&mut h, "Designator", "T1");
    assert_eq!(plug(&mut h)["designator"], "X1");
    assert!(h.state().message.as_deref().is_some_and(|message| message.contains("harness.designator_in_use")), "{:?}", h.state().message);
}

#[test]
fn bottom_bar_zooms_and_fits_like_the_schematic() {
    let mut h = one_wire();
    let view = h.state().views.active.id().0;
    assert_eq!(
        handles(&mut h, "canvas_navigation:"),
        ["zoom_out", "zoom_in", "fit", "zoom_selection"].map(|slot| format!("canvas_navigation:{view}:{slot}"))
    );
    assert_eq!(pane(&h)["camera"]["zoom"], 1.0);
    let before = rect_of(&mut h, "harness.canvas.card.X1");
    live_click(&mut h, &format!("canvas_navigation:{view}:zoom_in"));
    assert_eq!(pane(&h)["camera"]["zoom"], 1.25);
    let zoomed = rect_of(&mut h, "harness.canvas.card.X1");
    assert!((zoomed.width() / before.width() - 1.25).abs() < 0.02, "{before:?} -> {zoomed:?}");
    // A zoomed canvas still takes its clicks where it is drawn.
    live_click(&mut h, "harness.canvas.card.T1");
    let plugs = inspected(&mut h)["plugs"].clone();
    let t1 = plugs.as_array().unwrap().iter().find(|plug| plug["designator"] == "T1").unwrap();
    assert_eq!(pane(&h)["selection"], t1["id"]);
    live_click(&mut h, &format!("canvas_navigation:{view}:zoom_out"));
    live_click(&mut h, &format!("canvas_navigation:{view}:zoom_out"));
    assert_eq!(pane(&h)["camera"]["zoom"], 0.8);
    live_click(&mut h, &format!("canvas_navigation:{view}:fit"));
    assert_eq!(pane(&h)["camera"], json!({"zoom":1.0,"pan":[0.0,0.0]}));
    assert_eq!(rect_of(&mut h, "harness.canvas.card.X1"), before);
    // The same through the window commands MCP callers use.
    command(&mut h, "view.zoom", json!({"view":view,"zoom_percent":200})).unwrap();
    h.run();
    assert_eq!(pane(&h)["camera"]["zoom"], 2.0);
    command(&mut h, "view.fit", json!({"view":view})).unwrap();
    h.run();
    assert_eq!(pane(&h)["camera"]["zoom"], 1.0);
}

#[test]
fn grid_draws_dots_lines_or_nothing_and_snaps_new_nodes() {
    let mut h = two_nodes();
    let preferences = |h: &mut Harness<'_, PcbApp>| crate::window_commands::inspect_editor(h.state())["preferences"].clone();
    let shown = preferences(&mut h);
    assert_eq!(
        (&shown["harness_grid_visible"], &shown["harness_grid_style"], &shown["harness_grid_nm"], &shown["harness_grid_snap"]),
        (&json!(true), &json!("dots"), &json!(5_000_000), &json!(true)),
        "{shown}"
    );
    // Dots are filled circles on the canvas; lines are segments across it; off paints neither.
    let canvas = rect_of(&mut h, "harness.canvas.view");
    let dots = |h: &Harness<'_, PcbApp>| circles_in(h, canvas).len();
    let spans =
        |h: &Harness<'_, PcbApp>| layout_lines(h).iter().filter(|(points, _)| (points[0].y - points[1].y).abs() >= canvas.height() - 1.0).count();
    assert!(dots(&h) > 50 && spans(&h) == 0, "dots {} lines {}", dots(&h), spans(&h));
    command(&mut h, "app.set_preferences", json!({"harness_grid_style":"lines"})).unwrap();
    h.run();
    assert!(spans(&h) > 5, "lines {}", spans(&h));
    live_click(&mut h, "tab:View");
    live_click(&mut h, "toolbar:Display:Grid");
    assert_eq!(preferences(&mut h)["harness_grid_visible"], false);
    assert_eq!(spans(&h), 0);
    live_click(&mut h, "toolbar:Display:Grid");
    // A node placed off the grid lands on it; with snap off it stays where it was put.
    live_click(&mut h, "tab:Layout");
    live_click(&mut h, "toolbar:Topology:Node");
    let at = rect_of(&mut h, "harness.canvas.view").center() + egui::vec2(13.0, 41.0);
    command(&mut h, "ui.click", json!({"window":0,"target":{"x":at.x,"y":at.y}})).unwrap();
    pump(&mut h);
    let nodes = inspected(&mut h)["nodes"].as_array().cloned().unwrap();
    assert_eq!(nodes.len(), 3, "{nodes:?}");
    let position = &nodes[2]["position"];
    assert!(position[0].as_i64().unwrap() % 5_000 == 0 && position[1].as_i64().unwrap() % 5_000 == 0, "snapped to 5 mm: {position}");
    let view = h.state().views.active.id().0;
    command(&mut h, "view.set_grid", json!({"view":view,"spacing_nm":2_500_000,"snap":false})).unwrap();
    assert_eq!((&preferences(&mut h)["harness_grid_nm"], &preferences(&mut h)["harness_grid_snap"]), (&json!(2_500_000), &json!(false)));
}

/// The texture each ribbon tool under `prefix` paints its icon with, by handle.
fn tool_textures(h: &mut Harness<'_, PcbApp>, prefix: &str) -> Vec<(String, Vec<egui::TextureId>)> {
    handles(h, prefix)
        .into_iter()
        .map(|name| {
            let rect = rect_of(h, &name);
            let textures = h
                .output()
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Rect(shape) if rect.contains_rect(shape.rect) => Some(shape.fill_texture_id()),
                    egui::Shape::Mesh(mesh) if rect.contains_rect(mesh.calc_bounds()) => Some(mesh.texture_id),
                    _ => None,
                })
                .filter(|texture| *texture != egui::TextureId::default())
                .collect();
            (name, textures)
        })
        .collect()
}

#[test]
fn every_harness_ribbon_tool_paints_its_own_icon() {
    let mut h = one_wire();
    h.set_size(egui::vec2(1700.0, 800.0));
    h.run();
    let mut tools: Vec<(String, Vec<egui::TextureId>)> = Vec::new();
    for tab in ["Capture", "Layout", "Analyze", "Outputs", "Import", "View"] {
        live_click(&mut h, &format!("tab:{tab}"));
        h.run();
        // The pointer tools and the window tools draw the masters every workspace shares.
        let shared =
            ["Connect:Select", "Connect:Delete", "toolbar:Layout:", "toolbar:Display:", "toolbar:Panels:", "toolbar:search", "toolbar:workspace"];
        tools.extend(
            tool_textures(&mut h, "toolbar:")
                .into_iter()
                .filter(|(name, _)| !name.ends_with(":menu") && !shared.iter().any(|part| name.contains(part))),
        );
    }
    assert!(tools.len() >= 36, "{} harness tools: {tools:?}", tools.len());
    // Each tool paints a picture that no other tool paints.
    for (name, textures) in &tools {
        let own = textures.iter().any(|texture| tools.iter().filter(|(_, others)| others.contains(texture)).count() == 1);
        assert!(own, "{name} has no icon of its own: {textures:?}");
    }
}

/// The open paths painted with a stroke of `width` and `color`, as their points.
fn open_paths(h: &Harness<'_, PcbApp>, width: f32, color: egui::Color32) -> Vec<Vec<egui::Pos2>> {
    h.output()
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Path(path)
                if !path.closed
                    && (path.stroke.width - width).abs() < 0.01
                    && matches!(path.stroke.color, egui::epaint::ColorMode::Solid(solid) if solid == color) =>
            {
                Some(path.points.clone())
            }
            _ => None,
        })
        .collect()
}

/// The piece of `line` nearest to `point`: the distance to it and its unit direction.
fn nearest_piece(line: &[egui::Pos2], point: egui::Pos2) -> (f32, egui::Vec2) {
    line.windows(2)
        .map(|pair| {
            let step = pair[1] - pair[0];
            let along = if step.length_sq() > 0.0 { ((point - pair[0]).dot(step) / step.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
            ((pair[0] + step * along).distance(point), step.normalized())
        })
        .fold((f32::INFINITY, egui::Vec2::ZERO), |best, next| if next.0 < best.0 { next } else { best })
}

/// `Cable A` on the Capture tab: X1 (8 cavities) on the left, X2 (16 cavities) on the right, W1
/// X1:1-X2:15 red and W2 X1:2-X2:16 blue, so both wires run down at an angle between the cards.
fn angled_wires() -> Harness<'static, PcbApp> {
    let mut h = project();
    h.set_size(egui::vec2(1400.0, 1000.0));
    enter(&mut h);
    let revision = h.state().session.revision();
    command(&mut h, "harness.create", json!({"name":"Cable A","expected_revision":revision})).unwrap();
    for cavities in [8, 16] {
        harness_edit(&mut h, "harness.add_plug", json!({"kind":"connector","cavities":cavities}));
    }
    for (from, to, color) in [("X1:1", "X2:15", "RD"), ("X1:2", "X2:16", "BU")] {
        harness_edit(&mut h, "harness.add_wire", json!({"from":from,"to":to,"gauge":20,"color":color}));
    }
    h.run();
    h
}

/// The red and the blue wire of `angled_wires`, as painted.
fn red_and_blue(h: &Harness<'_, PcbApp>) -> Vec<Vec<egui::Pos2>> {
    let color = crate::harness_workspace::canvas::wire_color;
    ["RD", "BU"].iter().map(|code| open_paths(h, 3.5, color(code)).into_iter().next().unwrap_or_else(|| panic!("no {code} wire"))).collect()
}

/// Check the twist glyph of the one pair: its two waves run along both wires where it sits and
/// reach across to each. Returns the angle of the wires there, in degrees from the horizontal.
#[track_caller]
fn twist_angle(h: &Harness<'_, PcbApp>) -> f32 {
    let accent = pcbcraft_chrome::Tokens::get().accent;
    let waves: Vec<Vec<egui::Pos2>> = open_paths(h, 2.0, accent).into_iter().filter(|points| points.len() == 49).collect();
    assert_eq!(waves.len(), 2, "the twist glyph is two crossing waves");
    let (first, last) = (waves[0][0], waves[0][48]);
    let (center, chord) = (first + (last - first) / 2.0, (last - first).normalized());
    // How far the waves swing to each side of their own axis.
    let reach = waves.iter().flatten().map(|point| ((*point - center).dot(chord.rot90())).abs()).fold(0.0, f32::max);
    let wires = red_and_blue(h);
    for wire in &wires {
        let (away, along) = nearest_piece(wire, center);
        let turned = (chord.x * along.y - chord.y * along.x).abs();
        assert!(turned < 0.09, "the glyph runs along the wire: glyph {chord:?}, wire {along:?}");
        assert!(reach + 1.0 >= away, "the glyph spans the wire: it swings {reach} and the wire is {away} away");
    }
    let along = nearest_piece(&wires[0], center).1;
    along.y.abs().atan2(along.x.abs()).to_degrees()
}

#[test]
fn twist_glyph_follows_the_pair_at_an_angle() {
    let mut h = angled_wires();
    harness_edit(&mut h, "harness.group", json!({"kind":"pair","members":["W1","W2"]}));
    h.run();
    let angle = twist_angle(&h);
    assert!(angle > 20.0, "the curved wires run at an angle where the glyph sits: {angle}");
    // Bend points put both wires on one straight run at 30 degrees, W2 14 points beside W1.
    let (sin, cos) = 30f32.to_radians().sin_cos();
    for (wire, beside) in [("W1", 0.0), ("W2", 14.0)] {
        let start = egui::vec2(200.0 - sin * beside, 40.0 + cos * beside);
        let points: Vec<[i64; 2]> =
            [0.0, 700.0].iter().map(|along| [((start.x + cos * along) * 1000.0) as i64, ((start.y + sin * along) * 1000.0) as i64]).collect();
        harness_edit(&mut h, "harness.set_waypoints", json!({"item":wire,"points":points}));
    }
    h.run();
    let angle = twist_angle(&h);
    assert!((angle - 30.0).abs() < 2.0, "two wires at 30 degrees: the glyph lies along them, at {angle}");
}

#[test]
fn cable_and_shield_bands_run_along_their_wires() {
    let mut h = angled_wires();
    harness_edit(&mut h, "harness.group", json!({"kind":"cable","members":["W1","W2"]}));
    harness_edit(&mut h, "harness.group", json!({"kind":"shield","members":["W1","W2"]}));
    h.run();
    // The band view of a cable: its cores stay on their own curves.
    live_click(&mut h, "harness.view.cables");
    let t = pcbcraft_chrome::Tokens::get();
    let wires = red_and_blue(&h);
    let clear = |point: egui::Pos2| wires.iter().map(|wire| nearest_piece(wire, point).0).fold(f32::INFINITY, f32::min);
    // The jacket band: two edges of nine points, each 5 points clear of the wires, measured across them.
    let edges: Vec<Vec<egui::Pos2>> = open_paths(&h, 1.5, t.text_dim).into_iter().filter(|points| points.len() == 9).collect();
    assert_eq!(edges.len(), 2, "the cable band has two edges");
    for point in edges.iter().flatten() {
        assert!((4.5..=6.0).contains(&clear(*point)), "a jacket edge point is {} from the nearest wire, not 5", clear(*point));
    }
    // The shield band: dashes 9 points clear of the wires.
    let dashes: Vec<egui::Pos2> =
        layout_lines(&h).into_iter().filter(|(_, stroke)| stroke.color == t.accent && stroke.width == 1.5).flat_map(|(points, _)| points).collect();
    assert!(dashes.len() >= 12, "the shield band is dashed: {} dash ends", dashes.len());
    let off = dashes.iter().filter(|point| !(8.5..=24.0).contains(&clear(**point))).count();
    assert!(off <= dashes.len() / 6, "the shield dashes run 9 points beside the wires: {off} of {} do not", dashes.len());
}

/// `Cable A` on the Capture tab as in the report: X1 (8 cavities), X2 (4 cavities) and four
/// wires X1:5..8 to X2:1..4 in red, black, yellow and green.
fn four_wires() -> Harness<'static, PcbApp> {
    let mut h = project();
    h.set_size(egui::vec2(1400.0, 1000.0));
    enter(&mut h);
    let revision = h.state().session.revision();
    command(&mut h, "harness.create", json!({"name":"Cable A","expected_revision":revision})).unwrap();
    for cavities in [8, 4] {
        harness_edit(&mut h, "harness.add_plug", json!({"kind":"connector","cavities":cavities}));
    }
    for (index, color) in ["RD", "BK", "YE", "GN"].into_iter().enumerate() {
        harness_edit(
            &mut h,
            "harness.add_wire",
            json!({"from":format!("X1:{}", index + 5),"to":format!("X2:{}", index + 1),"gauge":20,"color":color}),
        );
    }
    h.run();
    h
}

#[test]
fn cable_draws_as_one_jacket_with_cores_fanning_out_at_the_plugs() {
    let mut h = four_wires();
    harness_edit(&mut h, "harness.group", json!({"kind":"cable","members":["W1","W2","W3","W4"]}));
    h.run();
    let color = crate::harness_workspace::canvas::wire_color;
    // The cores as drawn; a selected cable lights them, which draws them wider.
    let cores = |h: &Harness<'_, PcbApp>, width: f32| -> Vec<Vec<egui::Pos2>> {
        ["RD", "BK", "YE", "GN"]
            .iter()
            .map(|code| open_paths(h, width, color(code)).into_iter().next().unwrap_or_else(|| panic!("no {code} core")))
            .collect()
    };
    // How far apart the cores are at `at` of the way along.
    let spread = |cores: &[Vec<egui::Pos2>], at: f32| {
        let points: Vec<egui::Pos2> = cores.iter().map(|core| core[((core.len() - 1) as f32 * at).round() as usize]).collect();
        points.iter().flat_map(|a| points.iter().map(move |b| a.distance(*b))).fold(0.0, f32::max)
    };
    let jackets =
        |h: &Harness<'_, PcbApp>| open_paths(h, pcbcraft_chrome::theme::harness::JACKET_WIDTH, pcbcraft_chrome::theme::harness::CABLE).len();
    let drawn = cores(&h, 3.5);
    assert!(spread(&drawn, 0.5) < 1.0, "the cores run as one line in the middle: {} apart", spread(&drawn, 0.5));
    assert!(spread(&drawn, 0.0) > 40.0 && spread(&drawn, 1.0) > 40.0, "the cores fan out to their cavities at both plugs");
    assert_eq!(jackets(&h), 1, "one jacket line over the cable");
    // The jacket picks the cable.
    live_click(&mut h, "harness.canvas.group.C1");
    assert_eq!(pane(&h)["selection"], inspected(&mut h)["groups"][0]["id"]);
    // View > Cables off: every core on its own curve, under the band.
    assert_eq!(pane(&h)["view"]["cables"], true);
    live_click(&mut h, "harness.view.cables");
    assert_eq!(pane(&h)["view"]["cables"], false);
    assert!(spread(&cores(&h, 6.0), 0.5) > 40.0, "with Cables off the cores stay apart");
    assert_eq!(jackets(&h), 0);
}

/// A pair inside a cable: the cable's name, the pair's name and the twist mark keep clear of
/// each other, and a core's label stays off the jacket, drawn as one jacket and as a band.
#[test]
fn cable_and_pair_marks_keep_clear_of_each_other() {
    let mut h = four_wires();
    harness_edit(&mut h, "harness.group", json!({"kind":"cable","members":["W1","W2","W3","W4"]}));
    harness_edit(&mut h, "harness.group", json!({"kind":"pair","members":["W1","W2"]}));
    h.run();
    let jacket = open_paths(&h, pcbcraft_chrome::theme::harness::JACKET_WIDTH, pcbcraft_chrome::theme::harness::CABLE).remove(0);
    for wire in ["W1", "W2", "W3", "W4"] {
        let label = rect_of(&mut h, &format!("harness.canvas.wire.{wire}"));
        let (gap, _) = nearest_piece(&jacket, label.center());
        assert!(gap > label.height(), "{wire}'s label sits on the jacket ({gap} px from its middle)");
    }
    for cables in [true, false] {
        assert_eq!(pane(&h)["view"]["cables"], cables);
        let (cable, pair) = (rect_of(&mut h, "harness.canvas.group.C1"), rect_of(&mut h, "harness.canvas.group.P1"));
        assert!(!cable.intersects(pair), "C1 {cable:?} overlaps P1 {pair:?} (cables {cables})");
        live_click(&mut h, "harness.view.cables");
    }
}

/// How many nodes and segments `Cable A` has, and whether every wire is routed.
fn laid_out(h: &mut Harness<'_, PcbApp>) -> (usize, usize, bool) {
    let shown = inspected(h);
    let count = |name: &str| shown[name].as_array().map_or(0, Vec::len);
    let routed = shown["wires"].as_array().unwrap().iter().all(|wire| wire["path"].as_array().is_some_and(|path| !path.is_empty()));
    (count("nodes"), count("segments"), routed)
}

#[test]
fn layout_opens_laid_out_from_the_wiring_and_auto_layout_is_one_undo_step() {
    let mut h = four_wires();
    assert_eq!(laid_out(&mut h), (0, 0, false));
    // The first time the Layout view opens on an empty layout it is built from the wiring.
    live_click(&mut h, "tab:Layout");
    h.run();
    assert_eq!(laid_out(&mut h), (2, 1, true), "a node per plug, a segment per connected pair, the wires routed");
    assert_eq!(handles(&mut h, "harness.layout.node.").len(), 2);
    command(&mut h, "edit.undo", json!({})).unwrap();
    h.run();
    h.run();
    assert_eq!(laid_out(&mut h), (0, 0, false), "one undo step, and the view does not build it again");
    // The plugs with no node show as chips, so the layout can be built by hand too.
    assert_eq!(handles(&mut h, "harness.layout.unplaced."), ["harness.layout.unplaced.X1", "harness.layout.unplaced.X2"]);
    live_click(&mut h, "toolbar:Topology:Auto layout");
    assert_eq!(laid_out(&mut h), (2, 1, true));
    assert!(handles(&mut h, "harness.layout.unplaced.").is_empty());
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!(laid_out(&mut h), (0, 0, false), "the button is one undo step");
}

#[test]
fn layout_connector_pictures_follow_placed_and_unplaced_plugs() {
    let mut h = four_wires();
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGOQqFoGAAHmATkwK1Q4AAAAAElFTkSuQmCC";
    harness_edit(&mut h, "harness.set_item", json!({"item":"X1","fields":{"photo":png}}));
    h.run();
    live_click(&mut h, "tab:Layout");
    h.run();
    assert!(handles(&mut h, "harness.layout.face.").is_empty());
    live_click(&mut h, "harness.view.photos");
    assert!(handles(&mut h, "harness.layout.face.X1.photo").contains(&"harness.layout.face.X1.photo".to_owned()));
    assert!(handles(&mut h, "harness.layout.face.X2.missing_photo").contains(&"harness.layout.face.X2.missing_photo".to_owned()));
    assert!(handles(&mut h, "harness.layout.face.X1.1").is_empty(), "photo mode does not invent pin positions on a photograph");
    live_click(&mut h, "harness.view.pictures");
    let photo = rect_of(&mut h, "harness.layout.face.X1.photo");
    let first_pin = rect_of(&mut h, "harness.layout.face.X1.1");
    assert!(!photo.intersects(first_pin), "the actual photo sits beside its pin diagram");
    live_click(&mut h, "harness.layout.face.X1.5");
    assert_eq!(pane(&h)["selection"], wires(&mut h)[0]["id"], "X1:5 selects its wire");
    live_click(&mut h, "harness.view.photos");
    let pin_names = |h: &mut Harness<'_, PcbApp>| {
        let mut names = handles(h, "harness.layout.face.");
        names.sort();
        names
    };
    let pins = pin_names(&mut h);
    assert_eq!(pins.len(), 12, "all eight X1 pins and all four X2 pins: {pins:?}");
    let pin = rect_of(&mut h, "harness.layout.face.X1.1");
    let node = rect_of(&mut h, "harness.layout.node.N1");
    assert!(!pin.intersects(node), "dragging the endpoint must stay possible");
    // Undo the automatic layout. The connector diagrams move to the unplaced chips.
    command(&mut h, "edit.undo", json!({})).unwrap();
    h.run();
    assert_eq!(laid_out(&mut h).0, 0);
    assert_eq!(pin_names(&mut h), pins);
    live_click(&mut h, "toolbar:Topology:Node");
    live_click(&mut h, "harness.layout.unplaced.X1");
    assert_eq!(laid_out(&mut h).0, 1, "an unplaced chip must still place its node");
    assert_eq!(pin_names(&mut h), pins);
    live_click(&mut h, "harness.view.pictures");
    assert!(handles(&mut h, "harness.layout.face.").is_empty());
}

#[test]
fn node_tool_drops_a_node_on_an_unplaced_plug() {
    let mut h = four_wires();
    live_click(&mut h, "tab:Layout");
    h.run();
    command(&mut h, "edit.undo", json!({})).unwrap();
    h.run();
    live_click(&mut h, "toolbar:Topology:Node");
    live_click(&mut h, "harness.layout.unplaced.X2");
    let shown = inspected(&mut h);
    let x2 = shown["plugs"].as_array().unwrap().iter().find(|plug| plug["designator"] == "X2").unwrap()["id"].clone();
    assert_eq!(shown["nodes"].as_array().map(Vec::len), Some(1), "{shown}");
    assert_eq!(shown["nodes"][0]["at"], json!({"plug": x2}), "the node sits at the plug");
    assert_eq!(handles(&mut h, "harness.layout.unplaced."), ["harness.layout.unplaced.X1"]);
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!(laid_out(&mut h).0, 0, "one node is one undo step");
}

#[test]
fn color_cell_is_red_for_an_unknown_color_code() {
    let mut h = one_wire();
    let red = |h: &mut Harness<'_, PcbApp>| {
        let (cell, error) = (rect_of(h, "harness.table.color.W1"), pcbcraft_chrome::Tokens::get().error);
        h.output().shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Rect(rect) if rect.stroke.color == error && cell.expand(4.0).contains_rect(rect.rect) && rect.rect.width() > cell.width() * 0.8)
        })
    };
    assert!(!red(&mut h), "BK is a colour code");
    harness_edit(&mut h, "harness.set_item", json!({"item":"W1","fields":{"color":"BLE"}}));
    h.run();
    assert!(red(&mut h), "BLE is no colour code: its cell is outlined in the error colour");
}

#[test]
fn right_click_on_a_wire_opens_the_schematic_style_menu() {
    let mut h = one_wire();
    harness_edit(&mut h, "harness.add_wire", json!({"from":"X1:7","to":"open","gauge":20,"color":"RD"}));
    h.run();
    let view = h.state().views.active.id().0;
    open_menu(&mut h, "harness.canvas.wire.W1");
    let scope = format!("canvas_menu:{view}:harness:wire:W1:");
    let rows: Vec<String> = handles(&mut h, &scope).iter().filter_map(|name| name.strip_prefix(&scope)).map(str::to_owned).collect();
    assert_eq!(
        rows,
        [
            "Properties",
            "Edit spec",
            "Rename",
            "Set length/tolerance",
            "Twist with...",
            "Add to cable",
            "Add shield",
            "Split with splice",
            "Reroute",
            "Highlight net",
            "Select connected",
            "Copy",
            "Delete"
        ]
    );
    // Every row carries its icon, as the rows of the Schematic canvas menu do.
    for (name, textures) in tool_textures(&mut h, &scope) {
        assert!(!textures.is_empty(), "{name} has no icon");
    }
    // A row runs its harness command as one undo step.
    live_click(&mut h, &format!("{scope}Split with splice"));
    assert_eq!(inspected(&mut h)["splices"][0]["designator"], "S1");
    assert_eq!(wires(&mut h).len(), 3);
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert!(inspected(&mut h).get("splices").is_none(), "one split is one undo step");
    // Rename opens the Properties card on the wire's designator.
    open_menu(&mut h, "harness.canvas.wire.W1");
    live_click(&mut h, &format!("{scope}Rename"));
    h.run();
    assert_eq!(pane(&h)["selection"], wires(&mut h)[0]["id"]);
    assert!(handles(&mut h, "harness.properties.").contains(&"harness.properties.designator".to_owned()), "the Properties card is open");
}

#[test]
fn plug_splice_cable_segment_node_and_clip_menus_use_the_shared_menu() {
    let mut h = lookalike_layout();
    let view = h.state().views.active.id().0;
    let rows = |h: &mut Harness<'_, PcbApp>, item: &str| -> Vec<String> {
        let scope = format!("canvas_menu:{view}:harness:{item}:");
        handles(h, &scope).iter().filter_map(|name| name.strip_prefix(&scope)).map(str::to_owned).collect()
    };
    // Layout: a node, a segment and a clip.
    harness_edit(
        &mut h,
        "harness.dress",
        json!({"segment":"N2-N4","clip":{"part":{"library":"harness-basics","id":"clip-fir-tree-8-12","revision":1},"at_um":2_000_000}}),
    );
    h.run();
    open_menu(&mut h, "harness.layout.node.N2");
    assert_eq!(rows(&mut h, "node:N2"), ["Properties", "Rename", "Delete"]);
    command(&mut h, "ui.key", json!({"window":0,"key":"Escape"})).unwrap();
    pump(&mut h);
    open_menu(&mut h, "harness.layout.clip.K1");
    assert_eq!(rows(&mut h, "clip:K1"), ["Properties", "Rename", "Delete"]);
    command(&mut h, "ui.key", json!({"window":0,"key":"Escape"})).unwrap();
    pump(&mut h);
    let ((x1, y1), (x2, y2)) = (center(&mut h, "harness.layout.node.N2"), center(&mut h, "harness.layout.node.N4"));
    command(&mut h, "ui.click", json!({"window":0,"button":"right","target":{"x":x1 + (x2 - x1) * 0.5,"y":y1 + (y2 - y1) * 0.5}})).unwrap();
    pump(&mut h);
    assert_eq!(
        rows(&mut h, "segment:N2-N4"),
        ["Properties", "Set length/tolerance", "Split here", "Add bend point", "Tidy", "Fit to length", "Delete"]
    );
    command(&mut h, "ui.key", json!({"window":0,"key":"Escape"})).unwrap();
    pump(&mut h);
    // Capture: a plug, a cavity, a splice and a cable.
    live_click(&mut h, "tab:Capture");
    harness_edit(&mut h, "harness.group", json!({"kind":"cable","members":["W1","W2"]}));
    harness_edit(&mut h, "harness.add_wire", json!({"from":"X1:8","to":"open","gauge":20}));
    harness_edit(&mut h, "harness.add_wire", json!({"from":"X2:8","to":"open","gauge":20}));
    harness_edit(&mut h, "harness.add_splice", json!({"wires":["W8","W9"]}));
    h.run();
    open_menu(&mut h, "harness.canvas.card.X1");
    let plug = rows(&mut h, "plug:X1");
    assert_eq!(plug[..6], ["Properties", "Rename", "Rotate", "Wider", "Narrower", "Add shell"], "{plug:?}");
    assert_eq!(plug.last().map(String::as_str), Some("Delete"));
    command(&mut h, "ui.key", json!({"window":0,"key":"Escape"})).unwrap();
    pump(&mut h);
    open_menu(&mut h, "harness.canvas.cavity.X1.3");
    assert_eq!(rows(&mut h, "cavity:X1.3"), ["Not connected", "Plug cavity"]);
    command(&mut h, "ui.key", json!({"window":0,"key":"Escape"})).unwrap();
    pump(&mut h);
    open_menu(&mut h, "harness.canvas.splice.S1");
    assert_eq!(rows(&mut h, "splice:S1"), ["Properties", "Rename", "Select connected", "Delete"]);
    command(&mut h, "ui.key", json!({"window":0,"key":"Escape"})).unwrap();
    pump(&mut h);
    open_menu(&mut h, "harness.canvas.group.C1");
    assert_eq!(rows(&mut h, "group:C1"), ["Properties", "Rename", "Select wires", "Ungroup"]);
    live_click(&mut h, &format!("canvas_menu:{view}:harness:group:C1:Ungroup"));
    assert!(inspected(&mut h).get("groups").is_none(), "Ungroup deletes the cable and keeps its wires");
    assert_eq!(wires(&mut h).len(), 9);
}

#[test]
fn wires_table_is_a_floating_card_that_docks_and_folds() {
    let mut h = lookalike_layout();
    h.set_size(egui::vec2(1280.0, 800.0));
    h.run();
    let (canvas, card) = (rect_of(&mut h, "harness.canvas.view"), rect_of(&mut h, "panel:Wires:drag"));
    assert!(card.top() > canvas.center().y && card.right() < 1100.0, "the card floats at the bottom of the canvas: {card:?} in {canvas:?}");
    let view = h.state().views.active.id().0;
    let browser = rect_of(&mut h, &format!("browser:{view}:collapse"));
    assert!(card.left() > browser.right(), "the card stands clear of the Browser: {card:?}, Browser to {}", browser.right());
    assert!(!handles(&mut h, "harness.table.row.").is_empty());
    live_click(&mut h, "panel:Wires:collapse");
    h.run();
    assert!(handles(&mut h, "harness.table.row.").is_empty(), "the rows are folded away");
    assert_eq!(pane(&h)["table_collapsed"], true);
    live_click(&mut h, "panel:Wires:collapse");
    h.run();
    assert!(!handles(&mut h, "harness.table.row.").is_empty());
    live_click(&mut h, "panel:Wires:position");
    live_click(&mut h, "panel:Wires:position:right");
    h.run();
    let docked = rect_of(&mut h, "panel:Wires:drag");
    assert!(docked.right() > 1280.0 - 90.0 && docked.top() < canvas.center().y, "the card docks at the right edge: {docked:?}");
    assert!(!handles(&mut h, "harness.table.row.").is_empty());
}

/// A hard-coded font size or colour in `crates/app/src/harness_workspace`: the Harness workspace
/// takes both from the shared theme (`pcbcraft_chrome::Tokens` and `pcbcraft_chrome::theme::harness`),
/// as the Schematic does. A colour made from values (`Color32::from_rgb(r, g, b)`) is fine.
#[test]
fn harness_workspace_takes_fonts_and_colors_from_the_shared_theme() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/harness_workspace");
    let digit_after = |line: &str, call: &str| {
        line.match_indices(call).any(|(at, _)| line[at + call.len()..].trim_start().starts_with(|next: char| next.is_ascii_digit()))
    };
    let mut found = Vec::new();
    let mut files = 0;
    for entry in std::fs::read_dir(&folder).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|extension| extension != "rs") {
            continue;
        }
        files += 1;
        for (number, line) in std::fs::read_to_string(&path).unwrap().lines().enumerate() {
            let code = line.split("//").next().unwrap_or_default();
            let font = ["FontId::proportional(", "FontId::monospace(", "FontId::new(", ".size("].iter().any(|call| digit_after(code, call));
            let made = [
                "Color32::from_rgb(",
                "Color32::from_rgba_unmultiplied(",
                "Color32::from_rgba_premultiplied(",
                "Color32::from_gray(",
                "Color32::from_black_alpha(",
                "Color32::from_white_alpha(",
            ]
            .iter()
            .any(|call| digit_after(code, call));
            let named = code.match_indices("Color32::").any(|(at, _)| {
                let name: String = code[at + 9..].chars().take_while(|next| next.is_ascii_uppercase() || *next == '_').collect();
                name.len() > 1 && !["TRANSPARENT", "PLACEHOLDER"].contains(&name.as_str())
            });
            if font || made || named {
                found.push(format!("{}:{}: {}", path.file_name().unwrap().to_string_lossy(), number + 1, line.trim()));
            }
        }
    }
    assert!(files >= 10, "read {files} files of {}", folder.display());
    assert!(found.is_empty(), "hard-coded fonts or colours, use the shared theme:\n{}", found.join("\n"));
}

#[test]
fn browser_harness_menu_renames_deletes_and_opens_properties() {
    let mut h = one_wire();
    let view = h.state().views.active.id().0;
    let scope = format!("browser_menu:{view}:harness:Cable A:");
    open_menu(&mut h, &format!("browser:{view}:harness:Cable A"));
    let rows: Vec<String> = handles(&mut h, &scope).iter().filter_map(|name| name.strip_prefix(&scope)).map(str::to_owned).collect();
    assert_eq!(rows, ["Rename", "Properties", "Delete"]);
    live_click(&mut h, &format!("{scope}Rename"));
    h.run();
    assert!(handles(&mut h, "harness.properties.").contains(&"harness.properties.name".to_owned()), "Rename opens the card on the harness name");
    type_into(&mut h, "Name", "Cable B");
    let names = |h: &mut Harness<'_, PcbApp>| -> Vec<String> {
        let listed = command(h, LIST, json!({})).unwrap();
        listed["harnesses"].as_array().unwrap().iter().map(|harness| harness["name"].as_str().unwrap().to_owned()).collect()
    };
    assert_eq!(names(&mut h), ["Cable B"]);
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!(names(&mut h), ["Cable A"]);
    h.run();
    open_menu(&mut h, &format!("browser:{view}:harness:Cable A"));
    live_click(&mut h, &format!("{scope}Delete"));
    assert_eq!(harness_count(&mut h), 0, "Delete removes the harness");
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!(harness_count(&mut h), 1, "and one undo brings it back");
}

#[test]
fn view_toggles_are_icon_buttons_in_the_bottom_bar() {
    let mut h = two_wire_segment();
    let view = h.state().views.active.id().0;
    for wide in [false, true] {
        if wide {
            h.set_size(egui::vec2(2100.0, 950.0));
            h.run();
        }
        let zoom = rect_of(&mut h, &format!("canvas_navigation:{view}:zoom_in"));
        let names = handles(&mut h, "harness.view.");
        assert_eq!(names.len(), 10, "all toggles are visible in both widths");
        for name in names {
            let button = rect_of(&mut h, &name);
            if wide {
                assert!((button.center().y - zoom.center().y).abs() < 6.0, "{name} sits beside zoom");
            } else {
                assert!(button.bottom() <= zoom.top() && zoom.top() - button.bottom() < 20.0, "{name} sits just above zoom");
            }
            assert!(!button.intersects(zoom), "{name} leaves zoom usable");
            assert!(button.width() <= 32.0 && (button.width() - button.height()).abs() < 1.0, "{name} is an icon button: {button:?}");
        }
    }
    assert!(h.query_by_label("Show").is_none(), "the Show row is gone from the top bar");
    let icons = tool_textures(&mut h, "harness.view.");
    assert!(icons.len() == 10 && icons.iter().all(|(_, textures)| !textures.is_empty()), "each toggle paints an icon: {icons:?}");
}

#[test]
fn layout_node_and_clip_drag_move_them_and_the_label_tool_places_a_label() {
    let mut h = empty_segment();
    let node = |h: &mut Harness<'_, PcbApp>, index: usize| inspected(h)["nodes"][index]["position"].clone();
    // A node dragged to an empty place moves there.
    let (x, y) = center(&mut h, "harness.layout.node.N2");
    drag(&mut h, (x, y), (x - 40.0, y + 120.0), json!({}));
    let moved = node(&mut h, 1);
    assert!(moved[1].as_i64().unwrap() > 0 && moved != json!([1_000_000, 0]), "N2 moved down: {moved}");
    assert_eq!(inspected(&mut h)["segments"].as_array().map(Vec::len), Some(1), "a move adds no segment");
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!(node(&mut h, 1), json!([1_000_000, 0]), "one move is one undo step");
    h.run();
    // A clip dragged along its segment moves along it.
    harness_edit(
        &mut h,
        "harness.dress",
        json!({"segment":"N1-N2","clip":{"part":{"library":"harness-basics","id":"clip-fir-tree-8-12","revision":1},"at_um":200_000}}),
    );
    h.run();
    let (x, y) = center(&mut h, "harness.layout.clip.K1");
    let (far, _) = center(&mut h, "harness.layout.node.N2");
    drag(&mut h, (x, y), (x + (far - x) * 0.5, y), json!({}));
    let at = inspected(&mut h)["clips"][0]["at_um"].as_i64().unwrap();
    assert!(at > 400_000 && at < 900_000, "K1 moved along N1-N2: {at}");
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!(inspected(&mut h)["clips"][0]["at_um"], 200_000);
    h.run();
    // The Label tool places a label with no text typed first.
    live_click(&mut h, "toolbar:Dress:Label");
    assert!(!handles(&mut h, "harness.layout.label_text").is_empty());
    assert!(handles(&mut h, "harness.layout.segment_").is_empty());
    let ((x1, y1), (x2, _)) = (center(&mut h, "harness.layout.node.N1"), center(&mut h, "harness.layout.node.N2"));
    command(&mut h, "ui.click", json!({"window":0,"target":{"x":x1 + (x2 - x1) * 0.7,"y":y1}})).unwrap();
    pump(&mut h);
    let labels = inspected(&mut h)["labels"].clone();
    assert_eq!((labels.as_array().map(Vec::len), labels[0]["text"].as_str()), (Some(1), Some("Label")), "{labels}");
    assert!(handles(&mut h, "harness.layout.label.").len() == 1, "the label can be picked on the layout");
}

#[test]
fn shield_properties_set_drain_and_termination_and_the_menu_removes_it() {
    let mut h = two_open_wires();
    let view = h.state().views.active.id().0;
    harness_edit(&mut h, "harness.group", json!({"kind":"shield","members":["W1"]}));
    h.run();
    live_click(&mut h, "tab:View");
    live_click(&mut h, "toolbar:Panels:Properties");
    live_click(&mut h, "harness.canvas.group.SH1");
    let shield = |h: &mut Harness<'_, PcbApp>| inspected(h)["groups"][0]["kind"]["shield"].clone();
    live_click(&mut h, "harness.properties.drain");
    live_click(&mut h, "harness.properties.drain:W2");
    assert_eq!(shield(&mut h)["drain"], wires(&mut h)[1]["id"]);
    live_click(&mut h, "harness.properties.termination");
    live_click(&mut h, "harness.properties.termination:X1:8");
    assert_eq!(shield(&mut h)["termination"]["cavity"]["cavity"], "8");
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!(shield(&mut h)["termination"], "open", "one field is one undo step");
    h.run();
    open_menu(&mut h, "harness.canvas.group.SH1");
    live_click(&mut h, &format!("canvas_menu:{view}:harness:group:SH1:Remove shield"));
    assert!(inspected(&mut h).get("groups").is_none(), "Remove shield deletes the shield and keeps its wires");
    assert_eq!(wires(&mut h).len(), 2);
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!(inspected(&mut h)["groups"][0]["designator"], "SH1");
}

/// Click the handle `name` with Ctrl (Cmd on a Mac) held.
fn ctrl_click(h: &mut Harness<'_, PcbApp>, name: &str) {
    h.run();
    command(h, "ui.click", json!({"window":0,"target":{"handle":name},"modifiers":{"command":true}})).unwrap();
    pump(h);
}

#[test]
fn ctrl_click_on_the_canvas_adds_to_the_selection() {
    let mut h = two_open_wires();
    let ids: Vec<Value> = wires(&mut h).iter().map(|wire| wire["id"].clone()).collect();
    live_click(&mut h, "harness.canvas.wire.W1");
    ctrl_click(&mut h, "harness.canvas.wire.W2");
    assert_eq!((pane(&h)["selection"].clone(), pane(&h)["marked"].clone()), (ids[0].clone(), json!([ids[1]])));
    ctrl_click(&mut h, "harness.canvas.card.X1");
    assert_eq!(pane(&h)["marked"].as_array().map(Vec::len), Some(2), "a plug joins the selection");
    ctrl_click(&mut h, "harness.canvas.wire.W2");
    assert_eq!(pane(&h)["marked"].as_array().map(Vec::len), Some(1), "a second Ctrl click takes the wire out");
    // The table follows the canvas, and a plain click starts over.
    live_click(&mut h, "harness.canvas.wire.W2");
    assert_eq!((pane(&h)["selection"].clone(), pane(&h)["marked"].clone()), (ids[1].clone(), json!([])));
    // On the layout too: a node, then a second with Ctrl.
    harness_edit(&mut h, "harness.add_node", json!({"position":[0,0]}));
    harness_edit(&mut h, "harness.add_node", json!({"position":[500_000,0]}));
    h.run();
    live_click(&mut h, "tab:Layout");
    live_click(&mut h, "harness.layout.node.N1");
    ctrl_click(&mut h, "harness.layout.node.N2");
    assert_eq!(pane(&h)["marked"].as_array().map(Vec::len), Some(1), "Ctrl click adds a layout node");
}

#[test]
fn dragging_a_plug_and_a_splice_moves_them_in_one_undo_step() {
    let mut h = two_open_wires();
    harness_edit(&mut h, "harness.add_splice", json!({"wires":["W1","W2"]}));
    h.run();
    let plug =
        |h: &mut Harness<'_, PcbApp>| inspected(h)["plugs"].as_array().unwrap().iter().find(|plug| plug["designator"] == "T1").cloned().unwrap();
    assert!(plug(&mut h).get("position").is_none());
    let before = rect_of(&mut h, "harness.canvas.card.T1");
    let (x, y) = center(&mut h, "harness.canvas.card.T1");
    drag(&mut h, (x, y), (x - 150.0, y + 90.0), json!({}));
    assert!(plug(&mut h)["position"].is_array(), "the drop saves where T1 stands: {}", plug(&mut h));
    h.run();
    let after = rect_of(&mut h, "harness.canvas.card.T1");
    let moved = after.center() - before.center();
    assert!((moved.x + 150.0).abs() < 12.0 && (moved.y - 90.0).abs() < 12.0, "T1 moved with the pointer: {moved:?}");
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert!(plug(&mut h).get("position").is_none(), "one move is one undo step");
    h.run();
    let (x, y) = center(&mut h, "harness.canvas.splice.S1");
    drag(&mut h, (x, y), (x + 60.0, y + 80.0), json!({}));
    assert!(inspected(&mut h)["splices"][0]["position"].is_array(), "the drop saves where S1 stands");
    h.run();
    let (nx, ny) = center(&mut h, "harness.canvas.splice.S1");
    assert!((nx - x - 60.0).abs() < 12.0 && (ny - y - 80.0).abs() < 12.0, "S1 moved with the pointer");
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert!(inspected(&mut h)["splices"][0].get("position").is_none());
}

/// Whether the pane shows the layout canvas (else the wiring canvas).
fn on_layout(h: &mut Harness<'_, PcbApp>) -> bool {
    h.run();
    !handles(h, "harness.layout.canvas").is_empty()
}

#[test]
fn a_ribbon_tab_switch_keeps_the_page() {
    let mut h = two_nodes();
    live_click(&mut h, "tab:Capture");
    // Capture stays Capture on every other tab.
    for tab in ["Analyze", "Outputs", "Import", "View", "Analyze"] {
        live_click(&mut h, &format!("tab:{tab}"));
        assert!(!on_layout(&mut h), "{tab} left the Capture page");
    }
    // Fit shows the layout; going back to Capture and then to Analyze stays on Capture.
    live_click(&mut h, "toolbar:Fit:Fit");
    assert!(on_layout(&mut h), "Fit shows the bundles on the layout");
    live_click(&mut h, "tab:Capture");
    assert!(!on_layout(&mut h));
    live_click(&mut h, "tab:Analyze");
    assert!(!on_layout(&mut h), "Analyze jumped to the Layout page");
    // Layout stays Layout.
    live_click(&mut h, "tab:Layout");
    for tab in ["Analyze", "View", "Outputs", "Analyze"] {
        live_click(&mut h, &format!("tab:{tab}"));
        assert!(on_layout(&mut h), "{tab} left the Layout page");
    }
    assert_eq!(pane(&h)["page"], "layout");
}

/// The board pane's inspected pads as `reference:pad`, in order.
fn inspected_pads(h: &Harness<'_, PcbApp>, board: crate::ViewId) -> Vec<String> {
    let view = h.state().views.view(board).unwrap();
    crate::inspection_selection::labels(&h.state().session, &view.inspection)
}

/// J1 (nets A, B, GND, NC) mated by X1, with W1 X1:1-T1 and W2 X1:2-T2, beside a Board pane.
fn mated_lead() -> (Harness<'static, PcbApp>, crate::ViewId) {
    let (mut h, board) = board_beside_harness();
    harness_edit(&mut h, "harness.plug_from_board", json!({"footprint":"J1"}));
    harness_edit(&mut h, "harness.add_plug", json!({"kind":"terminal"}));
    harness_edit(&mut h, "harness.add_plug", json!({"kind":"terminal"}));
    harness_edit(&mut h, "harness.add_wire", json!({"from":"X1:1","to":"T1","gauge":20}));
    harness_edit(&mut h, "harness.add_wire", json!({"from":"X1:2","to":"T2","gauge":20}));
    h.run();
    (h, board)
}

#[test]
fn trace_from_a_wire_lights_only_the_pads_on_the_path_and_their_net() {
    let (mut h, board) = mated_lead();
    let revision = h.state().session.revision();
    live_click(&mut h, "tab:Analyze");
    live_click(&mut h, "toolbar:Check:Trace");
    live_click(&mut h, "harness.canvas.wire.W1");
    h.run();
    assert_eq!(pane(&h)["trace"], json!(["W1", "X1:1", "J1:1", "A", "T1:1"]));
    // The Board pane inspects pad 1 alone, as a pad click does: the footprint is not lit whole.
    assert_eq!(inspected_pads(&h, board), ["Pad J1.1"]);
    let whole = h.state().views.board_highlight_for(board, &h.state().session);
    assert!(whole.is_empty(), "whole footprints lit: {whole:?}");
    // The pad's net is highlighted by the shared net probe.
    let net = h.state().views.net_probe_for(board, &h.state().session).map(|probe| probe.name.clone());
    assert_eq!(net.as_deref(), Some("A"));
    assert_eq!(h.state().session.revision(), revision, "a trace only reads");
}

#[test]
fn trace_cross_probes_the_schematic_pins() {
    // A Schematic pane beside the Harness pane, with no Board pane open.
    let mut h = harness();
    h.state_mut().run("project.new", &json!({"create_board":true}));
    let ctx = h.ctx.clone();
    h.state_mut().live_control = Some(crate::live_control::LiveControl::start(&ctx).unwrap());
    h.state_mut().automation.observing = true;
    h.run();
    let edit = |h: &mut Harness<'_, PcbApp>, id: &str, mut params: Value| {
        params["expected_revision"] = json!(h.state().session.revision());
        command(h, id, params).unwrap();
    };
    edit(&mut h, "schematic.place_symbol", json!({"definition":"header-4","x_nm":0,"y_nm":0}));
    let symbol = h.state().session.project().unwrap().symbols()[0].id();
    let mapping = json!({"1":"1","2":"2","3":"3","4":"4"});
    edit(&mut h, "pcb.place_footprint", json!({"symbol":symbol,"definition":"header-1x04-254","mapping":mapping,"x_nm":0,"y_nm":0}));
    let pins: Vec<_> = ["A", "B", "GND", "NC"].iter().enumerate().map(|(index, name)| json!({"pin":(index + 1).to_string(),"name":name})).collect();
    edit(&mut h, "schematic.label_pins", json!({"symbol":symbol,"pins":pins,"style":"local"}));
    h.run();
    let schematic = h.state().views.active.id();
    command(&mut h, "app.set_workspace", json!({"workspace":"harness","placement":"beside"})).unwrap();
    h.run();
    edit(&mut h, "harness.create", json!({"name":"Cable A"}));
    h.run();
    harness_edit(&mut h, "harness.plug_from_board", json!({"footprint":"J1"}));
    harness_edit(&mut h, "harness.add_plug", json!({"kind":"terminal"}));
    harness_edit(&mut h, "harness.add_wire", json!({"from":"X1:2","to":"T1","gauge":20}));
    h.run();
    live_click(&mut h, "tab:Analyze");
    live_click(&mut h, "toolbar:Check:Trace");
    live_click(&mut h, "harness.canvas.wire.W1");
    h.run();
    let view = h.state().views.view(schematic).unwrap();
    assert_eq!(crate::inspection_selection::labels(&h.state().session, &view.inspection), ["Pin J1.2"]);
}

#[test]
fn trace_works_from_the_layout_page() {
    let (mut h, board) = mated_lead();
    harness_edit(&mut h, "harness.auto_layout", json!({}));
    h.run();
    live_click(&mut h, "tab:Layout");
    live_click(&mut h, "tab:Analyze");
    live_click(&mut h, "toolbar:Check:Trace");
    assert!(on_layout(&mut h));
    // A click on the bundle of X1 and T2 traces the wire in it, W2.
    let shown = inspected(&mut h);
    let node_of = |plug: &str| {
        let id = shown["plugs"].as_array().unwrap().iter().find(|item| item["designator"] == plug).unwrap()["id"].clone();
        let node = shown["nodes"].as_array().unwrap().iter().find(|node| node["at"]["plug"] == id).unwrap();
        format!("harness.layout.node.{}", node["name"].as_str().unwrap())
    };
    let ((x1, y1), (x2, y2)) = (center(&mut h, &node_of("X1")), center(&mut h, &node_of("T2")));
    command(&mut h, "ui.click", json!({"window":0,"target":{"x":x1 + (x2 - x1) * 0.5,"y":y1 + (y2 - y1) * 0.5}})).unwrap();
    pump(&mut h);
    h.run();
    assert_eq!(pane(&h)["trace"], json!(["W2", "X1:2", "J1:2", "B", "T2:1"]));
    assert_eq!(inspected_pads(&h, board), ["Pad J1.2"]);
    let net = h.state().views.net_probe_for(board, &h.state().session).map(|probe| probe.name.clone());
    assert_eq!(net.as_deref(), Some("B"));
}

/// A board with the 4-pin header J1 and the 3-pin header J2, and `Cable A` with a 4-cavity plug X1.
fn two_headers() -> Harness<'static, PcbApp> {
    let mut h = harness();
    // Tall enough for the Properties card to show the pin map rows.
    h.set_size(egui::vec2(1400.0, 1100.0));
    h.state_mut().run("project.new", &json!({"create_board":true}));
    let ctx = h.ctx.clone();
    h.state_mut().live_control = Some(crate::live_control::LiveControl::start(&ctx).unwrap());
    h.state_mut().automation.observing = true;
    h.run();
    let edit = |h: &mut Harness<'_, PcbApp>, id: &str, mut params: Value| {
        params["expected_revision"] = json!(h.state().session.revision());
        command(h, id, params).unwrap();
    };
    edit(&mut h, "schematic.place_symbol", json!({"definition":"header-4","x_nm":0,"y_nm":0}));
    edit(&mut h, "schematic.place_symbol", json!({"definition":"header-3","x_nm":20_000_000,"y_nm":0}));
    let symbols: Vec<_> = h.state().session.project().unwrap().symbols().iter().map(|symbol| symbol.id()).collect();
    let four = json!({"1":"1","2":"2","3":"3","4":"4"});
    edit(&mut h, "pcb.place_footprint", json!({"symbol":symbols[0],"definition":"header-1x04-254","mapping":four,"x_nm":0,"y_nm":0}));
    let three = json!({"1":"1","2":"2","3":"3"});
    edit(&mut h, "pcb.place_footprint", json!({"symbol":symbols[1],"definition":"header-1x03-254","mapping":three,"x_nm":20_000_000,"y_nm":0}));
    let pins: Vec<_> = ["A", "B", "GND", "NC"].iter().enumerate().map(|(index, name)| json!({"pin":(index + 1).to_string(),"name":name})).collect();
    edit(&mut h, "schematic.label_pins", json!({"symbol":symbols[0],"pins":pins,"style":"local"}));
    enter(&mut h);
    edit(&mut h, "harness.create", json!({"name":"Cable A"}));
    h.run();
    harness_edit(&mut h, "harness.add_plug", json!({"kind":"connector","cavities":4}));
    h.run();
    h
}

/// The status bar message.
fn message(h: &Harness<'_, PcbApp>) -> String {
    h.state().message.clone().unwrap_or_default()
}

#[test]
fn plug_menu_mates_with_a_header_edits_the_pin_map_and_unmates() {
    let mut h = two_headers();
    let view = h.state().views.active.id().0;
    let scope = format!("canvas_menu:{view}:harness:plug:X1:");
    let mates = |h: &mut Harness<'_, PcbApp>| inspected(h)["plugs"][0]["mates"].clone();
    live_click(&mut h, "tab:View");
    live_click(&mut h, "toolbar:Panels:Properties");
    // The menu lists the board's connector footprints; a pick is one harness.mate, one undo step.
    open_menu(&mut h, "harness.canvas.card.X1");
    let rows = handles(&mut h, &scope);
    for row in ["Mate with header...", "Unmate"] {
        assert!(rows.contains(&format!("{scope}{row}")), "{row} missing from {rows:?}");
    }
    live_click(&mut h, &format!("{scope}Mate with header..."));
    live_click(&mut h, "harness.mate.header.J1");
    assert_eq!(mates(&mut h)["reference"], "J1");
    assert_eq!(mates(&mut h)["pin_map"], json!({"1":"1","2":"2","3":"3","4":"4"}), "the default map is 1:1");
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert!(mates(&mut h).is_null(), "one mate is one undo step");
    command(&mut h, "edit.redo", json!({})).unwrap();
    h.run();
    // The Properties card of the mated plug shows the header and one row per cavity: pad and net.
    live_click(&mut h, "harness.canvas.card.X1");
    h.run();
    let fields = handles(&mut h, "harness.properties.");
    for field in ["mate", "pin.1", "pin.2", "pin.3", "pin.4"] {
        assert!(fields.contains(&format!("harness.properties.{field}")), "{field} missing from {fields:?}");
    }
    live_click(&mut h, "harness.properties.pin.1");
    live_click(&mut h, "harness.properties.pin.1:3");
    assert_eq!(mates(&mut h)["pin_map"]["1"], "3");
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!(mates(&mut h)["pin_map"]["1"], "1", "one pad pick is one undo step");
    h.run();
    // Unmate clears the mate in one undo step.
    open_menu(&mut h, "harness.canvas.card.X1");
    live_click(&mut h, &format!("{scope}Unmate"));
    assert!(mates(&mut h).is_null());
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!(mates(&mut h)["reference"], "J1");
}

#[test]
fn a_refused_mate_reads_in_plain_words_and_the_pin_map_finishes_it() {
    let mut h = two_headers();
    let view = h.state().views.active.id().0;
    let scope = format!("canvas_menu:{view}:harness:plug:X1:");
    live_click(&mut h, "tab:View");
    live_click(&mut h, "toolbar:Panels:Properties");
    // X1 has 4 cavities and J2 has 3 pads: the mate is refused, in plain words.
    open_menu(&mut h, "harness.canvas.card.X1");
    live_click(&mut h, &format!("{scope}Mate with header..."));
    live_click(&mut h, "harness.mate.header.J2");
    h.run();
    let shown = message(&h);
    assert!(shown.starts_with("X1 has 4 cavities and J2 has 3 pads."), "{shown}");
    assert!(!shown.contains("harness.") && !shown.contains("pin_map"), "{shown}");
    assert!(inspected(&mut h)["plugs"][0]["mates"].is_null());
    // The pin map rows start 1:1 by position; Mate sends them as one undo step.
    live_click(&mut h, "harness.properties.pin.2");
    live_click(&mut h, "harness.properties.pin.2:none");
    live_click(&mut h, "harness.properties.pin.4");
    live_click(&mut h, "harness.properties.pin.4:2");
    live_click(&mut h, "harness.properties.mate_apply");
    let mates = inspected(&mut h)["plugs"][0]["mates"].clone();
    assert_eq!((mates["reference"].as_str(), &mates["pin_map"]), (Some("J2"), &json!({"1":"1","3":"3","4":"2"})));
    // The other two refusals read in plain words too.
    for (pin_map, said) in [(json!({"9":"1"}), "Plug X1 has no cavity 9."), (json!({"1":"7"}), "J2 has no pad 7.")] {
        let id = h.state().views.active.id();
        h.state_mut().harness_mate(id, "X1", "J2", pin_map);
        assert_eq!(message(&h), said);
    }
}

#[test]
fn browser_lists_inline_parts_with_their_value_and_the_canvas_menu() {
    let mut h = one_wire();
    let view = h.state().views.active.id().0;
    harness_edit(&mut h, "harness.add_inline", json!({"wire":"W1","kind":"resistor","value":"120R"}));
    harness_edit(&mut h, "harness.add_inline", json!({"wire":"W1","kind":"diode","value":"1N4148"}));
    h.run();
    let mut rows = handles(&mut h, &format!("browser:{view}:inline"));
    rows.sort();
    let expected = ["inline:D1", "inline:R1", "inlines", "inlines:fold"].map(|row| format!("browser:{view}:{row}"));
    assert_eq!(rows, expected);
    assert!(h.query_all_by_label("Resistor R1, 120R, on W1").next().is_some(), "the row names the designator, the value and the wire");
    // A row click selects the part on the canvas.
    live_click(&mut h, &format!("browser:{view}:inline:D1"));
    let inlines = inspected(&mut h)["inlines"].clone();
    let d1 = inlines.as_array().unwrap().iter().find(|inline| inline["designator"] == "D1").unwrap();
    assert_eq!(pane(&h)["selection"], d1["id"]);
    assert_eq!(row_selected(&h, "Diode D1, 1N4148, on W1"), Some(true));
    // A right click on the row and on the canvas symbol open the same menu.
    let scope = format!("canvas_menu:{view}:harness:inline:R1:");
    let names = |h: &mut Harness<'_, PcbApp>| -> Vec<String> {
        handles(h, &scope).iter().filter_map(|name| name.strip_prefix(&scope)).map(str::to_owned).collect()
    };
    open_menu(&mut h, "harness.canvas.inline.R1");
    let on_canvas = names(&mut h);
    assert_eq!(on_canvas, ["Properties", "Rename", "Select wire", "Delete"]);
    h.key_press(egui::Key::Escape);
    h.run();
    open_menu(&mut h, &format!("browser:{view}:inline:R1"));
    assert_eq!(names(&mut h), on_canvas);
    live_click(&mut h, &format!("{scope}Delete"));
    assert_eq!(inspected(&mut h)["inlines"].as_array().map(Vec::len), Some(1));
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!(inspected(&mut h)["inlines"].as_array().map(Vec::len), Some(2), "one delete is one undo step");
    // The Properties card edits the value.
    h.run();
    live_click(&mut h, "tab:View");
    live_click(&mut h, "toolbar:Panels:Properties");
    live_click(&mut h, &format!("browser:{view}:inline:R1"));
    h.run();
    assert!(handles(&mut h, "harness.properties.").contains(&"harness.properties.value".to_owned()));
}

/// Send one pointer event and paint one frame.
fn pointer(h: &mut Harness<'_, PcbApp>, at: egui::Pos2, pressed: Option<bool>) {
    h.input_mut().events.push(match pressed {
        Some(pressed) => egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE },
        None => egui::Event::PointerMoved(at),
    });
    h.step();
}

/// Press the left button at `from` and move it to `to` over `frames` frames, the button held
/// down. `each` runs after every frame with the frame number and where the pointer is.
fn held_drag(
    h: &mut Harness<'_, PcbApp>,
    from: egui::Pos2,
    to: egui::Pos2,
    frames: usize,
    mut each: impl FnMut(&mut Harness<'_, PcbApp>, usize, egui::Pos2),
) {
    pointer(h, from, None);
    pointer(h, from, Some(true));
    for frame in 1..=frames {
        let at = from + (to - from) * (frame as f32 / frames as f32);
        pointer(h, at, None);
        each(h, frame, at);
    }
}

/// The centre of the handle `name` as a screen point.
fn point_of(h: &mut Harness<'_, PcbApp>, name: &str) -> egui::Pos2 {
    rect_of(h, name).center()
}

#[test]
fn wires_card_follows_a_long_drag_and_docks_at_the_bottom() {
    use crate::workspace_panels::ROUTER;
    use pcbcraft_chrome::workspace::panels::Position;
    let mut h = lookalike_layout();
    h.set_size(egui::vec2(1280.0, 800.0));
    h.run();
    let position = |h: &Harness<'_, PcbApp>| h.state().views.active.panels[ROUTER].position();
    // 24 frames with the button down: the card is under the pointer in every one of them.
    let from = point_of(&mut h, "panel:Wires:drag");
    let to = from + egui::vec2(-150.0, -260.0);
    let step = (to - from).length() / 24.0;
    held_drag(&mut h, from, to, 24, |h, frame, at| {
        let card = point_of(h, "panel:Wires:drag");
        assert!((card - at).length() <= step + 2.0, "frame {frame}: the card is at {card:?}, the pointer at {at:?}");
    });
    pointer(&mut h, to, Some(false));
    h.run();
    let dropped = point_of(&mut h, "panel:Wires:drag");
    assert!((dropped - to).length() < 3.0, "the card stays where it was dropped: {dropped:?}, not {to:?}");
    assert_eq!(position(&h), Position::Floating);
    // Docked at the bottom the card spans the canvas under the drawing, and the rows still show.
    live_click(&mut h, "panel:Wires:position");
    live_click(&mut h, "panel:Wires:position:bottom");
    h.run();
    assert_eq!(position(&h), Position::Bottom);
    let (pane, docked) = (h.ctx.content_rect(), rect_of(&mut h, "panel:Wires:drag"));
    assert!(docked.top() > pane.center().y && docked.width() > 600.0, "the card lies along the bottom edge: {docked:?}");
    let fit = format!("canvas_navigation:{}:fit", h.state().views.active.id().0);
    let bar = rect_of(&mut h, &fit);
    assert!(bar.bottom() <= docked.top(), "the navigation bar sits above the docked card: {bar:?} over {docked:?}");
    assert!(!handles(&mut h, "harness.table.row.").is_empty());
    live_click(&mut h, "panel:Wires:position");
    live_click(&mut h, "panel:Wires:position:float");
    h.run();
    assert_eq!(position(&h), Position::Floating);
    // A drag to the bottom edge docks it there; a drag off the edge floats it again.
    let from = point_of(&mut h, "panel:Wires:drag");
    let edge = egui::pos2(from.x, rect_of(&mut h, "harness.layout.canvas").bottom() - 20.0);
    held_drag(&mut h, from, edge, 12, |_, _, _| {});
    pointer(&mut h, edge, Some(false));
    h.run();
    assert_eq!(position(&h), Position::Bottom, "a drop on the bottom edge docks the card");
    let from = point_of(&mut h, "panel:Wires:drag");
    let up = from + egui::vec2(0.0, -220.0);
    held_drag(&mut h, from, up, 12, |_, _, _| {});
    pointer(&mut h, up, Some(false));
    h.run();
    assert_eq!(position(&h), Position::Floating, "a drag off the edge floats the card");
}

#[test]
fn layout_node_and_clip_follow_the_pointer_and_the_view_keeps_still() {
    let mut h = empty_segment();
    let revision = h.state().session.revision();
    let n1 = point_of(&mut h, "harness.layout.node.N1");
    let from = point_of(&mut h, "harness.layout.node.N2");
    let to = from + egui::vec2(-60.0, 140.0);
    // The node is under the pointer in every frame of the drag, and no edit runs before the drop.
    held_drag(&mut h, from, to, 20, |h, frame, at| {
        let node = point_of(h, "harness.layout.node.N2");
        assert!((node - at).length() < 3.0, "frame {frame}: N2 is at {node:?}, the pointer at {at:?}");
        assert_eq!(h.state().session.revision(), revision, "frame {frame}: the drag itself edits nothing");
        let still = point_of(h, "harness.layout.node.N1");
        assert!((still - n1).length() < 0.5, "frame {frame}: N1 keeps its place: {still:?}");
    });
    pointer(&mut h, to, Some(false));
    h.run();
    assert_eq!(h.state().session.revision(), revision + 1, "the drop is one edit");
    let (still, moved) = (point_of(&mut h, "harness.layout.node.N1"), point_of(&mut h, "harness.layout.node.N2"));
    assert!((still - n1).length() < 0.5, "the view does not refit after the move: N1 went from {n1:?} to {still:?}");
    assert!((moved - to).length() < 4.0, "N2 stays where it was dropped: {moved:?}, not {to:?}");
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!(inspected(&mut h)["nodes"][1]["position"], json!([1_000_000, 0]), "one move is one undo step");
    h.run();
    // A clip slides along its segment under the pointer.
    harness_edit(
        &mut h,
        "harness.dress",
        json!({"segment":"N1-N2","clip":{"part":{"library":"harness-basics","id":"clip-fir-tree-8-12","revision":1},"at_um":200_000}}),
    );
    h.run();
    let revision = h.state().session.revision();
    let from = point_of(&mut h, "harness.layout.clip.K1");
    let to = from + egui::vec2(180.0, 0.0);
    held_drag(&mut h, from, to, 12, |h, frame, at| {
        let clip = point_of(h, "harness.layout.clip.K1");
        assert!((clip.x - at.x).abs() < 3.0, "frame {frame}: K1 is at {clip:?}, the pointer at {at:?}");
        assert_eq!(h.state().session.revision(), revision);
    });
    pointer(&mut h, to, Some(false));
    h.run();
    assert_eq!(h.state().session.revision(), revision + 1);
    assert!(inspected(&mut h)["clips"][0]["at_um"].as_i64().unwrap() > 200_000);
}

#[test]
fn layout_label_follows_a_long_drag_along_its_segment_in_one_undo_step() {
    let mut h = empty_segment();
    harness_edit(&mut h, "harness.dress", json!({"segment":"N1-N2","label":{"text":"ANT","at_um":200_000}}));
    h.run();
    let at_um = |h: &mut Harness<'_, PcbApp>| inspected(h)["labels"][0]["on"]["segment"][1].as_i64().unwrap();
    assert_eq!(at_um(&mut h), 200_000);
    let revision = h.state().session.revision();
    let from = point_of(&mut h, "harness.layout.label.L1");
    let to = from + egui::vec2(180.0, 0.0);
    // The flag is under the pointer in every frame of a held drag, and nothing is edited before the drop.
    held_drag(&mut h, from, to, 24, |h, frame, at| {
        let flag = point_of(h, "harness.layout.label.L1");
        assert!((flag.x - at.x).abs() < 3.0, "frame {frame}: L1 is at {flag:?}, the pointer at {at:?}");
        assert_eq!(h.state().session.revision(), revision, "frame {frame}: the drag itself edits nothing");
    });
    pointer(&mut h, to, Some(false));
    h.run();
    assert_eq!(h.state().session.revision(), revision + 1, "the drop is one edit");
    let moved = at_um(&mut h);
    assert!(moved > 200_000 && moved % 1000 == 0, "L1 moved along N1-N2 to a whole millimetre: {moved}");
    let dropped = point_of(&mut h, "harness.layout.label.L1");
    assert!((dropped.x - to.x).abs() < 4.0, "L1 stays where it was dropped: {dropped:?}, not {to:?}");
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!(at_um(&mut h), 200_000, "one move is one undo step");
    h.run();
    // At (mm) in Properties still moves it.
    harness_edit(&mut h, "harness.set_item", json!({"item":"L1","fields":{"at_um":350_000}}));
    assert_eq!(at_um(&mut h), 350_000);
}

#[test]
fn harness_bom_opens_in_the_schematic_bom_window() {
    let mut h = project();
    enter(&mut h);
    let yaml = std::fs::read_to_string(fixture("ant-lookalike.yml")).unwrap();
    let revision = command(&mut h, LIST, json!({})).unwrap()["revision"].clone();
    command(&mut h, "harness.import_wireviz", json!({"name":"Lead","yaml":yaml,"expected_revision":revision})).unwrap();
    h.run();
    let shown = command(&mut h, "harness.inspect", json!({"harness":"Lead"})).unwrap()["harness"].clone();
    let plug = |name: &str| shown["plugs"].as_array().unwrap().iter().find(|plug| plug["designator"] == name).unwrap()["id"].clone();
    live_click(&mut h, "tab:Outputs");
    live_click(&mut h, "toolbar:Data:BOM");
    h.run();
    assert!(matches!(h.state().dialog, Dialog::Bom(_)), "the BOM opens in the BOM window: {:?}", h.state().dialog);
    assert!(handles(&mut h, "harness.bom.").is_empty(), "the pane shows no second BOM table");
    // Grouped first, as WireViz lists it; per part each designator has its row.
    assert!(h.query_by_label("6 rows").is_some() && h.query_by_label("T1, T2").is_some());
    live_click(&mut h, "dialog:bom:rows");
    live_click(&mut h, "dialog:bom:rows:parts");
    assert!(h.query_by_label("9 rows").is_some() && h.query_by_label("T1, T2").is_none());
    live_click(&mut h, "dialog:bom:rows");
    live_click(&mut h, "dialog:bom:rows:grouped");
    // A row click selects the row's items on the harness canvas.
    h.get_by_label("Connector, Ring terminal M4").click();
    h.run();
    assert_eq!((pane(&h)["selection"].clone(), pane(&h)["marked"].clone()), (plug("T1"), json!([plug("T2")])));
    assert!(matches!(h.state().dialog, Dialog::Bom(_)), "the window stays open");
    // Export file writes the harness.export bytes of the chosen format.
    live_click(&mut h, "dialog:bom:export");
    let (name, bytes) = h.state().fabrication_exports.captured_file.clone().expect("the BOM was handed to the save worker");
    assert_eq!(name, "Lead-bom.tsv");
    assert_eq!(bytes, include_bytes!("../../../engine/tests/fixtures/harness/ant-lookalike.bom.tsv"));
    live_click(&mut h, "dialog:bom:close");
    assert!(matches!(h.state().dialog, Dialog::None));
}

#[test]
fn wires_connect_to_a_splice_by_tool_drag_and_end_handle() {
    let mut h = two_open_wires();
    harness_edit(&mut h, "harness.add_splice", json!({"wires":["W1","W2"]}));
    h.run();
    let splice = inspected(&mut h)["splices"][0]["id"].clone();
    let on_splice = json!({"splice":{"splice":splice}});
    let wire =
        |h: &mut Harness<'_, PcbApp>, name: &str| wires(h).into_iter().find(|wire| wire["designator"] == name).unwrap_or_else(|| panic!("no {name}"));
    // The Wire tool ends a wire on the splice, and starts one there.
    live_click(&mut h, "toolbar:Connect:Wire");
    live_click(&mut h, "harness.canvas.cavity.X1.3");
    click_fresh(&mut h, "harness.canvas.splice.S1");
    assert_eq!((wire(&mut h, "W3")["from"]["cavity"]["cavity"].clone(), wire(&mut h, "W3")["to"].clone()), (json!("3"), on_splice.clone()));
    click_fresh(&mut h, "harness.canvas.splice.S1");
    let pending = crate::window_commands::inspect_editor(h.state()).to_string();
    assert!(pending.contains(r#""pending":"S1""#), "{pending}");
    click_fresh(&mut h, "harness.canvas.cavity.X1.4");
    assert_eq!((wire(&mut h, "W4")["from"].clone(), wire(&mut h, "W4")["to"]["cavity"]["cavity"].clone()), (on_splice.clone(), json!("4")));
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert_eq!(wires(&mut h).len(), 3, "one wire is one undo step");
    h.run();
    // With the Wire tool a drag from the splice draws a wire; the splice stays where it is.
    let (from, to) = (center(&mut h, "harness.canvas.splice.S1"), center(&mut h, "harness.canvas.cavity.X1.4"));
    drag(&mut h, from, to, json!({}));
    assert_eq!(wire(&mut h, "W4")["from"], on_splice);
    assert!(inspected(&mut h)["splices"][0].get("position").is_none(), "the splice did not move");
    // A drag from a cavity onto the splice adds a wire to it.
    live_click(&mut h, "toolbar:Connect:Select");
    let (from, to) = (center(&mut h, "harness.canvas.cavity.X1.5"), center(&mut h, "harness.canvas.splice.S1"));
    drag(&mut h, from, to, json!({}));
    assert_eq!(wire(&mut h, "W5")["to"], on_splice);
    // A Ctrl-drag moves the wire end on a cavity to the splice.
    harness_edit(&mut h, "harness.add_wire", json!({"from":"X1:6","to":"T1","gauge":20}));
    h.run();
    let (from, to) = (center(&mut h, "harness.canvas.cavity.T1.1"), center(&mut h, "harness.canvas.splice.S1"));
    drag(&mut h, from, to, json!({"ctrl":true}));
    assert_eq!(wire(&mut h, "W6")["to"], on_splice, "W6 left T1 for S1");
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert!(wire(&mut h, "W6")["to"].get("cavity").is_some(), "one move is one undo step");
    h.run();
    // The end handle of a selected wire drags onto the splice.
    click_fresh(&mut h, "harness.canvas.wire.W6");
    let (from, to) = (center(&mut h, "harness.canvas.end.W6.to"), center(&mut h, "harness.canvas.splice.S1"));
    drag(&mut h, from, to, json!({}));
    assert_eq!(wire(&mut h, "W6")["to"], on_splice, "the dragged end is on S1");
    assert_eq!(wire(&mut h, "W6")["from"]["cavity"]["cavity"], "6", "the other end stays");
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert!(wire(&mut h, "W6")["to"].get("cavity").is_some(), "one move is one undo step");
    // The Wires table reads the splice as the end.
    assert!(h.query_all_by_label("S1").count() >= 3, "W1, W2 and W3 end on S1 in the table");
}

#[test]
fn covering_canvas_browser_properties_and_drag_share_one_item() {
    let mut h = empty_segment();
    h.set_size(egui::vec2(1500.0, 1000.0));
    harness_edit(
        &mut h,
        "harness.dress",
        json!({"segment":"N1-N2","covering":{"part":{"library":"harness-basics","id":"sleeve-braid-10","revision":1},"start_um":200_000,"end_um":450_000}}),
    );
    h.run();
    let covering = |h: &mut Harness<'_, PcbApp>| inspected(h)["segments"][0]["coverings"][0].clone();
    let id = covering(&mut h)["id"].as_str().unwrap().to_owned();
    let target = format!("harness.layout.covering.{id}");
    let browser = format!("browser:{}:covering:{id}", h.state().views.active.id().0);
    let (x, y) = center(&mut h, &target);
    let (far, _) = center(&mut h, "harness.layout.node.N2");
    drag(&mut h, (x, y), (x + (far - x) * 0.35, y), json!({}));
    let moved = covering(&mut h);
    let start = moved["start_um"].as_i64().unwrap();
    assert!(start > 200_000 && moved["end_um"].as_i64().unwrap() - start == 250_000, "{moved}");
    command(&mut h, "edit.undo", json!({})).unwrap();
    h.run();
    assert_eq!(covering(&mut h)["start_um"], 200_000);
    live_click(&mut h, &target);
    assert_eq!(pane(&h)["selection"], id);
    assert!(handles(&mut h, "harness.properties.").contains(&"harness.properties.start_um".to_owned()));
    live_click(&mut h, &browser);
    live_click(&mut h, "harness.properties.covering-type");
    live_click(&mut h, "harness.properties.covering-type:harness-basics/heat-shrink-12");
    assert_eq!(covering(&mut h)["item"]["part"]["id"], "heat-shrink-12");
    live_click(&mut h, "harness.properties.covering-type");
    live_click(&mut h, "harness.properties.covering-type:harness-basics/raychem-rnf100-quarter-black/RNF-100-1/4-0-SP");
    let built = command(&mut h, "harness.bom", json!({"harness":"Cable A"})).unwrap().to_string();
    assert!(built.contains("RNF-100-1/4-0-SP") && built.contains("TE Connectivity"), "{built}");
    type_into(&mut h, "MPN", "TEST-TUBE");
    assert!(command(&mut h, "harness.bom", json!({"harness":"Cable A"})).unwrap().to_string().contains("TEST-TUBE"));
}

/// What the drawing shows: the canvas view rect, the camera, and where two drawn items are.
/// A handle is listed only while no card covers its middle, so the items and the card moves of a
/// test are chosen to keep them clear.
fn drawing_state(h: &mut Harness<'_, PcbApp>, items: [&str; 2]) -> (egui::Rect, Value, [egui::Rect; 2]) {
    (rect_of(h, "harness.canvas.view"), pane(h)["camera"].clone(), items.map(|item| rect_of(h, item)))
}

/// Whether two drawing states are the same to half a point.
fn same_drawing(a: &(egui::Rect, Value, [egui::Rect; 2]), b: &(egui::Rect, Value, [egui::Rect; 2])) -> bool {
    let near = |a: egui::Rect, b: egui::Rect| (a.min - b.min).length() < 0.5 && (a.max - b.max).length() < 0.5;
    near(a.0, b.0) && a.1 == b.1 && near(a.2[0], b.2[0]) && near(a.2[1], b.2[1])
}

/// Paint, so the handles are fresh after a read, then click `handle`.
fn fresh_click(h: &mut Harness<'_, PcbApp>, handle: &str) {
    h.run();
    live_click(h, handle);
}

#[test]
fn panels_float_over_the_canvas_and_never_move_the_drawing() {
    use crate::workspace_panels::PROPERTIES;
    use pcbcraft_chrome::workspace::panels::Position;
    let mut h = lookalike_layout();
    let id = h.state().views.active.id();
    let view = id.0;
    let pages = [
        ("tab:Layout", ["harness.layout.node.N1", "harness.layout.node.N2"]),
        ("tab:Capture", ["harness.canvas.card.X1", "harness.canvas.cavity.X1.3"]),
    ];
    for (tab, items) in pages {
        fresh_click(&mut h, tab);
        h.run();
        let mut before = drawing_state(&mut h, items);
        let check = |h: &mut Harness<'_, PcbApp>, before: &(egui::Rect, Value, [egui::Rect; 2]), step: &str| {
            let now = drawing_state(h, items);
            assert!(same_drawing(before, &now), "{tab}, {step}: the drawing moved from {before:?} to {now:?}");
        };
        // The Properties card opens (and, on the second page, closes first) over the drawing.
        fresh_click(&mut h, "tab:View");
        fresh_click(&mut h, "toolbar:Panels:Properties");
        h.run();
        check(&mut h, &before, "Properties toggled");
        if handles(&mut h, "panel:Properties:drag").is_empty() {
            fresh_click(&mut h, "toolbar:Panels:Properties");
            h.run();
            check(&mut h, &before, "Properties opened");
        }
        // A selection changes the height of the card.
        fresh_click(&mut h, &format!("browser:{view}:wire:W1"));
        h.run();
        check(&mut h, &before, "a wire selected");
        // A long drag of the card by its header: the drawing is still in every frame.
        let from = point_of(&mut h, "panel:Properties:drag");
        let to = from + egui::vec2(-90.0, 300.0);
        held_drag(&mut h, from, to, 24, |h, frame, _| check(h, &before, &format!("Properties drag frame {frame}")));
        pointer(&mut h, to, Some(false));
        h.run();
        let dropped = point_of(&mut h, "panel:Properties:drag");
        assert!((dropped - to).length() < 3.0, "{tab}: the card stays where it was dropped: {dropped:?}, not {to:?}");
        assert_eq!(h.state().views.active.panels[PROPERTIES].position(), Position::Floating);
        check(&mut h, &before, "Properties dropped");
        for side in ["left", "right"] {
            h.state_mut().set_panel_position(id, &json!({"panel":"properties","position":side})).unwrap();
            h.run();
            check(&mut h, &before, &format!("Properties docked {side}"));
        }
        for card in ["panel:Properties:collapse".to_owned(), format!("browser:{view}:collapse")] {
            for fold in ["folded", "unfolded"] {
                fresh_click(&mut h, &card);
                h.run();
                check(&mut h, &before, &format!("{card} {fold}"));
            }
        }
        // Zoomed, the camera and the items keep their place under a moving card too.
        fresh_click(&mut h, &format!("canvas_navigation:{view}:zoom_out"));
        h.run();
        before = drawing_state(&mut h, items);
        assert_ne!(before.1, json!({"zoom":1.0,"pan":[0.0,0.0]}));
        let from = point_of(&mut h, "panel:Properties:drag");
        let to = from + egui::vec2(-90.0, 300.0);
        held_drag(&mut h, from, to, 24, |h, frame, _| check(h, &before, &format!("zoomed drag frame {frame}")));
        pointer(&mut h, to, Some(false));
        h.run();
        check(&mut h, &before, "zoomed drop");
        // Fit is the one that looks at the cards: it frames the drawing in the canvas they leave clear.
        h.state_mut().set_panel_position(id, &json!({"panel":"properties","position":"right"})).unwrap();
        fresh_click(&mut h, &format!("canvas_navigation:{view}:fit"));
        h.run();
        let (shown, card) = (rect_of(&mut h, "harness.canvas.view"), rect_of(&mut h, "panel:Properties:drag"));
        assert!(!shown.intersects(card), "{tab}: Fit frames the drawing clear of the docked card: {shown:?}, card {card:?}");
        assert_eq!(pane(&h)["camera"], json!({"zoom":1.0,"pan":[0.0,0.0]}));
    }
}

#[test]
fn long_property_values_keep_the_properties_card_width() {
    use egui::accesskit::Role;
    let mut h = empty_segment();
    h.set_size(egui::vec2(1500.0, 1100.0));
    harness_edit(
        &mut h,
        "harness.dress",
        json!({"segment":"N1-N2","covering":{"part":{"library":"harness-basics","id":"sleeve-braid-10","revision":1},"start_um":200_000,"end_um":450_000}}),
    );
    h.run();
    let view = h.state().views.active.id().0;
    let id = inspected(&mut h)["segments"][0]["coverings"][0]["id"].as_str().unwrap().to_owned();
    fresh_click(&mut h, &format!("browser:{view}:covering:{id}"));
    if handles(&mut h, "panel:Properties:drag").is_empty() {
        fresh_click(&mut h, "tab:View");
        fresh_click(&mut h, "toolbar:Panels:Properties");
    }
    h.run();
    let header = |h: &mut Harness<'_, PcbApp>| (rect_of(h, "panel:Properties:drag"), rect_of(h, "panel:Properties:collapse"));
    let short = header(&mut h);
    // The card keeps its width and every field stays inside it, whatever the values hold.
    let fits = |h: &mut Harness<'_, PcbApp>, what: &str| {
        for _ in 0..4 {
            h.run();
        }
        let (drag, collapse) = header(h);
        assert!(
            (drag.left() - short.0.left()).abs() < 0.5 && (collapse.right() - short.1.right()).abs() < 0.5,
            "{what}: the card keeps its width: header {drag:?} {collapse:?}, was {short:?}"
        );
        let fields = handles(h, "harness.properties.");
        assert!(!fields.is_empty(), "{what}: the card shows fields");
        for field in fields {
            let rect = rect_of(h, &field);
            assert!(
                rect.left() >= drag.left() - 1.0 && rect.right() <= collapse.right() + 1.0,
                "{what}: {field} {rect:?} runs past the card, {} to {}",
                drag.left(),
                collapse.right()
            );
        }
        h.run();
    };
    let long = "Black heat shrink, 6.4 mm supplied, 3.2 mm recovered, 2:1 ratio, polyolefin, flame retardant, cut to length on the bench".to_owned();
    assert!(long.len() >= 120);
    fresh_click(&mut h, "harness.properties.covering-type");
    fresh_click(&mut h, "harness.properties.covering-type:harness-basics/raychem-rnf100-quarter-black/RNF-100-1/4-0-SP");
    harness_edit(&mut h, "harness.set_item", json!({"item":id,"fields":{"description":long,"manufacturer":long}}));
    fits(&mut h, "covering");
    // The labels read in full: the column is as wide as its widest label.
    let label = h.get_by_role_and_label(Role::Label, "Cut length (mm)").rect();
    let field = h.get_by_role_and_label(Role::TextInput, "Manufacturer").rect();
    assert!(
        label.width() > 72.0 && label.right() <= field.left(),
        "the label column holds `Cut length (mm)`: {label:?}, fields from {}",
        field.left()
    );
    // A long value is cut with an ellipsis while it only shows, and is whole while it is edited.
    let value = |h: &Harness<'_, PcbApp>| h.get_by_role_and_label(Role::TextInput, "Description").accesskit_node().value().unwrap_or_default();
    let shown = value(&h);
    assert!(shown.ends_with('…') && shown.len() < long.len() && long.starts_with(shown.trim_end_matches('…')), "cut with an ellipsis: {shown}");
    h.get_by_role_and_label(Role::TextInput, "Description").click();
    h.run();
    h.run();
    assert_eq!(value(&h), long, "the whole text shows while the field is edited");
    h.key_press(egui::Key::Tab);
    h.run();
    h.run();
    assert!(value(&h).ends_with('…'), "the field is cut again when the keyboard leaves it");
    assert_eq!(inspected(&mut h)["segments"][0]["coverings"][0]["item"]["description"], long, "a look does not edit the value");
    fits(&mut h, "covering after an edit");
    // The same rows serve a plug and a wire.
    harness_edit(&mut h, "harness.set_item", json!({"item":"X1","fields":{"description":long,"manufacturer":long,"mpn":long}}));
    fresh_click(&mut h, &format!("browser:{view}:plug:X1"));
    fits(&mut h, "plug");
    harness_edit(&mut h, "harness.set_item", json!({"item":"W1","fields":{"description":long,"manufacturer":long,"mpn":long}}));
    fresh_click(&mut h, &format!("browser:{view}:wire:W1"));
    fits(&mut h, "wire");
}
