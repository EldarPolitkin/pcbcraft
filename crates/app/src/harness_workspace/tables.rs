//! The from-to table: one row per wire (designator, from, to, gauge, colour, length, net, and the cable,
//! pair or shield it is in). A row click selects the wire on the canvas too, and a Ctrl or Shift
//! click adds it to the selection; the colour cell edits the wire through `harness.set_item`.
use super::Action;
use egui::{RichText, Ui};
use pcbcraft_engine::harness::Harness;
use uuid::Uuid;

/// The colour cell being typed: the wire and its draft text.
pub(super) type Draft = Option<(Uuid, String)>;

/// Paint the from-to table of `harness` and return the person's action, if any. `draft` holds
/// the colour being typed; it commits when the cell loses focus.
pub(super) fn show(ui: &mut Ui, harness: &Harness, chosen: &[Uuid], draft: &mut Draft) -> Option<Action> {
    let t = pcbcraft_chrome::Tokens::get();
    let mut action = None;
    ui.label(pcbcraft_chrome::shell::dim(format!("Wires ({})", harness.wires.len())));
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
