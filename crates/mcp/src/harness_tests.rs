//! Headless/live parity for the `harness.*` commands: one catalog, one revision check, one undo.

use super::{Backend, Headless};
use crate::{live::call_editor, net_registry_tests::OpenEditor};
use pcbcraft_engine::{
    Session,
    harness::commands::{CREATE, DELETE, INSPECT, LIST, RENAME},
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
