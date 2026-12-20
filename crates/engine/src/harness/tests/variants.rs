//! Harness variants: a variant omits items or swaps their parts, and the BOM, the outputs and
//! the check of that variant see the filtered harness while the full harness stays unchanged.
use crate::{
    CommandError, Session,
    harness::commands::{ADD_VARIANT, ADD_WIRE, BOM, CHECK, EXPORT, IMPORT_WIREVIZ, INSPECT, MOVE_CONNECTIONS, SET_ITEM, SET_VARIANT, SET_WAYPOINTS},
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

/// The X1 cavity wire `name` starts on, as `variant` (or the full harness) reads it.
fn starts_on(session: &mut Session, name: &str, variant: Option<&str>) -> Option<String> {
    let harness = apply(session, INSPECT, json!({"variant":variant})).unwrap()["harness"].clone();
    let wire = harness["wires"].as_array().unwrap().iter().find(|wire| wire["designator"] == name)?.clone();
    Some(wire["from"]["cavity"]["cavity"].as_str().unwrap_or("open").to_owned())
}

/// The lead with `Variant 1` (no W2, so X1:7 is free there) and `Variant 2` (no W1).
fn two_variants() -> Session {
    let mut s = lookalike();
    apply(&mut s, ADD_VARIANT, json!({"name":"Variant 1","omit":["W2"]})).unwrap();
    apply(&mut s, ADD_VARIANT, json!({"name":"Variant 2","omit":["W1"]})).unwrap();
    s
}

#[test]
fn a_wire_end_moved_in_a_variant_stays_in_that_variant() {
    let mut s = two_variants();
    let checks = |s: &mut Session| [None, Some("Variant 1"), Some("Variant 2")].map(|variant| codes(s, variant));
    let clean = checks(&mut s);
    // X1:7 holds W2 in the full harness, so the full harness refuses the move.
    let error = apply(&mut s, SET_ITEM, json!({"item":"W1","fields":{"from":"X1:7"}})).unwrap_err();
    assert!(error.to_string().contains("harness.cavity_in_use"), "{error:?}");
    // Variant 1 has no W2: there the cavity is free, and the move is Variant 1's own.
    let before = s.revision();
    apply(&mut s, SET_ITEM, json!({"item":"W1","fields":{"from":"X1:7"},"variant":"Variant 1"})).unwrap();
    assert_eq!(s.revision(), before + 1, "one move is one revision");
    assert_eq!(starts_on(&mut s, "W1", Some("Variant 1")).as_deref(), Some("7"), "the move is in Variant 1");
    assert_eq!(starts_on(&mut s, "W1", None).as_deref(), Some("6"), "the full harness keeps W1 on X1:6");
    assert_eq!(starts_on(&mut s, "W2", None).as_deref(), Some("7"));
    assert_eq!((starts_on(&mut s, "W1", Some("Variant 2")), starts_on(&mut s, "W2", Some("Variant 2")).as_deref()), (None, Some("7")));
    assert_eq!(checks(&mut s), clean, "no build gains a finding");
    assert_eq!(export(&mut s, "bom", "tsv", None)["file"]["contents"], GOLDEN, "the full BOM is unchanged");
    // One undo step takes the move back, redo brings it again.
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert_eq!(starts_on(&mut s, "W1", Some("Variant 1")).as_deref(), Some("6"));
    s.execute("edit.redo", &json!({})).unwrap();
    assert_eq!(starts_on(&mut s, "W1", Some("Variant 1")).as_deref(), Some("7"));
    // Back on its own cavity the variant holds nothing of its own, so the stored file is as before.
    apply(&mut s, SET_ITEM, json!({"item":"W1","fields":{"from":"X1:6"},"variant":"Variant 1"})).unwrap();
    assert!(s.snapshot().unwrap().harnesses().next().unwrap().variants.iter().all(|variant| variant.ends.is_empty()));
    // Only the two ends of a wire can differ in a variant.
    let error = apply(&mut s, SET_ITEM, json!({"item":"W1","fields":{"color":"RD"},"variant":"Variant 1"})).unwrap_err();
    assert!(matches!(error, CommandError::InvalidParams(_)), "{error:?}");
    let error = apply(&mut s, SET_ITEM, json!({"item":"W1","fields":{"from":"X1:7"},"variant":"Nope"})).unwrap_err();
    assert!(error.to_string().contains("harness.unknown_variant"), "{error:?}");
}

#[test]
fn move_connections_in_a_variant_moves_only_that_variants_wires() {
    let mut s = two_variants();
    let error = apply(&mut s, MOVE_CONNECTIONS, json!({"from":"X1:6","to":"X1:7"})).unwrap_err();
    assert!(error.to_string().contains("harness.cavity_in_use"), "{error:?}");
    apply(&mut s, MOVE_CONNECTIONS, json!({"from":"X1:6","to":"X1:7","variant":"Variant 1"})).unwrap();
    assert_eq!(starts_on(&mut s, "W1", Some("Variant 1")).as_deref(), Some("7"));
    assert_eq!((starts_on(&mut s, "W1", None).as_deref(), starts_on(&mut s, "W2", None).as_deref()), (Some("6"), Some("7")));
    // In Variant 1 the cavity now holds W1, so a second move onto it is refused there.
    apply(&mut s, ADD_WIRE, json!({"from":"X1:1","to":"open","gauge":20})).unwrap();
    let error = apply(&mut s, MOVE_CONNECTIONS, json!({"from":"X1:1","to":"X1:7","variant":"Variant 1"})).unwrap_err();
    assert!(error.to_string().contains("harness.cavity_in_use"), "{error:?}");
    apply(&mut s, "edit.undo", json!({})).unwrap();
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert_eq!(starts_on(&mut s, "W1", Some("Variant 1")).as_deref(), Some("6"), "one move is one undo step");
}

#[test]
fn an_edit_that_would_put_two_wires_on_a_variants_cavity_is_refused() {
    let mut s = two_variants();
    // X1:3 is free in every build; Variant 1 moves W1 there.
    apply(&mut s, SET_ITEM, json!({"item":"W1","fields":{"from":"X1:3"},"variant":"Variant 1"})).unwrap();
    let error = apply(&mut s, ADD_WIRE, json!({"from":"X1:3","to":"open","gauge":20})).unwrap_err();
    assert!(error.to_string().contains("harness.cavity_in_use") && error.to_string().contains("Variant 1"), "{error:?}");
    // Variant 1 may not take W2 back while its W1 sits on W2's cavity.
    apply(&mut s, SET_ITEM, json!({"item":"W1","fields":{"from":"X1:7"},"variant":"Variant 1"})).unwrap();
    let error = apply(&mut s, SET_VARIANT, json!({"variant":"Variant 1","omit":[]})).unwrap_err();
    assert!(error.to_string().contains("harness.cavity_in_use"), "{error:?}");
    // A deleted wire leaves no end behind in a variant.
    apply(&mut s, crate::harness::commands::DELETE_ITEMS, json!({"items":["W1"]})).unwrap();
    assert!(s.snapshot().unwrap().harnesses().next().unwrap().variants.iter().all(|variant| variant.ends.is_empty()));
}

#[test]
fn bend_points_are_one_drawing_for_every_variant() {
    let mut s = two_variants();
    apply(&mut s, SET_WAYPOINTS, json!({"item":"W1","points":[[10_000,20_000]]})).unwrap();
    for variant in [None, Some("Variant 1")] {
        let harness = apply(&mut s, INSPECT, json!({"variant":variant})).unwrap()["harness"].clone();
        assert_eq!(harness["wires"][0]["waypoints"], json!([[10_000, 20_000]]), "{variant:?}");
    }
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert!(apply(&mut s, INSPECT, json!({"variant":"Variant 1"})).unwrap()["harness"]["wires"][0].get("waypoints").is_none());
}
