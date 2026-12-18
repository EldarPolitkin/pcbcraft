//! Harness variants: a variant omits items or swaps their parts, and the BOM, the outputs and
//! the check of that variant see the filtered harness while the full harness stays unchanged.
use crate::{
    CommandError, Session,
    harness::commands::{ADD_VARIANT, BOM, CHECK, EXPORT, IMPORT_WIREVIZ, INSPECT, SET_VARIANT},
};
use serde_json::{Value, json};

const LOOKALIKE: &str = include_str!("../../../tests/fixtures/harness/ant-lookalike.yml");
const GOLDEN: &str = include_str!("../../../tests/fixtures/harness/ant-lookalike.bom.tsv");

/// Apply a command on harness `Lead` exactly as GUI and MCP callers do; edits are revision checked.
fn apply(session: &mut Session, command: &str, mut params: Value) -> Result<Value, CommandError> {
    if !matches!(command, "edit.undo" | BOM | EXPORT | CHECK | INSPECT) {
        params["expected_revision"] = json!(session.revision());
    }
    if command != IMPORT_WIREVIZ && command != "edit.undo" && params.get("harness").is_none() {
        params["harness"] = json!("Lead");
    }
    session.execute(command, &params)
}

/// The look-alike lead imported as harness `Lead`.
fn lookalike() -> Session {
    let mut session = Session::default();
    session.execute("project.new", &json!({})).unwrap();
    apply(&mut session, IMPORT_WIREVIZ, json!({"name":"Lead","yaml":LOOKALIKE})).unwrap();
    session
}

/// The BOM descriptions of `Lead`, of `variant` when given.
fn descriptions(session: &mut Session, variant: Option<&str>) -> Vec<String> {
    let rows = apply(session, BOM, json!({"variant":variant})).unwrap()["rows"].clone();
    let rows: Vec<Vec<String>> = serde_json::from_value(rows).unwrap();
    rows.into_iter().map(|row| row[1].clone()).collect()
}

/// The `harness.export` text of `kind` as csv or tsv, of `variant` when given.
fn export(session: &mut Session, kind: &str, format: &str, variant: Option<&str>) -> Value {
    apply(session, EXPORT, json!({"kind":kind,"format":format,"variant":variant})).unwrap()
}

/// The check codes of `Lead`, of `variant` when given.
fn codes(session: &mut Session, variant: Option<&str>) -> Vec<String> {
    let report = apply(session, CHECK, json!({"variant":variant})).unwrap();
    report["findings"].as_array().unwrap().iter().map(|finding| finding["code"].as_str().unwrap().to_owned()).collect()
}

#[test]
fn add_variant_omits_wire_from_bom_and_outputs() {
    let mut s = lookalike();
    let before = s.revision();
    apply(&mut s, ADD_VARIANT, json!({"name":"Short","omit":["W2"]})).unwrap();
    assert!(s.revision() > before);
    let short = descriptions(&mut s, Some("Short"));
    assert!(!short.iter().any(|description| description.contains("GN")), "{short:?}");
    assert!(short.iter().any(|description| description.contains("BK")), "{short:?}");
    assert_eq!(export(&mut s, "bom", "tsv", None)["file"]["contents"], GOLDEN, "the full BOM is unchanged");
    let file = export(&mut s, "bom", "tsv", Some("Short"))["file"].clone();
    assert_eq!(file["name"], "Lead-Short-bom.tsv");
    assert!(!file["contents"].as_str().unwrap().contains("W2"));
    let cut = export(&mut s, "cut_list", "csv", Some("Short"))["file"]["contents"].as_str().unwrap().to_owned();
    assert!(cut.contains("W1,") && !cut.contains("W2,"), "{cut}");
    let full =
        crate::harness::outputs::formboard::pages(s.snapshot().unwrap().harnesses().next().unwrap(), &crate::library::sources::Catalog::bundled())
            .unwrap();
    let short = s.snapshot().unwrap().harnesses().next().unwrap().for_variant("Short").unwrap();
    assert!(short.wires.iter().all(|wire| wire.designator != "W2"));
    assert!(
        crate::harness::outputs::formboard::pages(&short, &crate::library::sources::Catalog::bundled()).unwrap().len() < full.len(),
        "the 6 m W2 leaves the formboard"
    );
    let inspected = apply(&mut s, INSPECT, json!({"variant":"Short"})).unwrap();
    assert_eq!(inspected["harness"]["wires"].as_array().unwrap().len(), 1);
    // One undo step removes the variant.
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert!(s.snapshot().unwrap().harnesses().next().unwrap().variants.is_empty());
}

#[test]
fn variant_replace_swaps_part_in_bom() {
    let mut s = lookalike();
    let housing = json!({"part":{"library":"harness-basics","id":"housing-sealed-4","revision":1},"description":"Generic sealed 4-way housing","manufacturer":"Example Connectors","mpn":"EXC-4S-002"});
    apply(&mut s, ADD_VARIANT, json!({"name":"Sealed","replace":{"X1":housing}})).unwrap();
    let rows = apply(&mut s, BOM, json!({"variant":"Sealed"})).unwrap()["rows"].clone();
    let rows: Vec<Vec<String>> = serde_json::from_value(rows).unwrap();
    let x1 = rows.iter().find(|row| row[4] == "X1" && row[1].starts_with("Connector")).unwrap();
    assert_eq!((x1[1].as_str(), x1[6].as_str()), ("Connector, Generic sealed 4-way housing, 8 pins", "EXC-4S-002"));
    assert!(descriptions(&mut s, None).iter().any(|description| description.contains("8-way receptacle")), "the full harness keeps X1's part");
    // set_variant replaces the omit and replace sets and can rename.
    apply(&mut s, SET_VARIANT, json!({"variant":"sealed","name":"Sealed lead","replace":{}})).unwrap();
    assert!(descriptions(&mut s, Some("Sealed lead")).iter().any(|description| description.contains("8-way receptacle")));
    apply(&mut s, SET_VARIANT, json!({"variant":"Sealed lead","delete":true})).unwrap();
    assert!(s.snapshot().unwrap().harnesses().next().unwrap().variants.is_empty());
}

#[test]
fn variant_check_runs_on_filtered_harness() {
    let mut s = lookalike();
    apply(&mut s, ADD_VARIANT, json!({"name":"No T2","omit":["T2"]})).unwrap();
    assert!(!codes(&mut s, None).contains(&"open_end".to_owned()));
    let report = apply(&mut s, CHECK, json!({"variant":"No T2"})).unwrap();
    let open: Vec<&Value> = report["findings"].as_array().unwrap().iter().filter(|finding| finding["code"] == "open_end").collect();
    assert_eq!(open.len(), 1, "{report}");
    assert_eq!(open[0]["designators"], json!(["W2"]));
}

#[test]
fn variant_refuses_unknown_item() {
    let mut s = lookalike();
    let error = apply(&mut s, ADD_VARIANT, json!({"name":"Bad","omit":["W9"]})).unwrap_err();
    assert!(matches!(error, CommandError::InvalidParams(ref message) if message.starts_with("harness.unknown_item")), "{error:?}");
    let error = apply(&mut s, BOM, json!({"variant":"Nope"})).unwrap_err();
    assert!(matches!(error, CommandError::InvalidParams(ref message) if message.starts_with("harness.unknown_variant")), "{error:?}");
    apply(&mut s, ADD_VARIANT, json!({"name":"Short","omit":["W2"]})).unwrap();
    let error = apply(&mut s, ADD_VARIANT, json!({"name":"short"})).unwrap_err();
    assert!(matches!(error, CommandError::InvalidParams(ref message) if message.starts_with("harness.duplicate_variant")), "{error:?}");
}

#[test]
fn deleting_an_item_drops_it_from_variants() {
    let mut s = lookalike();
    apply(&mut s, ADD_VARIANT, json!({"name":"Short","omit":["W2"]})).unwrap();
    apply(&mut s, crate::harness::commands::DELETE_ITEMS, json!({"items":["W2"]})).unwrap();
    assert!(s.snapshot().unwrap().harnesses().next().unwrap().variants[0].omit.is_empty());
}
