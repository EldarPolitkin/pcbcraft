//! Plugs made from board headers and board-to-plug mating: cavities and labels from the pads,
//! the mate kept by placement ID so a reference rename shows with no harness edit, and wire nets
//! derived from the mated pads.
use crate::{
    CommandError, PLACE_FOOTPRINT, PLACE_SYMBOL, Session,
    harness::commands::{ADD_PLUG, ADD_WIRE, CREATE, INSPECT, MATE, PLUG_FROM_BOARD, SET_ITEM},
    schematic::label_pins::LABEL_PINS,
};
use serde_json::{Value, json};

/// Apply a revision-checked command exactly as GUI and MCP callers do.
fn apply(session: &mut Session, command: &str, mut params: Value) -> Result<Value, CommandError> {
    if !matches!(command, "project.new" | "edit.undo" | "edit.redo") {
        params["expected_revision"] = json!(session.revision());
    }
    session.execute(command, &params)
}

/// A board project with a basic-components 4-pin header J1 on a 1x04 footprint whose pins carry
/// the nets A, B, GND and NC, and an empty harness `Cable A`.
fn board() -> Session {
    let mut s = Session::default();
    apply(&mut s, "project.new", json!({"create_board":true})).unwrap();
    apply(&mut s, PLACE_SYMBOL, json!({"definition":"header-4","x_nm":0,"y_nm":0})).unwrap();
    let symbol = s.project().unwrap().symbols()[0].id();
    let mapping = json!({"1":"1","2":"2","3":"3","4":"4"});
    apply(&mut s, PLACE_FOOTPRINT, json!({"symbol":symbol,"definition":"header-1x04-254","mapping":mapping,"x_nm":0,"y_nm":0})).unwrap();
    let pins: Vec<_> = ["A", "B", "GND", "NC"].iter().enumerate().map(|(index, name)| json!({"pin":(index + 1).to_string(),"name":name})).collect();
    apply(&mut s, LABEL_PINS, json!({"symbol":symbol,"pins":pins,"style":"local"})).unwrap();
    apply(&mut s, CREATE, json!({"name":"Cable A"})).unwrap();
    s
}

/// `params` on harness `Cable A`.
fn on_cable(mut params: Value) -> Value {
    params["harness"] = json!("Cable A");
    params
}

/// The harness `Cable A` as `harness.inspect` reports it.
fn inspect(session: &mut Session) -> Value {
    session.execute(INSPECT, &json!({"harness":"Cable A"})).unwrap()["harness"].clone()
}

/// The refusal message, which starts with its stable harness reason.
#[track_caller]
fn refused(result: Result<Value, CommandError>, reason: &str) {
    let error = result.unwrap_err();
    assert!(error.to_string().contains(reason), "expected {reason}, got {error:?}");
}

#[test]
fn plug_from_board_copies_pin_count_and_net_labels() {
    let mut s = board();
    let reply = apply(&mut s, PLUG_FROM_BOARD, on_cable(json!({"footprint":"J1"}))).unwrap();
    assert_eq!(reply["plug"]["designator"], "X1");
    let footprint = s.project().unwrap().boards().next().unwrap().footprints().next().unwrap().id;
    let plug = inspect(&mut s)["plugs"][0].clone();
    let cavities: Vec<_> = plug["cavities"].as_array().unwrap().iter().map(|cavity| (cavity["name"].clone(), cavity["label"].clone())).collect();
    assert_eq!(cavities, [("1", "A"), ("2", "B"), ("3", "GND"), ("4", "NC")].map(|(name, label)| (json!(name), json!(label))));
    assert_eq!(plug["mates"]["footprint"], json!(footprint));
    assert_eq!(plug["mates"]["reference"], "J1");
    assert_eq!(plug["mates"]["pin_map"], json!({"1":"1","2":"2","3":"3","4":"4"}));
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert_eq!(inspect(&mut s)["plugs"].as_array().map_or(0, Vec::len), 0, "one plug_from_board is one undo step");
}

#[test]
fn plug_from_board_refuses_unknown_footprint() {
    let mut s = board();
    let revision = s.revision();
    refused(apply(&mut s, PLUG_FROM_BOARD, on_cable(json!({"footprint":"J9"}))), "harness.unknown_footprint");
    assert_eq!(s.revision(), revision);
}

#[test]
fn plug_from_board_without_board_refuses() {
    let mut s = Session::default();
    apply(&mut s, "project.new", json!({})).unwrap();
    apply(&mut s, CREATE, json!({"name":"Cable A"})).unwrap();
    refused(apply(&mut s, PLUG_FROM_BOARD, on_cable(json!({"footprint":"J1"}))), "harness.no_board");
}

#[test]
fn mate_refuses_size_mismatch_without_pin_map() {
    let mut s = board();
    apply(&mut s, ADD_PLUG, on_cable(json!({"kind":"connector","cavities":8}))).unwrap();
    let revision = s.revision();
    refused(apply(&mut s, MATE, on_cable(json!({"plug":"X1","footprint":"J1"}))), "harness.pin_map_mismatch");
    assert_eq!(s.revision(), revision);
    refused(apply(&mut s, MATE, on_cable(json!({"plug":"X1","footprint":"J1","pin_map":{"9":"1"}}))), "harness.unknown_cavity");
    refused(apply(&mut s, MATE, on_cable(json!({"plug":"X1","footprint":"J1","pin_map":{"1":"7"}}))), "harness.unknown_pad");
    apply(&mut s, MATE, on_cable(json!({"plug":"X1","footprint":"J1","pin_map":{"5":"1","6":"2","7":"3","8":"4"}}))).unwrap();
    let plug = inspect(&mut s)["plugs"][0].clone();
    assert_eq!(plug["mates"]["reference"], "J1");
    assert_eq!(plug["mates"]["pin_map"], json!({"5":"1","6":"2","7":"3","8":"4"}));
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert!(inspect(&mut s)["plugs"][0].get("mates").is_none(), "one mate is one undo step");
}

#[test]
fn mate_survives_reference_rename() {
    let mut s = board();
    apply(&mut s, PLUG_FROM_BOARD, on_cable(json!({"footprint":"J1"}))).unwrap();
    let symbol = s.project().unwrap().symbols()[0].id();
    let stored = s.snapshot().unwrap().harnesses().next().unwrap().clone();
    apply(&mut s, "schematic.set_symbol_fields", json!({"symbol":symbol,"reference":"J5"})).unwrap();
    assert_eq!(inspect(&mut s)["plugs"][0]["mates"]["reference"], "J5");
    assert_eq!(s.snapshot().unwrap().harnesses().next().unwrap(), &stored, "the rename edits no harness");
}

#[test]
fn wire_net_is_derived_from_mated_cavity() {
    let mut s = board();
    apply(&mut s, PLUG_FROM_BOARD, on_cable(json!({"footprint":"J1"}))).unwrap();
    apply(&mut s, ADD_PLUG, on_cable(json!({"kind":"terminal"}))).unwrap();
    apply(&mut s, ADD_WIRE, on_cable(json!({"from":"X1:1","to":"T1:1","gauge":20}))).unwrap();
    assert_eq!(inspect(&mut s)["wires"][0]["net"], "A");
    assert!(s.snapshot().unwrap().harnesses().next().unwrap().wires[0].net.is_none(), "the net is derived, not stored");
}

#[test]
fn set_item_mates_null_unmates_in_one_undo_step() {
    let mut s = board();
    apply(&mut s, PLUG_FROM_BOARD, on_cable(json!({"footprint":"J1"}))).unwrap();
    // Only null is taken: a mate is made by harness.mate.
    refused(apply(&mut s, SET_ITEM, on_cable(json!({"item":"X1","fields":{"mates":"J1"}}))), "harness.unknown_field");
    apply(&mut s, SET_ITEM, on_cable(json!({"item":"X1","fields":{"mates":null}}))).unwrap();
    assert!(inspect(&mut s)["plugs"][0].get("mates").is_none(), "the plug is unmated");
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert_eq!(inspect(&mut s)["plugs"][0]["mates"]["reference"], "J1", "one unmate is one undo step");
}
