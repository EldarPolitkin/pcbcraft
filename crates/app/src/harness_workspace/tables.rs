//! The from-to table: one row per wire (designator, from, to, gauge, colour, length, net, and the cable,
//! pair or shield it is in). A row click selects the wire on the canvas too, and a Ctrl or Shift
//! click adds it to the selection; the colour cell edits the wire through `harness.set_item`. The
//! Fit table lists each segment's bundle diameter and each covering's fill.
use super::Action;
use egui::{RichText, Ui};
use pcbcraft_engine::harness::Harness;
use uuid::Uuid;

/// The height of the strip folded to its title row, in points.
pub(super) const TITLE_ROW: f32 = 36.0;

/// Paint the strip's title row: the fold button, then what the table lists. True when the button
/// was clicked. The button publishes `harness.table.collapse`.
pub(super) fn title(ui: &mut Ui, title: &str, collapsed: bool) -> bool {
    ui.horizontal(|ui| {
        let button = pcbcraft_chrome::controls::small_button(ui, if collapsed { "Show table" } else { "Hide table" }).on_hover_text(if collapsed {
            "Show the table under the canvas"
        } else {
            "Fold the table away to give the canvas its room"
        });
        pcbcraft_chrome::automation::publish(ui, &button, "harness.table.collapse");
        ui.label(pcbcraft_chrome::shell::dim(title));
        button.clicked()
    })
    .inner
}

/// The colour cell being typed: the wire and its draft text.
pub(super) type Draft = Option<(Uuid, String)>;

/// Paint the from-to table of `harness` and return the person's action, if any. `draft` holds
/// the colour being typed; it commits when the cell loses focus.
pub(super) fn show(ui: &mut Ui, harness: &Harness, chosen: &[Uuid], draft: &mut Draft) -> Option<Action> {
    let t = pcbcraft_chrome::Tokens::get();
    let mut action = None;
    egui::ScrollArea::vertical().id_salt("harness_from_to").show(ui, |ui| {
        egui::Grid::new("harness_from_to_grid").striped(true).num_columns(8).spacing([12.0, 4.0]).show(ui, |ui| {
            for heading in ["Wire", "From", "To", "Gauge", "Color", "Length", "Net", "Group"] {
                ui.label(RichText::new(heading).strong());
            }
            ui.end_row();
            for wire in &harness.wires {
                let selected = chosen.contains(&wire.id);
                let name = if wire.spare { format!("{} (spare)", wire.designator) } else { wire.designator.clone() };
                let row = ui.selectable_label(selected, name);
                pcbcraft_chrome::automation::publish(ui, &row, format!("harness.table.row.{}", wire.designator));
                if row.clicked() {
                    let adding = ui.input(|input| input.modifiers.command || input.modifiers.shift);
                    action = Some(if adding { Action::Toggle(wire.id) } else { Action::Select(Some(wire.id)) });
                }
                ui.label(harness.end_text(&wire.from));
                ui.label(harness.end_text(&wire.to));
                ui.label(wire.gauge.to_string());
                ui.horizontal(|ui| {
                    let (swatch, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                    ui.painter().rect_filled(swatch, 2.0, super::canvas::wire_color(&wire.color));
                    ui.painter().rect_stroke(swatch, 2.0, egui::Stroke::new(1.0, t.border), egui::StrokeKind::Outside);
                    let editing = draft.as_ref().is_some_and(|(id, _)| *id == wire.id);
                    let mut text = if editing { draft.as_ref().map(|(_, text)| text.clone()).unwrap_or_default() } else { wire.color.clone() };
                    let response = ui.add_sized([48.0, 18.0], egui::TextEdit::singleline(&mut text)).labelled_by(row.id);
                    pcbcraft_chrome::automation::publish(ui, &response, format!("harness.table.color.{}", wire.designator));
                    // A code that is no colour (such as BLE) gets the error outline; the check lists it too.
                    if let Some(part) = pcbcraft_engine::harness::wiring::unknown_color(&text) {
                        ui.painter().rect_stroke(response.rect, 2.0, egui::Stroke::new(1.5, t.error), egui::StrokeKind::Outside);
                        response.clone().on_hover_text(format!("{part} is not a colour code (BK, RD, GN/YE) or a colour name."));
                    }
                    if response.has_focus() || response.changed() {
                        *draft = Some((wire.id, text.clone()));
                    }
                    if response.lost_focus() {
                        *draft = None;
                        if text.trim() != wire.color {
                            action = Some(Action::SetColor(wire.id, text.trim().to_owned()));
                        }
                    }
                });
                ui.label(wire.length.as_ref().map(super::layout::with_tolerance).unwrap_or_default());
                ui.label(wire.net.as_deref().unwrap_or(""));
                let groups: Vec<&str> =
                    harness.groups.iter().filter(|group| group.members.contains(&wire.id)).map(|group| group.designator.as_str()).collect();
                ui.label(groups.join(", "));
                ui.end_row();
            }
        });
    });
    action
}

/// Paint the Fit table of `harness`: one row per segment with its wire count, bare and dressed
/// bundle diameter in mm, and each covering's fill. Rows publish `harness.fit.row.<N1-N2>`.
pub(super) fn fit(ui: &mut Ui, harness: &Harness) {
    let rows = pcbcraft_engine::harness::geometry::fit(harness);
    let rows = rows.as_array().map(Vec::as_slice).unwrap_or_default();
    let mm = |um: &serde_json::Value| format!("{:.2} mm", um.as_i64().unwrap_or(0) as f64 / 1000.0);
    egui::ScrollArea::vertical().id_salt("harness_fit").show(ui, |ui| {
        egui::Grid::new("harness_fit_grid").striped(true).num_columns(5).spacing([12.0, 4.0]).show(ui, |ui| {
            for heading in ["Segment", "Wires", "Bundle", "Dressed", "Covering fill"] {
                ui.label(RichText::new(heading).strong());
            }
            ui.end_row();
            for row in rows {
                let name = row["segment"].as_str().unwrap_or_default();
                let response = ui.label(name);
                pcbcraft_chrome::automation::publish(ui, &response, format!("harness.fit.row.{name}"));
                ui.label(row["wires"].to_string());
                ui.label(mm(&row["bundle_um"]));
                ui.label(mm(&row["dressed_um"]));
                let fills: Vec<String> = row["coverings"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|covering| match covering["fill"].as_f64() {
                        Some(fill) => format!("{} {fill:.3}", covering["description"].as_str().unwrap_or("covering")),
                        None => format!("{} (no inner diameter)", covering["description"].as_str().unwrap_or("covering")),
                    })
                    .collect();
                ui.label(fills.join("; "));
                ui.end_row();
            }
        });
    });
}
