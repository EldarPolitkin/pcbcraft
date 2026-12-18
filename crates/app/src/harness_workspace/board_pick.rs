//! Capture > Place > Plug from board: the board's connector footprints, one button each. A pick
//! runs `harness.plug_from_board`; each button publishes `harness.board_pick.<reference>`.
use egui::Ui;
use pcbcraft_engine::Project;
use std::collections::BTreeSet;

/// The reference prefixes of connectors.
// shortcut: the reference prefix stands in for the part category, since a symbol placed without a native part has none; read the category when every placement has a part.
const CONNECTOR_PREFIXES: [&str; 4] = ["J", "P", "X", "CN"];

/// Whether `reference` names a connector: a connector prefix followed by a digit, such as `J1`.
fn is_connector(reference: &str) -> bool {
    let upper = reference.to_ascii_uppercase();
    CONNECTOR_PREFIXES.iter().any(|prefix| upper.strip_prefix(prefix).is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit())))
}

/// The board's connector footprints as `(reference, pad count)`, in reference order. Empty with no board.
pub(super) fn connectors(project: &Project) -> Vec<(String, usize)> {
    let Some(board) = project.boards().next() else { return Vec::new() };
    let mut rows: Vec<(String, usize)> = board
        .footprints()
        .filter(|footprint| is_connector(&footprint.reference))
        .map(|footprint| {
            let pads: BTreeSet<&str> = footprint.pads.iter().map(|pad| pad.number.as_str()).filter(|number| !number.is_empty()).collect();
            (footprint.reference.to_string(), pads.len())
        })
        .filter(|(_, pads)| *pads > 0)
        .collect();
    rows.sort();
    rows
}

/// Paint the connector list and return the reference the person picked, if any.
pub(super) fn show(ui: &mut Ui, rows: &[(String, usize)]) -> Option<String> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        ui.label(pcbcraft_chrome::shell::dim("Plug from board:"));
        if rows.is_empty() {
            ui.label(pcbcraft_chrome::shell::dim("The board has no connector footprints."));
        }
        for (reference, pads) in rows {
            let response = pcbcraft_chrome::controls::small_button(ui, format!("{reference}  ({pads} pads)"));
            pcbcraft_chrome::automation::publish(ui, &response, format!("harness.board_pick.{reference}"));
            if response.clicked() {
                picked = Some(reference.clone());
            }
        }
    });
    picked
}

#[cfg(test)]
mod tests {
    use super::is_connector;

    #[test]
    fn connector_prefixes() {
        assert!(is_connector("J1") && is_connector("p12") && is_connector("X3") && is_connector("CN2"));
        assert!(!is_connector("R1") && !is_connector("JP") && !is_connector("U1") && !is_connector("PWR1"));
    }
}
