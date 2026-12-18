//! Harness commands, undo and native storage: one undo step per edit, the stale-revision
//! refusal, a byte-identical save and reopen, and a refused unregistered or missing document.
use crate::{
    CommandError, Session,
    harness::commands::{CREATE, DELETE, INSPECT, LIST, RENAME},
    persistence::{CURRENT_PROJECT_FORMAT, Documents, ENTRY_POINT, decode_documents, decode_packed, encode_documents, encode_packed},
};
use serde_json::{Value, json};

/// Apply a revision-checked command exactly as GUI and MCP callers do.
fn apply(session: &mut Session, command: &str, mut params: Value) -> Value {
    if !matches!(command, "project.new" | "edit.undo" | "edit.redo") {
        params["expected_revision"] = json!(session.revision());
    }
    session.execute_without_inspection(command, &params).unwrap()
}

/// A new project with one harness named `name`, and the harness ID the create reply names.
fn with_harness(name: &str) -> (Session, String) {
    let mut session = Session::default();
    apply(&mut session, "project.new", json!({}));
    let reply = apply(&mut session, CREATE, json!({"name":name}));
    let id = reply["harness"].as_str().unwrap().to_owned();
    (session, id)
}

/// The `harness.list` entries.
fn list(session: &mut Session) -> Vec<Value> {
    session.execute(LIST, &json!({})).unwrap()["harnesses"].as_array().unwrap().clone()
}

/// Parse one saved JSON document.
fn document(docs: &Documents, path: &str) -> Value {
    serde_json::from_slice(&docs[path]).unwrap()
}

/// Decoding must fail for `reason`; any other failure or a success fails the test.
#[track_caller]
fn refused_on_read(documents: &Documents, reason: &str) {
    let refusal = decode_documents(documents).err().unwrap_or_else(|| panic!("expected {reason:?}, the documents decoded"));
    assert!(refusal.contains(reason), "expected {reason:?}, got {refusal:?}");
}

#[test]
fn create_adds_one_harness_and_one_undo_step() {
    let (mut s, id) = with_harness("Cable A");
    let harnesses = list(&mut s);
    assert_eq!(harnesses.len(), 1);
    assert_eq!(harnesses[0]["id"], id);
    assert_eq!(harnesses[0]["name"], "Cable A");
    assert_eq!(harnesses[0]["revision"], "A");
    assert!(uuid::Uuid::parse_str(&id).is_ok());
    apply(&mut s, "edit.undo", json!({}));
    assert!(list(&mut s).is_empty());
    apply(&mut s, "edit.redo", json!({}));
    assert_eq!(list(&mut s)[0]["id"], id);
    let inspected = s.execute(INSPECT, &json!({"harness":"cable a"})).unwrap();
    assert_eq!(inspected["harness"]["id"], id);
    assert_eq!(inspected["harness"]["name"], "Cable A");
}

#[test]
fn create_refuses_stale_revision() {
    let mut s = Session::default();
    apply(&mut s, "project.new", json!({}));
    let stale = s.revision() - 1;
    let error = s.apply(CREATE, &json!({"name":"Cable A","expected_revision":stale})).unwrap_err();
    assert!(matches!(error, CommandError::StaleRevision { current } if current == s.revision()), "{error:?}");
    assert!(list(&mut s).is_empty());
}

#[test]
fn create_refuses_a_name_in_use_without_regard_to_case() {
    let (mut s, _) = with_harness("Cable A");
    let revision = s.revision();
    let error = s.apply(CREATE, &json!({"name":"CABLE A","expected_revision":revision})).unwrap_err();
    assert!(matches!(error, CommandError::InvalidParams(ref reason) if reason.contains("Cable A")), "{error:?}");
    assert_eq!(s.revision(), revision);
}

#[test]
fn rename_and_delete_are_single_steps() {
    let (mut s, id) = with_harness("Cable A");
    apply(&mut s, RENAME, json!({"harness":id,"name":"Cable B"}));
    assert_eq!(list(&mut s)[0]["name"], "Cable B");
    let revision = s.revision();
    apply(&mut s, RENAME, json!({"harness":"Cable B","name":"Cable B"}));
    assert_eq!(s.revision(), revision, "a rename to the same name publishes nothing");
    apply(&mut s, "edit.undo", json!({}));
    assert_eq!(list(&mut s)[0]["name"], "Cable A");
    apply(&mut s, DELETE, json!({"harness":id}));
    assert!(list(&mut s).is_empty());
    apply(&mut s, "edit.undo", json!({}));
    assert_eq!(list(&mut s)[0]["id"], id);
    let revision = s.revision();
    let error = s.apply(DELETE, &json!({"harness":"No such cable","expected_revision":revision})).unwrap_err();
    assert!(matches!(error, CommandError::InvalidParams(ref reason) if reason.contains("Unknown harness")), "{error:?}");
}

#[test]
fn save_open_round_trip_is_byte_identical() {
    let (s, id) = with_harness("Cable A");
    let project = s.snapshot().unwrap();
    let docs = encode_documents(project.clone()).unwrap();
    let path = format!("harnesses/{id}.json");
    assert_eq!(document(&docs, &path)["format"], "pcbcraft-harness/1");
    assert_eq!(document(&docs, &path)["harness"]["name"], "Cable A");
    let entry = document(&docs, ENTRY_POINT);
    assert_eq!(entry["format"], "pcbcraft-project/79");
    assert_eq!(entry["harnesses"], json!([id]));
    let reopened = decode_documents(&docs).unwrap();
    assert_eq!(reopened.harnesses().collect::<Vec<_>>(), project.harnesses().collect::<Vec<_>>());
    assert_eq!(encode_documents(reopened).unwrap(), docs);
    assert_eq!(decode_packed(&encode_packed(project).unwrap()).unwrap().documents, docs);
}

#[test]
fn project_without_harness_keeps_its_format() {
    let (mut s, _) = with_harness("Cable A");
    apply(&mut s, "edit.undo", json!({}));
    let docs = encode_documents(s.snapshot().unwrap()).unwrap();
    assert_eq!(document(&docs, ENTRY_POINT)["format"], CURRENT_PROJECT_FORMAT);
    assert!(document(&docs, ENTRY_POINT).get("harnesses").is_none());
    assert!(!docs.keys().any(|path| path.starts_with("harnesses/")));
}

#[test]
fn unknown_file_under_harnesses_refuses_open() {
    let (s, _) = with_harness("Cable A");
    let mut docs = encode_documents(s.snapshot().unwrap()).unwrap();
    let stranger = format!("harnesses/{}.json", uuid::Uuid::from_u128(7));
    docs.insert(stranger.clone(), docs.iter().find(|(path, _)| path.starts_with("harnesses/")).unwrap().1.clone());
    refused_on_read(&docs, &format!("{stranger}: unexpected or unused project document"));
}

#[test]
fn harness_registry_and_documents_must_match() {
    let (s, id) = with_harness("Cable A");
    let docs = encode_documents(s.snapshot().unwrap()).unwrap();
    let mut missing = docs.clone();
    missing.remove(&format!("harnesses/{id}.json"));
    refused_on_read(&missing, "missing harness document");
    let mut renamed = docs.clone();
    let other = uuid::Uuid::from_u128(7);
    let bytes = renamed.remove(&format!("harnesses/{id}.json")).unwrap();
    renamed.insert(format!("harnesses/{other}.json"), bytes);
    let mut entry = document(&renamed, ENTRY_POINT);
    entry["harnesses"] = json!([other]);
    renamed.insert(ENTRY_POINT.into(), serde_json::to_vec_pretty(&entry).unwrap());
    refused_on_read(&renamed, "harness identity does not match");
    let mut empty = docs.clone();
    let mut entry = document(&docs, ENTRY_POINT);
    entry["harnesses"] = json!([]);
    empty.insert(ENTRY_POINT.into(), serde_json::to_vec_pretty(&entry).unwrap());
    refused_on_read(&empty, "harnesses requires pcbcraft-project/79");
    let mut older = docs;
    let mut entry = document(&older, ENTRY_POINT);
    entry["format"] = json!("pcbcraft-project/78");
    older.insert(ENTRY_POINT.into(), serde_json::to_vec_pretty(&entry).unwrap());
    refused_on_read(&older, "harnesses requires pcbcraft-project/79");
}

/// The published contracts list exactly the `harness.*` commands the catalog runs, so no harness
/// command is missing from the snapshot and no stale one stays in it.
#[test]
fn contracts_json_lists_every_harness_command() {
    let snapshot: Value = serde_json::from_str(include_str!("../../../../../docs/schemas/command-contracts.json")).unwrap();
    let listed: std::collections::BTreeSet<&str> =
        snapshot["commands"].as_object().unwrap().keys().map(String::as_str).filter(|id| id.starts_with("harness.")).collect();
    let catalog: std::collections::BTreeSet<&str> =
        crate::catalog().iter().map(|command| command.id).filter(|id| id.starts_with("harness.")).collect();
    assert_eq!(listed, catalog);
    assert_eq!(catalog.len(), 34, "{catalog:?}");
}
