//! The BOM preview of the Outputs tab: the `harness.bom` table, a format choice and Export,
//! which saves the `harness.export` file through the shared output save, like the BOM of the
//! Manufacturing workspace. Both are read-only commands, the same ones MCP runs.
use egui::{RichText, Ui};
use pcbcraft_engine::board::assembly::bom::FORMATS;
use serde_json::Value;

/// What a click in the preview asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Request {
    /// Choose the export format.
    Format(&'static str),
    /// Export the BOM in the chosen format.
    Export,
}

/// Paint the `harness.bom` reply `bom` (or its refusal) with the `format` choice and the
/// Export button, and return the person's request, if any.
pub(super) fn show(ui: &mut Ui, bom: &Result<Value, String>, format: &str) -> Option<Request> {
    let mut request = None;
    ui.horizontal(|ui| {
        ui.label(RichText::new("Harness BOM").strong());
        let choice = egui::ComboBox::from_id_salt("harness_bom_format").selected_text(format).show_ui(ui, |ui| {
            for option in FORMATS {
                if ui.selectable_label(option == format, option).clicked() {
                    request = Some(Request::Format(option));
                }
            }
        });
        choice.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, "Export format"));
        pcbcraft_chrome::automation::publish(ui, &choice.response, "harness.bom.format");
        let export = ui.add_enabled(bom.is_ok(), egui::Button::new("Export..."));
        pcbcraft_chrome::automation::publish(ui, &export, "harness.bom.export");
        if export.clicked() {
            request = Some(Request::Export);
        }
    });
    let bom = match bom {
        Ok(bom) => bom,
        Err(error) => {
            ui.label(RichText::new(error).color(pcbcraft_chrome::Tokens::get().error));
            return request;
        }
    };
    let columns: Vec<&str> = bom["columns"].as_array().map(|columns| columns.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    let rows = bom["rows"].as_array().map(Vec::as_slice).unwrap_or_default();
    ui.label(pcbcraft_chrome::shell::dim(format!("Rows ({})", rows.len())));
    egui::ScrollArea::both().id_salt("harness_bom").show(ui, |ui| {
        egui::Grid::new("harness_bom_grid").striped(true).num_columns(columns.len()).spacing([16.0, 4.0]).show(ui, |ui| {
            for (index, heading) in columns.iter().enumerate() {
                let cell = ui.label(RichText::new(*heading).strong());
                if index == 0 {
                    pcbcraft_chrome::automation::publish(ui, &cell, "harness.bom.row.0");
                }
            }
            ui.end_row();
            for (number, row) in rows.iter().enumerate() {
                for (index, text) in row.as_array().map(Vec::as_slice).unwrap_or_default().iter().enumerate() {
                    let cell = ui.label(text.as_str().unwrap_or_default());
                    if index == 0 {
                        pcbcraft_chrome::automation::publish(ui, &cell, format!("harness.bom.row.{}", number + 1));
                    }
                }
                ui.end_row();
            }
        });
    });
    request
}
