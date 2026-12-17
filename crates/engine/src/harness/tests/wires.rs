//! Plugs, pin-to-pin wires and wire spec parts: designators, endpoint parsing, cavity checks,
//! item edits as one undo step each, and the bundled `harness-basics` library.
use crate::{
    CommandError, Session,
    harness::{
        commands::{ADD_PLUG, ADD_WIRE, CREATE, DELETE_ITEMS, INSPECT, SET_ITEM},
        model::{End, Gauge, PlugKind},
    },
    library::parts::Reference,
};
use serde_json::{Value, json};

/// Apply a revision-checked command exactly as GUI and MCP callers do.
fn apply(session: &mut Session, command: &str, mut params: Value) -> Result<Value, CommandError> {
    if !matches!(command, "project.new" | "edit.undo" | "edit.redo") {
        params["expected_revision"] = json!(session.revision());
    }
    session.execute_without_inspection(command, &params)
}

/// A new project with one harness `Cable A`.
fn cable() -> Session {
    let mut session = Session::default();
    apply(&mut session, "project.new", json!({})).unwrap();
    apply(&mut session, CREATE, json!({"name":"Cable A"})).unwrap();
    session
}

/// Add a plug to `Cable A` and return its designator.
fn plug(session: &mut Session, params: Value) -> String {
    let mut params = params;
    params["harness"] = json!("Cable A");
    let reply = apply(session, ADD_PLUG, params).unwrap();
    reply["plug"]["designator"].as_str().unwrap().to_owned()
}

/// Add a wire to `Cable A`.
fn wire(session: &mut Session, params: Value) -> Result<Value, CommandError> {
    let mut params = params;
    params["harness"] = json!("Cable A");
    apply(session, ADD_WIRE, params)
}

/// The harness `Cable A` as stored.
fn harness(session: &Session) -> crate::harness::Harness {
    session.snapshot().unwrap().harnesses().next().unwrap().clone()
}

/// X1 with 8 cavities, T1 with one, and W1 from X1:6 to T1:1 in black 20 AWG.
fn x1_t1_w1() -> Session {
    let mut s = cable();
    plug(&mut s, json!({"kind":"connector","cavities":8}));
    plug(&mut s, json!({"kind":"terminal"}));
    wire(&mut s, json!({"from":"X1:6","to":"T1:1","gauge":20,"color":"BK"})).unwrap();
    s
}

/// The refusal message, which starts with its stable harness reason.
#[track_caller]
fn refused(result: Result<Value, CommandError>, reason: &str) {
    let error = result.unwrap_err();
    assert!(matches!(error, CommandError::InvalidParams(ref message) if message.starts_with(reason)), "expected {reason}, got {error:?}");
}

#[test]
fn add_plug_allocates_designator_x1_x2() {
    let mut s = cable();
    assert_eq!(plug(&mut s, json!({"kind":"connector","cavities":2})), "X1");
    assert_eq!(plug(&mut s, json!({"kind":"connector","cavities":2})), "X2");
    assert_eq!(plug(&mut s, json!({"kind":"terminal"})), "T1");
    let stored = harness(&s);
    assert_eq!(stored.plugs.iter().map(|plug| plug.designator.as_str()).collect::<Vec<_>>(), ["T1", "X1", "X2"]);
    assert_eq!(stored.plug("T1").unwrap().kind, PlugKind::Terminal);
    assert_eq!(stored.plug("t1").unwrap().cavities.len(), 1);
    let revision = s.revision();
    refused(apply(&mut s, ADD_PLUG, json!({"harness":"Cable A","kind":"connector","designator":"x1"})), "harness.designator_in_use");
    assert_eq!(s.revision(), revision);
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert!(harness(&s).plug("T1").is_none(), "one add_plug is one undo step");
}

#[test]
fn add_plug_with_labels_sets_cavity_labels() {
    let mut s = cable();
    let labels = ["NC", "NC", "NC", "NC", "NC", "SIG-", "SIG+", "NC"];
    plug(&mut s, json!({"kind":"connector","cavities":8,"labels":labels,"description":"Generic 8-cavity housing"}));
    let stored = harness(&s);
    let x1 = stored.plug("X1").unwrap();
    assert_eq!(x1.cavities.iter().map(|cavity| cavity.name.as_str()).collect::<Vec<_>>(), ["1", "2", "3", "4", "5", "6", "7", "8"]);
    assert_eq!(x1.cavities.iter().map(|cavity| cavity.label.as_str()).collect::<Vec<_>>(), labels);
    assert_eq!(x1.item.description, "Generic 8-cavity housing");
    plug(&mut s, json!({"kind":"connector","cavities":["A","B"],"labels":["+"]}));
    let x2 = harness(&s).plug("X2").unwrap().clone();
    assert_eq!((x2.cavities[0].name.as_str(), x2.cavities[0].label.as_str(), x2.cavities[1].label.as_str()), ("A", "+", ""));
    refused(apply(&mut s, ADD_PLUG, json!({"harness":"Cable A","kind":"connector","cavities":2,"labels":["a","b","c"]})), "harness.invalid_cavities");
}

#[test]
fn add_wire_parses_endpoints() {
    let mut s = cable();
    plug(&mut s, json!({"kind":"connector","cavities":8}));
    plug(&mut s, json!({"kind":"terminal"}));
    let reply = wire(&mut s, json!({"from":"X1:6","to":"T1:1","gauge":20,"color":"BK","net":"SIG-"})).unwrap();
    assert_eq!(reply["wire"]["designator"], "W1");
    let stored = harness(&s);
    let w1 = stored.wire("W1").unwrap();
    assert_eq!(reply["wire"]["id"], w1.id.to_string());
    assert_eq!(w1.from, End::Cavity { plug: stored.plug("X1").unwrap().id, cavity: "6".into() });
    assert_eq!(w1.to, End::Cavity { plug: stored.plug("T1").unwrap().id, cavity: "1".into() });
    assert_eq!((w1.gauge, w1.color.as_str(), w1.net.as_deref()), (Gauge::Awg(20), "BK", Some("SIG-")));
    // A bare one-cavity plug names its cavity; a UUID names the plug.
    plug(&mut s, json!({"kind":"terminal"}));
    let x1 = harness(&s).plug("X1").unwrap().id;
    let reply = wire(&mut s, json!({"from":format!("{x1}:7"),"to":"T2","gauge":{"mm2_milli":500}})).unwrap();
    assert_eq!(reply["wire"]["designator"], "W2");
    assert_eq!(harness(&s).wire("W2").unwrap().gauge, Gauge::Mm2Milli(500));
    let inspected = s.execute(INSPECT, &json!({"harness":"Cable A"})).unwrap();
    assert_eq!(inspected["harness"]["wires"].as_array().unwrap().len(), 2);
}

#[test]
fn add_wire_refuses_unknown_cavity() {
    let mut s = x1_t1_w1();
    let revision = s.revision();
    refused(wire(&mut s, json!({"from":"X1:9","to":"T1:1","gauge":20})), "harness.unknown_cavity");
    refused(wire(&mut s, json!({"from":"X1","to":"X1:1","gauge":20})), "harness.unknown_cavity");
    refused(wire(&mut s, json!({"from":"X9:1","to":"X1:1","gauge":20})), "harness.unknown_item");
    refused(wire(&mut s, json!({"from":"X1:1","to":"X1:2"})), "harness.missing_gauge");
    assert_eq!(s.revision(), revision);
}

#[test]
fn add_wire_refuses_occupied_cavity() {
    let mut s = x1_t1_w1();
    let revision = s.revision();
    refused(wire(&mut s, json!({"from":"X1:6","to":"X1:1","gauge":20})), "harness.cavity_in_use");
    refused(wire(&mut s, json!({"from":"X1:1","to":"T1:1","gauge":20})), "harness.cavity_in_use");
    refused(wire(&mut s, json!({"from":"X1:1","to":"X1:1","gauge":20})), "harness.same_cavity");
    assert_eq!(s.revision(), revision);
}

#[test]
fn wire_spec_fills_gauge_from_library() {
    let mut s = cable();
    plug(&mut s, json!({"kind":"connector","cavities":2}));
    let spec = json!({"library":"harness-basics","id":"wire-txl-20","revision":1});
    wire(&mut s, json!({"from":"X1:1","to":"X1:2","spec":spec,"color":"GN"})).unwrap();
    let w1 = harness(&s).wire("W1").unwrap().clone();
    assert_eq!(w1.gauge, Gauge::Awg(20));
    assert_eq!(w1.od_um, Some(1330));
    assert_eq!(w1.spec.part.as_ref().map(|part| part.id.as_str()), Some("wire-txl-20"));
    assert!(!w1.spec.description.is_empty());
    apply(&mut s, SET_ITEM, json!({"harness":"Cable A","item":"W1","fields":{"spec":{"library":"harness-basics","id":"wire-gxl-18","revision":1}}}))
        .unwrap();
    let w1 = harness(&s).wire("W1").unwrap().clone();
    assert_eq!((w1.gauge, w1.od_um, w1.color.as_str()), (Gauge::Awg(18), Some(1830), "GN"));
    let housing = json!({"library":"harness-basics","id":"housing-generic-8","revision":1});
    refused(apply(&mut s, SET_ITEM, json!({"harness":"Cable A","item":"W1","fields":{"spec":housing}})), "harness.invalid_spec");
}

#[test]
fn set_item_changes_color_one_undo_step() {
    let mut s = x1_t1_w1();
    apply(&mut s, SET_ITEM, json!({"harness":"Cable A","item":"W1","fields":{"color":"GN"}})).unwrap();
    assert_eq!(harness(&s).wire("W1").unwrap().color, "GN");
    let revision = s.revision();
    apply(&mut s, SET_ITEM, json!({"harness":"Cable A","item":"W1","fields":{"color":"GN"}})).unwrap();
    assert_eq!(s.revision(), revision, "an unchanged value publishes nothing");
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert_eq!(harness(&s).wire("W1").unwrap().color, "BK");
    apply(&mut s, SET_ITEM, json!({"harness":"Cable A","item":"X1","fields":{"designator":"X10","labels":["A"]}})).unwrap();
    let stored = harness(&s);
    assert_eq!(stored.plug("X10").unwrap().cavities[0].label, "A");
    assert_eq!(stored.end_text(&stored.wire("W1").unwrap().from), "X10:6", "wires follow the plug by UUID");
}

#[test]
fn set_item_refuses_unknown_field() {
    let mut s = x1_t1_w1();
    let revision = s.revision();
    refused(apply(&mut s, SET_ITEM, json!({"harness":"Cable A","item":"W1","fields":{"foo":1}})), "harness.unknown_field");
    refused(apply(&mut s, SET_ITEM, json!({"harness":"Cable A","item":"X1","fields":{"color":"BK"}})), "harness.unknown_field");
    refused(apply(&mut s, SET_ITEM, json!({"harness":"Cable A","item":"W9","fields":{"color":"BK"}})), "harness.unknown_item");
    refused(apply(&mut s, SET_ITEM, json!({"harness":"Cable A","item":"W1","fields":{"designator":"X1"}})), "harness.designator_in_use");
    assert_eq!(s.revision(), revision);
}

#[test]
fn delete_plug_with_wire_refuses() {
    let mut s = x1_t1_w1();
    let revision = s.revision();
    refused(apply(&mut s, DELETE_ITEMS, json!({"harness":"Cable A","items":["X1"]})), "harness.item_in_use");
    assert_eq!(s.revision(), revision);
    apply(&mut s, DELETE_ITEMS, json!({"harness":"Cable A","items":["X1","W1"]})).unwrap();
    let stored = harness(&s);
    assert!(stored.plug("X1").is_none() && stored.wires.is_empty());
    assert!(stored.plug("T1").is_some());
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert!(harness(&s).wire("W1").is_some(), "one delete is one undo step");
}

#[test]
fn bundled_library_lists_harness_basics() {
    let s = Session::default();
    let sources = s.libraries().inspect().to_string();
    assert!(sources.contains("\"harness-basics\""), "{sources}");
    for id in ["wire-txl-20", "wire-txl-22", "wire-gxl-18", "housing-generic-8", "ring-terminal-m4"] {
        let reference = Reference { library: "harness-basics".into(), id: id.into(), revision: 1 };
        let part = s.libraries().resolve_part(&reference).unwrap_or_else(|error| panic!("{id}: {error}"));
        assert!(part.category.is_some(), "{id} has a category");
        assert!(part.definition.packages.is_empty(), "{id} has no package");
    }
}

#[test]
fn items_save_and_reopen_unchanged() {
    let s = x1_t1_w1();
    let project = s.snapshot().unwrap();
    let docs = crate::persistence::encode_documents(project.clone()).unwrap();
    let reopened = crate::persistence::decode_documents(&docs).unwrap();
    assert_eq!(reopened.harnesses().collect::<Vec<_>>(), project.harnesses().collect::<Vec<_>>());
    assert_eq!(crate::persistence::encode_documents(reopened).unwrap(), docs);
}
