//! Headless/live parity for the `harness.*` commands: one catalog, one revision check, one undo.

use super::{Backend, Headless};
use crate::{live::call_editor, net_registry_tests::OpenEditor};
use pcbcraft_engine::{
    Session,
    harness::commands::{ADD_PLUG, ADD_WIRE, CREATE, DELETE, DELETE_ITEMS, INSPECT, LIST, RENAME, SET_ITEM},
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
