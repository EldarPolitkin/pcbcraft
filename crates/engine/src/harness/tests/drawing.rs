//! Direct drawing, Batch 16: split a segment with a branch point, merge it back by deleting the
//! node, merge two wires by deleting their splice, move a cavity's wires, set bend points and
//! route wires on a newly drawn segment. Each edit is one undo step.
use crate::{
    CommandError, Session,
    harness::{
        commands::{
            ADD_NODE, ADD_SEGMENT, ADD_SPLICE, DELETE_ITEMS, DRESS, IMPORT_WIREVIZ, INSPECT, MOVE_CONNECTIONS, ROUTE_WIRE, SET_WAYPOINTS,
            SPLIT_SEGMENT,
        },
        model::{End, LengthSource},
    },
};
use serde_json::{Value, json};

const LOOKALIKE: &str = include_str!("../../../tests/fixtures/harness/ant-lookalike.yml");

/// Apply a revision-checked command exactly as GUI and MCP callers do.
fn apply(session: &mut Session, command: &str, mut params: Value) -> Result<Value, CommandError> {
    if !matches!(command, "project.new" | "edit.undo" | INSPECT) {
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

/// `lead` laid out as a Y (N1 at X1, branch N2, N3 at T1, N4 at T2; N1-N2 300 mm, N2-N3 900 mm
/// +5/-2 mm, N2-N4 5700 mm) with both wires routed.
fn y_lead() -> Session {
    let mut s = lead();
    apply(&mut s, ADD_NODE, json!({"position":[0,0],"at":"X1"})).unwrap();
    apply(&mut s, ADD_NODE, json!({"position":[300_000,0]})).unwrap();
    apply(&mut s, ADD_NODE, json!({"position":[900_000,-300_000],"at":"T1"})).unwrap();
    apply(&mut s, ADD_NODE, json!({"position":[900_000,300_000],"at":"T2"})).unwrap();
    apply(&mut s, ADD_SEGMENT, json!({"from":"N1","to":"N2","length_um":300_000})).unwrap();
    apply(&mut s, ADD_SEGMENT, json!({"from":"N2","to":"N3","length_um":900_000,"plus_um":5_000,"minus_um":2_000})).unwrap();
    apply(&mut s, ADD_SEGMENT, json!({"from":"N2","to":"N4","length_um":5_700_000})).unwrap();
    apply(&mut s, ROUTE_WIRE, json!({"wire":"W1"})).unwrap();
    apply(&mut s, ROUTE_WIRE, json!({"wire":"W2"})).unwrap();
    s
}

/// The stored harness `Lead`.
fn stored(session: &Session) -> crate::harness::Harness {
    session.snapshot().unwrap().harnesses().next().unwrap().clone()
}

/// The `(name, nominal, plus, minus)` of every segment.
fn segments(session: &Session) -> Vec<(String, i64, i64, i64)> {
    let harness = stored(session);
    harness.segments.iter().map(|s| (harness.segment_name(s), s.length.nominal_um, s.length.plus_um, s.length.minus_um)).collect()
}

/// Wire `designator` of the stored `Lead`.
fn wire(session: &Session, designator: &str) -> crate::harness::model::Wire {
    stored(session).wires.into_iter().find(|wire| wire.designator == designator).unwrap()
}

/// Undo once.
fn undo(session: &mut Session) {
    apply(session, "edit.undo", json!({})).unwrap();
}

#[test]
fn split_segment_adds_a_branch_point_in_one_undo_step() {
    let mut s = y_lead();
    let before = stored(&s);
    let reply = apply(&mut s, SPLIT_SEGMENT, json!({"segment":"N2-N3","at_um":400_000})).unwrap();
    assert_eq!(reply["node"]["designator"], "N5");
    assert_eq!(
        segments(&s),
        [
            ("N1-N2".to_owned(), 300_000, 0, 0),
            ("N2-N4".to_owned(), 5_700_000, 0, 0),
            ("N2-N5".to_owned(), 400_000, 2_222, 889),
            ("N5-N3".to_owned(), 500_000, 2_778, 1_111),
        ]
    );
    let harness = stored(&s);
    let n5 = harness.node("N5").unwrap();
    assert_eq!(n5.position, [566_667, -133_333], "on the drawn segment, 4/9 of the way");
    // W1 now runs over both halves, in order, and keeps its length.
    let w1 = wire(&s, "W1");
    let names: Vec<_> = w1.path.iter().map(|id| harness.segment_name(harness.segments.iter().find(|seg| seg.id == *id).unwrap())).collect();
    assert_eq!(names, ["N1-N2", "N2-N5", "N5-N3"]);
    assert_eq!(w1.length.unwrap().nominal_um, 1_200_000);
    undo(&mut s);
    assert_eq!(stored(&s), before, "one undo step");
}

#[test]
fn split_segment_refuses_the_ends() {
    let mut s = y_lead();
    for at in [0, 900_000, 950_000] {
        refused(apply(&mut s, SPLIT_SEGMENT, json!({"segment":"N2-N3","at_um":at})), "harness.range_outside_segment");
    }
    refused(apply(&mut s, SPLIT_SEGMENT, json!({"segment":"N7-N9","at_um":10})), "harness.unknown_item");
}

#[test]
fn split_segment_keeps_dress_in_place() {
    let mut s = y_lead();
    let sleeve = json!({"library":"harness-basics","id":"sleeve-braid-10","revision":1});
    apply(&mut s, DRESS, json!({"segment":"N2-N4","covering":{"part":sleeve,"start_um":1_000_000,"end_um":3_000_000}})).unwrap();
    apply(&mut s, DRESS, json!({"segment":"N2-N4","clip":{"at_um":4_000_000}})).unwrap();
    apply(&mut s, SPLIT_SEGMENT, json!({"segment":"N2-N4","at_um":2_000_000})).unwrap();
    let harness = stored(&s);
    let ranges = |name: &str| -> Vec<(i64, i64)> {
        harness.segment(name).unwrap().coverings.iter().map(|covering| (covering.start_um, covering.end_um)).collect()
    };
    assert_eq!(ranges("N2-N5"), [(1_000_000, 2_000_000)]);
    assert_eq!(ranges("N5-N4"), [(0, 1_000_000)]);
    let clip = &harness.clips[0];
    assert_eq!((clip.segment, clip.at_um), (harness.segment("N5-N4").unwrap().id, 2_000_000));
}

#[test]
fn deleting_a_two_way_node_merges_its_segments() {
    let mut s = y_lead();
    apply(&mut s, SPLIT_SEGMENT, json!({"segment":"N2-N3","at_um":400_000})).unwrap();
    let split = stored(&s);
    apply(&mut s, DELETE_ITEMS, json!({"items":["N5"]})).unwrap();
    assert_eq!(
        segments(&s),
        [("N1-N2".to_owned(), 300_000, 0, 0), ("N2-N3".to_owned(), 900_000, 5_000, 2_000), ("N2-N4".to_owned(), 5_700_000, 0, 0)],
        "summed length and tolerance"
    );
    let harness = stored(&s);
    assert_eq!(harness.segment("N2-N3").unwrap().waypoints, [[566_667, -133_333]], "the node stays as a bend point");
    let w1 = wire(&s, "W1");
    assert_eq!((w1.path.len(), w1.length.unwrap().nominal_um), (2, 1_200_000));
    undo(&mut s);
    assert_eq!(stored(&s), split, "one undo step");
}

#[test]
fn deleting_a_segment_or_a_branch_node_unroutes_its_wires() {
    let mut s = y_lead();
    apply(&mut s, DELETE_ITEMS, json!({"items":["N2-N3"]})).unwrap();
    let w1 = wire(&s, "W1");
    assert!(w1.path.is_empty());
    assert_eq!(w1.length.unwrap().source, LengthSource::Typed);
    assert_eq!(w1.length.unwrap().nominal_um, 1_200_000);
    assert_eq!(wire(&s, "W2").path.len(), 2, "W2 keeps its route");
    // N2 joins three segments, so they go with it.
    let mut s = y_lead();
    apply(&mut s, DELETE_ITEMS, json!({"items":["N2"]})).unwrap();
    assert!(stored(&s).segments.is_empty());
    assert!(wire(&s, "W1").path.is_empty() && wire(&s, "W2").path.is_empty());
}

#[test]
fn deleting_a_splice_of_two_wires_merges_them() {
    let mut s = lead();
    apply(&mut s, ADD_SPLICE, json!({"wires":["W1","W2"]})).unwrap();
    let spliced = stored(&s);
    apply(&mut s, DELETE_ITEMS, json!({"items":["S1"]})).unwrap();
    let harness = stored(&s);
    assert!(harness.splices.is_empty());
    assert_eq!(harness.wires.len(), 1);
    let w1 = &harness.wires[0];
    assert_eq!(w1.designator, "W1");
    assert_eq!((harness.end_text(&w1.from), harness.end_text(&w1.to)), ("X1:6".to_owned(), "X1:7".to_owned()));
    assert_eq!(w1.length.unwrap().nominal_um, 7_200_000, "summed length");
    undo(&mut s);
    assert_eq!(stored(&s), spliced, "one undo step");
}

#[test]
fn move_connections_moves_every_wire_end_on_a_cavity() {
    let mut s = lead();
    let before = stored(&s);
    apply(&mut s, MOVE_CONNECTIONS, json!({"from":"X1:6","to":"X1:3"})).unwrap();
    let harness = stored(&s);
    assert_eq!(harness.end_text(&wire(&s, "W1").from), "X1:3");
    assert!(matches!(wire(&s, "W2").from, End::Cavity { ref cavity, .. } if cavity == "7"));
    undo(&mut s);
    assert_eq!(stored(&s), before, "one undo step");
    refused(apply(&mut s, MOVE_CONNECTIONS, json!({"from":"X1:6","to":"X1:7"})), "harness.cavity_in_use");
    refused(apply(&mut s, MOVE_CONNECTIONS, json!({"from":"X1:6","to":"X1:9"})), "harness.unknown_cavity");
}

#[test]
fn move_connections_unroutes_a_wire_whose_path_no_longer_fits() {
    let mut s = y_lead();
    // W1 moves from T1 to a cavity of X1: its path N1..N3 no longer joins its ends.
    apply(&mut s, MOVE_CONNECTIONS, json!({"from":"T1","to":"X1:2"})).unwrap();
    let w1 = wire(&s, "W1");
    assert!(w1.path.is_empty());
    assert_eq!(w1.length.unwrap().source, LengthSource::Typed);
}

#[test]
fn set_waypoints_on_a_wire_and_a_segment() {
    let mut s = y_lead();
    let before = stored(&s);
    apply(&mut s, SET_WAYPOINTS, json!({"item":"W1","points":[[10_000,20_000],[30_000,20_000]]})).unwrap();
    assert_eq!(wire(&s, "W1").waypoints, [[10_000, 20_000], [30_000, 20_000]]);
    apply(&mut s, SET_WAYPOINTS, json!({"item":"N2-N3","points":[[300_000,-300_000]]})).unwrap();
    assert_eq!(stored(&s).segment("N2-N3").unwrap().waypoints, [[300_000, -300_000]]);
    assert_eq!(wire(&s, "W1").length.unwrap().nominal_um, 1_200_000, "bend points never change a length");
    apply(&mut s, SET_WAYPOINTS, json!({"item":"W1","points":[]})).unwrap();
    assert!(wire(&s, "W1").waypoints.is_empty());
    undo(&mut s);
    undo(&mut s);
    undo(&mut s);
    assert_eq!(stored(&s), before, "one undo step each");
    refused(apply(&mut s, SET_WAYPOINTS, json!({"item":"W9","points":[]})), "harness.unknown_item");
}

#[test]
fn add_segment_with_route_routes_the_wires_it_joins() {
    let mut s = lead();
    apply(&mut s, ADD_NODE, json!({"position":[0,0],"at":"X1"})).unwrap();
    apply(&mut s, ADD_NODE, json!({"position":[500_000,0],"at":"T1"})).unwrap();
    let before = stored(&s);
    apply(&mut s, ADD_SEGMENT, json!({"from":"N1","to":"N2","length_um":800_000,"route":true})).unwrap();
    let w1 = wire(&s, "W1");
    assert_eq!(w1.path.len(), 1);
    assert_eq!(w1.length.unwrap().nominal_um, 800_000);
    assert!(wire(&s, "W2").path.is_empty(), "T2 has no node");
    undo(&mut s);
    assert_eq!(stored(&s), before, "one undo step");
    // Without the flag nothing routes.
    apply(&mut s, ADD_SEGMENT, json!({"from":"N1","to":"N2","length_um":800_000})).unwrap();
    assert!(wire(&s, "W1").path.is_empty());
}
