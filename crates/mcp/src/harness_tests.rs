//! Headless/live parity for the `harness.*` commands: one catalog, one revision check, one undo.

use super::{Backend, Headless};
use crate::{live::call_editor, net_registry_tests::OpenEditor};
use pcbcraft_engine::{
    Session,
    harness::commands::{
        ADD_ACCESSORY, ADD_INLINE, ADD_NODE, ADD_NOTE, ADD_PLUG, ADD_SEGMENT, ADD_SPLICE, ADD_VARIANT, ADD_WIRE, BOM, CATALOG, CHECK, CREATE, DELETE,
        DELETE_ITEMS, DRESS, EXPORT, FRAME, GROUP, IMPORT_FROMTO, IMPORT_WIREVIZ, INSPECT, LIST, MATE, MATING_PARTS, PLUG_FROM_BOARD, RELEASE,
        RENAME, REVIEW_BOARDS, ROUTE_WIRE, SET_CAVITY, SET_ITEM, SET_SIGNALS, SET_VARIANT, SYNC_BOARDS, TRACE,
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
    for kind in ["plugs", "wires", "groups", "splices", "inlines", "notes", "frames"] {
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

/// Both hosts return the same bytes for every output kind and format of the look-alike, and no
/// export moves the revision.
#[test]
fn harness_exports_share_live_and_headless_behavior() {
    let yaml = include_str!("../../engine/tests/fixtures/harness/ant-lookalike.yml");
    let mut setup = Session::default();
    setup.apply("project.new", &json!({})).unwrap();
    setup.apply(IMPORT_WIREVIZ, &json!({"name":"Lead","yaml":yaml,"expected_revision":setup.revision()})).unwrap();
    let snapshot = setup.snapshot().unwrap();
    let mut backend = Headless::with_project(snapshot.clone());
    let mut session = Session::default();
    session.open_snapshot(snapshot);
    let mut editor = OpenEditor { session, blocked: false };
    let revision = editor.session.revision();
    for (kind, format) in [
        ("loading_tables", "tsv"),
        ("loading_tables", "pdf"),
        ("formboard", "pdf"),
        ("test_netlist", "csv"),
        ("cut_list", "csv"),
        ("cut_list", "xlsx"),
        ("labels", "pdf"),
    ] {
        let params = json!({"harness":"Lead","kind":kind,"format":format});
        let live_reply = live(&mut editor, EXPORT, params.clone());
        let headless_reply = headless(&mut backend, EXPORT, params);
        assert_eq!(live_reply["file"], headless_reply["file"], "{kind} {format}");
        assert_eq!(live_reply["pages"], headless_reply["pages"], "{kind} {format}");
        assert!(!live_reply["file"]["contents"].as_str().unwrap().is_empty(), "{kind} {format}");
    }
    assert_eq!(editor.session.revision(), revision, "exports publish no history entry");
}

/// Both hosts list `harness.check`, give equal reports for the look-alike with one open wire,
/// and the check publishes no history entry.
#[test]
fn harness_check_share_live_and_headless_behavior() {
    let yaml = include_str!("../../engine/tests/fixtures/harness/ant-lookalike.yml");
    let mut setup = Session::default();
    setup.apply("project.new", &json!({})).unwrap();
    setup.apply(IMPORT_WIREVIZ, &json!({"name":"Lead","yaml":yaml,"expected_revision":setup.revision()})).unwrap();
    edit(&mut setup, ADD_WIRE, json!({"harness":"Lead","from":"X1:1","to":"open","gauge":20}));
    let snapshot = setup.snapshot().unwrap();
    let mut backend = Headless::with_project(snapshot.clone());
    let mut session = Session::default();
    session.open_snapshot(snapshot);
    let mut editor = OpenEditor { session, blocked: false };
    for catalog in
        [backend.call("engine.commands", json!({})).unwrap(), call_editor(&mut editor, &json!({"method":"engine.commands","params":{}})).unwrap()]
    {
        assert!(catalog.as_array().unwrap().iter().any(|entry| entry["id"] == CHECK), "{CHECK} missing");
    }
    let revision = editor.session.revision();
    let report = live(&mut editor, CHECK, json!({"harness":"Lead"}));
    let other = headless(&mut backend, CHECK, json!({"harness":"Lead"}));
    assert_eq!((&report["findings"], &report["counts"]), (&other["findings"], &other["counts"]));
    assert_eq!(report["rules"], 17);
    assert_eq!(report["counts"]["error"], 1, "{report}");
    assert_eq!(report["findings"][0]["code"], "open_end");
    assert_eq!(report["findings"][0]["location"], "X1:1");
    assert_eq!(editor.session.revision(), revision, "a check publishes no history entry");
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

/// Both hosts list the group commands, build cable C1, pair P1, splice S1 and a plugged cavity
/// with the same replies, inspect equal harnesses, refuse the same pair of three, and undo the
/// splice in one step.
#[test]
fn harness_groups_and_splices_share_live_and_headless_behavior() {
    let mut setup = Session::default();
    setup.apply("project.new", &json!({})).unwrap();
    edit(&mut setup, CREATE, json!({"name":"Cable A"}));
    edit(&mut setup, ADD_PLUG, json!({"harness":"Cable A","kind":"connector","cavities":8}));
    for (from, to) in [("X1:1", "X1:2"), ("X1:3", "X1:4"), ("X1:5", "open"), ("X1:6", "open")] {
        edit(&mut setup, ADD_WIRE, json!({"harness":"Cable A","from":from,"to":to,"gauge":22}));
    }
    let snapshot = setup.snapshot().unwrap();
    let mut backend = Headless::with_project(snapshot.clone());
    let mut session = Session::default();
    session.open_snapshot(snapshot);
    let mut editor = OpenEditor { session, blocked: false };
    for catalog in
        [backend.call("engine.commands", json!({})).unwrap(), call_editor(&mut editor, &json!({"method":"engine.commands","params":{}})).unwrap()]
    {
        for command in [GROUP, ADD_SPLICE, SET_CAVITY] {
            assert!(catalog.as_array().unwrap().iter().any(|entry| entry["id"] == command), "{command} missing");
        }
    }
    let steps = [
        (GROUP, json!({"harness":"Cable A","kind":"cable","members":["W1","W2"]}), "group", "C1"),
        (GROUP, json!({"harness":"Cable A","kind":"pair","members":["W1","W2"],"twist_per_m":33}), "group", "P1"),
        (ADD_SPLICE, json!({"harness":"Cable A","wires":["W3","W4"]}), "splice", "S1"),
        (SET_CAVITY, json!({"harness":"Cable A","plug":"X1","cavity":"8","plugged":true}), "revision", ""),
    ];
    for (command, params, field, designator) in steps {
        let mut params = params;
        params["expected_revision"] = json!(editor.session.revision());
        let live_reply = live(&mut editor, command, params.clone());
        let headless_reply = headless(&mut backend, command, params);
        assert_eq!(live_reply["revision"], headless_reply["revision"], "{command}");
        if !designator.is_empty() {
            assert_eq!(
                (live_reply[field]["designator"].as_str(), headless_reply[field]["designator"].as_str()),
                (Some(designator), Some(designator))
            );
        }
    }
    let inspected = live(&mut editor, INSPECT, json!({"harness":"Cable A"}));
    assert_eq!(match_items(inspected.clone()), match_items(headless(&mut backend, INSPECT, json!({"harness":"Cable A"}))));
    assert_eq!(inspected["harness"]["plugs"][0]["cavities"][7]["plugged"], true);
    let bom = live(&mut editor, BOM, json!({"harness":"Cable A"}));
    assert!(bom["rows"].as_array().unwrap().iter().any(|row| row[1] == "Cable, 2 x 22 AWG"), "{bom}");
    let three = json!({"command":GROUP,"inspect":false,"params":{"harness":"Cable A","kind":"pair","members":["W1","W2","W3"],"expected_revision":editor.session.revision()}});
    let refusal = call_editor(&mut editor, &json!({"method":"engine.execute","params":three})).unwrap_err().to_string();
    assert!(refusal.contains("harness.pair_needs_two"), "{refusal}");
    call_editor(&mut editor, &json!({"method":"engine.execute","params":{"command":"edit.undo","params":{}}})).unwrap();
    call_editor(&mut editor, &json!({"method":"engine.execute","params":{"command":"edit.undo","params":{}}})).unwrap();
    assert!(live(&mut editor, INSPECT, json!({"harness":"Cable A"}))["harness"].get("splices").is_none(), "one splice is one undo step");
}

/// Both hosts list the topology commands, build the Y layout N1-N4 with three segments, route W1
/// and change a segment with the same replies, inspect equal harnesses and lengths, refuse the
/// same loop, and undo the segment change in one step.
#[test]
fn harness_topology_share_live_and_headless_behavior() {
    let mut setup = Session::default();
    setup.apply("project.new", &json!({})).unwrap();
    edit(&mut setup, CREATE, json!({"name":"Cable A"}));
    edit(&mut setup, ADD_PLUG, json!({"harness":"Cable A","kind":"connector","cavities":8}));
    edit(&mut setup, ADD_PLUG, json!({"harness":"Cable A","kind":"terminal"}));
    edit(&mut setup, ADD_PLUG, json!({"harness":"Cable A","kind":"terminal"}));
    edit(&mut setup, ADD_WIRE, json!({"harness":"Cable A","from":"X1:6","to":"T1","gauge":20}));
    let snapshot = setup.snapshot().unwrap();
    let mut backend = Headless::with_project(snapshot.clone());
    let mut session = Session::default();
    session.open_snapshot(snapshot);
    let mut editor = OpenEditor { session, blocked: false };
    for catalog in
        [backend.call("engine.commands", json!({})).unwrap(), call_editor(&mut editor, &json!({"method":"engine.commands","params":{}})).unwrap()]
    {
        for command in [ADD_NODE, ADD_SEGMENT, ROUTE_WIRE] {
            assert!(catalog.as_array().unwrap().iter().any(|entry| entry["id"] == command), "{command} missing");
        }
    }
    let steps = [
        (ADD_NODE, json!({"harness":"Cable A","position":[0,0],"at":"X1"}), "node", "N1"),
        (ADD_NODE, json!({"harness":"Cable A","position":[300_000,0]}), "node", "N2"),
        (ADD_NODE, json!({"harness":"Cable A","position":[900_000,-300_000],"at":"T1"}), "node", "N3"),
        (ADD_NODE, json!({"harness":"Cable A","position":[900_000,300_000],"at":"T2"}), "node", "N4"),
        (ADD_SEGMENT, json!({"harness":"Cable A","from":"N1","to":"N2","length_um":300_000}), "segment", "N1-N2"),
        (ADD_SEGMENT, json!({"harness":"Cable A","from":"N2","to":"N3","length_um":900_000,"plus_um":5_000}), "segment", "N2-N3"),
        (ADD_SEGMENT, json!({"harness":"Cable A","from":"N2","to":"N4","length_um":5_700_000}), "segment", "N2-N4"),
        (ROUTE_WIRE, json!({"harness":"Cable A","wire":"W1"}), "revision", ""),
        (SET_ITEM, json!({"harness":"Cable A","item":"N2-N3","fields":{"length_um":1_000_000}}), "revision", ""),
    ];
    for (command, params, field, designator) in steps {
        let mut params = params;
        params["expected_revision"] = json!(editor.session.revision());
        let live_reply = live(&mut editor, command, params.clone());
        let headless_reply = headless(&mut backend, command, params);
        assert_eq!(live_reply["revision"], headless_reply["revision"], "{command}");
        if !designator.is_empty() {
            assert_eq!(
                (live_reply[field]["designator"].as_str(), headless_reply[field]["designator"].as_str()),
                (Some(designator), Some(designator))
            );
        }
    }
    let inspected = live(&mut editor, INSPECT, json!({"harness":"Cable A"}));
    let mirrored = headless(&mut backend, INSPECT, json!({"harness":"Cable A"}));
    assert_eq!(inspected["lengths"], mirrored["lengths"]);
    assert_eq!(inspected["harness"]["nodes"].as_array().map(Vec::len), mirrored["harness"]["nodes"].as_array().map(Vec::len));
    assert_eq!(inspected["lengths"][0]["nominal_um"], 1_300_000, "{}", inspected["lengths"]);
    assert_eq!(inspected["lengths"][0]["source"], "path");
    let lap = json!({"command":ADD_SEGMENT,"inspect":false,"params":{"harness":"Cable A","from":"N3","to":"N4","length_um":1,"expected_revision":editor.session.revision()}});
    let refusal = call_editor(&mut editor, &json!({"method":"engine.execute","params":lap})).unwrap_err().to_string();
    assert!(refusal.contains("harness.topology_cycle"), "{refusal}");
    call_editor(&mut editor, &json!({"method":"engine.execute","params":{"command":"edit.undo","params":{}}})).unwrap();
    assert_eq!(live(&mut editor, INSPECT, json!({"harness":"Cable A"}))["lengths"][0]["nominal_um"], 1_200_000, "one segment edit is one undo step");
}

/// Live and headless MCP dress a segment with a covering, a clip and a label with the same
/// replies, report the same bundle diameter and fill, list the same BOM rows, refuse the same
/// range off the segment, and undo each dress in one step.
#[test]
fn harness_dress_share_live_and_headless_behavior() {
    let mut setup = Session::default();
    setup.apply("project.new", &json!({})).unwrap();
    edit(&mut setup, CREATE, json!({"name":"Cable A"}));
    edit(&mut setup, ADD_PLUG, json!({"harness":"Cable A","kind":"connector","cavities":8}));
    edit(&mut setup, ADD_PLUG, json!({"harness":"Cable A","kind":"terminal"}));
    edit(&mut setup, ADD_WIRE, json!({"harness":"Cable A","from":"X1:6","to":"T1","gauge":20}));
    edit(&mut setup, ADD_WIRE, json!({"harness":"Cable A","from":"X1:7","to":"open","gauge":20}));
    edit(&mut setup, ADD_NODE, json!({"harness":"Cable A","position":[0,0],"at":"X1"}));
    edit(&mut setup, ADD_NODE, json!({"harness":"Cable A","position":[900_000,0],"at":"T1"}));
    edit(&mut setup, ADD_SEGMENT, json!({"harness":"Cable A","from":"N1","to":"N2","length_um":900_000}));
    for wire in ["W1", "W2"] {
        edit(&mut setup, SET_ITEM, json!({"harness":"Cable A","item":wire,"fields":{"od_um":1_500}}));
    }
    edit(&mut setup, ROUTE_WIRE, json!({"harness":"Cable A","wire":"W1"}));
    edit(&mut setup, ROUTE_WIRE, json!({"harness":"Cable A","wire":"W2","segments":["N1-N2"]}));
    let snapshot = setup.snapshot().unwrap();
    let mut backend = Headless::with_project(snapshot.clone());
    let mut session = Session::default();
    session.open_snapshot(snapshot);
    let mut editor = OpenEditor { session, blocked: false };
    for catalog in
        [backend.call("engine.commands", json!({})).unwrap(), call_editor(&mut editor, &json!({"method":"engine.commands","params":{}})).unwrap()]
    {
        assert!(catalog.as_array().unwrap().iter().any(|entry| entry["id"] == DRESS), "harness.dress missing");
    }
    let sleeve = json!({"library":"harness-basics","id":"sleeve-braid-10","revision":1});
    let steps = [
        (json!({"segment":"N1-N2","covering":{"part":sleeve,"start_um":0,"end_um":900_000}}), "covering", "N1-N2"),
        (json!({"segment":"N1-N2","clip":{"at_um":450_000,"description":"Clip"}}), "clip", "K1"),
        (json!({"label":{"text":"SIG+","on":"W1"}}), "label", "L1"),
    ];
    for (params, field, designator) in steps {
        let mut params = params;
        params["harness"] = json!("Cable A");
        params["expected_revision"] = json!(editor.session.revision());
        let live_reply = live(&mut editor, DRESS, params.clone());
        let headless_reply = headless(&mut backend, DRESS, params);
        assert_eq!(live_reply["revision"], headless_reply["revision"]);
        assert_eq!((live_reply[field]["designator"].as_str(), headless_reply[field]["designator"].as_str()), (Some(designator), Some(designator)));
    }
    let inspected = live(&mut editor, INSPECT, json!({"harness":"Cable A"}));
    let mirrored = headless(&mut backend, INSPECT, json!({"harness":"Cable A"}));
    // Each side mints its own covering id; everything else matches.
    let without_ids = |reply: &Value| {
        let mut rows = reply["segments"].clone();
        rows[0]["coverings"][0].as_object_mut().unwrap().remove("id");
        rows
    };
    assert_eq!(without_ids(&inspected), without_ids(&mirrored));
    // 1.155 * sqrt(2 * 1.5^2) mm = 2.450 mm; fill (2.45 / 10)^2 = 0.060.
    assert_eq!(
        (inspected["segments"][0]["bundle_um"].as_i64(), inspected["segments"][0]["coverings"][0]["fill"].as_f64()),
        (Some(2_450), Some(0.06))
    );
    assert_eq!(live(&mut editor, BOM, json!({"harness":"Cable A"}))["rows"], headless(&mut backend, BOM, json!({"harness":"Cable A"}))["rows"]);
    let off = json!({"command":DRESS,"inspect":false,"params":{"harness":"Cable A","segment":"N1-N2","clip":{"at_um":900_001},"expected_revision":editor.session.revision()}});
    let refusal = call_editor(&mut editor, &json!({"method":"engine.execute","params":off})).unwrap_err().to_string();
    assert!(refusal.contains("harness.range_outside_segment"), "{refusal}");
    call_editor(&mut editor, &json!({"method":"engine.execute","params":{"command":"edit.undo","params":{}}})).unwrap();
    let undone = live(&mut editor, INSPECT, json!({"harness":"Cable A"}));
    assert!(
        undone["harness"].get("labels").is_none() && undone["harness"]["clips"].as_array().map(Vec::len) == Some(1),
        "one label is one undo step"
    );
}

/// Both hosts list the trace and board review commands, trace net A from J1 through W1 to J2
/// with equal hops, review the same renamed net, sync it in one undo step and leave the
/// revision alone on the reads.
#[test]
fn harness_trace_and_sync_share_live_and_headless_behavior() {
    let mut setup = board_with_j1();
    // X1 was made when pad 2 was net OLD; J1 calls it B now.
    edit(&mut setup, ADD_PLUG, json!({"harness":"Cable A","kind":"connector","cavities":["1","2","3","4"],"labels":["A","OLD","GND","NC"]}));
    edit(&mut setup, MATE, json!({"harness":"Cable A","plug":"X1","footprint":"J1","pin_map":{"1":"1","2":"2","3":"3","4":"4"}}));
    edit(&mut setup, ADD_PLUG, json!({"harness":"Cable A","kind":"terminal"}));
    edit(&mut setup, ADD_WIRE, json!({"harness":"Cable A","from":"X1:1","to":"T1","gauge":20}));
    let snapshot = setup.snapshot().unwrap();
    let mut backend = Headless::with_project(snapshot.clone());
    let mut session = Session::default();
    session.open_snapshot(snapshot);
    let mut editor = OpenEditor { session, blocked: false };
    for catalog in
        [backend.call("engine.commands", json!({})).unwrap(), call_editor(&mut editor, &json!({"method":"engine.commands","params":{}})).unwrap()]
    {
        for command in [TRACE, REVIEW_BOARDS, SYNC_BOARDS] {
            assert!(catalog.as_array().unwrap().iter().any(|entry| entry["id"] == command), "{command} missing");
        }
    }
    let revision = editor.session.revision();
    let trace = json!({"harness":"Cable A","net":"A"});
    let hops = live(&mut editor, TRACE, trace.clone());
    assert_eq!(hops["hops"], headless(&mut backend, TRACE, trace)["hops"]);
    let walked: Vec<_> = hops["hops"].as_array().unwrap().iter().map(|hop| hop["designator"].clone()).collect();
    assert_eq!(walked, [json!("A"), json!("J1:1"), json!("X1:1"), json!("W1"), json!("T1:1")]);
    let review = json!({"harness":"Cable A"});
    let changes = live(&mut editor, REVIEW_BOARDS, review.clone());
    assert_eq!(changes["changes"], headless(&mut backend, REVIEW_BOARDS, review)["changes"]);
    assert_eq!(changes["changes"][0]["detail"], "OLD->B", "{changes}");
    assert_eq!(editor.session.revision(), revision, "trace and review publish no history entry");
    let sync = json!({"harness":"Cable A","expected_revision":revision});
    let live_reply = live(&mut editor, SYNC_BOARDS, sync.clone());
    assert_eq!(live_reply["revision"], headless(&mut backend, SYNC_BOARDS, sync)["revision"]);
    assert_eq!(live(&mut editor, REVIEW_BOARDS, json!({"harness":"Cable A"}))["changes"], json!([]));
    call_editor(&mut editor, &json!({"method":"engine.execute","params":{"command":"edit.undo","params":{}}})).unwrap();
    assert_eq!(editor.session.revision(), revision + 2, "undo is one more revision");
    assert_eq!(live(&mut editor, REVIEW_BOARDS, json!({"harness":"Cable A"}))["changes"][0]["detail"], "OLD->B", "one undo restores the label");
}

/// Both hosts list the variant and release commands, add and rename the same variant, give equal
/// variant BOMs, refuse the same unknown item, release revision A with the same output set, and
/// undo each edit in one step.
#[test]
fn harness_variants_and_release_share_live_and_headless_behavior() {
    let yaml = include_str!("../../engine/tests/fixtures/harness/ant-lookalike.yml");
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
        for id in [ADD_VARIANT, SET_VARIANT, RELEASE] {
            assert!(catalog.as_array().unwrap().iter().any(|entry| entry["id"] == id), "{id} missing");
        }
    }
    let steps = [
        (ADD_VARIANT, json!({"name":"Short","omit":["W2"]})),
        (SET_VARIANT, json!({"variant":"Short","name":"Short lead"})),
        (RELEASE, json!({"note":"first","date":"2026-12-17"})),
    ];
    for (command, params) in steps {
        let mut params = params;
        params["harness"] = json!("Lead");
        params["expected_revision"] = json!(editor.session.revision());
        let before = editor.session.revision();
        let live_reply = live(&mut editor, command, params.clone());
        let headless_reply = headless(&mut backend, command, params);
        assert_eq!(live_reply["revision"], headless_reply["revision"], "{command}");
        assert_eq!(editor.session.revision(), before + 1, "{command} is one revision");
        if command == RELEASE {
            // Each side mints its own variant id, so the digests differ; the rest matches.
            let without_digest = |reply: &Value| {
                let mut release = reply["release"].clone();
                release.as_object_mut().unwrap().remove("digest").map(|digest| digest.as_str().unwrap().len()).zip(Some(release))
            };
            assert_eq!(without_digest(&live_reply), without_digest(&headless_reply));
            // The formboard and drawing sheets print the digest in their title block; every other file matches.
            let differing: Vec<_> = live_reply["files"]
                .as_array()
                .unwrap()
                .iter()
                .zip(headless_reply["files"].as_array().unwrap())
                .filter(|(live, headless)| live != headless)
                .map(|(live, _)| live["name"].as_str().unwrap())
                .collect();
            assert_eq!(differing, ["Lead-rev-A-formboard.pdf", "Lead-rev-A-wiring.pdf", "Lead-rev-A-layout.pdf"]);
            let names: Vec<_> = live_reply["files"].as_array().unwrap().iter().map(|file| file["name"].as_str().unwrap()).collect();
            assert_eq!(
                names,
                [
                    "Lead-rev-A-bom.tsv",
                    "Lead-rev-A-loading-tables.pdf",
                    "Lead-rev-A-formboard.pdf",
                    "Lead-rev-A-test-netlist.csv",
                    "Lead-rev-A-cut-list.csv",
                    "Lead-rev-A-labels.pdf",
                    "Lead-rev-A-wiring.pdf",
                    "Lead-rev-A-layout.pdf"
                ]
            );
        }
    }
    let variant = json!({"harness":"Lead","variant":"Short lead"});
    let bom = live(&mut editor, BOM, variant.clone());
    assert_eq!(bom["rows"], headless(&mut backend, BOM, variant)["rows"]);
    assert!(!bom["rows"].to_string().contains("GN"), "{bom}");
    let inspected = live(&mut editor, INSPECT, json!({"harness":"Lead"}));
    assert_eq!(inspected["harness"]["revision"], "B", "{inspected}");
    assert_eq!(inspected["harness"]["releases"][0]["date"], "2026-12-17", "{inspected}");
    let unknown = json!({"command":ADD_VARIANT,"inspect":false,"params":{"harness":"Lead","name":"Bad","omit":["W99"],"expected_revision":editor.session.revision()}});
    let refusal = call_editor(&mut editor, &json!({"method":"engine.execute","params":unknown})).unwrap_err().to_string();
    let other = backend.call("engine.execute", unknown).unwrap_err().to_string();
    assert!(refusal.contains("harness.unknown_item") && other.contains("harness.unknown_item"), "{refusal} / {other}");
    let undo =
        |editor: &mut OpenEditor| call_editor(editor, &json!({"method":"engine.execute","params":{"command":"edit.undo","params":{}}})).unwrap();
    undo(&mut editor);
    let undone = live(&mut editor, INSPECT, json!({"harness":"Lead"}));
    assert!(undone["harness"].get("releases").is_none() && undone["harness"]["revision"] == "A", "one release is one undo step: {undone}");
    undo(&mut editor);
    assert_eq!(live(&mut editor, INSPECT, json!({"harness":"Lead"}))["harness"]["variants"][0]["name"], "Short", "one rename is one undo step");
    undo(&mut editor);
    assert!(live(&mut editor, INSPECT, json!({"harness":"Lead"}))["harness"].get("variants").is_none(), "one variant is one undo step");
}

/// Every `harness.*` command of the engine catalog is in the catalog an open editor publishes,
/// and none is headless only, so a live MCP client reaches every harness edit and read.
#[test]
fn every_harness_command_is_a_live_mcp_tool() {
    let mut session = Session::default();
    session.apply("project.new", &json!({})).unwrap();
    let mut editor = OpenEditor { session, blocked: false };
    let live_catalog = call_editor(&mut editor, &json!({"method":"engine.commands","params":{}})).unwrap();
    let live_ids: Vec<&str> = live_catalog.as_array().unwrap().iter().filter_map(|entry| entry["id"].as_str()).collect();
    let harness: Vec<&str> = pcbcraft_engine::catalog().iter().map(|command| command.id).filter(|id| id.starts_with("harness.")).collect();
    assert_eq!(harness.len(), 44, "{harness:?}");
    for id in harness {
        assert!(!pcbcraft_engine::headless_only(id), "{id} is headless only");
        assert!(live_ids.contains(&id), "{id} missing from the live catalog");
    }
}

/// The look-alike lead built by MCP with `add_plug`, `add_wire` and `add_accessory` only exports
/// the same BOM bytes as the WireViz import of it.
#[test]
fn harness_full_build_by_mcp_matches_import() {
    let golden = include_str!("../../engine/tests/fixtures/harness/ant-lookalike.bom.tsv");
    let mut session = Session::default();
    session.apply("project.new", &json!({})).unwrap();
    let mut editor = OpenEditor { session, blocked: false };
    let maker = |name: &str| format!("Example {name}");
    let mut steps = vec![
        (CREATE, json!({"name":"Lead"})),
        (
            ADD_PLUG,
            json!({"kind":"connector","cavities":8,"designator":"X1","description":"Generic 8-way receptacle","manufacturer":maker("Connectors"),"mpn":"EXC-8R-001","labels":["NC","NC","NC","NC","NC","SIG-","SIG+","NC"]}),
        ),
        (
            ADD_ACCESSORY,
            json!({"plug":"X1","description":"Crimp contact","manufacturer":maker("Connectors"),"mpn":"EXC-CT-22","qty":"populated","unit":"pcs"}),
        ),
        (ADD_ACCESSORY, json!({"plug":"X1","description":"Heat shrink, adhesive, 12 mm","qty":1,"unit":"pcs"})),
    ];
    for terminal in ["T1", "T2"] {
        steps.push((
            ADD_PLUG,
            json!({"kind":"terminal","designator":terminal,"description":"Ring terminal M4","manufacturer":maker("Terminals"),"mpn":"EXT-R4-20"}),
        ));
        steps.push((ADD_ACCESSORY, json!({"plug":terminal,"description":"Heat shrink, adhesive, 12 mm","qty":1,"unit":"pcs"})));
    }
    for (from, to, color, length_um) in [("X1:6", "T1:1", "BK", 1_200_000), ("X1:7", "T2:1", "GN", 6_000_000)] {
        steps.push((
            ADD_WIRE,
            json!({"from":from,"to":to,"gauge":20,"color":color,"length_um":length_um,"manufacturer":maker("Wire"),"mpn":"EXW-TXL-20"}),
        ));
    }
    for (command, mut params) in steps {
        if command != CREATE {
            params["harness"] = json!("Lead");
        }
        params["expected_revision"] = json!(editor.session.revision());
        let before = editor.session.revision();
        live(&mut editor, command, params);
        assert_eq!(editor.session.revision(), before + 1, "{command} is one undo step");
    }
    let exported = live(&mut editor, EXPORT, json!({"harness":"Lead","kind":"bom","format":"tsv"}));
    assert_eq!(exported["file"]["contents"], golden);
}

/// Both hosts fill a signal column, put a diode on a wire, a note on the canvas and a device
/// frame round X1 with the same replies, each as one undo step, and list the diode and the
/// device in the BOM.
#[test]
fn harness_wiring_view_items_share_live_and_headless_behavior() {
    let mut setup = Session::default();
    setup.apply("project.new", &json!({})).unwrap();
    edit(&mut setup, CREATE, json!({"name":"Lead"}));
    edit(&mut setup, ADD_PLUG, json!({"harness":"Lead","kind":"connector","cavities":4}));
    edit(&mut setup, ADD_WIRE, json!({"harness":"Lead","from":"X1:1","to":"open","gauge":22}));
    let snapshot = setup.snapshot().unwrap();
    let mut backend = Headless::with_project(snapshot.clone());
    let mut session = Session::default();
    session.open_snapshot(snapshot);
    let mut editor = OpenEditor { session, blocked: false };
    let steps = [
        (SET_SIGNALS, json!({"harness":"Lead","plug":"X1","text":"CAN_H\nCAN_L\nGND"})),
        (ADD_INLINE, json!({"harness":"Lead","wire":"W1","kind":"diode","value":"1N4148"})),
        (ADD_NOTE, json!({"harness":"Lead","text":"Keep away from the motor","position":[0, 0]})),
        (FRAME, json!({"harness":"Lead","name":"Amplifier","kind":"device","members":["X1"],"description":"Amplifier box"})),
    ];
    for (command, params) in steps {
        let before = editor.session.revision();
        let mut params = params;
        params["expected_revision"] = json!(before);
        let live_reply = live(&mut editor, command, params.clone());
        let headless_reply = headless(&mut backend, command, params);
        assert_eq!(live_reply["revision"], headless_reply["revision"], "{command}");
        assert_eq!(editor.session.revision(), before + 1, "{command} is one undo step");
    }
    let inspected = live(&mut editor, INSPECT, json!({"harness":"Lead"}));
    assert_eq!(match_items(inspected.clone()), match_items(headless(&mut backend, INSPECT, json!({"harness":"Lead"}))));
    assert_eq!(inspected["harness"]["plugs"][0]["cavities"][1]["label"], "CAN_L", "{inspected}");
    let bom = live(&mut editor, BOM, json!({"harness":"Lead"}));
    let rows = bom["rows"].as_array().unwrap();
    for name in ["Diode, 1N4148", "Device, Amplifier box"] {
        assert!(rows.iter().any(|row| row[1] == name), "{name}: {bom}");
    }
    call_editor(&mut editor, &json!({"method":"engine.execute","params":{"command":"edit.undo","params":{}}})).unwrap();
    assert!(live(&mut editor, INSPECT, json!({"harness":"Lead"}))["harness"].get("frames").is_none(), "one frame is one undo step");
}

/// The connector catalog reads the same on a live editor and headless, with no project open on
/// either: a search finds the bundled 2x4 Micro-Fit housing and its header finds it back. A plug
/// placed from that part takes its cavities, maker and MPN in one undo step, and its BOM line
/// carries the MPN.
#[test]
fn harness_catalog_share_live_and_headless_behavior() {
    let mut backend = Headless::default();
    let mut editor = OpenEditor { session: Session::default(), blocked: false };
    let search = json!({"query":"Micro-Fit 2x4","kind":"housing"});
    let found = live(&mut editor, CATALOG, search.clone());
    assert_eq!(found, headless(&mut backend, CATALOG, search), "one catalog on both hosts, with no project open");
    assert_eq!(found["total"], 1, "{found}");
    let row = &found["rows"][0];
    assert_eq!((&row["cavities"], &row["rows"], &row["pitch_um"]), (&json!(8), &json!(2), &json!(3000)));
    assert_eq!((&row["options"][0]["manufacturer"], &row["options"][0]["mpn"]), (&json!("Molex"), &json!("43025-0800")));
    let part = row["part"].clone();
    let mates = json!({"mpn":"43045-0812"});
    let housings = live(&mut editor, MATING_PARTS, mates.clone());
    assert_eq!(housings, headless(&mut backend, MATING_PARTS, mates));
    assert_eq!(housings["mates"][0]["part"], part);
    let face = live(&mut editor, CATALOG, json!({"part":part}))["part"]["face"].clone();
    assert_eq!((face["cavities"].as_array().unwrap().len(), &face["source"]), (8, &json!("part")));

    editor.session.apply("project.new", &json!({})).unwrap();
    let revision = editor.session.revision();
    live(&mut editor, CREATE, json!({"name":"Lead","expected_revision":revision}));
    let before = editor.session.revision();
    live(&mut editor, ADD_PLUG, json!({"harness":"Lead","kind":"connector","part":part,"config":"Standard","expected_revision":before}));
    assert_eq!(editor.session.revision(), before + 1, "one history entry");
    let plug = live(&mut editor, INSPECT, json!({"harness":"Lead"}))["harness"]["plugs"][0].clone();
    assert_eq!(plug["cavities"].as_array().unwrap().len(), 8);
    assert_eq!((&plug["item"]["manufacturer"], &plug["item"]["mpn"]), (&json!("Molex"), &json!("43025-0800")));
    let bom = live(&mut editor, BOM, json!({"harness":"Lead"}));
    assert!(bom["rows"].as_array().unwrap().iter().any(|row| row.as_array().unwrap().contains(&json!("43025-0800"))), "{bom}");
    live(&mut editor, "edit.undo", json!({}));
    assert!(live(&mut editor, INSPECT, json!({"harness":"Lead"}))["harness"].get("plugs").is_none(), "one undo removes the plug");
    let stale = call_editor(
        &mut editor,
        &json!({"method":"engine.execute","params":{"command":ADD_PLUG,"inspect":false,"params":{"harness":"Lead","kind":"connector","part":part,"expected_revision":0}}}),
    );
    assert!(stale.is_err(), "a stale revision is refused");
}
