//! Where a plug and a splice stand on the wiring canvas, a clip moved along its segment, a
//! label's text, a shield's drain and termination, the shield in the BOM, and the wire lengths
//! the BOM lists on the sensor-node example, and the wiring sheet's dashes.
use crate::{
    CommandError, Session,
    harness::commands::{
        ADD_NODE, ADD_PLUG, ADD_SEGMENT, ADD_SPLICE, ADD_WIRE, AUTO_LAYOUT, BOM, CREATE, DRESS, EXPORT, GROUP, INSPECT, PLUG_FROM_BOARD, SET_ITEM,
    },
};
use serde_json::{Value, json};

const EXAMPLE: &[u8] = include_bytes!("../../../../../examples/sensor-node.pc");

/// Apply a revision-checked command on harness `Cable A`, as GUI and MCP callers do.
fn apply(session: &mut Session, command: &str, mut params: Value) -> Result<Value, CommandError> {
    if !matches!(command, "project.new" | "edit.undo" | INSPECT | BOM | EXPORT) {
        params["expected_revision"] = json!(session.revision());
    }
    if !matches!(command, "project.new" | "edit.undo" | CREATE) {
        params["harness"] = json!("Cable A");
    }
    session.execute(command, &params)
}

/// The refusal message, which holds its stable harness reason.
#[track_caller]
fn refused(result: Result<Value, CommandError>, reason: &str) {
    let error = result.unwrap_err();
    assert!(error.to_string().contains(reason), "expected {reason}, got {error:?}");
}

/// `Cable A`: X1 with 8 cavities, T1, T2 and T3, W1 X1:1-T1 BK, W2 X1:2-T2 RD and W3 X1:3-T3 GN.
fn cable() -> Session {
    let mut s = Session::default();
    s.execute("project.new", &json!({})).unwrap();
    apply(&mut s, CREATE, json!({"name":"Cable A"})).unwrap();
    apply(&mut s, ADD_PLUG, json!({"kind":"connector","cavities":8})).unwrap();
    for (index, color) in ["BK", "RD", "GN"].into_iter().enumerate() {
        apply(&mut s, ADD_PLUG, json!({"kind":"terminal"})).unwrap();
        apply(&mut s, ADD_WIRE, json!({"from":format!("X1:{}", index + 1),"to":format!("T{}", index + 1),"gauge":20,"color":color})).unwrap();
    }
    s
}

/// `Cable A` as `harness.inspect` reports it.
fn inspected(session: &mut Session) -> Value {
    apply(session, INSPECT, json!({})).unwrap()["harness"].clone()
}

/// The BOM row whose description is `description`, without its Id.
fn bom_row(session: &mut Session, description: &str) -> Option<Vec<String>> {
    let rows: Vec<Vec<String>> = serde_json::from_value(apply(session, BOM, json!({})).unwrap()["rows"].clone()).unwrap();
    rows.into_iter().find(|row| row[1] == description).map(|row| row[2..5].to_vec())
}

#[test]
fn set_item_puts_a_plug_on_the_canvas_and_null_puts_it_back() {
    let mut s = cable();
    assert!(inspected(&mut s)["plugs"][3].get("position").is_none(), "a new plug stands where the canvas puts it");
    apply(&mut s, SET_ITEM, json!({"item":"X1","fields":{"position":[120_000, 40_000]}})).unwrap();
    assert_eq!(inspected(&mut s)["plugs"][3]["position"], json!([120_000, 40_000]));
    s.execute("edit.undo", &json!({})).unwrap();
    assert!(inspected(&mut s)["plugs"][3].get("position").is_none(), "a move is one undo step");
    apply(&mut s, SET_ITEM, json!({"item":"X1","fields":{"position":[1_000, 2_000]}})).unwrap();
    apply(&mut s, SET_ITEM, json!({"item":"X1","fields":{"position":null}})).unwrap();
    assert!(inspected(&mut s)["plugs"][3].get("position").is_none(), "null hands the plug back to the canvas");
    assert!(apply(&mut s, SET_ITEM, json!({"item":"X1","fields":{"position":"left"}})).is_err());
}

#[test]
fn set_item_puts_a_splice_on_the_canvas() {
    let mut s = cable();
    apply(&mut s, ADD_SPLICE, json!({"wires":["W1","W2"]})).unwrap();
    assert!(inspected(&mut s)["splices"][0].get("position").is_none());
    apply(&mut s, SET_ITEM, json!({"item":"S1","fields":{"position":[300_000, 90_000],"description":"Crimp splice"}})).unwrap();
    let splice = inspected(&mut s)["splices"][0].clone();
    assert_eq!((splice["position"].clone(), splice["item"]["description"].clone()), (json!([300_000, 90_000]), json!("Crimp splice")));
    s.execute("edit.undo", &json!({})).unwrap();
    assert!(inspected(&mut s)["splices"][0].get("position").is_none(), "a move is one undo step");
    apply(&mut s, SET_ITEM, json!({"item":"S1","fields":{"position":[5, 6]}})).unwrap();
    apply(&mut s, SET_ITEM, json!({"item":"S1","fields":{"position":null}})).unwrap();
    assert!(inspected(&mut s)["splices"][0].get("position").is_none());
}

/// `cable()` with nodes N1 at X1 and N2 at T1, a 300 mm segment, clip K1 at 100 mm and label L1 at 50 mm.
fn dressed() -> Session {
    let mut s = cable();
    apply(&mut s, ADD_NODE, json!({"position":[0, 0],"at":"X1"})).unwrap();
    apply(&mut s, ADD_NODE, json!({"position":[300_000, 0],"at":"T1"})).unwrap();
    apply(&mut s, ADD_SEGMENT, json!({"from":"N1","to":"N2","length_um":300_000})).unwrap();
    apply(&mut s, DRESS, json!({"segment":"N1-N2","clip":{"at_um":100_000,"description":"Fir tree clip"}})).unwrap();
    apply(&mut s, DRESS, json!({"segment":"N1-N2","label":{"text":"LEAD-01","at_um":50_000}})).unwrap();
    s
}

#[test]
fn set_item_moves_a_clip_along_its_segment() {
    let mut s = dressed();
    apply(&mut s, SET_ITEM, json!({"item":"K1","fields":{"at_um":250_000}})).unwrap();
    assert_eq!(inspected(&mut s)["clips"][0]["at_um"], 250_000);
    refused(apply(&mut s, SET_ITEM, json!({"item":"K1","fields":{"at_um":300_001}})), "harness.range_outside_segment");
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(inspected(&mut s)["clips"][0]["at_um"], 100_000, "a move is one undo step");
    apply(&mut s, SET_ITEM, json!({"item":"K1","fields":{"designator":"K7","description":"Edge clip"}})).unwrap();
    let clip = inspected(&mut s)["clips"][0].clone();
    assert_eq!((clip["designator"].clone(), clip["item"]["description"].clone()), (json!("K7"), json!("Edge clip")));
    refused(apply(&mut s, SET_ITEM, json!({"item":"K7","fields":{"color":"RD"}})), "harness.unknown_field");
}

#[test]
fn set_item_changes_a_label_text_and_its_place() {
    let mut s = dressed();
    apply(&mut s, SET_ITEM, json!({"item":"L1","fields":{"text":"LEAD-02","at_um":120_000}})).unwrap();
    let label = inspected(&mut s)["labels"][0].clone();
    assert_eq!(label["text"], "LEAD-02");
    assert_eq!(label["on"]["segment"][1], 120_000);
    refused(apply(&mut s, SET_ITEM, json!({"item":"L1","fields":{"at_um":900_000}})), "harness.range_outside_segment");
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(inspected(&mut s)["labels"][0]["text"], "LEAD-01");
}

#[test]
fn set_item_sets_a_shield_drain_and_termination() {
    let mut s = cable();
    apply(&mut s, GROUP, json!({"kind":"shield","members":["W1","W2"]})).unwrap();
    apply(&mut s, SET_ITEM, json!({"item":"SH1","fields":{"drain":"W3","termination":"X1:8"}})).unwrap();
    let harness = inspected(&mut s);
    let shield = harness["groups"][0]["kind"]["shield"].clone();
    assert_eq!(shield["drain"], harness["wires"][2]["id"]);
    assert_eq!(shield["termination"]["cavity"]["cavity"], "8");
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(inspected(&mut s)["groups"][0]["kind"]["shield"], json!({"drain":null,"termination":"open"}), "one undo step");
    apply(&mut s, SET_ITEM, json!({"item":"SH1","fields":{"drain":"W3","termination":"X1:8"}})).unwrap();
    apply(&mut s, SET_ITEM, json!({"item":"SH1","fields":{"drain":null,"termination":"open"}})).unwrap();
    assert_eq!(inspected(&mut s)["groups"][0]["kind"]["shield"], json!({"drain":null,"termination":"open"}));
    refused(apply(&mut s, SET_ITEM, json!({"item":"SH1","fields":{"drain":"W9"}})), "harness.unknown_item");
    refused(apply(&mut s, SET_ITEM, json!({"item":"SH1","fields":{"termination":"X1:99"}})), "harness.unknown_cavity");
    apply(&mut s, GROUP, json!({"kind":"cable","members":["W3"]})).unwrap();
    refused(apply(&mut s, SET_ITEM, json!({"item":"C1","fields":{"drain":"W3"}})), "harness.unknown_field");
}

#[test]
fn bom_lists_a_shield_over_wires_and_not_one_over_a_cable() {
    let mut s = cable();
    for (wire, length) in [("W1", 1_200_000), ("W2", 800_000), ("W3", 500_000)] {
        apply(&mut s, SET_ITEM, json!({"item":wire,"fields":{"length_um":length}})).unwrap();
    }
    apply(&mut s, GROUP, json!({"kind":"shield","members":["W1","W2"],"description":"Braid, tinned copper","mpn":"BR-6"})).unwrap();
    assert_eq!(
        bom_row(&mut s, "Shield, Braid, tinned copper"),
        Some(vec!["1.2".to_owned(), "m".to_owned(), "SH1".to_owned()]),
        "as long as its longest wire"
    );
    apply(&mut s, GROUP, json!({"kind":"cable","members":["W3"]})).unwrap();
    apply(&mut s, GROUP, json!({"kind":"shield","members":["C1"]})).unwrap();
    assert_eq!(bom_row(&mut s, "Shield"), None, "a shielded cable is bought with its shield");
    assert!(bom_row(&mut s, "Cable, 1 x 20 AWG shielded").is_some());
    apply(&mut s, "harness.delete_items", json!({"items":["SH1"]})).unwrap();
    assert_eq!(bom_row(&mut s, "Shield, Braid, tinned copper"), None, "a removed shield leaves the BOM");
    s.execute("edit.undo", &json!({})).unwrap();
    assert!(bom_row(&mut s, "Shield, Braid, tinned copper").is_some(), "and undo brings it back");
}

#[test]
fn bom_wire_lengths_on_the_sensor_node_example() {
    let mut s = Session::default();
    s.open_snapshot(crate::persistence::decode_packed(EXAMPLE).unwrap().project);
    apply(&mut s, CREATE, json!({"name":"Cable A"})).unwrap();
    for footprint in ["J1", "J2", "J3"] {
        apply(&mut s, PLUG_FROM_BOARD, json!({"footprint":footprint})).unwrap();
    }
    apply(&mut s, ADD_WIRE, json!({"from":"X1:1","to":"X2:1","gauge":22,"color":"RD","length_um":250_000})).unwrap();
    apply(&mut s, ADD_WIRE, json!({"from":"X1:2","to":"X2:2","gauge":22,"color":"BK"})).unwrap();
    let length = |s: &mut Session, color: &str| bom_row(s, &format!("Wire, 22 AWG, {color}")).unwrap()[0].clone();
    assert_eq!(length(&mut s, "RD"), "0.25", "the set length");
    // The layout routes both wires: each is as long as its path.
    apply(&mut s, AUTO_LAYOUT, json!({})).unwrap();
    assert_eq!([length(&mut s, "RD"), length(&mut s, "BK")], ["0.25", "0.25"], "the routed length");
    apply(&mut s, SET_ITEM, json!({"item":"N1-N2","fields":{"length_um":450_000}})).unwrap();
    assert_eq!([length(&mut s, "RD"), length(&mut s, "BK")], ["0.45", "0.45"], "the routed length follows the segment");
    // A wire drawn after the layout is not routed yet: the BOM takes the path between its plugs.
    apply(&mut s, ADD_WIRE, json!({"from":"X2:3","to":"X3:1","gauge":22,"color":"GN"})).unwrap();
    apply(&mut s, ADD_SEGMENT, json!({"from":"N2","to":"N3","length_um":200_000})).unwrap();
    assert!(inspected(&mut s)["wires"][2]["path"].as_array().is_none_or(Vec::is_empty), "W3 is not routed");
    assert_eq!(length(&mut s, "GN"), "0.2", "the path between its plugs");
    let rows: Vec<Vec<String>> = serde_json::from_value(apply(&mut s, BOM, json!({})).unwrap()["rows"].clone()).unwrap();
    assert!(rows.iter().filter(|row| row[3] == "m").all(|row| row[2] != "0"), "no wire lists 0 m: {rows:?}");
}

#[test]
fn wiring_sheet_dashes_only_a_spare_wire() {
    let mut s = cable();
    let sheet = |s: &mut Session| apply(s, EXPORT, json!({"kind":"wiring_pdf","format":"pdf"})).unwrap()["file"].clone();
    let plain = sheet(&mut s);
    // A layout the wires are not routed on changes nothing: dashes mean spare, not unrouted.
    apply(&mut s, ADD_NODE, json!({"position":[0, 0],"at":"X1"})).unwrap();
    apply(&mut s, ADD_NODE, json!({"position":[300_000, 0],"at":"T1"})).unwrap();
    apply(&mut s, ADD_SEGMENT, json!({"from":"N1","to":"N2","length_um":300_000})).unwrap();
    assert!(inspected(&mut s)["wires"][0]["path"].as_array().is_none_or(Vec::is_empty), "W1 is not routed");
    assert_eq!(sheet(&mut s), plain, "an unrouted wire draws as a routed one");
    apply(&mut s, SET_ITEM, json!({"item":"W1","fields":{"spare":true}})).unwrap();
    assert_ne!(sheet(&mut s), plain, "a spare wire draws dashed");
}
