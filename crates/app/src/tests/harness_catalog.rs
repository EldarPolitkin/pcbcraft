//! The Parts Catalog in Harness scope: the Plug tool opens the same catalog the Schematic uses,
//! it lists connector housings (parts with no symbol), and Place runs `harness.add_plug`.
use super::{
    assembly_export::{command, live_click},
    *,
};

/// The bundled 2x4 Micro-Fit housing row.
const MICRO_FIT_8: &str = r#"catalog:item:part:["connectors","micro-fit-43025-0800",1]"#;
/// The bundled 2-way XH housing row.
const XH_2: &str = r#"catalog:item:part:["connectors","xh-xhp-2",1]"#;

/// An empty harness `Cable A` shown in the Harness workspace, with live control running.
fn cable() -> Harness<'static, PcbApp> {
    let mut h = harness();
    h.state_mut().run("project.new", &json!({}));
    let ctx = h.ctx.clone();
    h.state_mut().live_control = Some(crate::live_control::LiveControl::start(&ctx).unwrap());
    h.state_mut().automation.observing = true;
    h.run();
    command(&mut h, "app.set_workspace", json!({"workspace":"harness"})).unwrap();
    h.run();
    let revision = h.state().session.revision();
    command(&mut h, "harness.create", json!({"name":"Cable A","expected_revision":revision})).unwrap();
    h.run();
    h
}

/// The published handles that start with `prefix`.
fn handles(h: &mut Harness<'_, PcbApp>, prefix: &str) -> Vec<String> {
    let found = command(h, "ui.handles", json!({"window":0,"prefix":prefix})).unwrap();
    found["handles"].as_array().unwrap().iter().filter_map(|item| item["name"].as_str().map(str::to_owned)).collect()
}

/// The plugs of `Cable A`, read from the session: the open catalog is modal, so it holds live commands.
fn plugs(h: &mut Harness<'_, PcbApp>) -> Vec<Value> {
    let project = h.state().session.project().unwrap();
    let harness = project.harnesses().next().unwrap();
    serde_json::to_value(&harness.plugs).unwrap().as_array().cloned().unwrap_or_default()
}

/// Type `text` into the catalog search field.
fn search(h: &mut Harness<'_, PcbApp>, text: &str) {
    live_click(h, "catalog:search");
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Search parts").type_text(text);
    h.run();
}

#[test]
fn add_plug_opens_the_catalog_in_harness_scope() {
    let mut h = cable();
    live_click(&mut h, "toolbar:Place:Plug");
    assert!(plugs(&mut h).is_empty(), "the Plug button opens the catalog; it adds no plug yet");
    let rows = handles(&mut h, "catalog:item:");
    assert_eq!(rows.first().map(String::as_str), Some("catalog:item:generic"), "{rows:?}");
    assert!(!handles(&mut h, "catalog:place").is_empty());
}

#[test]
fn harness_scope_lists_a_housing_that_has_no_symbol() {
    let mut h = cable();
    live_click(&mut h, "toolbar:Place:Plug");
    search(&mut h, "Micro-Fit 2x4");
    let rows = handles(&mut h, "catalog:item:");
    assert_eq!(rows, ["catalog:item:generic", MICRO_FIT_8]);
}

#[test]
fn schematic_scope_still_hides_parts_without_a_symbol() {
    let mut h = cable();
    // The harness catalog was open before; the Schematic catalog must not keep its scope.
    live_click(&mut h, "toolbar:Place:Plug");
    h.key_press(Key::Escape);
    h.run();
    command(&mut h, "app.set_workspace", json!({"workspace":"schematic"})).unwrap();
    h.run();
    h.key_press(Key::A);
    h.run();
    let rows = handles(&mut h, "catalog:item:");
    assert!(!rows.is_empty(), "the Schematic catalog lists parts");
    assert!(!rows.iter().any(|row| row.contains("connectors") || row.contains("generic")), "{rows:?}");
}

#[test]
fn cavity_filter_narrows_the_rows() {
    let mut h = cable();
    live_click(&mut h, "toolbar:Place:Plug");
    search(&mut h, "XH");
    assert!(handles(&mut h, "catalog:item:").iter().any(|row| row == XH_2));
    live_click(&mut h, "catalog:filters");
    live_click(&mut h, "catalog:filters:cavities_min:8");
    let rows = handles(&mut h, "catalog:item:part:");
    assert_eq!(rows, [r#"catalog:item:part:["connectors","xh-xhp-8",1]"#], "only the 8-way XH housing has 8 cavities or more");
}

#[test]
fn preview_shows_the_mating_face_with_cavity_names() {
    let mut h = cable();
    live_click(&mut h, "toolbar:Place:Plug");
    search(&mut h, "Micro-Fit 2x4");
    live_click(&mut h, MICRO_FIT_8);
    let face = handles(&mut h, "catalog:face:");
    assert_eq!(face.len(), 8, "{face:?}");
    assert!(face.contains(&"catalog:face:1".to_owned()) && face.contains(&"catalog:face:8".to_owned()));
}

#[test]
fn place_runs_add_plug_with_the_part() {
    let mut h = cable();
    live_click(&mut h, "toolbar:Place:Plug");
    search(&mut h, "Micro-Fit 2x4");
    live_click(&mut h, MICRO_FIT_8);
    live_click(&mut h, "catalog:place");
    let placed = plugs(&mut h);
    assert_eq!(placed.len(), 1);
    assert_eq!(placed[0]["cavities"].as_array().unwrap().len(), 8);
    assert_eq!((placed[0]["item"]["manufacturer"].as_str(), placed[0]["item"]["mpn"].as_str()), (Some("Molex"), Some("43025-0800")));
    assert_eq!(placed[0]["item"]["config"], "Standard");
    assert!(handles(&mut h, "catalog:").is_empty(), "Place closes the catalog");
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert!(plugs(&mut h).is_empty(), "a placed plug is one undo step");
}

#[test]
fn generic_plug_row_places_the_generic_plug() {
    let mut h = cable();
    live_click(&mut h, "toolbar:Place:Plug");
    live_click(&mut h, "catalog:item:generic");
    live_click(&mut h, "catalog:place");
    let placed = plugs(&mut h);
    assert_eq!(placed.len(), 1);
    assert_eq!(placed[0]["cavities"].as_array().unwrap().len(), 4);
    assert!(placed[0]["item"].get("part").is_none(), "{}", placed[0]);
    // The key opens the catalog on the generic row, so P then Enter still adds the generic plug.
    h.key_press(Key::P);
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(plugs(&mut h).len(), 2);
}

#[test]
fn escape_closes_the_catalog() {
    let mut h = cable();
    live_click(&mut h, "toolbar:Place:Plug");
    assert!(!handles(&mut h, "catalog:item:").is_empty());
    h.key_press(Key::Escape);
    h.run();
    assert!(handles(&mut h, "catalog:").is_empty());
    assert!(plugs(&mut h).is_empty());
}

#[test]
fn terminal_button_lists_contacts() {
    let mut h = cable();
    live_click(&mut h, "toolbar:Place:Terminal");
    let rows = handles(&mut h, "catalog:item:");
    assert_eq!(rows.first().map(String::as_str), Some("catalog:item:generic"));
    assert!(rows.iter().any(|row| row.contains("micro-fit-43030-0001")), "{rows:?}");
    assert!(!rows.iter().any(|row| row == MICRO_FIT_8), "a housing is no terminal");
    live_click(&mut h, "catalog:place");
    let placed = plugs(&mut h);
    assert_eq!((placed[0]["designator"].as_str(), placed[0]["cavities"].as_array().unwrap().len()), (Some("T1"), 1));
}

#[test]
fn change_part_replaces_the_plug_part() {
    let mut h = cable();
    let revision = h.state().session.revision();
    command(&mut h, "harness.add_plug", json!({"harness":"Cable A","kind":"connector","cavities":4,"expected_revision":revision})).unwrap();
    h.run();
    live_click(&mut h, "tab:View");
    live_click(&mut h, "toolbar:Panels:Properties");
    live_click(&mut h, "harness.canvas.card.X1");
    live_click(&mut h, "harness.properties.change_part");
    let rows = handles(&mut h, "catalog:item:");
    assert!(!rows.contains(&"catalog:item:generic".to_owned()), "a part change offers no generic row");
    search(&mut h, "XH 1x4");
    live_click(&mut h, r#"catalog:item:part:["connectors","xh-xhp-4",1]"#);
    live_click(&mut h, "catalog:place");
    let placed = plugs(&mut h);
    assert_eq!(placed.len(), 1, "the plug is changed, not added");
    assert_eq!((placed[0]["designator"].as_str(), placed[0]["item"]["mpn"].as_str()), (Some("X1"), Some("XHP-4")));
    command(&mut h, "edit.undo", json!({})).unwrap();
    assert!(plugs(&mut h)[0]["item"].get("mpn").is_none(), "a part change is one undo step");
}

#[test]
fn mated_header_opens_the_catalog_limited_to_its_housings() {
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
    // The header's value is its MPN with the maker's plating suffix; the XH 4-way housing names it.
    edit(&mut h, "schematic.place_symbol", json!({"definition":"header-4","x_nm":0,"y_nm":0,"value":"B4B-XH-A(LF)(SN)"}));
    let symbol = h.state().session.project().unwrap().symbols()[0].id();
    edit(
        &mut h,
        "pcb.place_footprint",
        json!({"symbol":symbol,"definition":"header-1x04-254","mapping":{"1":"1","2":"2","3":"3","4":"4"},"x_nm":0,"y_nm":0}),
    );
    command(&mut h, "app.set_workspace", json!({"workspace":"harness"})).unwrap();
    h.run();
    edit(&mut h, "harness.create", json!({"name":"Cable A"}));
    h.run();
    live_click(&mut h, "toolbar:Place:Plug from board");
    live_click(&mut h, "harness.board_pick.J1");
    assert_eq!(handles(&mut h, "catalog:item:"), [r#"catalog:item:part:["connectors","xh-xhp-4",1]"#]);
    live_click(&mut h, "catalog:place");
    let placed = plugs(&mut h);
    assert_eq!((placed[0]["item"]["mpn"].as_str(), placed[0]["mates"]["reference"].as_str()), (Some("XHP-4"), Some("J1")));
    assert_eq!(placed[0]["cavities"].as_array().unwrap().len(), 4);
}
