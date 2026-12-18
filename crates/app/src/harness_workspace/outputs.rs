//! The output previews of the Outputs tab: Drawings (wiring, layout, formboard, labels) and Data
//! (BOM, loading tables, test netlist, cut list, formboard data). Each shows a preview, a format choice and Export, which saves
//! the `harness.export` file through the shared output save, like the BOM of the Manufacturing
//! workspace. The previews and the export are read-only commands, the same ones MCP runs.
use egui::{RichText, Ui};
use pcbcraft_engine::harness::commands::{BOM, EXPORT};
use serde_json::{Value, json};

/// Each output: its `harness.export` kind, ribbon button, tooltip and formats, default first.
pub(super) const OUTPUTS: [(&str, &str, &str, &[&str]); 9] = [
    ("wiring_pdf", "Wiring", "Preview the wiring drawing and export it as an A3 PDF with its title block and connection tables", &["pdf"]),
    ("layout_pdf", "Layout", "Preview the layout drawing and export it as an A3 PDF with its title block", &["pdf"]),
    ("formboard", "Formboard", "Preview the 1:1 formboard and export it as a tiled A3 PDF", &["pdf"]),
    ("labels", "Labels", "Preview the label sheet and export it as a PDF", &["pdf"]),
    ("bom", "BOM", "Show the harness BOM and export it as CSV, TSV, XLSX or HTML", &["tsv", "csv", "xlsx", "html"]),
    ("loading_tables", "Loading tables", "Show the cavity loading table of each plug and export it", &["pdf", "tsv", "csv", "xlsx", "html"]),
    ("test_netlist", "Test netlist", "Show the nets and continuity pairs for the tester and export them as CSV", &["csv"]),
    ("cut_list", "Cut list", "Show the cut-and-strip list in machine order and export it", &["csv", "tsv", "xlsx", "html"]),
    ("formboard_data", "Formboard data", "Show the formboard geometry in board millimetres and export it as CSV for a plotter", &["csv"]),
];
/// How many of [`OUTPUTS`] are drawings; the rest are data.
pub(super) const DRAWINGS: usize = 4;

/// The formats `kind` takes, default first.
pub(super) fn formats(kind: &str) -> &'static [&'static str] {
    OUTPUTS.iter().find(|output| output.0 == kind).map_or(&[], |output| output.3)
}

/// What a click in the preview asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Request {
    /// Choose the export format.
    Format(&'static str),
    /// Export the output in the chosen format.
    Export,
}

/// The preview of `kind` for `harness`, or its `variant`: the BOM rows, a table output's rows (read from its TSV
/// export), the test netlist's CSV text, or a drawing's page count.
pub(super) fn preview(session: &mut pcbcraft_engine::Session, harness: uuid::Uuid, kind: &str, variant: Option<&str>) -> Result<Value, String> {
    let error = |error: pcbcraft_engine::CommandError| error.to_string();
    if kind == "bom" {
        return session.execute(BOM, &json!({"harness": harness, "variant": variant})).map_err(error);
    }
    let format = match kind {
        "loading_tables" | "cut_list" => "tsv",
        "test_netlist" | "formboard_data" => "csv",
        _ => "pdf",
    };
    let reply = session.execute(EXPORT, &json!({"harness": harness, "kind": kind, "format": format, "variant": variant})).map_err(error)?;
    let contents = reply["file"]["contents"].as_str().unwrap_or_default();
    Ok(match format {
        "tsv" => {
            let mut lines = contents.lines().map(|line| line.split('\t').collect::<Vec<_>>());
            json!({"columns": lines.next().unwrap_or_default(), "rows": lines.collect::<Vec<_>>()})
        }
        "csv" => json!({"text": contents}),
        _ => json!({"text": format!("{}: {} page(s), {}", reply["file"]["name"].as_str().unwrap_or_default(), reply["pages"], match kind {
            "formboard" => "A3 landscape at 1:1, only the panels with content, with panel references, cutlines, join marks and a 100 mm scale bar on every page. Print at 100 % (actual size).",
            "wiring_pdf" => "A3 landscape wiring drawing with a zone border, the title block and a connection table per plug.",
            "layout_pdf" => "A3 landscape layout drawing with a zone border, the title block and the segment lengths.",
            _ => "A4, one 60 x 20 mm label per label item.",
        })}),
    })
}

/// Paint the preview of `kind` (or its refusal) with the `format` choice and the Export button,
/// and return the person's request, if any.
pub(super) fn show(ui: &mut Ui, kind: &'static str, preview: &Result<Value, String>, format: &str) -> Option<Request> {
    let mut request = None;
    let title = OUTPUTS.iter().find(|output| output.0 == kind).map_or(kind, |output| output.1);
    ui.horizontal(|ui| {
        let heading = ui.label(RichText::new(format!("Harness {title}")).strong());
        pcbcraft_chrome::automation::publish(ui, &heading, format!("harness.{kind}.preview"));
        let choice = pcbcraft_chrome::controls::Choice::from_id_salt(("harness_output_format", kind)).selected_text(format).show_ui(ui, |ui| {
            for &option in formats(kind) {
                if ui.selectable_label(option == format, option).clicked() {
                    request = Some(Request::Format(option));
                }
            }
        });
        choice.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, "Export format"));
        pcbcraft_chrome::automation::publish(ui, &choice.response, format!("harness.{kind}.format"));
        let export = pcbcraft_chrome::controls::enabled_button(ui, preview.is_ok(), "Export...");
        pcbcraft_chrome::automation::publish(ui, &export, format!("harness.{kind}.export"));
        if export.clicked() {
            request = Some(Request::Export);
        }
    });
    let preview = match preview {
        Ok(preview) => preview,
        Err(error) => {
            ui.label(RichText::new(error).color(pcbcraft_chrome::Tokens::get().error));
            return request;
        }
    };
    if let Some(text) = preview["text"].as_str() {
        egui::ScrollArea::both().id_salt(("harness_output", kind)).show(ui, |ui| ui.label(RichText::new(text).monospace()));
        return request;
    }
    let columns: Vec<&str> = preview["columns"].as_array().map(|columns| columns.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    let rows = preview["rows"].as_array().map(Vec::as_slice).unwrap_or_default();
    ui.label(pcbcraft_chrome::shell::dim(format!("Rows ({})", rows.len())));
    egui::ScrollArea::both().id_salt(("harness_output", kind)).show(ui, |ui| {
        egui::Grid::new(("harness_output_grid", kind)).striped(true).num_columns(columns.len()).spacing([16.0, 4.0]).show(ui, |ui| {
            for (index, heading) in columns.iter().enumerate() {
                let cell = ui.label(RichText::new(*heading).strong());
                if index == 0 {
                    pcbcraft_chrome::automation::publish(ui, &cell, format!("harness.{kind}.row.0"));
                }
            }
            ui.end_row();
            for (number, row) in rows.iter().enumerate() {
                for (index, text) in row.as_array().map(Vec::as_slice).unwrap_or_default().iter().enumerate() {
                    let cell = ui.label(text.as_str().unwrap_or_default());
                    if index == 0 {
                        pcbcraft_chrome::automation::publish(ui, &cell, format!("harness.{kind}.row.{}", number + 1));
                    }
                }
                ui.end_row();
            }
        });
    });
    request
}
