//! The check results pane of the Analyze tab: the `harness.check` report as a list of findings
//! (severity, rule, message, where). A row click selects the finding's item and zooms the canvas
//! to it. Rows publish `harness.check.row.<n>` (from 1, in report order).
use egui::{RichText, Ui};
use serde_json::Value;

/// The colour of a warning's severity mark: amber, between the error red and the dim info.
const WARNING: egui::Color32 = egui::Color32::from_rgb(222, 160, 40);

/// The rule name a finding code reads as: `open_end` is `Open end`.
fn rule(code: &str) -> String {
    let mut text = code.replace('_', " ");
    if let Some(first) = text.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    text
}

/// Paint the check `report` of harness `title` and return the index of the finding clicked.
/// `focused` is the finding shown selected.
pub(super) fn show(ui: &mut Ui, title: &str, report: &Value, focused: Option<usize>) -> Option<usize> {
    let t = pcbcraft_chrome::Tokens::get();
    let count = |severity: &str| report["counts"][severity].as_u64().unwrap_or(0);
    let plural = |n: u64, word: &str| if n == 1 { format!("1 {word}") } else { format!("{n} {word}s") };
    let summary = format!(
        "Check harness  ·  {title}  ·  {} rules  ·  {}, {}, {} info",
        report["rules"].as_u64().unwrap_or(0),
        plural(count("error"), "error"),
        plural(count("warning"), "warning"),
        count("info")
    );
    let response = ui.label(RichText::new(summary).strong());
    pcbcraft_chrome::automation::publish(ui, &response, "harness.check.summary");
    let findings = report["findings"].as_array().map(Vec::as_slice).unwrap_or_default();
    if findings.is_empty() {
        ui.label(pcbcraft_chrome::shell::dim("No findings: every rule passes."));
        return None;
    }
    let mut clicked = None;
    egui::ScrollArea::vertical().id_salt("harness_check").show(ui, |ui| {
        egui::Grid::new("harness_check_grid").striped(true).num_columns(4).spacing([16.0, 4.0]).show(ui, |ui| {
            for heading in ["Severity", "Rule", "Message", "Where"] {
                ui.label(RichText::new(heading).strong());
            }
            ui.end_row();
            for (index, finding) in findings.iter().enumerate() {
                let severity = finding["severity"].as_str().unwrap_or_default();
                let color = match severity {
                    "error" => t.error,
                    "warning" => WARNING,
                    _ => t.text_dim,
                };
                let word = match severity {
                    "error" => "Error",
                    "warning" => "Warning",
                    _ => "Info",
                };
                ui.label(RichText::new(format!("● {word}")).color(color).strong());
                ui.label(rule(finding["code"].as_str().unwrap_or_default()));
                ui.label(finding["message"].as_str().unwrap_or_default());
                let place = format!("{}  ⤴", finding["location"].as_str().unwrap_or_default());
                let response = ui.selectable_label(focused == Some(index), RichText::new(place).color(t.accent));
                pcbcraft_chrome::automation::publish(ui, &response, format!("harness.check.row.{}", index + 1));
                if response.clicked() {
                    clicked = Some(index);
                }
                ui.end_row();
            }
        });
    });
    clicked
}

#[cfg(test)]
mod tests {
    #[test]
    fn rule_names_read_as_words() {
        assert_eq!(super::rule("open_end"), "Open end");
        assert_eq!(super::rule("bend_radius"), "Bend radius");
    }
}
