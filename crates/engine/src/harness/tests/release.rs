//! Harness release: a release freezes the current revision with the digest of its document and
//! moves the harness to the next letter, refuses while the check has errors, and returns the
//! full output set stamped with the released revision.
use crate::{
    CommandError, Session,
    harness::{
        commands::{ADD_VARIANT, ADD_WIRE, IMPORT_WIREVIZ, RELEASE},
        outputs::formboard,
        release::next_revision,
    },
    persistence::{decode_documents, encode_documents},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const LOOKALIKE: &str = include_str!("../../../tests/fixtures/harness/ant-lookalike.yml");

/// Apply a revision-checked command on harness `Lead` exactly as GUI and MCP callers do.
fn apply(session: &mut Session, command: &str, mut params: Value) -> Result<Value, CommandError> {
    if command != "edit.undo" {
        params["expected_revision"] = json!(session.revision());
    }
    if !matches!(command, IMPORT_WIREVIZ | "edit.undo") && params.get("harness").is_none() {
        params["harness"] = json!("Lead");
    }
    session.execute(command, &params)
}

/// The look-alike lead imported as harness `Lead`.
fn lookalike() -> Session {
    let mut session = Session::default();
    session.execute("project.new", &json!({})).unwrap();
    apply(&mut session, IMPORT_WIREVIZ, json!({"name":"Lead","yaml":LOOKALIKE})).unwrap();
    session
}

/// The stored harness `Lead`.
fn stored(session: &Session) -> crate::harness::Harness {
    session.snapshot().unwrap().harnesses().next().unwrap().clone()
}

#[test]
fn revision_letters_run_a_to_z_then_aa() {
    assert_eq!(next_revision("A"), "B");
    assert_eq!(next_revision("Y"), "Z");
    assert_eq!(next_revision("Z"), "AA");
    assert_eq!(next_revision("AZ"), "BA");
    assert_eq!(next_revision("ZZ"), "AAA");
}

#[test]
fn release_freezes_revision_and_bumps() {
    let mut s = lookalike();
    let reply = apply(&mut s, RELEASE, json!({"note":"first","date":"2026-12-17"})).unwrap();
    let harness = stored(&s);
    assert_eq!(harness.revision, "B");
    assert_eq!(harness.releases.len(), 1);
    let release = &harness.releases[0];
    assert_eq!((release.revision.as_str(), release.note.as_str(), release.date.as_str()), ("A", "first", "2026-12-17"));
    assert_eq!(release.digest.len(), 64);
    assert_eq!(reply["release"]["revision"], "A");
    // One undo step takes the release back.
    apply(&mut s, "edit.undo", json!({})).unwrap();
    let harness = stored(&s);
    assert_eq!((harness.revision.as_str(), harness.releases.len()), ("A", 0));
}

#[test]
fn release_refuses_with_check_errors() {
    let mut s = lookalike();
    apply(&mut s, ADD_WIRE, json!({"from":"X1:1","to":"open","gauge":20})).unwrap();
    let before = s.revision();
    let error = apply(&mut s, RELEASE, json!({"date":"2026-12-17"})).unwrap_err();
    assert!(
        matches!(error, CommandError::InvalidParams(ref message) if message.starts_with("harness.release_blocked") && message.contains("open_end")),
        "{error:?}"
    );
    assert_eq!(s.revision(), before);
    // A variant with errors blocks the release too, and names the variant.
    let mut s = lookalike();
    apply(&mut s, ADD_VARIANT, json!({"name":"No T2","omit":["T2"]})).unwrap();
    let error = apply(&mut s, RELEASE, json!({"date":"2026-12-17"})).unwrap_err();
    assert!(matches!(error, CommandError::InvalidParams(ref message) if message.contains("No T2") && message.contains("open_end")), "{error:?}");
}

#[test]
fn release_digest_is_sha256_of_canonical_document() {
    let mut s = lookalike();
    let before = stored(&s);
    apply(&mut s, RELEASE, json!({"date":"2026-12-17"})).unwrap();
    let bytes = before.encode().unwrap();
    let digest: String = Sha256::digest(&bytes).iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(stored(&s).releases[0].digest, digest);
    // A second release of the unchanged harness at B leaves out the releases, so the digest only
    // differs by the revision letter.
    apply(&mut s, RELEASE, json!({"date":"2026-12-18"})).unwrap();
    let harness = stored(&s);
    assert_eq!((harness.revision.as_str(), harness.releases[1].revision.as_str()), ("C", "B"));
    assert_ne!(harness.releases[1].digest, digest);
}

#[test]
fn released_outputs_carry_revision() {
    let mut s = lookalike();
    let reply = apply(&mut s, RELEASE, json!({"note":"first","date":"2026-12-17"})).unwrap();
    let names: Vec<&str> = reply["files"].as_array().unwrap().iter().map(|file| file["name"].as_str().unwrap()).collect();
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
    let released = crate::harness::release::as_released(&stored(&s)).unwrap();
    let title = formboard::title(&released);
    assert!(title.contains("Rev A") && title.contains("released 2026-12-17"), "{title}");
    assert!(formboard::title(&stored(&s)).contains("Rev B - draft"));
}

#[test]
fn released_harness_reopens_byte_identical() {
    let mut s = lookalike();
    apply(&mut s, ADD_VARIANT, json!({"name":"Short","omit":["W2"]})).unwrap();
    apply(&mut s, RELEASE, json!({"note":"first","date":"2026-12-17"})).unwrap();
    let docs = encode_documents(s.snapshot().unwrap()).unwrap();
    let reopened = decode_documents(&docs).unwrap();
    assert_eq!(reopened.harnesses().next().unwrap().releases, stored(&s).releases);
    assert_eq!(encode_documents(reopened).unwrap(), docs);
}

#[test]
fn release_archive_holds_the_output_set() {
    let mut s = lookalike();
    assert!(s.release_archive(&json!({"harness":"Lead"})).unwrap().is_none(), "no release yet");
    apply(&mut s, RELEASE, json!({"date":"2026-12-17"})).unwrap();
    let (name, bytes) = s.release_archive(&json!({"harness":"Lead"})).unwrap().unwrap();
    assert_eq!(name, "Lead-rev-A.zip");
    assert_eq!(bytes, s.release_archive(&json!({"harness":"Lead"})).unwrap().unwrap().1, "deterministic");
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    assert_eq!(zip.len(), 8);
    assert!(zip.by_name("Lead-rev-A-formboard.pdf").is_ok());
}
