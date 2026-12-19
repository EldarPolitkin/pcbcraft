//! Outputs > Data: every data output opens in the BOM window the Schematic uses. The rows are
//! the output's `harness.export` rows, a row click selects the items it names on the Harness
//! pane, and Export file saves the `harness.export` file of the chosen format.
use super::{
    assembly_export::{command, live_click},
    harness_workspace::{enter, fixture, handles, pane, project},
    *,
};

/// The look-alike lead imported as harness `Lead`, on the Outputs tab.
fn lead() -> Harness<'static, PcbApp> {
    let mut h = project();
    enter(&mut h);
    let yaml = std::fs::read_to_string(fixture("ant-lookalike.yml")).unwrap();
    let revision = command(&mut h, "harness.list", json!({})).unwrap()["revision"].clone();
    command(&mut h, "harness.import_wireviz", json!({"name":"Lead","yaml":yaml,"expected_revision":revision})).unwrap();
    h.run();
    live_click(&mut h, "tab:Outputs");
    h
}

/// The `harness.export` file of `kind` in `format`: its name, bytes and text lines.
fn exported(h: &mut Harness<'_, PcbApp>, kind: &str, format: &str) -> (String, Vec<u8>) {
    let reply = command(h, "harness.export", json!({"harness":"Lead","kind":kind,"format":format})).unwrap();
    let contents = reply["file"]["contents"].as_str().unwrap();
    let bytes = if reply["file"]["encoding"] == "base64" {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.decode(contents).unwrap()
    } else {
        contents.as_bytes().to_vec()
    };
    (reply["file"]["name"].as_str().unwrap().to_owned(), bytes)
}

#[test]
fn every_data_output_opens_in_the_bom_window_with_its_export_rows() {
    // Each button, its kind, the format the window starts in and the separator of that file's rows.
    for (button, kind, format) in [
        ("Wire list", "wire_list", "tsv"),
        ("Loading tables", "loading_tables", "tsv"),
        ("Test netlist", "test_netlist", "csv"),
        ("Cut list", "cut_list", "csv"),
        ("Formboard data", "formboard_data", "csv"),
    ] {
        let mut h = lead();
        // Read first: a command waits while a window is open.
        let (name, bytes) = exported(&mut h, kind, format);
        live_click(&mut h, &format!("toolbar:Data:{button}"));
        h.run();
        assert!(matches!(h.state().dialog, Dialog::Bom(_)), "{button} opens in the BOM window: {:?}", h.state().dialog);
        assert!(handles(&mut h, &format!("harness.{kind}.")).is_empty(), "{button}: the pane shows no second table");
        let shown = crate::window_commands::inspect_editor(h.state()).to_string();
        assert!(shown.contains(r#""output":null"#), "{button} takes no canvas: {shown}");
        // The table lists the rows of the export: the first block of lines, less its heading.
        let text = String::from_utf8(bytes.clone()).unwrap();
        let block: Vec<&str> = text.lines().take_while(|line| !line.is_empty()).collect();
        let rows = block.len() - 1;
        let summary = if rows == 1 { "1 row".to_owned() } else { format!("{rows} rows") };
        assert!(h.query_by_label(&summary).is_some(), "{button}: the window lists {summary}");
        let separator = if format == "tsv" { '\t' } else { ',' };
        for heading in block[0].split(separator) {
            assert!(h.query_all_by_label(heading).next().is_some(), "{button}: column {heading}");
        }
        // Export file hands the harness.export bytes of the chosen format to the save worker.
        live_click(&mut h, "dialog:bom:export");
        let (saved, written) = h.state().fabrication_exports.captured_file.clone().expect("the file was handed to the save worker");
        assert_eq!((saved, written), (name, bytes), "{button}");
        live_click(&mut h, "dialog:bom:close");
        assert!(matches!(h.state().dialog, Dialog::None));
    }
}

#[test]
fn data_window_row_click_selects_the_items_it_names() {
    let mut h = lead();
    let shown = command(&mut h, "harness.inspect", json!({"harness":"Lead"})).unwrap()["harness"].clone();
    let id = |list: &str, name: &str| shown[list].as_array().unwrap().iter().find(|item| item["designator"] == name).unwrap()["id"].clone();
    live_click(&mut h, "toolbar:Data:Wire list");
    h.run();
    // W2 runs X1:7 - T2:1: the row names the wire and both plugs. The window is drawn last.
    h.get_all_by_label("T2:1").last().unwrap().click();
    h.run();
    assert_eq!((pane(&h)["selection"].clone(), pane(&h)["marked"].clone()), (id("wires", "W2"), json!([id("plugs", "X1"), id("plugs", "T2")])));
    assert!(matches!(h.state().dialog, Dialog::Bom(_)), "the window stays open");
    live_click(&mut h, "dialog:bom:close");
    // The test netlist has two tables; the window shows one at a time.
    live_click(&mut h, "toolbar:Data:Test netlist");
    h.run();
    // The Wires card under the canvas has its own From column, so count the window's.
    let from = |h: &Harness<'_, PcbApp>| h.query_all_by_label("From").count();
    let before = from(&h);
    assert!(h.query_all_by_label("Endpoint").next().is_some(), "the nets first");
    live_click(&mut h, "dialog:bom:table");
    live_click(&mut h, "dialog:bom:table:1");
    assert!(h.query_all_by_label("Endpoint").next().is_none() && from(&h) == before + 1, "the continuity pairs");
    // The loading tables also save as the PDF with a page per plug.
    live_click(&mut h, "dialog:bom:close");
    live_click(&mut h, "toolbar:Data:Loading tables");
    live_click(&mut h, "dialog:bom:format");
    live_click(&mut h, "dialog:bom:format:pdf");
    live_click(&mut h, "dialog:bom:export");
    let (name, bytes) = h.state().fabrication_exports.captured_file.clone().unwrap();
    assert_eq!(name, "Lead-loading-tables.pdf");
    assert!(bytes.starts_with(b"%PDF-"));
}
