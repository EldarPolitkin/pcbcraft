//! Wire ends on a splice: a new wire that starts or ends on one, one wire end moved by
//! `harness.set_item`, every end on a cavity moved by `harness.move_connections`, and the splice
//! in the test netlist. Also the BOM listed per part.
use crate::{
    CommandError, Session,
    harness::commands::{ADD_PLUG, ADD_SPLICE, ADD_WIRE, BOM, CREATE, EXPORT, INSPECT, MOVE_CONNECTIONS, SET_ITEM},
};
use serde_json::{Value, json};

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

/// `Cable A`: X1 with 8 cavities and T1; W1 X1:1-open and W2 X1:2-open joined in splice S1, and
/// W3 X1:3-T1.
fn spliced() -> Session {
    let mut s = Session::default();
    s.execute("project.new", &json!({})).unwrap();
    apply(&mut s, CREATE, json!({"name":"Cable A"})).unwrap();
    apply(&mut s, ADD_PLUG, json!({"kind":"connector","cavities":8})).unwrap();
    apply(&mut s, ADD_PLUG, json!({"kind":"terminal"})).unwrap();
    for from in ["X1:1", "X1:2"] {
        apply(&mut s, ADD_WIRE, json!({"from":from,"to":"open","gauge":20,"color":"BK"})).unwrap();
    }
    apply(&mut s, ADD_SPLICE, json!({"wires":["W1","W2"]})).unwrap();
    apply(&mut s, ADD_WIRE, json!({"from":"X1:3","to":"T1","gauge":20,"color":"RD"})).unwrap();
    s
}

/// The wire `designator` of `Cable A` as `harness.inspect` reports it.
fn wire(session: &mut Session, designator: &str) -> Value {
    let harness = apply(session, INSPECT, json!({})).unwrap()["harness"].clone();
    harness["wires"].as_array().unwrap().iter().find(|wire| wire["designator"] == designator).cloned().unwrap()
}

/// The ID of splice S1.
fn s1(session: &mut Session) -> Value {
    apply(session, INSPECT, json!({})).unwrap()["harness"]["splices"][0]["id"].clone()
}

#[test]
fn a_wire_starts_or_ends_on_a_splice_and_the_netlist_lists_the_splice() {
    let mut s = spliced();
    let splice = s1(&mut s);
    apply(&mut s, ADD_WIRE, json!({"from":"X1:4","to":"S1","gauge":20})).unwrap();
    apply(&mut s, ADD_WIRE, json!({"from":"S1","to":"X1:5","gauge":20})).unwrap();
    assert_eq!(wire(&mut s, "W4")["to"], json!({"splice":{"splice":splice}}));
    assert_eq!(wire(&mut s, "W5")["from"], json!({"splice":{"splice":splice}}));
    let reply = apply(&mut s, EXPORT, json!({"kind":"test_netlist","format":"csv"})).unwrap();
    let csv = reply["file"]["contents"].as_str().unwrap();
    let (endpoints, pairs) = csv.split_once("From,To").unwrap();
    for endpoint in ["W1,X1:1", "W1,X1:2", "W1,X1:4", "W1,X1:5", "W1,S1"] {
        assert!(endpoints.contains(endpoint), "the net of S1 lists {endpoint}: {csv}");
    }
    assert!(!pairs.contains("S1"), "a tester probes cavities, not a splice: {csv}");
}

#[test]
fn set_item_moves_one_wire_end_to_a_splice_in_one_undo_step() {
    let mut s = spliced();
    let splice = s1(&mut s);
    apply(&mut s, SET_ITEM, json!({"item":"W3","fields":{"to":"S1"}})).unwrap();
    assert_eq!(wire(&mut s, "W3")["to"], json!({"splice":{"splice":splice}}));
    assert_eq!(wire(&mut s, "W3")["from"]["cavity"]["cavity"], "3", "the other end stays");
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert!(wire(&mut s, "W3")["to"].get("cavity").is_some(), "one move is one undo step");
    // An end moves to a free cavity too, and never to a cavity that holds a wire.
    apply(&mut s, SET_ITEM, json!({"item":"W3","fields":{"from":"X1:8"}})).unwrap();
    assert_eq!(wire(&mut s, "W3")["from"]["cavity"]["cavity"], "8");
    let taken = apply(&mut s, SET_ITEM, json!({"item":"W3","fields":{"from":"X1:1"}})).unwrap_err();
    assert!(taken.to_string().contains("harness.cavity_in_use"), "{taken:?}");
    let same = apply(&mut s, SET_ITEM, json!({"item":"W1","fields":{"from":"S1"}})).unwrap_err();
    assert!(same.to_string().contains("harness.same_cavity"), "{same:?}");
}

#[test]
fn move_connections_moves_a_cavitys_wire_ends_to_a_splice() {
    let mut s = spliced();
    let splice = s1(&mut s);
    apply(&mut s, MOVE_CONNECTIONS, json!({"from":"T1","to":"S1"})).unwrap();
    assert_eq!(wire(&mut s, "W3")["to"], json!({"splice":{"splice":splice}}));
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert!(wire(&mut s, "W3")["to"].get("cavity").is_some(), "one move is one undo step");
    let twice = apply(&mut s, MOVE_CONNECTIONS, json!({"from":"X1:1","to":"S1"})).unwrap_err();
    assert!(twice.to_string().contains("harness.same_cavity"), "W1 already ends on S1: {twice:?}");
    let from_splice = apply(&mut s, MOVE_CONNECTIONS, json!({"from":"S1","to":"X1:7"})).unwrap_err();
    assert!(from_splice.to_string().contains("plug cavity"), "{from_splice:?}");
}

#[test]
fn bom_lists_one_row_per_part_when_not_grouped() {
    let mut s = spliced();
    let rows =
        |s: &mut Session, params: Value| -> Vec<Vec<String>> { serde_json::from_value(apply(s, BOM, params).unwrap()["rows"].clone()).unwrap() };
    let grouped = rows(&mut s, json!({}));
    let black = grouped.iter().find(|row| row[1] == "Wire, 20 AWG, BK").unwrap();
    assert_eq!(black[4], "W1, W2", "equal wires share a grouped row");
    assert_eq!(rows(&mut s, json!({"grouped":true})), grouped, "grouped is the default");
    let parts = rows(&mut s, json!({"grouped":false}));
    let designators: Vec<&str> = parts.iter().filter(|row| row[1] == "Wire, 20 AWG, BK").map(|row| row[4].as_str()).collect();
    assert_eq!(designators, ["W1", "W2"], "one row per wire: {parts:?}");
    assert_eq!(parts.iter().map(|row| row[0].clone()).collect::<Vec<_>>(), (1..=parts.len()).map(|id| id.to_string()).collect::<Vec<_>>());
}
