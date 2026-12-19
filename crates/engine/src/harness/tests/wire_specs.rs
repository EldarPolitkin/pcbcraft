//! Own wire specs: a wire spec is a native part of the harness wire category plus, when it names
//! a maker, a manufacturer part record with no package. `wire_spec_documents` builds the records
//! from the Wire specs form, `harness.catalog` lists them, and a wire that takes the spec copies
//! its gauge, outer diameter, manufacturer and MPN. Test specs use an invented maker.
use crate::{
    CommandError, Session,
    harness::{
        commands::{ADD_PLUG, ADD_WIRE, BOM, CATALOG, CREATE, INSPECT, SET_ITEM},
        library::wire_spec_documents,
    },
    library::sources::LOAD,
};
use serde_json::{Value, json};

/// Apply a command; edits carry the current revision and every harness command names `Lead`.
fn apply(session: &mut Session, command: &str, mut params: Value) -> Result<Value, CommandError> {
    if !matches!(command, BOM | INSPECT | CATALOG | LOAD | "project.new" | "edit.undo") {
        params["expected_revision"] = json!(session.revision());
    }
    if !matches!(command, CREATE | CATALOG | LOAD | "project.new" | "edit.undo") {
        params["harness"] = json!("Lead");
    }
    session.execute(command, &params)
}

/// The form of a 26 AWG spec with every field set.
fn form() -> Value {
    json!({
        "name":"Hookup 26", "gauge_awg":26, "cross_section_milli":129, "od_um":1100, "insulation":"ptfe", "temperature_c":200,
        "colors":["RD","BK","WH"], "price_per_m":"0.42", "manufacturer":"Acme Wire", "mpn":"HU-26", "description":"Hookup wire 26 AWG"
    })
}

/// A session with harness `Lead`, two plugs, and the library `mine` holding the spec of `form`.
fn session(form: &Value) -> Session {
    let mut s = Session::default();
    apply(&mut s, "project.new", json!({})).unwrap();
    let mut documents: serde_json::Map<String, Value> =
        wire_spec_documents("mine", "wire-hookup-26", 1, form).unwrap().into_iter().map(|(path, text)| (path, json!(text))).collect();
    documents.insert("library.json".into(), json!(json!({"format":"pcbcraft-library/1","id":"mine","name":"Mine","license":"MIT"}).to_string()));
    s.execute(LOAD, &json!({"source":"mine","documents":documents})).unwrap();
    apply(&mut s, CREATE, json!({"name":"Lead"})).unwrap();
    for _ in 0..2 {
        apply(&mut s, ADD_PLUG, json!({"kind":"connector","cavities":2})).unwrap();
    }
    s
}

/// The spec's part reference.
fn spec() -> Value {
    json!({"library":"mine","id":"wire-hookup-26","revision":1})
}

#[test]
fn wire_spec_documents_build_a_part_the_catalog_lists() {
    let mut s = session(&form());
    let rows = apply(&mut s, CATALOG, json!({"kind":"wire","query":"hookup"})).unwrap()["rows"].clone();
    assert_eq!(rows.as_array().unwrap().len(), 1, "{rows}");
    let row = &rows[0];
    assert_eq!(row["part"], spec());
    assert_eq!((row["name"].as_str(), row["gauge_awg"].as_i64(), row["cross_section_milli"].as_i64()), (Some("Hookup 26"), Some(26), Some(129)));
    assert_eq!((row["od_um"].as_i64(), row["insulation"].as_str(), row["temperature_c"].as_i64()), (Some(1100), Some("ptfe"), Some(200)));
    assert_eq!(row["colors"], json!(["RD", "BK", "WH"]));
    assert_eq!(row["price_per_m"], "0.42");
    assert_eq!((row["options"][0]["manufacturer"].as_str(), row["options"][0]["mpn"].as_str()), (Some("Acme Wire"), Some("HU-26")));
}

#[test]
fn a_wire_spec_carries_its_ppn_and_datasheet_link_like_a_component() {
    let mut full = form();
    full["ppn"] = json!("PPN-W0001");
    full["datasheet"] = json!("https://example.com/hu-26.pdf");
    let mut s = session(&full);
    let rows = apply(&mut s, CATALOG, json!({"kind":"wire","query":"PPN-W0001"})).unwrap()["rows"].clone();
    assert_eq!(rows.as_array().unwrap().len(), 1, "a wire spec is found by its PPN: {rows}");
    assert_eq!(rows[0]["options"], json!([{"manufacturer":"Acme Wire","mpn":"HU-26","ppn":"PPN-W0001","datasheet":"https://example.com/hu-26.pdf"}]));
    let refused = |change: Value| {
        let mut bad = full.clone();
        for (name, value) in change.as_object().unwrap() {
            bad[name] = value.clone();
        }
        wire_spec_documents("mine", "wire-x", 1, &bad).unwrap_err()
    };
    assert!(refused(json!({"datasheet":"C:/sheets/hu-26.pdf"})).contains("http"));
    assert!(refused(json!({"manufacturer":"","mpn":""})).contains("PPN"), "a PPN needs the maker and the MPN");
}

#[test]
fn catalog_lists_bundled_and_own_wire_specs() {
    let mut s = session(&form());
    let rows = apply(&mut s, CATALOG, json!({"kind":"wire"})).unwrap()["rows"].clone();
    let ids: Vec<&str> = rows.as_array().unwrap().iter().map(|row| row["part"]["id"].as_str().unwrap()).collect();
    for id in ["wire-gxl-18", "wire-txl-20", "wire-txl-22", "wire-hookup-26"] {
        assert!(ids.contains(&id), "{id} in {ids:?}");
    }
}

#[test]
fn a_spec_with_no_maker_has_no_manufacturer_part_record() {
    let mut plain = form();
    for field in ["manufacturer", "mpn"] {
        plain.as_object_mut().unwrap().remove(field);
    }
    let documents = wire_spec_documents("mine", "wire-hookup-26", 1, &plain).unwrap();
    assert_eq!(documents.iter().map(|(path, _)| path.as_str()).collect::<Vec<_>>(), ["parts/wire-hookup-26.json"]);
    let mut s = session(&plain);
    let rows = apply(&mut s, CATALOG, json!({"kind":"wire","query":"hookup"})).unwrap()["rows"].clone();
    assert_eq!(rows[0]["options"], json!([]));
}

#[test]
fn wire_spec_documents_refuse_bad_fields() {
    let refused = |change: Value| {
        let mut bad = form();
        for (name, value) in change.as_object().unwrap() {
            bad[name] = value.clone();
        }
        wire_spec_documents("mine", "wire-x", 1, &bad).unwrap_err()
    };
    assert!(refused(json!({"name":" "})).contains("name"));
    assert!(refused(json!({"gauge_awg":null,"cross_section_milli":null})).contains("gauge"));
    assert!(refused(json!({"gauge_awg":77})).contains("AWG"));
    assert!(refused(json!({"od_um":0})).contains("diameter"));
    assert!(refused(json!({"insulation":"wool"})).contains("insulation"));
    assert!(refused(json!({"colors":["RD","??"]})).contains("colour"));
    assert!(refused(json!({"price_per_m":"cheap"})).contains("price"));
    assert!(refused(json!({"mpn":""})).contains("MPN"), "a maker with no MPN is refused");
}

#[test]
fn set_item_spec_copies_gauge_od_manufacturer_and_mpn() {
    let mut s = session(&form());
    apply(&mut s, ADD_WIRE, json!({"from":"X1:1","to":"X2:1","gauge":20,"color":"RD"})).unwrap();
    apply(&mut s, SET_ITEM, json!({"item":"W1","fields":{"spec":spec()}})).unwrap();
    let wire = apply(&mut s, INSPECT, json!({})).unwrap()["harness"]["wires"][0].clone();
    assert_eq!(wire["gauge"], json!({"awg":26}));
    assert_eq!(wire["od_um"], 1100, "Fit reads the wire's outer diameter");
    assert_eq!((wire["spec"]["manufacturer"].as_str(), wire["spec"]["mpn"].as_str()), (Some("Acme Wire"), Some("HU-26")));
    assert_eq!(wire["spec"]["part"], spec());
    let bom = apply(&mut s, BOM, json!({})).unwrap();
    let row = bom["rows"].as_array().unwrap().iter().find(|row| row.to_string().contains("HU-26")).cloned();
    let row = row.unwrap_or_else(|| panic!("no HU-26 row in {bom}")).to_string();
    assert!(row.contains("Hookup wire 26 AWG") && row.contains("Acme Wire"), "{row}");
    apply(&mut s, "edit.undo", json!({})).unwrap();
    let wire = apply(&mut s, INSPECT, json!({})).unwrap()["harness"]["wires"][0].clone();
    assert_eq!(wire["gauge"], json!({"awg":20}), "one spec change is one undo step");
}

#[test]
fn add_wire_with_an_own_spec_takes_its_maker() {
    let mut s = session(&form());
    apply(&mut s, ADD_WIRE, json!({"from":"X1:1","to":"X2:1","spec":spec()})).unwrap();
    let wire = apply(&mut s, INSPECT, json!({})).unwrap()["harness"]["wires"][0].clone();
    assert_eq!((wire["gauge"].clone(), wire["spec"]["mpn"].as_str()), (json!({"awg":26}), Some("HU-26")));
}

#[test]
fn harness_wire_r2_keeps_r1_parts_valid() {
    let mut s = Session::default();
    apply(&mut s, "project.new", json!({})).unwrap();
    let rows = apply(&mut s, CATALOG, json!({"kind":"wire","query":"TXL 22"})).unwrap()["rows"].clone();
    assert_eq!(rows[0]["gauge_awg"], 22, "{rows}");
    assert_eq!(rows[0]["colors"], json!([]));
}
