//! Batch C6 drawing exports: the Wiring and Layout sheets with a zone border and a title block
//! from the release record, per-plug connection tables, a formboard that prints only the panels
//! holding harness content, its geometry as data, and the one-step fit of an off-scale segment.
use crate::{
    CommandError, Session,
    harness::{
        commands::{ADD_NODE, ADD_SEGMENT, DRESS, EXPORT, FIT_SEGMENT, IMPORT_WIREVIZ, INSPECT, RELEASE, ROUTE_WIRE},
        drawing::drawn_um,
        outputs::formboard,
    },
    library::sources::Catalog,
    schematic_pdf::tests::{objects, text_runs},
};
use base64::Engine as _;
use serde_json::{Value, json};

const LOOKALIKE: &str = include_str!("../../../tests/fixtures/harness/ant-lookalike.yml");

/// Apply a command on harness `Lead` exactly as GUI and MCP callers do.
fn apply(session: &mut Session, command: &str, mut params: Value) -> Result<Value, CommandError> {
    if !matches!(command, EXPORT | INSPECT | "edit.undo") {
        params["expected_revision"] = json!(session.revision());
    }
    if !matches!(command, IMPORT_WIREVIZ | "edit.undo") && params.get("harness").is_none() {
        params["harness"] = json!("Lead");
    }
    session.execute(command, &params)
}

/// The look-alike lead imported as harness `Lead`, with no layout.
fn lookalike() -> Session {
    let mut session = Session::default();
    session.execute("project.new", &json!({})).unwrap();
    apply(&mut session, IMPORT_WIREVIZ, json!({"name":"Lead","yaml":LOOKALIKE})).unwrap();
    session
}

/// The look-alike laid out as the routed tour lead that printed 195 A3 formboard pages before C6:
/// X1 at N1, branch N2, T1 at N3, T2 at N4; N1-N2 300 mm +5/-2, N2-N3 900 mm, N2-N4 5700 mm drawn
/// as a 721 mm diagonal; both wires routed, a braided sleeve, a clip and a label.
fn routed() -> Session {
    let mut s = lookalike();
    apply(&mut s, ADD_NODE, json!({"position":[0,0],"at":"X1"})).unwrap();
    apply(&mut s, ADD_NODE, json!({"position":[300_000,0]})).unwrap();
    apply(&mut s, ADD_NODE, json!({"position":[900_000,-300_000],"at":"T1"})).unwrap();
    apply(&mut s, ADD_NODE, json!({"position":[900_000,400_000],"at":"T2"})).unwrap();
    apply(&mut s, ADD_SEGMENT, json!({"from":"N1","to":"N2","length_um":300_000,"plus_um":5_000,"minus_um":2_000})).unwrap();
    apply(&mut s, ADD_SEGMENT, json!({"from":"N2","to":"N3","length_um":900_000})).unwrap();
    apply(&mut s, ADD_SEGMENT, json!({"from":"N2","to":"N4","length_um":5_700_000})).unwrap();
    apply(&mut s, ROUTE_WIRE, json!({"wire":"W1"})).unwrap();
    apply(&mut s, ROUTE_WIRE, json!({"wire":"W2"})).unwrap();
    let sleeve = json!({"library":"harness-basics","id":"sleeve-braid-10","revision":1});
    let clip = json!({"library":"harness-basics","id":"clip-fir-tree-8-12","revision":1});
    apply(&mut s, DRESS, json!({"segment":"N2-N4","covering":{"part":sleeve,"start_um":500_000,"end_um":5_200_000}})).unwrap();
    apply(&mut s, DRESS, json!({"segment":"N2-N4","clip":{"part":clip,"at_um":2_850_000}})).unwrap();
    apply(&mut s, DRESS, json!({"segment":"N1-N2","label":{"text":"LEAD-01","at_um":150_000}})).unwrap();
    s
}

/// The stored harness `Lead`.
fn stored(session: &Session) -> crate::harness::Harness {
    session.snapshot().unwrap().harnesses().next().unwrap().clone()
}

/// The decoded bytes of an exported or released file reply.
fn bytes(file: &Value) -> Vec<u8> {
    let contents = file["contents"].as_str().unwrap();
    if file["encoding"] == "base64" { base64::engine::general_purpose::STANDARD.decode(contents).unwrap() } else { contents.as_bytes().to_vec() }
}

/// `harness.export` of `kind` in `format`: the file bytes and the reply.
fn export(session: &mut Session, kind: &str, format: &str) -> (Vec<u8>, Value) {
    let reply = apply(session, EXPORT, json!({"kind":kind,"format":format})).unwrap();
    (bytes(&reply["file"]), reply)
}

/// The text runs of every page of a PDF, page by page, decoded through the fonts' Unicode maps.
fn page_texts(pdf: &[u8]) -> Vec<Vec<String>> {
    let objects = objects(pdf);
    let pages: Vec<usize> = (1..=objects.len()).filter(|id| objects[id - 1].starts_with("<< /Type /Page /")).collect();
    pages.into_iter().map(|page| text_runs(&objects, page).into_iter().map(|(text, _)| text).collect()).collect()
}

#[test]
fn formboard_prints_only_panels_with_content() {
    let mut s = routed();
    let (pdf, reply) = export(&mut s, "formboard", "pdf");
    let count = reply["pages"].as_u64().unwrap() as usize;
    assert!(count < 20, "the routed look-alike printed 195 A3 pages, most blank; now {count}");
    let texts = page_texts(&pdf);
    assert_eq!(texts.len(), count);
    let pages = formboard::pages(&stored(&s), &Catalog::bundled()).unwrap();
    assert_eq!(pages.len(), count);
    for (index, page) in pages.iter().enumerate() {
        // The tile's drawing sits between the frame clip and its restore; it must hold harness ink.
        let drawn = page.ink().split("re W n\n").nth(2).and_then(|rest| rest.split("\nQ\n").next()).unwrap_or_default();
        assert!(drawn.contains(" l\n") || drawn.contains("Tj"), "page {} is blank", index + 1);
        let panel = texts[index].iter().find(|text| text.contains("panel ")).unwrap_or_else(|| panic!("page {} names no panel", index + 1));
        let reference = panel.split("panel ").nth(1).unwrap().split(' ').next().unwrap();
        assert!(reference.chars().next().unwrap().is_ascii_uppercase() && reference[1..].parse::<usize>().is_ok(), "{panel}");
    }
}

#[test]
fn formboard_keeps_the_scale_bar_on_every_panel() {
    let pages = formboard::pages(&stored(&routed()), &Catalog::bundled()).unwrap();
    let marker = format!("{:.5} w\n", formboard::BAR_WIDTH);
    for page in &pages {
        let at = page.ink().find(&marker).expect("a scale bar");
        let lines: Vec<&str> = page.ink()[at + marker.len()..].lines().take(2).collect();
        let x = |line: &str| line.split(' ').next().unwrap().parse::<f64>().unwrap();
        assert!((x(lines[1]) - x(lines[0]) - 283.465).abs() < 0.001, "100 mm is 283.465 pt: {lines:?}");
    }
}

#[test]
fn formboard_marks_cutlines_and_bend_radius() {
    let mut s = routed();
    let (pdf, _) = export(&mut s, "formboard", "pdf");
    let all: Vec<String> = page_texts(&pdf).into_iter().flatten().collect();
    for plug in ["X1", "T1", "T2"] {
        assert!(all.iter().any(|text| text == &format!("CUT {plug}")), "a cutline at the {plug} end: {all:?}");
    }
    for segment in ["N1-N2", "N2-N3", "N2-N4"] {
        assert!(all.iter().any(|text| text.starts_with(segment) && text.contains("R min ")), "bend radius on {segment}: {all:?}");
    }
    // The braided sleeve bends no tighter than its part's 30 mm; the bare branch 10 bundle diameters.
    assert!(all.iter().any(|text| text.starts_with("N2-N4") && text.contains("R min 30 mm")), "{all:?}");
}

#[test]
fn formboard_data_lists_the_board_geometry() {
    let mut s = routed();
    let (csv, reply) = export(&mut s, "formboard_data", "csv");
    assert_eq!(reply["file"]["name"], "Lead-formboard-data.csv");
    let text = String::from_utf8(csv).unwrap();
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some("kind,name,x1_mm,y1_mm,x2_mm,y2_mm,length_mm,bend_radius_mm,note"));
    let rows: Vec<Vec<&str>> = lines.map(|line| line.split(',').collect()).collect();
    let segments: Vec<&Vec<&str>> = rows.iter().filter(|row| row[0] == "segment").collect();
    assert_eq!(segments.len(), 3);
    for row in segments {
        let number = |index: usize| row[index].parse::<f64>().unwrap();
        let drawn = (number(4) - number(2)).hypot(number(5) - number(3));
        assert!((drawn - number(6)).abs() < 0.01, "a segment lies at its set length: {row:?}");
    }
    let (_, pdf) = export(&mut s, "formboard", "pdf");
    assert_eq!(rows.iter().filter(|row| row[0] == "panel").count() as u64, pdf["pages"].as_u64().unwrap(), "one panel row per printed page");
    assert_eq!(rows.iter().filter(|row| row[0] == "cutline").count(), 3);
}

#[test]
fn wiring_pdf_draws_the_view_and_connection_tables() {
    let mut s = lookalike();
    let (pdf, reply) = export(&mut s, "wiring_pdf", "pdf");
    assert_eq!(reply["file"]["name"], "Lead-wiring.pdf");
    assert_eq!(reply["pages"], 2, "the wiring sheet, then one sheet of connection tables");
    let pages = page_texts(&pdf);
    for item in ["X1", "T1", "T2", "W1", "W2"] {
        assert!(pages[0].iter().any(|text| text == item), "{item} on the wiring sheet: {:?}", pages[0]);
    }
    // The zone border: columns 1..8 along the top and bottom, rows A..F down the sides.
    for zone in ["1", "8", "A", "F"] {
        assert!(pages[0].iter().filter(|text| *text == zone).count() >= 2, "zone marker {zone} on both sides");
    }
    assert!(pages[0].iter().any(|text| text == "draft"), "an unreleased sheet says draft: {:?}", pages[0]);
    for column in ["Cavity", "Wire", "Contact", "Seal", "To"] {
        assert!(pages[1].iter().any(|text| text == column), "{column} column: {:?}", pages[1]);
    }
    assert!(pages[1].iter().any(|text| text == "EXT-R4-20"), "the terminal contact: {:?}", pages[1]);
    assert!(pages[1].iter().any(|text| text.starts_with("X1 ")) && pages[1].iter().any(|text| text.starts_with("T2 ")), "a table per plug");
}

#[test]
fn layout_pdf_draws_segments_with_names_and_lengths() {
    let mut s = routed();
    let (pdf, reply) = export(&mut s, "layout_pdf", "pdf");
    assert_eq!(reply["file"]["name"], "Lead-layout.pdf");
    assert_eq!(reply["pages"], 1);
    let texts = page_texts(&pdf).remove(0);
    // N1-N2 is drawn at its length; N2-N3 (671 mm) and N2-N4 (721 mm) are more than 10 % off.
    for item in [
        "X1",
        "T1",
        "T2",
        "N1-N2  300 mm +5/-2",
        "N2-N3  900 mm (drawn 671 mm, not to scale)",
        "N2-N4  5700 mm (drawn 721 mm, not to scale)",
        "LEAD-01",
    ] {
        assert!(texts.iter().any(|text| text == item), "{item}: {texts:?}");
    }
}

#[test]
fn released_sheets_carry_the_release_record() {
    let mut s = routed();
    let reply = apply(&mut s, RELEASE, json!({"date":"2026-12-18","note":"first"})).unwrap();
    let digest = reply["release"]["digest"].as_str().unwrap().to_owned();
    let files = reply["files"].as_array().unwrap();
    for name in ["Lead-rev-A-wiring.pdf", "Lead-rev-A-layout.pdf", "Lead-rev-A-formboard.pdf"] {
        let file = files.iter().find(|file| file["name"] == name).unwrap_or_else(|| panic!("{name} in the release set"));
        let texts: Vec<String> = page_texts(&bytes(file)).into_iter().flatten().collect();
        assert!(texts.iter().any(|text| text.contains(&format!("SHA-256 {digest}"))), "{name} carries the digest: {texts:?}");
        assert!(texts.iter().any(|text| text.contains("2026-12-18")), "{name} carries the release date");
        if name.ends_with("formboard.pdf") {
            assert!(texts.iter().any(|text| text.contains("Rev A - released 2026-12-18")), "{texts:?}");
        } else {
            assert!(texts.iter().any(|text| text == "released") && texts.iter().any(|text| text == "A"), "{name} title block: {texts:?}");
        }
    }
}

#[test]
fn drawing_exports_take_their_formats() {
    let mut s = lookalike();
    for (kind, format) in [("wiring_pdf", "csv"), ("layout_pdf", "tsv"), ("formboard_data", "pdf")] {
        let error = apply(&mut s, EXPORT, json!({"kind":kind,"format":format})).unwrap_err();
        assert!(matches!(error, CommandError::InvalidParams(ref message) if message.starts_with("harness.unsupported_format")), "{error:?}");
    }
    let revision = s.revision();
    for (kind, format) in [("wiring_pdf", "pdf"), ("layout_pdf", "pdf"), ("formboard_data", "csv")] {
        assert_eq!(export(&mut s, kind, format).0, export(&mut s, kind, format).0, "{kind} is deterministic");
    }
    assert_eq!(s.revision(), revision, "exports are reads");
}

#[test]
fn fit_segment_moves_the_far_side_to_the_set_length() {
    let mut s = routed();
    let segment = |s: &Session, name: &str| stored(s).segment(name).unwrap().clone();
    let before = stored(&s);
    assert_eq!(drawn_um(&before, &segment(&s, "N2-N4")), 721_110, "drawn as a 721 mm diagonal");
    let revision = s.revision();
    apply(&mut s, FIT_SEGMENT, json!({"segment":"N2-N4"})).unwrap();
    assert_eq!(s.revision(), revision + 1, "one edit");
    let after = stored(&s);
    assert!((drawn_um(&after, &segment(&s, "N2-N4")) - 5_700_000).abs() <= 1, "drawn at its set length");
    let node = |harness: &crate::harness::Harness, name: &str| harness.nodes.iter().find(|node| node.name == name).unwrap().position;
    assert_eq!(node(&after, "N3"), node(&before, "N3"), "the other branch stays");
    assert_eq!(node(&after, "N2"), node(&before, "N2"), "the near end stays");
    // Already at its length: nothing to do, no revision.
    apply(&mut s, FIT_SEGMENT, json!({"segment":"N2-N4"})).unwrap();
    assert_eq!(s.revision(), revision + 1);
    apply(&mut s, "edit.undo", json!({})).unwrap();
    assert_eq!(stored(&s).nodes, before.nodes, "one undo step");
    let error = apply(&mut s, FIT_SEGMENT, json!({"segment":"N7-N9"})).unwrap_err();
    assert!(matches!(error, CommandError::InvalidParams(ref message) if message.starts_with("harness.unknown_item")), "{error:?}");
}
