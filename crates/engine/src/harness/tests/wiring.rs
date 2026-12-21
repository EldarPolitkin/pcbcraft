//! The wiring view model: cavity signals pasted as one undo step and propagated over the net,
//! not-connected cavities, connector card rotation, width and shell, wire idents, diode and
//! resistor inline items that break a net, notes with pictures, and named frames that collapse,
//! lock and put a device in the BOM.
use crate::{
    CommandError, Session,
    harness::commands::{
        ADD_INLINE, ADD_NOTE, ADD_PLUG, ADD_SPLICE, ADD_WIRE, BOM, CHECK, DELETE_ITEMS, FRAME, IMPORT_WIREVIZ, INSPECT, SET_CAVITY, SET_ITEM,
        SET_SIGNALS,
    },
};
use serde_json::{Value, json};

const LOOKALIKE: &str = include_str!("../../../tests/fixtures/harness/ant-lookalike.yml");
/// A 1x1 transparent PNG, base64.
const DOT_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

/// Apply a command on harness `Lead`; edits carry the current revision.
fn apply(session: &mut Session, command: &str, mut params: Value) -> Result<Value, CommandError> {
    if !matches!(command, INSPECT | BOM | CHECK | "edit.undo") {
        params["expected_revision"] = json!(session.revision());
    }
    if command != IMPORT_WIREVIZ && command != "edit.undo" {
        params["harness"] = json!("Lead");
    }
    session.execute(command, &params)
}

/// Assert a refusal names `code`.
fn refused(result: Result<Value, CommandError>, code: &str) {
    match result {
        Err(CommandError::InvalidParams(message)) => assert!(message.starts_with(code) || message.contains(&format!(" {code}:")), "{message}"),
        other => panic!("expected {code}, got {other:?}"),
    }
}

/// The look-alike lead (X1 8-way with SIG-/SIG+ on 6 and 7, W1 X1:6-T1, W2 X1:7-T2) plus an
/// unlabelled 8-way X2.
fn lead() -> Session {
    let mut s = Session::default();
    s.execute("project.new", &json!({})).unwrap();
    apply(&mut s, IMPORT_WIREVIZ, json!({"name":"Lead","yaml":LOOKALIKE})).unwrap();
    apply(&mut s, ADD_PLUG, json!({"kind":"connector","designator":"X2","cavities":8})).unwrap();
    s
}

/// The harness as `harness.inspect` shows it.
fn inspect(s: &mut Session) -> Value {
    apply(s, INSPECT, json!({})).unwrap()
}

/// The labels of X2's cavities in order.
fn x2_labels(s: &mut Session) -> Vec<String> {
    let harness = inspect(s)["harness"].clone();
    let x2 = harness["plugs"].as_array().unwrap().iter().find(|plug| plug["designator"] == "X2").unwrap().clone();
    x2["cavities"].as_array().unwrap().iter().map(|cavity| cavity["label"].as_str().unwrap_or_default().to_owned()).collect()
}

/// The signal each cavity shows, as `X2:1=SIG-` (`~` marks one that came over the net).
fn signals(s: &mut Session) -> Vec<String> {
    let reply = inspect(s);
    reply["signals"]
        .as_array()
        .unwrap_or_else(|| panic!("inspect lists signals: {reply}"))
        .iter()
        .map(|row| {
            let mark = if row["propagated"] == true { "~" } else { "" };
            format!("{}={mark}{}", row["location"].as_str().unwrap(), row["signal"].as_str().unwrap())
        })
        .collect()
}

/// A static RGB PNG with valid pixel data and checksums.
const PLUG_PHOTO: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGOQqFoGAAHmATkwK1Q4AAAAAElFTkSuQmCC";

#[test]
fn plug_photo_round_trips_clears_and_undoes() {
    let mut s = lead();
    let before = s.snapshot().unwrap();
    let plug = |project: &crate::Project| project.harnesses().next().unwrap().plug("X2").unwrap().clone();
    assert!(serde_json::to_value(plug(&before)).unwrap().get("photo").is_none());
    apply(&mut s, SET_ITEM, json!({"item":"X2","fields":{"photo":PLUG_PHOTO}})).unwrap();
    let docs = crate::persistence::encode_documents(s.snapshot().unwrap()).unwrap();
    let saved = crate::persistence::decode_documents(&docs).unwrap();
    assert_eq!(plug(&saved).photo.as_deref(), Some(PLUG_PHOTO));
    assert_eq!(crate::persistence::encode_documents(saved).unwrap(), docs);
    apply(&mut s, SET_ITEM, json!({"item":"X2","fields":{"photo":""}})).unwrap();
    assert!(plug(&s.snapshot().unwrap()).photo.is_none());
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert_eq!(plug(&s.snapshot().unwrap()).photo.as_deref(), Some(PLUG_PHOTO));
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert_eq!(plug(&s.snapshot().unwrap()), plug(&before));
}

#[test]
fn plug_photo_refuses_invalid_pixels_large_dimensions_and_oversize_input() {
    let mut s = lead();
    let revision = s.revision();
    let too_long = "A".repeat(crate::harness::wiring::MAX_PICTURE + 1);
    // A valid 769 x 1 PNG. Pixel and byte limits apply independently.
    let too_wide = "iVBORw0KGgoAAAANSUhEUgAAAwEAAAABCAIAAAAJlTXfAAAAG0lEQVR4nGOQqFo2ikbRKBpFo2gUjaJRNNIQACRmqWbMFZFkAAAAAElFTkSuQmCC";
    let corrupted = PLUG_PHOTO.replace("qFoG", "pFoG");
    for invalid in [too_long.as_str(), too_wide, &corrupted, "iVBORw0KGgo=", "not base64"] {
        refused(apply(&mut s, SET_ITEM, json!({"item":"X2","fields":{"photo": invalid}})), "harness.invalid_photo");
        let mut stored = serde_json::to_value(s.snapshot().unwrap().harnesses().next().unwrap().plug("X2").unwrap()).unwrap();
        stored["photo"] = json!(invalid);
        assert!(serde_json::from_value::<crate::harness::model::Plug>(stored).is_err());
    }
    refused(apply(&mut s, SET_ITEM, json!({"item":"X2","fields":{"photo":123}})), "harness.invalid_photo");
    assert_eq!(s.revision(), revision);
}

#[test]
fn paste_of_eight_lines_fills_eight_cavities_in_one_history_entry() {
    let mut s = lead();
    let revision = s.revision();
    let reply = apply(&mut s, SET_SIGNALS, json!({"plug":"X2","text":"CAN_H\nCAN_L\r\nGND\n+12V\nTX\nRX\nSHIELD\nSPARE\n"})).unwrap();
    assert_eq!(reply["revision"], revision + 1, "one history entry: {reply}");
    assert_eq!(x2_labels(&mut s), ["CAN_H", "CAN_L", "GND", "+12V", "TX", "RX", "SHIELD", "SPARE"]);
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert!(x2_labels(&mut s).iter().all(String::is_empty), "one undo clears all eight");
    // From a start cavity, as a list; a column longer than the cavities left is refused.
    apply(&mut s, SET_SIGNALS, json!({"plug":"X2","start":"7","signals":["A","B"]})).unwrap();
    assert_eq!(x2_labels(&mut s)[6..], ["A", "B"]);
    refused(apply(&mut s, SET_SIGNALS, json!({"plug":"X2","start":"7","signals":["A","B","C"]})), "harness.invalid_cavities");
    refused(apply(&mut s, SET_SIGNALS, json!({"plug":"X9","signals":["A"]})), "harness.unknown_item");
}

#[test]
fn signal_propagates_over_the_net_and_stops_at_a_diode() {
    let mut s = lead();
    apply(&mut s, ADD_PLUG, json!({"kind":"connector","designator":"X3","cavities":4})).unwrap();
    apply(&mut s, SET_SIGNALS, json!({"plug":"X2","signals":["PWR","RF"]})).unwrap();
    apply(&mut s, ADD_WIRE, json!({"from":"X2:1","to":"X3:1","gauge":20})).unwrap();
    apply(&mut s, ADD_WIRE, json!({"from":"X2:2","to":"open","gauge":20})).unwrap();
    apply(&mut s, ADD_WIRE, json!({"from":"X3:2","to":"open","gauge":20})).unwrap();
    apply(&mut s, ADD_SPLICE, json!({"wires":["W4","W5"]})).unwrap();
    let shown = signals(&mut s);
    for expected in ["X1:6=SIG-", "T1:1=~SIG-", "T2:1=~SIG+", "X2:1=PWR", "X3:1=~PWR", "X3:2=~RF"] {
        assert!(shown.contains(&expected.to_owned()), "{expected} in {shown:?}");
    }
    // A diode on W3 (X2:1-X3:1) breaks the net there: X3:1 loses PWR, the splice still carries RF.
    let reply = apply(&mut s, ADD_INLINE, json!({"wire":"W3","kind":"diode","value":"1N4148"})).unwrap();
    assert_eq!(reply["inline"]["designator"], "D1", "{reply}");
    let shown = signals(&mut s);
    assert!(!shown.iter().any(|row| row.starts_with("X3:1=")), "{shown:?}");
    assert!(shown.contains(&"X3:2=~RF".to_owned()), "{shown:?}");
    // A resistor breaks a net too, and takes the next R designator.
    let reply = apply(&mut s, ADD_INLINE, json!({"wire":"W4","kind":"resistor","value":"120R"})).unwrap();
    assert_eq!(reply["inline"]["designator"], "R1");
    assert!(!signals(&mut s).iter().any(|row| row.starts_with("X3:2=")));
    refused(apply(&mut s, ADD_INLINE, json!({"wire":"W9","kind":"diode"})), "harness.unknown_item");
}

#[test]
fn nc_cavity_wired_is_a_check_finding() {
    let mut s = lead();
    apply(&mut s, SET_CAVITY, json!({"plug":"X1","cavity":"6","nc":true})).unwrap();
    apply(&mut s, SET_CAVITY, json!({"plug":"X1","cavity":"8","nc":true})).unwrap();
    let report = apply(&mut s, CHECK, json!({})).unwrap();
    assert_eq!(report["rules"], 18);
    let found: Vec<_> = report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|finding| finding["code"] == "nc_cavity_wired")
        .map(|finding| (finding["severity"].clone(), finding["location"].clone()))
        .collect();
    assert_eq!(found, [(json!("warning"), json!("X1:6"))], "only the wired one: {report}");
    let x1 = inspect(&mut s)["harness"]["plugs"][2].clone();
    assert_eq!((x1["designator"].as_str(), x1["cavities"][7]["nc"].as_bool()), (Some("X1"), Some(true)), "{x1}");
}

#[test]
fn card_rotation_width_shell_and_wire_idents_are_fields() {
    let mut s = lead();
    apply(&mut s, SET_ITEM, json!({"item":"X2","fields":{"rotation":90,"card_width":220,"shell":true}})).unwrap();
    let x2 = inspect(&mut s)["harness"]["plugs"][3].clone();
    assert_eq!((x2["rotation"].as_u64(), x2["card_width"].as_u64()), (Some(90), Some(220)), "{x2}");
    assert_eq!(x2["cavities"].as_array().map(Vec::len), Some(9), "the shell is one more cavity");
    assert_eq!(x2["cavities"][8]["name"], "shell");
    let bom = apply(&mut s, BOM, json!({})).unwrap();
    assert!(bom["rows"].as_array().unwrap().iter().any(|row| row[1] == "Connector, 8 pins"), "the shell is not a pin: {bom}");
    refused(apply(&mut s, SET_ITEM, json!({"item":"X2","fields":{"rotation":45}})), "harness.invalid_rotation");
    apply(&mut s, ADD_WIRE, json!({"from":"X2:shell","to":"open","gauge":20})).unwrap();
    refused(apply(&mut s, SET_ITEM, json!({"item":"X2","fields":{"shell":false}})), "harness.cavity_in_use");
    apply(&mut s, SET_ITEM, json!({"item":"W1","fields":{"stripe":"WH","idents":["A1","A1"]}})).unwrap();
    let w1 = inspect(&mut s)["harness"]["wires"][0].clone();
    assert_eq!((w1["stripe"].as_str(), w1["idents"].clone()), (Some("WH"), json!(["A1", "A1"])), "{w1}");
}

#[test]
fn inline_items_and_device_frames_list_in_the_bom() {
    let mut s = lead();
    apply(&mut s, ADD_INLINE, json!({"wire":"W1","kind":"diode","value":"1N4148","manufacturer":"Example Semi","mpn":"EX4148"})).unwrap();
    apply(&mut s, ADD_INLINE, json!({"wire":"W2","kind":"resistor","value":"120R"})).unwrap();
    apply(&mut s, FRAME, json!({"name":"Antenna amp","kind":"device","members":["X2"],"description":"Amplifier box","mpn":"EX-AMP-1"})).unwrap();
    apply(&mut s, FRAME, json!({"name":"Rear","kind":"region","members":["T1","T2"]})).unwrap();
    let bom = apply(&mut s, BOM, json!({})).unwrap();
    let rows: Vec<(String, String, String)> = bom["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| (row[1].as_str().unwrap().to_owned(), row[2].as_str().unwrap().to_owned(), row[4].as_str().unwrap().to_owned()))
        .collect();
    for expected in [("Diode, 1N4148", "1", "D1"), ("Resistor, 120R", "1", "R1"), ("Device, Amplifier box", "1", "F1")] {
        let expected = (expected.0.to_owned(), expected.1.to_owned(), expected.2.to_owned());
        assert!(rows.contains(&expected), "{expected:?} in {rows:?}");
    }
    assert!(!rows.iter().any(|row| row.2 == "F2"), "a region is no part: {rows:?}");
}

#[test]
fn locked_frame_refuses_member_edits_and_collapses() {
    let mut s = lead();
    let reply = apply(&mut s, FRAME, json!({"name":"Front","kind":"device","members":["X1"],"locked":true})).unwrap();
    assert_eq!(reply["frame"]["designator"], "F1", "{reply}");
    refused(apply(&mut s, SET_ITEM, json!({"item":"X1","fields":{"description":"Other"}})), "harness.frame_locked");
    refused(apply(&mut s, SET_SIGNALS, json!({"plug":"X1","signals":["A"]})), "harness.frame_locked");
    refused(apply(&mut s, DELETE_ITEMS, json!({"items":["X1"]})), "harness.frame_locked");
    apply(&mut s, FRAME, json!({"frame":"F1","collapsed":true})).unwrap();
    let frame = inspect(&mut s)["harness"]["frames"][0].clone();
    assert_eq!(
        (frame["name"].as_str(), frame["kind"].as_str(), frame["collapsed"].as_bool(), frame["locked"].as_bool()),
        (Some("Front"), Some("device"), Some(true), Some(true)),
        "{frame}"
    );
    apply(&mut s, FRAME, json!({"frame":"F1","locked":false})).unwrap();
    apply(&mut s, SET_ITEM, json!({"item":"X1","fields":{"description":"Other"}})).unwrap();
    refused(apply(&mut s, FRAME, json!({"name":"Empty","kind":"region","members":["X9"]})), "harness.unknown_item");
    refused(apply(&mut s, FRAME, json!({"name":"Odd","kind":"box","members":["X1"]})), "harness.unknown_kind");
}

#[test]
fn note_with_picture_sits_on_the_canvas() {
    let mut s = lead();
    let reply = apply(&mut s, ADD_NOTE, json!({"text":"Crimp with tool EX-T1","position":[40_000,300_000],"picture":DOT_PNG})).unwrap();
    assert_eq!(reply["note"]["designator"], "NT1", "{reply}");
    let note = inspect(&mut s)["harness"]["notes"][0].clone();
    assert_eq!(
        (note["text"].as_str(), note["position"].clone(), note["picture"].as_str()),
        (Some("Crimp with tool EX-T1"), json!([40_000, 300_000]), Some(DOT_PNG))
    );
    apply(&mut s, SET_ITEM, json!({"item":"NT1","fields":{"text":"Crimp with tool EX-T2","position":[0,0]}})).unwrap();
    assert_eq!(inspect(&mut s)["harness"]["notes"][0]["text"], "Crimp with tool EX-T2");
    refused(apply(&mut s, ADD_NOTE, json!({"text":"x","position":[0,0],"picture":"bm90IGEgcG5n"})), "harness.invalid_picture");
    apply(&mut s, DELETE_ITEMS, json!({"items":["NT1"]})).unwrap();
    assert!(inspect(&mut s)["harness"].get("notes").is_none());
}

#[test]
fn set_item_edits_an_inline_part() {
    let mut s = lead();
    apply(&mut s, ADD_INLINE, json!({"wire":"W1","kind":"resistor"})).unwrap();
    apply(&mut s, SET_ITEM, json!({"item":"R1","fields":{"value":"120R","description":"Pull-up"}})).unwrap();
    apply(&mut s, SET_ITEM, json!({"item":"R1","fields":{"designator":"R7"}})).unwrap();
    let inline = inspect(&mut s)["harness"]["inlines"][0].clone();
    assert_eq!((inline["designator"].as_str(), inline["value"].as_str()), (Some("R7"), Some("120R")), "{inline}");
    assert_eq!(inline["item"]["description"], "Pull-up");
    refused(apply(&mut s, SET_ITEM, json!({"item":"R7","fields":{"gauge":20}})), "harness.unknown_field");
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert_eq!(inspect(&mut s)["harness"]["inlines"][0]["designator"], "R1", "one field edit is one undo step");
}
