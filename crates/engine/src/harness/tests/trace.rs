//! `harness.follow_signal`: a signal walks board net -> mated pad -> cavity -> wires and splices -> far
//! cavity -> its pad and net. One board per project today, so the walk crosses two headers on
//! one board joined by a loop-back harness: J1 (nets A, B, GND, NC) and J2 (nets C, D, E, F).
use crate::{
    CommandError, PLACE_FOOTPRINT, PLACE_SYMBOL, Session,
    harness::commands::{ADD_SPLICE, ADD_WIRE, CREATE, INSPECT, PLUG_FROM_BOARD, TRACE},
    schematic::label_pins::LABEL_PINS,
};
use serde_json::{Value, json};

/// Apply a revision-checked command exactly as GUI and MCP callers do; harness items go to `Loop`.
fn apply(session: &mut Session, command: &str, mut params: Value) -> Result<Value, CommandError> {
    if !matches!(command, "project.new" | TRACE | INSPECT) {
        params["expected_revision"] = json!(session.revision());
    }
    if command.starts_with("harness.") && command != CREATE {
        params["harness"] = json!("Loop");
    }
    session.execute(command, &params)
}

/// Place a 4-pin header with its 1x04 footprint at `x_nm`, its pins labelled `nets`.
fn header(s: &mut Session, x_nm: i64, nets: [&str; 4]) {
    apply(s, PLACE_SYMBOL, json!({"definition":"header-4","x_nm":x_nm,"y_nm":0})).unwrap();
    let symbol = s.project().unwrap().symbols().last().unwrap().id();
    let mapping = json!({"1":"1","2":"2","3":"3","4":"4"});
    apply(s, PLACE_FOOTPRINT, json!({"symbol":symbol,"definition":"header-1x04-254","mapping":mapping,"x_nm":x_nm,"y_nm":0})).unwrap();
    let pins: Vec<_> = nets.iter().enumerate().map(|(index, name)| json!({"pin":(index + 1).to_string(),"name":name})).collect();
    apply(s, LABEL_PINS, json!({"symbol":symbol,"pins":pins,"style":"local"})).unwrap();
}

/// A board with J1 and J2 and harness `Loop` with X1 from J1 and X2 from J2.
fn two_headers() -> Session {
    let mut s = Session::default();
    s.execute("project.new", &json!({"create_board":true})).unwrap();
    header(&mut s, 0, ["A", "B", "GND", "NC"]);
    header(&mut s, 20_000_000, ["C", "D", "E", "F"]);
    apply(&mut s, CREATE, json!({"name":"Loop"})).unwrap();
    apply(&mut s, PLUG_FROM_BOARD, json!({"footprint":"J1"})).unwrap();
    apply(&mut s, PLUG_FROM_BOARD, json!({"footprint":"J2"})).unwrap();
    s
}

/// The hops of a trace as `kind designator` texts, in reply order.
fn hops(reply: &Value) -> Vec<String> {
    reply["hops"].as_array().unwrap().iter().map(|hop| format!("{} {}", hop["kind"].as_str().unwrap(), hop["designator"].as_str().unwrap())).collect()
}

#[test]
fn trace_net_from_board_reaches_far_plug() {
    let mut s = two_headers();
    apply(&mut s, ADD_WIRE, json!({"from":"X1:1","to":"X2:3","gauge":20})).unwrap();
    let revision = s.revision();
    let reply = apply(&mut s, TRACE, json!({"net":"A"})).unwrap();
    assert_eq!(hops(&reply), ["net A", "pad J1:1", "cavity X1:1", "wire W1", "cavity X2:3", "pad J2:3", "net E"]);
    let harness = apply(&mut s, INSPECT, json!({})).unwrap()["harness"].clone();
    assert_eq!(reply["hops"][2]["id"], harness["plugs"][0]["id"], "a cavity hop carries its plug UUID");
    assert_eq!(reply["hops"][3]["id"], harness["wires"][0]["id"], "a wire hop carries its UUID");
    let footprint = s.project().unwrap().boards().next().unwrap().footprints().next().unwrap().id;
    assert_eq!(reply["hops"][1]["id"], json!(format!("{footprint}:1")), "a pad hop carries its placement ID and pad");
    assert_eq!(reply["hops"][0]["parent"], Value::Null);
    assert_eq!(reply["hops"][4]["parent"], 3, "each hop names the hop it came from");
    assert_eq!(s.revision(), revision, "a trace only reads");
}

#[test]
fn trace_through_splice_lists_both_branches() {
    let mut s = two_headers();
    for from in ["X1:1", "X2:3", "X2:4"] {
        apply(&mut s, ADD_WIRE, json!({"from":from,"to":"open","gauge":20})).unwrap();
    }
    apply(&mut s, ADD_SPLICE, json!({"wires":["W1","W2","W3"]})).unwrap();
    let reply = apply(&mut s, TRACE, json!({"net":"A"})).unwrap();
    assert_eq!(
        hops(&reply),
        [
            "net A",
            "pad J1:1",
            "cavity X1:1",
            "wire W1",
            "splice S1",
            "wire W2",
            "cavity X2:3",
            "pad J2:3",
            "net E",
            "wire W3",
            "cavity X2:4",
            "pad J2:4",
            "net F"
        ]
    );
    let splice = reply["hops"].as_array().unwrap().iter().position(|hop| hop["kind"] == "splice").unwrap();
    assert_eq!(reply["hops"][5]["parent"], splice);
    assert_eq!(reply["hops"][9]["parent"], splice, "both branches leave the splice");
}

#[test]
fn trace_from_endpoint_back_to_board_net() {
    let mut s = two_headers();
    apply(&mut s, ADD_WIRE, json!({"from":"X1:1","to":"X2:3","gauge":20})).unwrap();
    let reply = apply(&mut s, TRACE, json!({"endpoint":"X2:3"})).unwrap();
    let walked = hops(&reply);
    assert_eq!(walked[0], "cavity X2:3");
    assert!(walked.contains(&"net A".to_owned()), "{walked:?}");
    assert!(walked.contains(&"net E".to_owned()), "the near side's net too: {walked:?}");
    let from_wire = apply(&mut s, TRACE, json!({"wire":"W1"})).unwrap();
    assert_eq!(hops(&from_wire)[0], "wire W1");
    assert_eq!(hops(&from_wire).len(), 7);
}

#[test]
fn trace_unknown_net_is_empty_not_error() {
    let mut s = two_headers();
    let reply = apply(&mut s, TRACE, json!({"net":"NOPE"})).unwrap();
    assert_eq!(reply["hops"], json!([]));
    let error = apply(&mut s, TRACE, json!({"endpoint":"X1:9"})).unwrap_err();
    assert!(error.to_string().contains("harness.unknown_cavity"), "{error}");
    let error = apply(&mut s, TRACE, json!({})).unwrap_err();
    assert!(error.to_string().contains("harness.trace_start"), "{error}");
}
