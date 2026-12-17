//! Headless/live parity for the `harness.*` commands: one catalog, one revision check, one undo.

use super::{Backend, Headless};
use crate::{live::call_editor, net_registry_tests::OpenEditor};
use pcbcraft_engine::{
    Session,
    harness::commands::{
        ADD_ACCESSORY, ADD_PLUG, ADD_WIRE, BOM, CREATE, DELETE, DELETE_ITEMS, EXPORT, IMPORT_FROMTO, IMPORT_WIREVIZ, INSPECT, LIST, MATE,
        PLUG_FROM_BOARD, RENAME, SET_ITEM,
    },
};
use serde_json::{Value, json};

/// Run one `engine.execute` request on the live editor.
fn live(editor: &mut OpenEditor, command: &str, params: Value) -> Value {
    call_editor(editor, &json!({"method":"engine.execute","params":{"command":command,"inspect":false,"params":params}})).unwrap()
}

/// Run the same request on the headless backend.
fn headless(backend: &mut Headless, command: &str, params: Value) -> Value {
    backend.call("engine.execute", json!({"command":command,"inspect":false,"params":params})).unwrap()
}

/// The live and the headless client list the same five commands, give the same `harness.create`
/// reply shape, return equal list and inspect replies for one project, and share one undo step.
#[test]
fn harness_create_list_share_live_and_headless_behavior() {
    let mut setup = Session::default();
    setup.apply("project.new", &json!({})).unwrap();
    setup.apply(CREATE, &json!({"name":"Cable A","expected_revision":setup.revision()})).unwrap();
    let snapshot = setup.snapshot().unwrap();
    let mut backend = Headless::with_project(snapshot.clone());
    let mut session = Session::default();
    session.open_snapshot(snapshot);
    let mut editor = OpenEditor { session, blocked: false };

    for catalog in
        [backend.call("engine.commands", json!({})).unwrap(), call_editor(&mut editor, &json!({"method":"engine.commands","params":{}})).unwrap()]
    {
        for command in [CREATE, RENAME, DELETE, LIST, INSPECT] {
            assert!(catalog.as_array().unwrap().iter().any(|entry| entry["id"] == command), "{command} missing");
        }
    }
    for (command, params) in [(LIST, json!({})), (INSPECT, json!({"harness":"Cable A"}))] {
        assert_eq!(live(&mut editor, command, params.clone()), headless(&mut backend, command, params));
    }

    let revision = editor.session.revision();
    let created = live(&mut editor, CREATE, json!({"name":"Cable B","expected_revision":revision}));
    let mirrored = headless(&mut backend, CREATE, json!({"name":"Cable B","expected_revision":revision}));
    let keys = |reply: &Value| reply.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert_eq!(keys(&created), vec!["harness".to_owned(), "revision".to_owned()]);
    assert_eq!(keys(&created), keys(&mirrored));
    assert_eq!(created["revision"], mirrored["revision"]);
    let id = created["harness"].as_str().unwrap();
    let listed = live(&mut editor, LIST, json!({}));
    assert!(listed["harnesses"].as_array().unwrap().iter().any(|row| row["id"] == id && row["name"] == "Cable B"));
    let stale = json!({"command":CREATE,"inspect":false,"params":{"name":"Cable C","expected_revision":revision}});
    assert!(call_editor(&mut editor, &json!({"method":"engine.execute","params":stale})).is_err());

    call_editor(&mut editor, &json!({"method":"engine.execute","params":{"command":"edit.undo","params":{}}})).unwrap();
    let names: Vec<_> = live(&mut editor, LIST, json!({}))["harnesses"].as_array().unwrap().iter().map(|row| row["name"].clone()).collect();
    assert_eq!(names, vec![json!("Cable A")]);
}

/// Replace each plug and wire UUID of an inspected harness with its designator, so two hosts'
/// fresh identities compare equal.
fn match_items(mut inspected: Value) -> String {
    let mut text = inspected.to_string();
    for kind in ["plugs", "wires"] {
        for item in inspected["harness"][kind].as_array_mut().into_iter().flatten() {
            let (id, designator) = (item["id"].as_str().unwrap_or_default().to_owned(), item["designator"].as_str().unwrap_or_default().to_owned());
            text = text.replace(&id, &format!("<{designator}>"));
        }
    }
    text
}

/// Both hosts list the item commands, build X1 (8 cavities), T1 and W1 with the same replies,
/// inspect equal harnesses after matching fresh UUIDs, and undo one wire in one step.
#[test]
fn harness_add_plug_and_wire_share_live_and_headless_behavior() {
    let mut setup = Session::default();
    setup.apply("project.new", &json!({})).unwrap();
    setup.apply(CREATE, &json!({"name":"Cable A","expected_revision":setup.revision()})).unwrap();
    let snapshot = setup.snapshot().unwrap();
    let mut backend = Headless::with_project(snapshot.clone());
    let mut session = Session::default();
    session.open_snapshot(snapshot);
    let mut editor = OpenEditor { session, blocked: false };
    for catalog in
        [backend.call("engine.commands", json!({})).unwrap(), call_editor(&mut editor, &json!({"method":"engine.commands","params":{}})).unwrap()]
    {
        for command in [ADD_PLUG, ADD_WIRE, SET_ITEM, DELETE_ITEMS] {
            assert!(catalog.as_array().unwrap().iter().any(|entry| entry["id"] == command), "{command} missing");
        }
    }
    let steps = [
        (ADD_PLUG, json!({"harness":"Cable A","kind":"connector","cavities":8,"labels":["NC","NC","NC","NC","NC","SIG-","SIG+","NC"]})),
        (ADD_PLUG, json!({"harness":"Cable A","kind":"terminal"})),
        (
            ADD_WIRE,
            json!({"harness":"Cable A","from":"X1:6","to":"T1:1","spec":{"library":"harness-basics","id":"wire-txl-20","revision":1},"color":"BK"}),
        ),
        (SET_ITEM, json!({"harness":"Cable A","item":"W1","fields":{"net":"SIG-"}})),
    ];
    for (command, params) in steps {
        let mut params = params;
        params["expected_revision"] = json!(editor.session.revision());
        let live_reply = live(&mut editor, command, params.clone());
        let headless_reply = headless(&mut backend, command, params);
        assert_eq!(live_reply["revision"], headless_reply["revision"], "{command}");
        for field in ["plug", "wire"] {
            assert_eq!(live_reply[field]["designator"], headless_reply[field]["designator"], "{command} {field}");
        }
    }
    let inspected = live(&mut editor, INSPECT, json!({"harness":"Cable A"}));
    assert_eq!(match_items(inspected.clone()), match_items(headless(&mut backend, INSPECT, json!({"harness":"Cable A"}))));
    assert_eq!(inspected["harness"]["wires"][0]["gauge"], json!({"awg":20}));
    let busy = json!({"command":ADD_WIRE,"inspect":false,"params":{"harness":"Cable A","from":"X1:6","to":"X1:1","gauge":20,"expected_revision":editor.session.revision()}});
    let refusal = call_editor(&mut editor, &json!({"method":"engine.execute","params":busy})).unwrap_err().to_string();
    assert!(refusal.contains("harness.cavity_in_use"), "{refusal}");
    call_editor(&mut editor, &json!({"method":"engine.execute","params":{"command":"edit.undo","params":{}}})).unwrap();
    assert!(live(&mut editor, INSPECT, json!({"harness":"Cable A"}))["harness"]["wires"][0].get("net").is_none(), "one set_item is one undo step");
}

/// Both hosts list the import commands, import the look-alike WireViz file with zero warnings
/// into equal harnesses, add the same from-to wires and accessory, and undo the import in one step.
#[test]
fn harness_import_wireviz_share_live_and_headless_behavior() {
    let yaml = include_str!("../../engine/tests/fixtures/harness/ant-lookalike.yml");
    let mut setup = Session::default();
    setup.apply("project.new", &json!({})).unwrap();
    let snapshot = setup.snapshot().unwrap();
    let mut backend = Headless::with_project(snapshot.clone());
    let mut session = Session::default();
    session.open_snapshot(snapshot);
    let mut editor = OpenEditor { session, blocked: false };
    for catalog in
        [backend.call("engine.commands", json!({})).unwrap(), call_editor(&mut editor, &json!({"method":"engine.commands","params":{}})).unwrap()]
    {
        for command in [IMPORT_WIREVIZ, IMPORT_FROMTO, ADD_ACCESSORY] {
            assert!(catalog.as_array().unwrap().iter().any(|entry| entry["id"] == command), "{command} missing");
        }
    }
    let steps = [
        (IMPORT_WIREVIZ, json!({"name":"Lead","yaml":yaml})),
        (IMPORT_FROMTO, json!({"harness":"Lead","text":"Wire,From,To,Gauge,Color\nW3,X1:1,T3,20,RD\n"})),
        (ADD_ACCESSORY, json!({"harness":"Lead","plug":"T3","description":"Heat shrink","qty":1,"unit":"pcs"})),
    ];
    for (command, params) in steps {
        let mut params = params;
        params["expected_revision"] = json!(editor.session.revision());
        let live_reply = live(&mut editor, command, params.clone());
        let headless_reply = headless(&mut backend, command, params);
        assert_eq!(live_reply["revision"], headless_reply["revision"], "{command}");
        assert_eq!(live_reply["warnings"], headless_reply["warnings"], "{command}");
    }
    let inspected = live(&mut editor, INSPECT, json!({"harness":"Lead"}));
    // Each host imported its own harness, so its ID is fresh too.
    let without_id = |mut inspected: Value| {
        inspected["harness"]["id"] = Value::Null;
        match_items(inspected)
    };
    assert_eq!(without_id(inspected.clone()), without_id(headless(&mut backend, INSPECT, json!({"harness":"Lead"}))));
    assert_eq!(inspected["harness"]["plugs"].as_array().unwrap().len(), 4);
    assert_eq!(inspected["harness"]["wires"].as_array().unwrap().len(), 3);
    let bad = json!({"command":IMPORT_WIREVIZ,"inspect":false,"params":{"name":"Bad","yaml":"connections:\n  - [X9: [1]]\n","expected_revision":editor.session.revision()}});
    let refusal = call_editor(&mut editor, &json!({"method":"engine.execute","params":bad})).unwrap_err().to_string();
    assert!(refusal.contains("harness.import_unknown_designator: line 2"), "{refusal}");
    for _ in 0..3 {
        call_editor(&mut editor, &json!({"method":"engine.execute","params":{"command":"edit.undo","params":{}}})).unwrap();
    }
    assert_eq!(live(&mut editor, LIST, json!({}))["harnesses"], json!([]), "one import is one undo step");
}

/// Both hosts list the BOM commands, return the same rows and the same export bytes of the
/// imported look-alike in every format, and neither read moves the revision.
#[test]
fn harness_bom_share_live_and_headless_behavior() {
    let yaml = include_str!("../../engine/tests/fixtures/harness/ant-lookalike.yml");
    let golden = include_str!("../../engine/tests/fixtures/harness/ant-lookalike.bom.tsv");
    let mut setup = Session::default();
    setup.apply("project.new", &json!({})).unwrap();
    setup.apply(IMPORT_WIREVIZ, &json!({"name":"Lead","yaml":yaml,"expected_revision":setup.revision()})).unwrap();
    let snapshot = setup.snapshot().unwrap();
    let mut backend = Headless::with_project(snapshot.clone());
    let mut session = Session::default();
    session.open_snapshot(snapshot);
    let mut editor = OpenEditor { session, blocked: false };
    for catalog in
        [backend.call("engine.commands", json!({})).unwrap(), call_editor(&mut editor, &json!({"method":"engine.commands","params":{}})).unwrap()]
    {
        for command in [BOM, EXPORT] {
            assert!(catalog.as_array().unwrap().iter().any(|entry| entry["id"] == command), "{command} missing");
        }
    }
    let revision = editor.session.revision();
    let live_rows = live(&mut editor, BOM, json!({"harness":"Lead"}));
    assert_eq!(live_rows["rows"], headless(&mut backend, BOM, json!({"harness":"Lead"}))["rows"]);
    assert_eq!(live_rows["rows"].as_array().unwrap().len(), 6);
    for format in ["tsv", "csv", "html", "xlsx"] {
        let params = json!({"harness":"Lead","kind":"bom","format":format});
        let live_file = live(&mut editor, EXPORT, params.clone())["file"].clone();
        assert_eq!(live_file, headless(&mut backend, EXPORT, params)["file"], "{format}");
        if format == "tsv" {
            assert_eq!(live_file["contents"], golden);
        }
    }
    assert_eq!(editor.session.revision(), revision, "reads publish no history entry");
}

/// Apply one edit to `setup` at its current revision.
fn edit(setup: &mut Session, command: &str, mut params: Value) {
    params["expected_revision"] = json!(setup.revision());
    setup.apply(command, &params).unwrap();
}

/// A board project with header J1 (nets A, B, GND, NC on pads 1-4) and harness `Cable A`.
fn board_with_j1() -> Session {
    let mut setup = Session::default();
    setup.apply("project.new", &json!({"create_board":true})).unwrap();
    edit(&mut setup, pcbcraft_engine::PLACE_SYMBOL, json!({"definition":"header-4","x_nm":0,"y_nm":0}));
    let symbol = setup.project().unwrap().symbols()[0].id();
    let mapping = json!({"1":"1","2":"2","3":"3","4":"4"});
    edit(&mut setup, pcbcraft_engine::PLACE_FOOTPRINT, json!({"symbol":symbol,"definition":"header-1x04-254","mapping":mapping,"x_nm":0,"y_nm":0}));
    let pins: Vec<_> = ["A", "B", "GND", "NC"].iter().enumerate().map(|(index, name)| json!({"pin":(index + 1).to_string(),"name":name})).collect();
    edit(&mut setup, pcbcraft_engine::schematic::label_pins::LABEL_PINS, json!({"symbol":symbol,"pins":pins,"style":"local"}));
    edit(&mut setup, CREATE, json!({"name":"Cable A"}));
    setup
}

/// Both hosts list the board commands, make X1 from J1 with the same reply and labels, mate an
/// 8-cavity X2 with a pin map, refuse the same mismatch, and undo each edit in one step.
#[test]
fn harness_plug_from_board_share_live_and_headless_behavior() {
    let snapshot = board_with_j1().snapshot().unwrap();
    let mut backend = Headless::with_project(snapshot.clone());
    let mut session = Session::default();
    session.open_snapshot(snapshot);
    let mut editor = OpenEditor { session, blocked: false };
    for catalog in
        [backend.call("engine.commands", json!({})).unwrap(), call_editor(&mut editor, &json!({"method":"engine.commands","params":{}})).unwrap()]
    {
        for command in [PLUG_FROM_BOARD, MATE] {
            assert!(catalog.as_array().unwrap().iter().any(|entry| entry["id"] == command), "{command} missing");
        }
    }
    let steps = [
        (PLUG_FROM_BOARD, json!({"harness":"Cable A","footprint":"J1"})),
        (ADD_PLUG, json!({"harness":"Cable A","kind":"connector","cavities":8})),
        (MATE, json!({"harness":"Cable A","plug":"X2","footprint":"J1","pin_map":{"5":"1","6":"2","7":"3","8":"4"}})),
    ];
    for (command, params) in steps {
        let mut params = params;
        params["expected_revision"] = json!(editor.session.revision());
        let live_reply = live(&mut editor, command, params.clone());
        let headless_reply = headless(&mut backend, command, params);
        assert_eq!(live_reply["revision"], headless_reply["revision"], "{command}");
        assert_eq!(live_reply["plug"]["designator"], headless_reply["plug"]["designator"], "{command}");
    }
    let inspected = live(&mut editor, INSPECT, json!({"harness":"Cable A"}));
    assert_eq!(match_items(inspected.clone()), match_items(headless(&mut backend, INSPECT, json!({"harness":"Cable A"}))));
    let x1 = &inspected["harness"]["plugs"][0];
    let labels: Vec<_> = x1["cavities"].as_array().unwrap().iter().map(|cavity| cavity["label"].clone()).collect();
    assert_eq!(labels, [json!("A"), json!("B"), json!("GND"), json!("NC")]);
    assert_eq!(x1["mates"]["reference"], "J1");
    let mismatch = json!({"command":MATE,"inspect":false,"params":{"harness":"Cable A","plug":"X2","footprint":"J1","expected_revision":editor.session.revision()}});
    let refusal = call_editor(&mut editor, &json!({"method":"engine.execute","params":mismatch})).unwrap_err().to_string();
    assert!(refusal.contains("harness.pin_map_mismatch"), "{refusal}");
    call_editor(&mut editor, &json!({"method":"engine.execute","params":{"command":"edit.undo","params":{}}})).unwrap();
    assert!(live(&mut editor, INSPECT, json!({"harness":"Cable A"}))["harness"]["plugs"][1].get("mates").is_none(), "one mate is one undo step");
}
