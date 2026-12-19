//! The connector picture: every plug has a mating face. The part's own drawing comes first, then
//! the mated board footprint (pads become cavities, the courtyard the outline, mirrored to the
//! mating side), then a grid from the plug's cavities.
use crate::{
    CommandError, PLACE_FOOTPRINT, PLACE_SYMBOL, Session,
    harness::commands::{ADD_PLUG, CAVITY_LOADS, CREATE, MATE, PLUG_FROM_BOARD},
};
use serde_json::{Value, json};

/// Apply a revision-checked command exactly as GUI and MCP callers do.
fn apply(session: &mut Session, command: &str, mut params: Value) -> Result<Value, CommandError> {
    if !matches!(command, "project.new" | CAVITY_LOADS) {
        params["expected_revision"] = json!(session.revision());
    }
    session.execute(command, &params)
}

/// A board project with an empty harness `Cable A`.
fn board() -> Session {
    let mut s = Session::default();
    apply(&mut s, "project.new", json!({"create_board":true})).unwrap();
    apply(&mut s, CREATE, json!({"name":"Cable A"})).unwrap();
    s
}

/// Place the bundled 4-pin header J1 on its 1x04 footprint.
fn header_4(s: &mut Session) {
    apply(s, PLACE_SYMBOL, json!({"definition":"header-4","x_nm":0,"y_nm":0})).unwrap();
    let symbol = s.project().unwrap().symbols()[0].id();
    let mapping = json!({"1":"1","2":"2","3":"3","4":"4"});
    apply(s, PLACE_FOOTPRINT, json!({"symbol":symbol,"definition":"header-1x04-254","mapping":mapping,"x_nm":0,"y_nm":0})).unwrap();
}

/// Place a 2x5 header J1 of the test library `bench`: the bundled 2x3 header grown to five rows,
/// odd pads at x -1.27 mm, even pads at +1.27 mm, rows 2.54 mm apart, courtyard 5.58 x 13.20 mm.
fn header_2x5(s: &mut Session) {
    let mut symbol: Value = serde_json::from_str(include_str!("../../../../../libraries/basic-components/symbols/header-2x3.json")).unwrap();
    symbol["id"] = json!("header-2x5");
    let (terminal, pin) = (symbol["terminals"][0].clone(), symbol["units"][0]["pins"].clone());
    let mut pins = Vec::new();
    for index in 0..10_i64 {
        let mut next = pin[(index % 2) as usize].clone();
        next["terminal"] = json!((index + 1).to_string());
        next["at_nm"][1] = json!((index / 2 - 2) * 2_540_000);
        pins.push(next);
    }
    symbol["terminals"] = (1..=10).map(|number| json!({"id":number.to_string(),"electrical_type":terminal["electrical_type"]})).collect();
    symbol["units"][0]["pins"] = json!(pins);
    let mut footprint: Value =
        serde_json::from_str(include_str!("../../../../../libraries/basic-components/footprints/header-2x03-254.json")).unwrap();
    footprint["library"] = json!("bench");
    footprint["id"] = json!("header-2x05-254");
    let pad = footprint["pads"][1].clone();
    footprint["pads"] = (0..10_i64)
        .map(|index| {
            let mut next = pad.clone();
            next["number"] = json!((index + 1).to_string());
            next["center"] = json!({"x_nm":if index % 2 == 0 { -1_270_000 } else { 1_270_000 },"y_nm":(index / 2 - 2) * 2_540_000});
            next
        })
        .collect();
    footprint["graphics"] = json!([{"purpose":"courtyard","center":{"x_nm":0,"y_nm":0},"width_nm":5_580_000,"height_nm":13_200_000,"rotation":0}]);
    footprint.as_object_mut().unwrap().remove("silkscreen");
    let library = r#"{"format":"pcbcraft-library/1","id":"bench","name":"Bench","license":"MIT"}"#;
    let documents =
        json!({"library.json":library,"symbols/header-2x5.json":symbol.to_string(),"footprints/header-2x05-254.json":footprint.to_string()});
    s.execute("library.load_source", &json!({"source":"bench","documents":documents})).unwrap();
    let definition = s.libraries.symbol("bench", "header-2x5", 2).unwrap();
    let digest = crate::library::sources::symbol_digest(&definition).unwrap();
    apply(s, PLACE_SYMBOL, json!({"library":"bench","definition":"header-2x5","definition_revision":2,"definition_digest":digest,"x_nm":0,"y_nm":0}))
        .unwrap();
    let component = s.project().unwrap().components().next().unwrap().id();
    let mapping: serde_json::Map<String, Value> = (1..=10).map(|pin| (pin.to_string(), json!(pin.to_string()))).collect();
    apply(
        s,
        crate::board::assignment::ASSIGN_FOOTPRINT,
        json!({"component":component,"library":"bench","definition":"header-2x05-254","definition_revision":1,"mapping":mapping}),
    )
    .unwrap();
    apply(s, crate::board::assignment::PLACE_ASSIGNED_FOOTPRINT, json!({"component":component,"x_nm":0,"y_nm":0})).unwrap();
}

/// What `harness.cavity_loads` reports for plug `X1` of `Cable A`.
fn loads(s: &mut Session) -> Value {
    apply(s, CAVITY_LOADS, json!({"harness":"Cable A","plug":"X1"})).unwrap()["plugs"][0].clone()
}

/// The cavity names of a face with their centres.
fn cavities(face: &Value) -> Vec<(String, i64, i64)> {
    let list = face["cavities"].as_array().unwrap();
    list.iter()
        .map(|cavity| (cavity["name"].as_str().unwrap().to_owned(), cavity["at_um"][0].as_i64().unwrap(), cavity["at_um"][1].as_i64().unwrap()))
        .collect()
}

#[test]
fn plug_from_board_on_a_2x5_header_gives_a_10_cavity_face_matching_the_pads() {
    let mut s = board();
    header_2x5(&mut s);
    apply(&mut s, PLUG_FROM_BOARD, json!({"harness":"Cable A","footprint":"J1"})).unwrap();
    let plug = loads(&mut s);
    assert_eq!(plug["source"], "footprint");
    // The courtyard is the outline, with its top-left corner at the origin.
    assert_eq!(plug["drawing"]["outline_um"], json!([[0, 0], [5580, 0], [5580, 13200], [0, 13200]]));
    // The face is seen from the mating side, so the pad columns swap: odd pads sit on the right.
    let expected: Vec<(String, i64, i64)> =
        (0..10_i64).map(|index| ((index + 1).to_string(), if index % 2 == 0 { 4060 } else { 1520 }, 1520 + (index / 2) * 2540)).collect();
    assert_eq!(cavities(&plug["drawing"]), expected);
    assert_eq!(plug["drawing"]["cavities"][0]["d_um"], 1000, "a through-hole pad is drawn at its drill");
}

#[test]
fn face_source_order_part_then_footprint_then_grid() {
    let mut s = board();
    header_4(&mut s);
    // No part and no mate: a grid with the plug's own cavity names.
    apply(&mut s, ADD_PLUG, json!({"harness":"Cable A","kind":"connector","cavities":["A","B","C","D"]})).unwrap();
    let plug = loads(&mut s);
    assert_eq!(plug["source"], "grid");
    assert_eq!(cavities(&plug["drawing"]).iter().map(|cavity| cavity.0.as_str()).collect::<Vec<_>>(), ["A", "B", "C", "D"]);
    // Mated to a header: the footprint gives the face.
    apply(&mut s, MATE, json!({"harness":"Cable A","plug":"X1","footprint":"J1","pin_map":{"A":"1","B":"2","C":"3","D":"4"}})).unwrap();
    let plug = loads(&mut s);
    assert_eq!(plug["source"], "footprint");
    assert_eq!(cavities(&plug["drawing"]).iter().map(|cavity| cavity.0.as_str()).collect::<Vec<_>>(), ["A", "B", "C", "D"]);
    // A part with its own drawing wins over the mated footprint.
    let part = json!({"library":"connectors","id":"xh-xhp-4","revision":1});
    apply(&mut s, "harness.set_item", json!({"harness":"Cable A","item":"X1","fields":{"part":part,"adopt_cavities":true}}))
        .unwrap_or_else(|error| panic!("{error:?}"));
    let plug = loads(&mut s);
    assert_eq!(plug["source"], "part");
    assert_eq!(plug["drawing"]["cavities"].as_array().unwrap().len(), 4);
}

#[test]
fn footprint_face_draws_only_the_mapped_pads() {
    let mut s = board();
    header_4(&mut s);
    apply(&mut s, ADD_PLUG, json!({"harness":"Cable A","kind":"connector","cavities":2})).unwrap();
    apply(&mut s, MATE, json!({"harness":"Cable A","plug":"X1","footprint":"J1","pin_map":{"1":"2","2":"3"}})).unwrap();
    let plug = loads(&mut s);
    assert_eq!(plug["source"], "footprint");
    assert_eq!(cavities(&plug["drawing"]).len(), 2, "pads with no cavity are not drawn");
}

#[test]
fn every_plug_of_a_harness_has_a_face() {
    let mut s = board();
    apply(&mut s, ADD_PLUG, json!({"harness":"Cable A","kind":"connector","cavities":6})).unwrap();
    apply(&mut s, ADD_PLUG, json!({"harness":"Cable A","kind":"terminal"})).unwrap();
    let plugs = apply(&mut s, CAVITY_LOADS, json!({"harness":"Cable A"})).unwrap()["plugs"].clone();
    for plug in plugs.as_array().unwrap() {
        assert_eq!(plug["drawing"]["cavities"].as_array().unwrap().len(), plug["cavities"].as_array().unwrap().len(), "{plug}");
    }
}
