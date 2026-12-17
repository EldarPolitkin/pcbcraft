//! Nodes, segments and typed lengths: a harness layout is a tree of nodes joined by segments, a
//! routed wire's length is the sum of its segments, and each edit is one undo step.
use crate::{
    CommandError, Session,
    harness::{
        commands::{ADD_NODE, ADD_SEGMENT, BOM, IMPORT_WIREVIZ, INSPECT, ROUTE_WIRE, SET_ITEM},
        model::LengthSource,
    },
};
use serde_json::{Value, json};

const LOOKALIKE: &str = include_str!("../../../tests/fixtures/harness/ant-lookalike.yml");

/// Apply a revision-checked command exactly as GUI and MCP callers do.
fn apply(session: &mut Session, command: &str, mut params: Value) -> Result<Value, CommandError> {
    if !matches!(command, "project.new" | "edit.undo" | INSPECT | BOM) {
        params["expected_revision"] = json!(session.revision());
    }
    if !matches!(command, "project.new" | "edit.undo" | IMPORT_WIREVIZ) && params.get("harness").is_none() {
        params["harness"] = json!("Lead");
    }
    session.execute(command, &params)
}

/// The refusal message, which starts with its stable harness reason.
#[track_caller]
fn refused(result: Result<Value, CommandError>, reason: &str) {
    let error = result.unwrap_err();
    assert!(matches!(error, CommandError::InvalidParams(ref message) if message.starts_with(reason)), "expected {reason}, got {error:?}");
}

/// The look-alike lead `Lead` (W1 X1:6-T1 1.2 m, W2 X1:7-T2 6 m, both typed).
fn lead() -> Session {
    let mut s = Session::default();
    s.execute("project.new", &json!({})).unwrap();
    apply(&mut s, IMPORT_WIREVIZ, json!({"name":"Lead","yaml":LOOKALIKE})).unwrap();
    s
}

/// `lead` laid out as a Y: N1 at X1, branch N2, N3 at T1 and N4 at T2, with segments
/// N1-N2 300 mm, N2-N3 900 mm (+5/-2 mm) and N2-N4 5700 mm.
fn y_lead() -> Session {
    let mut s = lead();
    apply(&mut s, ADD_NODE, json!({"position":[0,0],"at":"X1"})).unwrap();
    apply(&mut s, ADD_NODE, json!({"position":[300_000,0]})).unwrap();
    apply(&mut s, ADD_NODE, json!({"position":[900_000,-300_000],"at":"T1"})).unwrap();
    apply(&mut s, ADD_NODE, json!({"position":[900_000,300_000],"at":"T2"})).unwrap();
    apply(&mut s, ADD_SEGMENT, json!({"from":"N1","to":"N2","length_um":300_000})).unwrap();
    apply(&mut s, ADD_SEGMENT, json!({"from":"N2","to":"N3","length_um":900_000,"plus_um":5_000,"minus_um":2_000})).unwrap();
    apply(&mut s, ADD_SEGMENT, json!({"from":"N2","to":"N4","length_um":5_700_000})).unwrap();
    s
}

/// The stored harness `Lead`.
fn stored(session: &Session) -> crate::harness::Harness {
    session.snapshot().unwrap().harnesses().next().unwrap().clone()
}

/// Wire `designator` of the stored `Lead`.
fn wire(session: &Session, designator: &str) -> crate::harness::model::Wire {
    stored(session).wires.into_iter().find(|wire| wire.designator == designator).unwrap()
}

#[test]
fn add_node_and_segment_build_a_tree() {
    let s = y_lead();
    let harness = stored(&s);
    let names: Vec<_> = harness.nodes.iter().map(|node| node.name.as_str()).collect();
    assert_eq!(names, ["N1", "N2", "N3", "N4"]);
    let x1 = harness.plug("X1").unwrap().id;
    assert_eq!(harness.nodes[0].at, Some(crate::harness::model::NodeAt::Plug(x1)));
    let segments: Vec<_> = harness.segments.iter().map(|segment| (harness.segment_name(segment), segment.length.nominal_um)).collect();
    assert_eq!(segments, [("N1-N2".to_owned(), 300_000), ("N2-N3".to_owned(), 900_000), ("N2-N4".to_owned(), 5_700_000)]);
    // The reply names the new node and segment, as add_plug names its plug.
    let mut s = s;
    let reply = apply(&mut s, ADD_NODE, json!({"position":[0,500_000]})).unwrap();
    assert_eq!(reply["node"]["designator"], "N5");
    let reply = apply(&mut s, ADD_SEGMENT, json!({"from":"N4","to":"N5","length_um":100_000})).unwrap();
    assert_eq!(reply["segment"]["designator"], "N4-N5");
}

#[test]
fn segment_refuses_cycle() {
    let mut s = y_lead();
    refused(apply(&mut s, ADD_SEGMENT, json!({"from":"N3","to":"N4","length_um":1_000})), "harness.topology_cycle");
    refused(apply(&mut s, ADD_SEGMENT, json!({"from":"N2","to":"N1","length_um":1_000})), "harness.topology_cycle");
}

#[test]
fn segment_refuses_self_loop() {
    let mut s = y_lead();
    refused(apply(&mut s, ADD_SEGMENT, json!({"from":"N2","to":"N2","length_um":1_000})), "harness.topology_cycle");
}

#[test]
fn route_wire_sets_path_and_path_length() {
    let mut s = y_lead();
    apply(&mut s, ROUTE_WIRE, json!({"wire":"W1","segments":["N1-N2","N2-N3"]})).unwrap();
    let w1 = wire(&s, "W1");
    let length = w1.length.unwrap();
    assert_eq!((length.source, length.nominal_um), (LengthSource::Path, 1_200_000));
    assert_eq!(w1.path.len(), 2);
    // Without segments the route is the one tree path between the wire's end nodes.
    apply(&mut s, ROUTE_WIRE, json!({"wire":"W2"})).unwrap();
    let w2 = wire(&s, "W2");
    assert_eq!((w2.length.unwrap().source, w2.length.unwrap().nominal_um, w2.path.len()), (LengthSource::Path, 6_000_000, 2));
    // The BOM length of a routed wire is its path length.
    let rows: Vec<Vec<String>> = serde_json::from_value(apply(&mut s, BOM, json!({})).unwrap()["rows"].clone()).unwrap();
    assert!(rows.iter().any(|row| row[1] == "Wire, 20 AWG, BK" && row[2] == "1.2"), "{rows:?}");
    assert!(rows.iter().any(|row| row[1] == "Wire, 20 AWG, GN" && row[2] == "6"), "{rows:?}");
}

#[test]
fn route_wire_refuses_disconnected_path() {
    let mut s = y_lead();
    // N1-N2 then N2-N4 is connected; N1-N2 then N1-N2 again is not a path either.
    refused(apply(&mut s, ROUTE_WIRE, json!({"wire":"W1","segments":["N2-N3","N1-N2","N2-N4"]})), "harness.path_gap");
    refused(apply(&mut s, ROUTE_WIRE, json!({"wire":"W1","segments":["N1-N2","N1-N2"]})), "harness.path_gap");
    // A node with no segment to the rest leaves no tree path to route on.
    apply(&mut s, crate::harness::commands::ADD_PLUG, json!({"kind":"terminal"})).unwrap();
    apply(&mut s, crate::harness::commands::ADD_WIRE, json!({"from":"X1:1","to":"T3","gauge":20})).unwrap();
    apply(&mut s, ADD_NODE, json!({"position":[0,900_000],"at":"T3"})).unwrap();
    refused(apply(&mut s, ROUTE_WIRE, json!({"wire":"W3"})), "harness.path_gap");
}

#[test]
fn route_wire_refuses_path_that_misses_wire_ends() {
    let mut s = y_lead();
    // W1 runs X1 (N1) to T1 (N3); N1-N2-N4 ends at T2.
    refused(apply(&mut s, ROUTE_WIRE, json!({"wire":"W1","segments":["N1-N2","N2-N4"]})), "harness.path_ends");
    refused(apply(&mut s, ROUTE_WIRE, json!({"wire":"W1","segments":["N1-N2"]})), "harness.path_ends");
    // The path may be given from either end.
    apply(&mut s, ROUTE_WIRE, json!({"wire":"W1","segments":["N2-N3","N1-N2"]})).unwrap();
    assert_eq!(wire(&s, "W1").length.unwrap().nominal_um, 1_200_000);
}

#[test]
fn typed_length_wins_until_routed() {
    let mut s = y_lead();
    let typed = wire(&s, "W1").length.unwrap();
    assert_eq!((typed.source, typed.nominal_um), (LengthSource::Typed, 1_200_000));
    apply(&mut s, SET_ITEM, json!({"item":"W1","fields":{"length_um":1_250_000,"plus_um":10_000}})).unwrap();
    assert_eq!(wire(&s, "W1").length.unwrap().nominal_um, 1_250_000);
    apply(&mut s, ROUTE_WIRE, json!({"wire":"W1"})).unwrap();
    let routed = wire(&s, "W1").length.unwrap();
    // Tolerances sum along the path: N1-N2 has none, N2-N3 +5/-2 mm.
    assert_eq!((routed.source, routed.nominal_um, routed.plus_um, routed.minus_um), (LengthSource::Path, 1_200_000, 5_000, 2_000));
    refused(apply(&mut s, SET_ITEM, json!({"item":"W1","fields":{"length_um":1}})), "harness.length_from_path");
    // An empty route keeps the last length as a typed one.
    apply(&mut s, ROUTE_WIRE, json!({"wire":"W1","segments":[]})).unwrap();
    let unrouted = wire(&s, "W1");
    assert_eq!((unrouted.length.unwrap().source, unrouted.length.unwrap().nominal_um, unrouted.path.len()), (LengthSource::Typed, 1_200_000, 0));
}

#[test]
fn set_segment_length_updates_routed_wires_in_one_step() {
    let mut s = y_lead();
    apply(&mut s, ROUTE_WIRE, json!({"wire":"W1"})).unwrap();
    apply(&mut s, SET_ITEM, json!({"item":"N2-N3","fields":{"length_um":1_000_000}})).unwrap();
    assert_eq!(wire(&s, "W1").length.unwrap().nominal_um, 1_300_000);
    assert_eq!(wire(&s, "W2").length.unwrap().source, LengthSource::Typed, "an unrouted wire keeps its typed length");
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert_eq!(wire(&s, "W1").length.unwrap().nominal_um, 1_200_000);
    let segment = stored(&s).segments.iter().find(|segment| segment.length.nominal_um == 900_000).cloned();
    assert!(segment.is_some(), "one undo restores the segment and the wire");
}

#[test]
fn wire_slack_and_strip_lengths_round_trip() {
    let mut s = y_lead();
    apply(&mut s, SET_ITEM, json!({"item":"W1","fields":{"strip_um":[5_000,7_000],"slack_um":[20_000,30_000]}})).unwrap();
    let w1 = wire(&s, "W1");
    assert_eq!((w1.strip_um, w1.slack_um), ([5_000, 7_000], [20_000, 30_000]));
    let text = String::from_utf8(stored(&s).encode().unwrap()).unwrap();
    assert_eq!(crate::harness::Harness::decode(text.as_bytes()).unwrap(), stored(&s));
    refused(apply(&mut s, SET_ITEM, json!({"item":"W1","fields":{"slack_um":[-1,0]}})), "harness.invalid_length");
    // Cut length = path length + slack at both ends + pair take-up, reported by harness.inspect.
    apply(&mut s, ROUTE_WIRE, json!({"wire":"W1"})).unwrap();
    let inspected = apply(&mut s, INSPECT, json!({})).unwrap();
    let cut = inspected["lengths"].as_array().unwrap().iter().find(|row| row["wire"] == "W1").cloned().unwrap();
    assert_eq!((cut["nominal_um"].as_i64(), cut["cut_um"].as_i64()), (Some(1_200_000), Some(1_250_000)));
}

#[test]
fn pair_take_up_adds_to_cut_length() {
    let mut s = y_lead();
    apply(&mut s, crate::harness::commands::GROUP, json!({"kind":"pair","members":["W1","W2"],"twist_per_m":33,"take_up_permille":30})).unwrap();
    let inspected = apply(&mut s, INSPECT, json!({})).unwrap();
    let cut = |name: &str| inspected["lengths"].as_array().unwrap().iter().find(|row| row["wire"] == name).unwrap()["cut_um"].as_i64();
    // 3 % of 1.2 m is 36 mm; of 6 m, 180 mm.
    assert_eq!((cut("W1"), cut("W2")), (Some(1_236_000), Some(6_180_000)));
}
