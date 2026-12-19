//! Libraries > Components, Wires tab: own wire specs are native parts in the writable library
//! `harness-parts`. `app.wire_spec_save` and `app.wire_spec_delete` write them, the window drives
//! the component commands of the wire kind, and the Type row of a wire's Properties lists them beside the bundled specs.
use super::{
    assembly_export::{command, live_click},
    *,
};

/// The library folder of own specs in this test, and an empty harness `Cable A` in the Harness
/// workspace with live control running. The folder is a temporary one, not the user data folder.
pub(super) fn cable() -> (tempfile::TempDir, Harness<'static, PcbApp>) {
    let folder = tempfile::tempdir().unwrap();
    let mut h = harness();
    h.state_mut().library_sources.harness_parts_root = Some(folder.path().join("harness-parts"));
    h.state_mut().run("project.new", &json!({}));
    let ctx = h.ctx.clone();
    h.state_mut().live_control = Some(crate::live_control::LiveControl::start(&ctx).unwrap());
    h.state_mut().automation.observing = true;
    h.set_size(egui::vec2(1400.0, 1100.0));
    h.run();
    command(&mut h, "app.set_workspace", json!({"workspace":"harness"})).unwrap();
    h.run();
    edit(&mut h, "harness.create", json!({"name":"Cable A"}));
    (folder, h)
}

/// One revision-checked edit over the live command path.
fn edit(h: &mut Harness<'_, PcbApp>, id: &str, mut params: Value) {
    params["expected_revision"] = json!(h.state().session.revision());
    command(h, id, params.clone()).unwrap_or_else(|error| panic!("{id} {params}: {error}"));
    h.run();
}

/// The wire spec rows of `harness.catalog` that match `query`, read from the session: the open
/// Wire specs window is modal, so it holds live commands.
fn specs(h: &mut Harness<'_, PcbApp>, query: &str) -> Vec<Value> {
    let reply = h.state_mut().session.execute("harness.catalog", &json!({"kind":"wire","query":query})).unwrap();
    reply["rows"].as_array().cloned().unwrap_or_default()
}

/// The published handles that start with `prefix`.
pub(super) fn handles(h: &mut Harness<'_, PcbApp>, prefix: &str) -> Vec<String> {
    let found = command(h, "ui.handles", json!({"window":0,"prefix":prefix})).unwrap();
    found["handles"].as_array().unwrap().iter().filter_map(|item| item["name"].as_str().map(str::to_owned)).collect()
}

/// Type `text` into the field labelled `label`, replacing what it holds.
pub(super) fn type_into(h: &mut Harness<'_, PcbApp>, label: &str, text: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label).click();
    h.run();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run();
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label).type_text(text);
    h.run();
    h.key_press(egui::Key::Tab);
    h.run();
}

/// A 26 AWG spec with an outer diameter, two colours and a maker.
fn hookup() -> Value {
    json!({"name":"Hookup 26","gauge_awg":26,"od_um":1100,"insulation":"ptfe","colors":"RD,BK","manufacturer":"Acme Wire","mpn":"HU-26"})
}

#[test]
fn wire_spec_save_adds_a_spec_the_catalog_lists() {
    let (folder, mut h) = cable();
    assert!(specs(&mut h, "hookup").is_empty());
    command(&mut h, "app.wire_spec_save", hookup()).unwrap();
    let rows = specs(&mut h, "hookup");
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["part"], json!({"library":"harness-parts","id":"wire-hookup-26","revision":1}));
    assert_eq!((rows[0]["gauge_awg"].as_i64(), rows[0]["od_um"].as_i64()), (Some(26), Some(1100)));
    assert_eq!(rows[0]["colors"], json!(["RD", "BK"]));
    assert_eq!(rows[0]["options"][0]["mpn"], "HU-26");
    assert!(folder.path().join("harness-parts/parts/wire-hookup-26.json").is_file());
    assert!(folder.path().join("harness-parts/manufacturer-parts/wire-hookup-26-option.json").is_file());
    // A second spec of the same name gets its own ID.
    command(&mut h, "app.wire_spec_save", hookup()).unwrap();
    assert_eq!(specs(&mut h, "hookup").len(), 2);
}

#[test]
fn wire_spec_save_with_id_publishes_the_next_revision() {
    let (folder, mut h) = cable();
    command(&mut h, "app.wire_spec_save", hookup()).unwrap();
    let mut changed = hookup();
    changed["id"] = json!("wire-hookup-26");
    changed["od_um"] = json!(1200);
    command(&mut h, "app.wire_spec_save", changed).unwrap();
    let rows = specs(&mut h, "hookup");
    assert_eq!(rows.len(), 1, "the catalog lists the newest revision: {rows:?}");
    assert_eq!((rows[0]["part"]["revision"].as_i64(), rows[0]["od_um"].as_i64()), (Some(2), Some(1200)));
    assert!(folder.path().join("harness-parts/parts/wire-hookup-26.r1.json").is_file(), "the older revision is kept");
}

#[test]
fn a_refused_spec_leaves_the_library_as_it_was() {
    let (_folder, mut h) = cable();
    command(&mut h, "app.wire_spec_save", hookup()).unwrap();
    let mut bad = hookup();
    bad["id"] = json!("wire-hookup-26");
    bad.as_object_mut().unwrap().remove("mpn");
    let error = command(&mut h, "app.wire_spec_save", bad).unwrap_err();
    assert!(error.to_string().contains("MPN"), "{error}");
    let rows = specs(&mut h, "hookup");
    assert_eq!((rows.len(), rows[0]["part"]["revision"].as_i64()), (1, Some(1)));
    let unknown = command(&mut h, "app.wire_spec_save", json!({"id":"wire-none","name":"None","gauge_awg":20})).unwrap_err();
    assert!(unknown.to_string().contains("no own wire spec"), "{unknown}");
}

#[test]
fn wire_spec_delete_removes_an_own_spec_and_refuses_a_bundled_one() {
    let (folder, mut h) = cable();
    command(&mut h, "app.wire_spec_save", hookup()).unwrap();
    let refused = command(&mut h, "app.wire_spec_delete", json!({"id":"wire-txl-22"})).unwrap_err();
    assert!(refused.to_string().contains("no own wire spec"), "{refused}");
    assert_eq!(specs(&mut h, "TXL 22").len(), 1, "the bundled spec stays");
    command(&mut h, "app.wire_spec_delete", json!({"id":"wire-hookup-26"})).unwrap();
    assert!(specs(&mut h, "hookup").is_empty());
    assert!(!folder.path().join("harness-parts/parts/wire-hookup-26.json").exists());
}

#[test]
fn wire_specs_window_adds_a_spec_from_the_form() {
    let (_folder, mut h) = cable();
    live_click(&mut h, "tab:Libraries");
    live_click(&mut h, "toolbar:Libraries:Components");
    live_click(&mut h, "dialog:harness_wire_specs:kind:wire");
    let rows = handles(&mut h, "dialog:harness_wire_specs:row:");
    assert!(rows.contains(&"dialog:harness_wire_specs:row:harness-basics/wire-txl-22".to_owned()), "the bundled specs are listed: {rows:?}");
    type_into(&mut h, "Name", "Hookup 26");
    live_click(&mut h, "dialog:harness_wire_specs:gauge");
    live_click(&mut h, "dialog:harness_wire_specs:gauge:26");
    type_into(&mut h, "OD (mm)", "1.1");
    live_click(&mut h, "dialog:harness_wire_specs:color:RD");
    live_click(&mut h, "dialog:harness_wire_specs:color:BU");
    live_click(&mut h, "dialog:harness_wire_specs:save");
    let found = specs(&mut h, "hookup");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0]["gauge_awg"].as_i64(), found[0]["od_um"].as_i64()), (Some(26), Some(1100)));
    assert_eq!(found[0]["colors"], json!(["RD", "BU"]));
    assert!(handles(&mut h, "dialog:harness_wire_specs:row:").contains(&"dialog:harness_wire_specs:row:harness-parts/wire-hookup-26".to_owned()));
}

#[test]
fn wire_specs_window_duplicates_and_deletes() {
    let (_folder, mut h) = cable();
    command(&mut h, "app.wire_spec_save", hookup()).unwrap();
    live_click(&mut h, "tab:Libraries");
    live_click(&mut h, "toolbar:Libraries:Components");
    live_click(&mut h, "dialog:harness_wire_specs:kind:wire");
    // A bundled spec only reads; its copy is an own spec.
    live_click(&mut h, "dialog:harness_wire_specs:row:harness-basics/wire-txl-22");
    live_click(&mut h, "dialog:harness_wire_specs:duplicate");
    live_click(&mut h, "dialog:harness_wire_specs:save");
    let copy = specs(&mut h, "copy");
    assert_eq!(copy.len(), 1, "{copy:?}");
    assert_eq!((copy[0]["part"]["library"].as_str(), copy[0]["gauge_awg"].as_i64()), (Some("harness-parts"), Some(22)));
    // Delete asks once more before it deletes.
    live_click(&mut h, "dialog:harness_wire_specs:row:harness-parts/wire-hookup-26");
    live_click(&mut h, "dialog:harness_wire_specs:delete");
    assert_eq!(specs(&mut h, "hookup").len(), 1, "the first press only arms Delete");
    live_click(&mut h, "dialog:harness_wire_specs:delete");
    assert!(specs(&mut h, "hookup").is_empty());
    live_click(&mut h, "dialog:harness_wire_specs:close");
    assert!(handles(&mut h, "dialog:harness_wire_specs:").is_empty());
}

#[test]
fn type_dropdown_lists_own_specs_and_assigns_one() {
    let (_folder, mut h) = cable();
    command(&mut h, "app.wire_spec_save", hookup()).unwrap();
    for _ in 0..2 {
        edit(&mut h, "harness.add_plug", json!({"harness":"Cable A","kind":"connector","cavities":2}));
    }
    edit(&mut h, "harness.add_wire", json!({"harness":"Cable A","from":"X1:1","to":"X2:1","gauge":20,"color":"RD"}));
    let view = h.state().views.active.id().0;
    live_click(&mut h, "tab:View");
    live_click(&mut h, "toolbar:Panels:Properties");
    live_click(&mut h, &format!("browser:{view}:wire:W1"));
    live_click(&mut h, "harness.properties.type");
    let options = handles(&mut h, "harness.properties.type:");
    for key in ["harness-basics/wire-txl-22", "harness-parts/wire-hookup-26"] {
        assert!(options.contains(&format!("harness.properties.type:{key}")), "{key} in {options:?}");
    }
    live_click(&mut h, "harness.properties.type:harness-parts/wire-hookup-26");
    let wire = command(&mut h, "harness.inspect", json!({"harness":"Cable A"})).unwrap()["harness"]["wires"][0].clone();
    assert_eq!((wire["gauge"].clone(), wire["od_um"].as_i64(), wire["spec"]["mpn"].as_str()), (json!({"awg":26}), Some(1100), Some("HU-26")));
    let bom = command(&mut h, "harness.bom", json!({"harness":"Cable A"})).unwrap().to_string();
    assert!(bom.contains("HU-26") && bom.contains("Acme Wire"), "the BOM lists the spec: {bom}");
    command(&mut h, "edit.undo", json!({})).unwrap();
    let wire = command(&mut h, "harness.inspect", json!({"harness":"Cable A"})).unwrap()["harness"]["wires"][0].clone();
    assert_eq!(wire["gauge"], json!({"awg":20}), "the assignment is one undo step");
}
