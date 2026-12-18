//! Harness production outputs through `harness.export`: loading tables, the 1:1 formboard PDF,
//! the test netlist, the cut-and-strip list and the label sheet, from the sanitized look-alike.
use crate::{
    CommandError, Session,
    harness::{
        commands::{ADD_NODE, ADD_SEGMENT, CREATE, DRESS, EXPORT, IMPORT_WIREVIZ, SET_ITEM},
        outputs::{formboard, labels},
    },
};
use base64::Engine as _;
use serde_json::{Value, json};

const LOOKALIKE: &str = include_str!("../../../tests/fixtures/harness/ant-lookalike.yml");
const LOADING: &str = include_str!("../../../tests/fixtures/harness/lookalike-loading.tsv");
const NETLIST: &str = include_str!("../../../tests/fixtures/harness/lookalike-netlist.csv");
const CUTLIST: &str = include_str!("../../../tests/fixtures/harness/lookalike-cutlist.csv");

/// Apply a command on harness `Lead` exactly as GUI and MCP callers do.
fn apply(session: &mut Session, command: &str, mut params: Value) -> Result<Value, CommandError> {
    if command != EXPORT {
        params["expected_revision"] = json!(session.revision());
    }
    if !matches!(command, IMPORT_WIREVIZ | CREATE) && params.get("harness").is_none() {
        params["harness"] = json!("Lead");
    }
    session.execute(command, &params)
}

/// A new project holding the look-alike imported as harness `Lead`.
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

/// The `harness.export` file of `kind` in `format` as bytes, with its reply.
fn export(session: &mut Session, kind: &str, format: &str) -> (Vec<u8>, Value) {
    let reply = apply(session, EXPORT, json!({"kind":kind,"format":format})).unwrap();
    let contents = reply["file"]["contents"].as_str().unwrap();
    let bytes = if reply["file"]["encoding"] == "base64" {
        base64::engine::general_purpose::STANDARD.decode(contents).unwrap()
    } else {
        contents.as_bytes().to_vec()
    };
    (bytes, reply)
}

/// A harness `Lead` of one straight 6 m segment between two bare nodes.
fn six_metres() -> Session {
    let mut session = Session::default();
    session.execute("project.new", &json!({})).unwrap();
    apply(&mut session, CREATE, json!({"name":"Lead"})).unwrap();
    apply(&mut session, ADD_NODE, json!({"position":[0,0]})).unwrap();
    apply(&mut session, ADD_NODE, json!({"position":[100_000,0]})).unwrap();
    apply(&mut session, ADD_SEGMENT, json!({"from":"N1","to":"N2","length_um":6_000_000})).unwrap();
    session
}

/// The length in points of every two-point path drawn with line width `width` in `ink`.
fn bars(ink: &str, width: f64) -> Vec<f64> {
    let marker = format!("{width:.5} w\n");
    ink.match_indices(&marker)
        .filter_map(|(at, _)| {
            let mut lines = ink[at + marker.len()..].lines();
            let point = |line: Option<&str>, op: &str| -> Option<[f64; 2]> {
                let parts: Vec<&str> = line?.split(' ').collect();
                (parts.len() == 3 && parts[2] == op).then(|| [parts[0].parse().ok(), parts[1].parse().ok()]).and_then(|[x, y]| Some([x?, y?]))
            };
            let (a, b) = (point(lines.next(), "m")?, point(lines.next(), "l")?);
            Some((b[0] - a[0]).hypot(b[1] - a[1]))
        })
        .collect()
}

#[test]
fn loading_table_x1_lookalike_golden() {
    let mut session = lookalike();
    let (bytes, reply) = export(&mut session, "loading_tables", "tsv");
    assert_eq!(reply["file"]["name"], "Lead-loading-tables.tsv");
    let text = String::from_utf8(bytes).unwrap();
    let x1: Vec<&str> = text.lines().filter(|line| line.starts_with("X1\t")).collect();
    assert_eq!(x1.iter().map(|line| line.split('\t').nth(1).unwrap()).collect::<Vec<_>>(), ["1", "2", "3", "4", "5", "6", "7", "8"]);
    let wired: Vec<&str> = x1.iter().filter(|line| !line.split('\t').nth(3).unwrap().is_empty()).copied().collect();
    assert_eq!(wired.len(), 2, "rows 6 and 7 hold wires: {wired:?}");
    for (line, (got, want)) in text.split("\r\n").zip(LOADING.split("\r\n")).enumerate() {
        assert_eq!(got, want, "line {}", line + 1);
    }
    assert_eq!(text, LOADING);
    let (pdf, reply) = export(&mut session, "loading_tables", "pdf");
    assert!(pdf.starts_with(b"%PDF-"), "a PDF");
    assert_eq!(reply["pages"], 3, "one page per plug");
}

#[test]
fn formboard_pdf_is_one_to_one() {
    let session = six_metres();
    let pages = formboard::pages(&stored(&session), &crate::library::sources::Catalog::bundled()).unwrap();
    assert!(!pages.is_empty());
    for (index, page) in pages.iter().enumerate() {
        let found = bars(page.ink(), formboard::BAR_WIDTH);
        assert_eq!(found.len(), 1, "one scale bar on page {}", index + 1);
        assert!((found[0] - 283.46).abs() <= 0.01, "100 mm is 283.46 pt, the bar is {} pt", found[0]);
    }
}

#[test]
fn formboard_tiles_long_segment_over_pages() {
    let session = six_metres();
    let pages = formboard::pages(&stored(&session), &crate::library::sources::Catalog::bundled()).unwrap();
    assert_eq!(pages.len(), (6000.0 / formboard::USABLE_MM[0]).ceil() as usize);
    let join = format!("{:.5} w\n", formboard::JOIN_WIDTH);
    for (index, page) in pages.iter().enumerate() {
        assert!(page.ink().contains(&join), "join marks on page {}", index + 1);
    }
    let mut session = six_metres();
    let (pdf, reply) = export(&mut session, "formboard", "pdf");
    assert!(pdf.starts_with(b"%PDF-"));
    assert_eq!(reply["pages"], pages.len());
    assert_eq!(reply["file"]["name"], "Lead-formboard.pdf");
}

#[test]
fn formboard_uses_draft_when_unreleased() {
    let title = formboard::title(&stored(&six_metres()));
    assert!(title.contains("draft"), "{title}");
    assert!(title.contains("Lead") && title.contains("Rev A"), "{title}");
}

#[test]
fn formboard_draws_unrouted_wires_at_their_length() {
    // The look-alike has no topology: its wires lie straight at their typed length, the 6 m one tiled.
    let pages = formboard::pages(&stored(&lookalike()), &crate::library::sources::Catalog::bundled()).unwrap();
    assert!(pages.len() >= (6000.0 / formboard::USABLE_MM[0]).ceil() as usize, "{} pages", pages.len());
}

#[test]
fn test_netlist_lookalike_golden() {
    let mut session = lookalike();
    let (bytes, reply) = export(&mut session, "test_netlist", "csv");
    assert_eq!(reply["file"]["name"], "Lead-test-netlist.csv");
    let text = String::from_utf8(bytes).unwrap();
    assert!(text.contains("SIG-,X1:6\r\n") && text.contains("SIG+,T2:1\r\n"), "{text}");
    assert_eq!(text, NETLIST);
}

#[test]
fn cut_list_adds_slack_and_rounds_up_mm() {
    let mut session = lookalike();
    let (bytes, _) = export(&mut session, "cut_list", "csv");
    assert_eq!(String::from_utf8(bytes).unwrap(), CUTLIST);
    apply(&mut session, SET_ITEM, json!({"item":"W1","fields":{"slack_um":[10_400, 20_000],"strip_um":[5_000, 7_200]}})).unwrap();
    let (bytes, _) = export(&mut session, "cut_list", "csv");
    let text = String::from_utf8(bytes).unwrap();
    let w1 = text.lines().find(|line| line.starts_with("W1,")).unwrap();
    assert_eq!(w1, "W1,EXW-TXL-20,20 AWG,BK,1231,5,8,EXC-CT-22,EXT-R4-20,1", "1200 + 10.4 + 20 mm = 1230.4, rounded up");
}

#[test]
fn labels_pdf_has_one_label_per_item() {
    let mut session = lookalike();
    apply(&mut session, DRESS, json!({"label":{"text":"SIG-","on":"W1"}})).unwrap();
    apply(&mut session, DRESS, json!({"label":{"text":"SIG+","on":"W2"}})).unwrap();
    apply(&mut session, DRESS, json!({"label":{"text":"ANT","on":"X1"}})).unwrap();
    let pages = labels::pages(&stored(&session)).unwrap();
    let marker = format!("{:.5} w\n", labels::LABEL_WIDTH);
    assert_eq!(pages.iter().map(|page| page.ink().matches(&marker).count()).sum::<usize>(), 3);
    let (pdf, reply) = export(&mut session, "labels", "pdf");
    assert!(pdf.starts_with(b"%PDF-"));
    assert_eq!(reply["file"]["name"], "Lead-labels.pdf");
}

#[test]
fn export_kind_unknown_refuses() {
    let mut session = lookalike();
    let error = apply(&mut session, EXPORT, json!({"kind":"gerber","format":"pdf"})).unwrap_err();
    assert!(matches!(error, CommandError::InvalidParams(ref message) if message.contains("harness.unknown_output")), "{error:?}");
    let error = apply(&mut session, EXPORT, json!({"kind":"formboard","format":"csv"})).unwrap_err();
    assert!(matches!(error, CommandError::InvalidParams(ref message) if message.starts_with("harness.unsupported_format")), "{error:?}");
}

#[test]
fn every_output_is_deterministic() {
    let mut session = lookalike();
    let revision = session.revision();
    for (kind, formats) in [
        ("bom", &["tsv", "csv", "xlsx", "html"][..]),
        ("loading_tables", &["tsv", "csv", "xlsx", "html", "pdf"]),
        ("formboard", &["pdf"]),
        ("test_netlist", &["csv"]),
        ("cut_list", &["csv", "tsv", "xlsx", "html"]),
        ("labels", &["pdf"]),
    ] {
        for format in formats {
            assert_eq!(export(&mut session, kind, format).0, export(&mut session, kind, format).0, "{kind} {format}");
        }
    }
    assert_eq!(session.revision(), revision, "exports are reads");
}
