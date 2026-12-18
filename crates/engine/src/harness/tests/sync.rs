//! Board change review: `harness.review_boards` lists what changed on the mated headers since
//! the plugs were made (pads added or removed, nets renamed) and only reads; `harness.sync_boards`
//! brings the plugs up to date in one undo step and never deletes a wired cavity.
use crate::{
    CommandError, PLACE_FOOTPRINT, PLACE_SYMBOL, Session,
    harness::commands::{ADD_PLUG, ADD_WIRE, CHECK, CREATE, FRAME, INSPECT, MATE, REVIEW_BOARDS, SYNC_BOARDS},
    schematic::label_pins::LABEL_PINS,
};
use serde_json::{Value, json};

/// Apply a revision-checked command exactly as GUI and MCP callers do; harness commands go to `Cable A`.
fn apply(session: &mut Session, command: &str, mut params: Value) -> Result<Value, CommandError> {
    if !matches!(command, "project.new" | "edit.undo" | REVIEW_BOARDS | CHECK | INSPECT) {
        params["expected_revision"] = json!(session.revision());
    }
    if command.starts_with("harness.") && command != CREATE {
        params["harness"] = json!("Cable A");
    }
    session.execute(command, &params)
}

/// The board as it is now: J1 is a 6-pin header (nets A, B2, GND, NC, P5, P6). The harness
/// plug X1 was made when J1 had 4 pins and pin 2 was net B: cavities 1-4 labelled A, B, GND,
/// NC, mated pad for pad.
fn grown_header() -> Session {
    let mut s = Session::default();
    s.execute("project.new", &json!({"create_board":true})).unwrap();
    apply(&mut s, PLACE_SYMBOL, json!({"definition":"header-6","x_nm":0,"y_nm":0})).unwrap();
    let symbol = s.project().unwrap().symbols()[0].id();
    let mapping = json!({"1":"1","2":"2","3":"3","4":"4","5":"5","6":"6"});
    apply(&mut s, PLACE_FOOTPRINT, json!({"symbol":symbol,"definition":"header-1x06-254","mapping":mapping,"x_nm":0,"y_nm":0})).unwrap();
    let nets = ["A", "B2", "GND", "NC", "P5", "P6"];
    let pins: Vec<_> = nets.iter().enumerate().map(|(index, name)| json!({"pin":(index + 1).to_string(),"name":name})).collect();
    apply(&mut s, LABEL_PINS, json!({"symbol":symbol,"pins":pins,"style":"local"})).unwrap();
    apply(&mut s, CREATE, json!({"name":"Cable A"})).unwrap();
    apply(&mut s, ADD_PLUG, json!({"kind":"connector","cavities":["1","2","3","4"],"labels":["A","B","GND","NC"]})).unwrap();
    apply(&mut s, MATE, json!({"plug":"X1","footprint":"J1","pin_map":{"1":"1","2":"2","3":"3","4":"4"}})).unwrap();
    s
}

/// The changes `harness.review_boards` reports, as `kind location detail` texts.
fn changes(s: &mut Session) -> Vec<String> {
    let reply = apply(s, REVIEW_BOARDS, json!({})).unwrap();
    reply["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|change| format!("{} {} {}", change["kind"].as_str().unwrap(), change["location"].as_str().unwrap(), change["detail"].as_str().unwrap()))
        .collect()
}

/// The `(name, label)` of each cavity of X1.
fn cavities(s: &mut Session) -> Vec<(String, String)> {
    let harness = apply(s, INSPECT, json!({})).unwrap()["harness"].clone();
    let x1 = harness["plugs"].as_array().unwrap().iter().find(|plug| plug["designator"] == "X1").unwrap().clone();
    x1["cavities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|cavity| (cavity["name"].as_str().unwrap().to_owned(), cavity["label"].as_str().unwrap_or_default().to_owned()))
        .collect()
}

#[test]
fn review_boards_reports_added_removed_renamed() {
    let mut s = grown_header();
    let revision = s.revision();
    assert_eq!(changes(&mut s), ["net_renamed X1:2 B->B2", "pad_added X1 J1:5 P5", "pad_added X1 J1:6 P6"]);
    let reply = apply(&mut s, REVIEW_BOARDS, json!({})).unwrap();
    assert_eq!(reply["changes"][1]["pad"], "5");
    assert_eq!(reply["changes"][0]["from"], "B");
    assert_eq!(reply["changes"][0]["to"], "B2");
    assert_eq!(s.revision(), revision, "a review only reads");
}

#[test]
fn sync_boards_updates_cavities_and_pin_map_in_one_step() {
    let mut s = grown_header();
    let before = cavities(&mut s);
    apply(&mut s, SYNC_BOARDS, json!({})).unwrap();
    let synced = cavities(&mut s);
    let expected = [("1", "A"), ("2", "B2"), ("3", "GND"), ("4", "NC"), ("5", "P5"), ("6", "P6")];
    assert_eq!(synced, expected.map(|(name, label)| (name.to_owned(), label.to_owned())));
    let harness = apply(&mut s, INSPECT, json!({})).unwrap()["harness"].clone();
    assert_eq!(harness["plugs"][0]["mates"]["pin_map"], json!({"1":"1","2":"2","3":"3","4":"4","5":"5","6":"6"}));
    assert!(changes(&mut s).is_empty(), "nothing left to review");
    let revision = s.revision();
    apply(&mut s, SYNC_BOARDS, json!({})).unwrap();
    assert_eq!(s.revision(), revision, "a sync with nothing to do publishes nothing");
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert_eq!(cavities(&mut s), before, "one undo restores the cavities and the labels");
    assert_eq!(changes(&mut s).len(), 3);
}

#[test]
fn sync_boards_never_deletes_wired_cavity() {
    let mut s = grown_header();
    // The plug grew a cavity 7 mated to pad 7 while J1 still had it; J1 has 6 pads now.
    let project = s.snapshot().unwrap();
    let mut harness = project.harnesses().next().unwrap().clone();
    let plug = &mut harness.plugs[0];
    for name in ["7", "8"] {
        plug.cavities.push(crate::harness::model::Cavity { name: name.into(), label: "OLD".into(), contact: None, plugged: false, nc: false });
        plug.mates.as_mut().unwrap().pin_map.insert(name.into(), name.into());
    }
    s.open_snapshot(std::sync::Arc::new(project.with_harness(harness)));
    apply(&mut s, ADD_PLUG, json!({"kind":"terminal"})).unwrap();
    apply(&mut s, ADD_WIRE, json!({"from":"X1:7","to":"T1","gauge":20})).unwrap();
    let found = changes(&mut s);
    assert!(found.contains(&"pad_removed_wired X1:7 J1:7".to_owned()), "{found:?}");
    assert!(found.contains(&"pad_removed X1:8 J1:8".to_owned()), "{found:?}");
    apply(&mut s, SYNC_BOARDS, json!({})).unwrap();
    let names: Vec<String> = cavities(&mut s).into_iter().map(|(name, _)| name).collect();
    assert!(names.contains(&"7".to_owned()), "the wired cavity stays: {names:?}");
    assert!(!names.contains(&"8".to_owned()), "the empty one goes: {names:?}");
    assert_eq!(changes(&mut s), ["pad_removed_wired X1:7 J1:7"]);
    let check = apply(&mut s, CHECK, json!({})).unwrap();
    let codes: Vec<_> = check["findings"].as_array().unwrap().iter().map(|finding| finding["code"].clone()).collect();
    assert!(codes.contains(&json!("pin_map")), "check still flags the stale pad: {codes:?}");
}

#[test]
fn device_frame_bound_to_a_footprint_follows_its_rename() {
    let mut s = grown_header();
    apply(&mut s, SYNC_BOARDS, json!({})).unwrap();
    let reply = apply(&mut s, FRAME, json!({"name":"J1","kind":"device","members":["X1"],"footprint":"J1"})).unwrap();
    assert_eq!(reply["frame"]["designator"], "F1", "{reply}");
    let frame = apply(&mut s, INSPECT, json!({})).unwrap()["harness"]["frames"][0].clone();
    assert_eq!(frame["mates"]["reference"], "J1", "{frame}");
    assert!(changes(&mut s).is_empty());
    let symbol = s.project().unwrap().symbols()[0].id();
    apply(&mut s, "schematic.set_symbol_fields", json!({"symbol":symbol,"reference":"J5"})).unwrap();
    assert_eq!(changes(&mut s), ["frame_renamed F1 J1->J5"]);
    apply(&mut s, SYNC_BOARDS, json!({})).unwrap();
    let frame = apply(&mut s, INSPECT, json!({})).unwrap()["harness"]["frames"][0].clone();
    assert_eq!((frame["name"].as_str(), frame["mates"]["reference"].as_str()), (Some("J5"), Some("J5")), "{frame}");
    assert!(changes(&mut s).is_empty(), "the frame is in step with the board");
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert_eq!(changes(&mut s), ["frame_renamed F1 J1->J5"], "one undo step");
}
