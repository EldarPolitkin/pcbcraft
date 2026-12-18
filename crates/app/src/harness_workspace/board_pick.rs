//! The board's connector footprints, one button each: Capture > Place > Plug from board (a pick
//! runs `harness.plug_from_board`, buttons `harness.board_pick.<reference>`) and a plug's Mate with
//! header (a pick runs `harness.mate`, buttons `harness.mate.header.<reference>`).
use egui::Ui;
use pcbcraft_engine::Project;

/// The reference prefixes of connectors.
// shortcut: the reference prefix stands in for the part category, since a symbol placed without a native part has none; read the category when every placement has a part.
const CONNECTOR_PREFIXES: [&str; 4] = ["J", "P", "X", "CN"];

/// Whether `reference` names a connector: a connector prefix followed by a digit, such as `J1`.
fn is_connector(reference: &str) -> bool {
    let upper = reference.to_ascii_uppercase();
    CONNECTOR_PREFIXES.iter().any(|prefix| upper.strip_prefix(prefix).is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit())))
}

/// One connector footprint of the board: its reference and its pads as `(number, net)`, each
/// pad number once, in footprint order. The net is empty for a pad on no net.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Header {
    pub(super) reference: String,
    pub(super) pads: Vec<(String, String)>,
}

/// The board's connector footprints, in reference order. Empty with no board.
pub(super) fn connectors(project: &Project) -> Vec<Header> {
    let Some(board) = project.boards().next() else { return Vec::new() };
    let mut rows: Vec<Header> = board
        .footprints()
        .filter(|footprint| is_connector(&footprint.reference))
        .map(|footprint| {
            let mut pads: Vec<(String, String)> = Vec::new();
            for pad in footprint.pads.iter().filter(|pad| !pad.number.is_empty()) {
                if !pads.iter().any(|(number, _)| *number == pad.number) {
                    pads.push((pad.number.clone(), pad.net.clone().unwrap_or_default()));
                }
            }
            Header { reference: footprint.reference.to_string(), pads }
        })
        .filter(|header| !header.pads.is_empty())
        .collect();
    rows.sort_by(|a, b| a.reference.cmp(&b.reference));
    rows
}

/// Paint the connector list after `title` and return the reference the person picked, if any.
/// Each button publishes `<handle>.<reference>`.
pub(super) fn show(ui: &mut Ui, rows: &[Header], title: &str, handle: &str) -> Option<String> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        ui.label(pcbcraft_chrome::shell::dim(title));
        if rows.is_empty() {
            ui.label(pcbcraft_chrome::shell::dim("The board has no connector footprints."));
        }
        for Header { reference, pads } in rows {
            let response = pcbcraft_chrome::controls::small_button(ui, format!("{reference}  ({} pads)", pads.len()));
            pcbcraft_chrome::automation::publish(ui, &response, format!("{handle}.{reference}"));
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
