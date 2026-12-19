//! Libraries > Components: own connectors, terminals, seals, coverings, clips, labels and wires
//! are native parts in the writable library `harness-parts`. `app.component_save` and
//! `app.component_delete` write them, and the Components window edits them, a tab per kind.
use super::{
    assembly_export::{command, live_click},
    harness_wire_specs::{cable, handles, type_into},
    *,
};

/// The rows of `harness.catalog` of `kind` that match `query`.
fn rows(h: &mut Harness<'_, PcbApp>, kind: &str, query: &str) -> Vec<Value> {
    let reply = h.state_mut().session.execute("harness.catalog", &json!({"kind":kind,"query":query})).unwrap();
    reply["rows"].as_array().cloned().unwrap_or_default()
}

/// A four cavity plug with every field the window has.
fn plug() -> Value {
    json!({
        "kind":"housing","name":"Test plug 4","manufacturer":"Acme","mpn":"TP-4","ppn":"PPN-T0001","description":"Test plug, 4 cavities",
        "family":"Test family","cavities":4,"rows":1,"pitch_um":2540,"gender":"socket","sealing":"unsealed","mates":"TH-4",
        "contacts":"TC-1, TC-2","datasheet":"https://example.com/tp-4.pdf","price":"0.42"
    })
}

#[test]
fn component_save_adds_a_connector_with_its_photo_and_datasheet_file() {
    let (folder, mut h) = cable();
    let photo = folder.path().join("plug.png");
    image::RgbaImage::from_pixel(8, 4, image::Rgba([200, 30, 30, 255])).save(&photo).unwrap();
    let sheet = folder.path().join("plug sheet.PDF");
    std::fs::write(&sheet, b"%PDF-1.4 test").unwrap();
    let mut form = plug();
    form["photo_file"] = json!(photo);
    form["datasheet_file"] = json!(sheet);
    command(&mut h, "app.component_save", form).unwrap();
    let found = rows(&mut h, "housing", "TP-4");
    assert_eq!(found.len(), 1, "{found:?}");
    let row = &found[0];
    assert_eq!(row["part"], json!({"library":"harness-parts","id":"housing-test-plug-4","revision":1}));
    assert_eq!((row["cavities"].as_i64(), row["rows"].as_i64(), row["pitch_um"].as_i64()), (Some(4), Some(1), Some(2540)));
    assert_eq!((row["family"].as_str(), row["price"].as_str(), row["gender"].as_str()), (Some("Test family"), Some("0.42"), Some("socket")));
    assert_eq!((row["mates"].clone(), row["contacts"].clone()), (json!(["TH-4"]), json!(["TC-1", "TC-2"])));
    assert_eq!(row["options"], json!([{"manufacturer":"Acme","mpn":"TP-4","ppn":"PPN-T0001","datasheet":"https://example.com/tp-4.pdf"}]));
    let root = folder.path().join("harness-parts");
    assert!(root.join("media/housing-test-plug-4.png").is_file() && root.join("datasheets/housing-test-plug-4.pdf").is_file());
    // The same name again is a second component, not an overwrite.
    command(&mut h, "app.component_save", plug()).unwrap();
    assert_eq!(rows(&mut h, "housing", "TP-4").len(), 2);
}

#[test]
fn component_save_takes_a_terminal_a_seal_a_covering_a_clip_and_a_label() {
    let (_folder, mut h) = cable();
    let parts = [
        json!({"kind":"contact","name":"Test ring","manufacturer":"Acme","mpn":"TR-6","stud_size":"M6","cross_section_min_milli":500,"cross_section_max_milli":1500}),
        json!({"kind":"accessory","name":"Test seal","manufacturer":"Acme","mpn":"TS-1"}),
        json!({"kind":"covering","name":"Test shrink","covering_kind":"heat-shrink","inner_d_max_um":12700,"wall_um":600}),
        json!({"kind":"clip","name":"Test clip","bundle_min_um":8000,"bundle_max_um":12000,"price":"0.1"}),
        json!({"kind":"label","name":"Test flag","max_characters":24,"bundle_max_um":9000}),
    ];
    for part in &parts {
        command(&mut h, "app.component_save", part.clone()).unwrap_or_else(|error| panic!("{part}: {error}"));
    }
    let one = |h: &mut Harness<'_, PcbApp>, kind: &str| {
        let found = rows(h, kind, "Test");
        assert_eq!(found.len(), 1, "{kind}: {found:?}");
        found[0].clone()
    };
    let ring = one(&mut h, "contact");
    assert_eq!(
        (ring["stud_size"].as_str(), ring["cross_section_min_milli"].as_i64(), ring["cross_section_max_milli"].as_i64()),
        (Some("M6"), Some(500), Some(1500))
    );
    assert_eq!(one(&mut h, "accessory")["accessory_kind"], "seal");
    let shrink = one(&mut h, "covering");
    assert_eq!(
        (shrink["covering_kind"].as_str(), shrink["inner_d_max_um"].as_i64(), shrink["wall_um"].as_i64()),
        (Some("heat-shrink"), Some(12700), Some(600))
    );
    let clip = one(&mut h, "clip");
    assert_eq!((clip["bundle_min_um"].as_i64(), clip["bundle_max_um"].as_i64(), clip["price"].as_str()), (Some(8000), Some(12000), Some("0.1")));
    assert_eq!(one(&mut h, "label")["max_characters"], 24);
}

#[test]
fn component_save_with_id_publishes_the_next_revision_and_refuses_bad_fields() {
    let (folder, mut h) = cable();
    command(&mut h, "app.component_save", plug()).unwrap();
    let mut changed = plug();
    changed["id"] = json!("housing-test-plug-4");
    changed["cavities"] = json!(6);
    command(&mut h, "app.component_save", changed.clone()).unwrap();
    let found = rows(&mut h, "housing", "TP-4");
    assert_eq!((found.len(), found[0]["part"]["revision"].as_i64(), found[0]["cavities"].as_i64()), (1, Some(2), Some(6)), "{found:?}");
    assert!(folder.path().join("harness-parts/parts/housing-test-plug-4.r1.json").is_file(), "the older revision stays");
    changed["datasheet"] = json!("C:/sheets/tp-4.pdf");
    let error = command(&mut h, "app.component_save", changed).unwrap_err();
    assert!(error.to_string().contains("http"), "{error}");
    assert_eq!(rows(&mut h, "housing", "TP-4")[0]["part"]["revision"], 2, "a refused form leaves the library as it was");
    // A wire spec is not a component, and a component is not a wire spec.
    command(&mut h, "app.wire_spec_save", json!({"name":"Hookup 26","gauge_awg":26})).unwrap();
    let wrong = command(&mut h, "app.component_save", json!({"kind":"housing","id":"wire-hookup-26","name":"X"})).unwrap_err();
    assert!(wrong.to_string().contains("no own component"), "{wrong}");
    assert!(command(&mut h, "app.wire_spec_delete", json!({"id":"housing-test-plug-4"})).is_err());
}

#[test]
fn component_save_takes_a_long_name_whose_cut_id_ends_on_a_word_break() {
    let (_folder, mut h) = cable();
    // 49 characters as a slug: a cut at 48 leaves a trailing "-", which no id may end with.
    let name = "Littelfuse inline ATO fuse holder with cover 20 A";
    let saved = command(&mut h, "app.component_save", json!({"kind":"accessory","name":name,"accessory_kind":"other"})).unwrap();
    let found = rows(&mut h, "accessory", "inline ATO");
    assert_eq!(found.len(), 1, "{saved} {found:?}");
    let id = found[0]["part"]["id"].as_str().unwrap();
    assert!(!id.ends_with('-') && id.starts_with("accessory-littelfuse-inline"), "{id}");
}

#[test]
fn component_delete_removes_an_own_component_and_its_files() {
    let (folder, mut h) = cable();
    let photo = folder.path().join("plug.png");
    image::RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 0, 255])).save(&photo).unwrap();
    let mut form = plug();
    form["photo_file"] = json!(photo);
    command(&mut h, "app.component_save", form).unwrap();
    assert!(command(&mut h, "app.component_delete", json!({"id":"housing-generic-8"})).is_err(), "a bundled part is refused");
    command(&mut h, "app.component_delete", json!({"id":"housing-test-plug-4"})).unwrap();
    assert!(rows(&mut h, "housing", "TP-4").is_empty());
    let root = folder.path().join("harness-parts");
    assert!(!root.join("parts/housing-test-plug-4.json").exists() && !root.join("media/housing-test-plug-4.png").exists());
}

#[test]
fn components_window_adds_a_terminal_and_copies_a_bundled_connector() {
    let (_folder, mut h) = cable();
    live_click(&mut h, "tab:Libraries");
    live_click(&mut h, "toolbar:Libraries:Components");
    let bundled = handles(&mut h, "dialog:harness_wire_specs:row:harness-basics/");
    assert!(!bundled.is_empty(), "the bundled connectors are listed");
    // A part with no MPN leaves out the empty detail, not "name  ·  ·  library".
    assert_eq!(h.query_all_by_label_contains("·    ·").count(), 0, "a list row shows an empty detail");
    // A bundled connector only reads; its copy is an own one with the same cavities.
    let first = rows(&mut h, "housing", "")
        .into_iter()
        .find(|row| bundled.contains(&format!("dialog:harness_wire_specs:row:harness-basics/{}", row["part"]["id"].as_str().unwrap())))
        .unwrap();
    live_click(&mut h, &format!("dialog:harness_wire_specs:row:harness-basics/{}", first["part"]["id"].as_str().unwrap()));
    live_click(&mut h, "dialog:harness_wire_specs:duplicate");
    live_click(&mut h, "dialog:harness_wire_specs:save");
    let copy = rows(&mut h, "housing", "copy");
    assert_eq!(copy.len(), 1, "{copy:?}");
    assert_eq!((copy[0]["part"]["library"].as_str(), copy[0]["cavities"].clone()), (Some("harness-parts"), first["cavities"].clone()));
    // A tab changes the list; the form of a terminal has its own fields.
    live_click(&mut h, "dialog:harness_wire_specs:kind:contact");
    type_into(&mut h, "Name", "Test ring");
    type_into(&mut h, "Manufacturer", "Acme");
    type_into(&mut h, "MPN", "TR-6");
    type_into(&mut h, "PPN", "PPN-T0002");
    type_into(&mut h, "Stud size", "M6");
    type_into(&mut h, "Wire from (mm²)", "0.5");
    type_into(&mut h, "Price", "0.08");
    live_click(&mut h, "dialog:harness_wire_specs:save");
    let ring = rows(&mut h, "contact", "TR-6");
    assert_eq!(ring.len(), 1, "{ring:?}");
    assert_eq!(
        (ring[0]["stud_size"].as_str(), ring[0]["cross_section_min_milli"].as_i64(), ring[0]["price"].as_str()),
        (Some("M6"), Some(500), Some("0.08"))
    );
    assert_eq!(ring[0]["options"][0]["ppn"], "PPN-T0002");
    assert!(handles(&mut h, "dialog:harness_wire_specs:row:").contains(&"dialog:harness_wire_specs:row:harness-parts/contact-test-ring".to_owned()));
}

#[test]
fn libraries_has_one_components_button_and_wires_are_a_kind_of_it() {
    let (folder, mut h) = cable();
    live_click(&mut h, "tab:Libraries");
    let buttons: Vec<String> = handles(&mut h, "toolbar:Libraries:").into_iter().filter(|name| !name.ends_with(":menu")).collect();
    assert_eq!(buttons, ["toolbar:Libraries:Components"], "one Libraries button");
    live_click(&mut h, "toolbar:Libraries:Components");
    // Every kind is a tab of the one window, Wires among them.
    for kind in ["housing", "contact", "accessory", "covering", "clip", "label", "wire"] {
        assert!(!handles(&mut h, &format!("dialog:harness_wire_specs:kind:{kind}")).is_empty(), "the {kind} tab");
    }
    live_click(&mut h, "dialog:harness_wire_specs:kind:wire");
    let listed = handles(&mut h, "dialog:harness_wire_specs:row:");
    assert!(listed.contains(&"dialog:harness_wire_specs:row:harness-basics/wire-txl-22".to_owned()), "the bundled wires are listed: {listed:?}");
    // Every label shows in full: the value column starts right of the longest label.
    // A label is merged into its field's node, so the form's left comes from the Choose button.
    let body = egui::TextStyle::Body.resolve(&h.ctx.global_style());
    let left = super::harness_workspace::rect_of(&mut h, "dialog:harness_wire_specs:datasheet_file:choose").left();
    for (label, field) in [("Manufacturer", "manufacturer"), ("Datasheet link", "datasheet"), ("Datasheet file", "datasheet_file")] {
        let width = h.ctx.fonts_mut(|fonts| fonts.layout_no_wrap(label.into(), body.clone(), egui::Color32::WHITE)).size().x;
        let value = super::harness_workspace::rect_of(&mut h, &format!("dialog:harness_wire_specs:{field}")).left();
        assert!(value - left >= width, "{label} ({width} wide at {left}) is cut by its value at {value}");
    }
    // A wire takes every component field and its own fields.
    type_into(&mut h, "Name", "Hookup 26");
    type_into(&mut h, "Manufacturer", "Acme Wire");
    type_into(&mut h, "MPN", "HU-26");
    type_into(&mut h, "PPN", "PPN-W0001");
    type_into(&mut h, "Description", "Hookup wire 26 AWG");
    live_click(&mut h, "dialog:harness_wire_specs:gauge");
    live_click(&mut h, "dialog:harness_wire_specs:gauge:26");
    type_into(&mut h, "OD (mm)", "1.1");
    live_click(&mut h, "dialog:harness_wire_specs:color:RD");
    type_into(&mut h, "Price per m", "0.42");
    type_into(&mut h, "Datasheet link", "https://example.com/hu-26.pdf");
    let photo = folder.path().join("wire.png");
    image::RgbaImage::from_pixel(8, 4, image::Rgba([200, 30, 30, 255])).save(&photo).unwrap();
    type_into(&mut h, "Photo file", photo.to_str().unwrap());
    live_click(&mut h, "dialog:harness_wire_specs:save");
    let wire = rows(&mut h, "wire", "HU-26");
    assert_eq!(wire.len(), 1, "{wire:?}");
    assert_eq!((wire[0]["gauge_awg"].as_i64(), wire[0]["od_um"].as_i64(), wire[0]["colors"].clone()), (Some(26), Some(1100), json!(["RD"])));
    assert_eq!(wire[0]["options"], json!([{"manufacturer":"Acme Wire","mpn":"HU-26","ppn":"PPN-W0001","datasheet":"https://example.com/hu-26.pdf"}]));
    assert!(folder.path().join("harness-parts/media/wire-hookup-26.png").is_file(), "the photo is kept beside the wire");
    // The saved wire shows its photo, and stays on the Wires tab.
    assert!(handles(&mut h, "dialog:harness_wire_specs:photo").contains(&"dialog:harness_wire_specs:photo".to_owned()), "the photo shows");
    assert!(handles(&mut h, "dialog:harness_wire_specs:row:").contains(&"dialog:harness_wire_specs:row:harness-parts/wire-hookup-26".to_owned()));
}

#[test]
fn component_save_takes_a_wire_and_component_delete_removes_it_with_its_files() {
    let (folder, mut h) = cable();
    let sheet = folder.path().join("hu-26.pdf");
    std::fs::write(&sheet, b"%PDF-1.4 test").unwrap();
    let wire = json!({
        "kind":"wire","name":"Hookup 26","gauge_awg":26,"od_um":1100,"insulation":"ptfe","temperature_c":200,"colors":"RD,BK",
        "price_per_m":"0.42","manufacturer":"Acme Wire","mpn":"HU-26","ppn":"PPN-W0001","datasheet_file":sheet
    });
    command(&mut h, "app.component_save", wire.clone()).unwrap();
    let found = rows(&mut h, "wire", "PPN-W0001");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!((found[0]["part"]["id"].as_str(), found[0]["colors"].clone()), (Some("wire-hookup-26"), json!(["RD", "BK"])));
    let root = folder.path().join("harness-parts");
    assert!(root.join("datasheets/wire-hookup-26.pdf").is_file());
    // app.wire_spec_save is the same save on the wire kind.
    command(&mut h, "app.wire_spec_save", json!({"id":"wire-hookup-26","name":"Hookup 26","gauge_awg":24})).unwrap();
    assert_eq!(rows(&mut h, "wire", "Hookup")[0]["part"]["revision"], 2);
    command(&mut h, "app.component_delete", json!({"id":"wire-hookup-26"})).unwrap();
    assert!(rows(&mut h, "wire", "Hookup").is_empty());
    assert!(!root.join("datasheets/wire-hookup-26.pdf").exists(), "the datasheet file goes with the wire");
}
