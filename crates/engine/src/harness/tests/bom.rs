//! The harness BOM: WireViz-compatible rows from the sanitized look-alike, grouped accessories,
//! populated-cavity multipliers, summed wire lengths, every export format, and no edit.
use crate::{
    CommandError, Session,
    harness::commands::{BOM, EXPORT, IMPORT_WIREVIZ},
};
use serde_json::{Value, json};

const LOOKALIKE: &str = include_str!("../../../tests/fixtures/harness/ant-lookalike.yml");
const GOLDEN: &str = include_str!("../../../tests/fixtures/harness/ant-lookalike.bom.tsv");

/// Apply a revision-checked command exactly as GUI and MCP callers do.
fn apply(session: &mut Session, command: &str, mut params: Value) -> Result<Value, CommandError> {
    if !matches!(command, "project.new" | BOM | EXPORT) {
        params["expected_revision"] = json!(session.revision());
    }
    session.execute(command, &params)
}

/// A new project holding `yaml` imported as harness `Lead`.
fn imported(yaml: &str) -> Session {
    let mut session = Session::default();
    apply(&mut session, "project.new", json!({})).unwrap();
    apply(&mut session, IMPORT_WIREVIZ, json!({"name":"Lead","yaml":yaml})).unwrap();
    session
}

/// The BOM rows of harness `Lead`.
fn rows(session: &mut Session) -> Vec<Vec<String>> {
    serde_json::from_value(apply(session, BOM, json!({"harness":"Lead"})).unwrap()["rows"].clone()).unwrap()
}

/// The row whose description is `description`.
#[track_caller]
fn row<'a>(rows: &'a [Vec<String>], description: &str) -> &'a [String] {
    rows.iter().find(|row| row[1] == description).unwrap_or_else(|| panic!("no {description} row in {rows:?}"))
}

#[test]
fn bom_lookalike_matches_golden_tsv_line_for_line() {
    let mut session = imported(LOOKALIKE);
    let reply = apply(&mut session, EXPORT, json!({"harness":"Lead","kind":"bom","format":"tsv"})).unwrap();
    assert_eq!(reply["file"]["name"], "Lead-bom.tsv");
    assert_eq!(reply["file"]["encoding"], "utf-8");
    let contents = reply["file"]["contents"].as_str().unwrap();
    for (line, (got, want)) in contents.split("\r\n").zip(GOLDEN.split("\r\n")).enumerate() {
        assert_eq!(got, want, "line {}", line + 1);
    }
    assert_eq!(contents, GOLDEN);
}

#[test]
fn bom_groups_heat_shrink_across_plugs() {
    let rows = rows(&mut imported(LOOKALIKE));
    assert_eq!(row(&rows, "Heat shrink, adhesive, 12 mm")[2..], ["3", "pcs", "T1, T2, X1", "", ""]);
}

#[test]
fn bom_populated_multiplier_counts_wired_cavities() {
    let rows = rows(&mut imported(LOOKALIKE));
    assert_eq!(row(&rows, "Crimp contact")[2..5], ["2", "pcs", "X1"], "cavities 6 and 7 hold wires");
}

#[test]
fn bom_wire_rows_sum_lengths_per_color() {
    let yaml = "connectors:\n  X1: {pincount: 2}\n  X2: {pincount: 2}\ncables:\n  W1: {gauge: 20 AWG, length: 1.2, colors: [BK]}\n  W2: {gauge: 20 AWG, length: 1.2, colors: [BK]}\nconnections:\n  - [X1: [1], W1: [1], X2: [1]]\n  - [X1: [2], W2: [1], X2: [2]]\n";
    let rows = rows(&mut imported(yaml));
    assert_eq!(row(&rows, "Wire, 20 AWG, BK")[2..5], ["2.4", "m", "W1, W2"]);
    assert_eq!(row(&rows, "Connector, 2 pins")[2..5], ["2", "", "X1, X2"]);
    assert_eq!(rows.iter().map(|row| row[0].as_str()).collect::<Vec<_>>(), ["1", "2"], "ids are 1..n in row order");
}

#[test]
fn bom_formats_csv_xlsx_html() {
    let mut session = imported(LOOKALIKE);
    for (format, encoding) in [("csv", "utf-8"), ("html", "utf-8"), ("xlsx", "base64"), ("tsv", "utf-8")] {
        let reply = apply(&mut session, EXPORT, json!({"harness":"Lead","kind":"bom","format":format})).unwrap();
        assert_eq!(reply["file"]["name"], format!("Lead-bom.{format}"));
        assert_eq!(reply["file"]["encoding"], encoding);
        let contents = reply["file"]["contents"].as_str().unwrap();
        assert!(!contents.is_empty(), "{format}");
        if format == "xlsx" {
            use base64::Engine as _;
            let bytes = base64::engine::general_purpose::STANDARD.decode(contents).unwrap();
            assert!(bytes.starts_with(b"PK"), "xlsx is a zip");
        }
    }
    let refused = apply(&mut session, EXPORT, json!({"harness":"Lead","kind":"bom","format":"pdf"})).unwrap_err();
    assert!(matches!(refused, CommandError::InvalidParams(_)), "{refused:?}");
}

#[test]
fn bom_is_read_only() {
    let mut session = imported(LOOKALIKE);
    let revision = session.revision();
    let reply = apply(&mut session, BOM, json!({"harness":"Lead","variant":null})).unwrap();
    assert_eq!(reply["revision"], json!(revision));
    assert_eq!(reply["columns"], json!(["Id", "Description", "Qty", "Unit", "Designators", "Manufacturer", "MPN"]));
    apply(&mut session, EXPORT, json!({"harness":"Lead","kind":"bom","format":"tsv"})).unwrap();
    assert_eq!(session.revision(), revision, "no edit, no history entry");
}
