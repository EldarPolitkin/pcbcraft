//! Harness imports from a file. The file chooser runs off the editor loop; the chosen text then
//! runs `harness.import_wireviz` (a new harness named after the file) or `harness.import_fromto`
//! (into the pane's harness), one undo step each, like the same commands over MCP. The Board
//! change review lists `harness.review_boards` and applies it with `harness.sync_boards`.
use crate::{Dialog, PcbApp, ViewId};
use pcbcraft_chrome::{controls, shell};
use pcbcraft_engine::harness::{
    commands::{IMPORT_FROMTO, IMPORT_WIREVIZ, REVIEW_BOARDS, SYNC_BOARDS},
    import::wireviz,
};
use serde_json::json;
use std::sync::mpsc::{Receiver, TryRecvError};

/// Which import a chosen file runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Import {
    WireViz,
    FromTo,
}

/// A chosen file's name and text, `None` when the chooser was cancelled, or why it was not read.
pub(crate) type Picked = Result<Option<(String, String)>, String>;

/// A file choice running off the editor loop, for the harness pane `view`.
#[derive(Debug)]
pub(crate) struct ImportJob {
    view: ViewId,
    kind: Import,
    result: Receiver<Picked>,
}

#[cfg(test)]
impl ImportJob {
    /// A file choice for pane `view` that already answered with `picked`.
    pub(crate) fn ready(view: ViewId, kind: Import, picked: Result<(String, String), String>) -> Self {
        let (send, result) = std::sync::mpsc::sync_channel(1);
        send.send(picked.map(Some)).expect("the receiver is open");
        Self { view, kind, result }
    }
}

/// The name and text of a regular UTF-8 file of at most the import limit.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn read_import_file(path: &std::path::Path) -> Result<(String, String), String> {
    use std::io::Read;
    let limit = pcbcraft_engine::harness::import::MAX_TEXT_BYTES;
    if !std::fs::metadata(path).map_err(|error| error.to_string())?.is_file() {
        return Err("Choose a file.".into());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|error| error.to_string())?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() > limit {
        return Err(format!("An import file is at most {} MiB.", limit >> 20));
    }
    let text = String::from_utf8(bytes).map_err(|_| "The file isn't UTF-8 text.".to_owned())?;
    Ok((path.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned()), text))
}

/// The desktop file chooser for `kind`.
#[cfg(not(target_arch = "wasm32"))]
fn pick(kind: Import) -> Picked {
    let dialog = match kind {
        Import::WireViz => rfd::FileDialog::new().set_title("Import WireViz harness").add_filter("WireViz YAML", &["yml", "yaml"]),
        Import::FromTo => rfd::FileDialog::new().set_title("Import from-to table").add_filter("From-to table (CSV, TSV)", &["csv", "tsv", "txt"]),
    };
    let Some(path) = dialog.pick_file() else { return Ok(None) };
    read_import_file(&path).map(Some)
}

/// The file name without its extension, or `Imported harness` when it has none.
fn stem(file: &str) -> &str {
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem).trim();
    if stem.is_empty() { "Imported harness" } else { stem }
}

impl PcbApp {
    /// Ask for a file to import into pane `view` without holding up the editor. The browser
    /// has no file to ask for and says so.
    pub(super) fn start_harness_import(&mut self, ctx: &egui::Context, view: ViewId, kind: Import) -> Result<(), String> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (ctx, view, kind);
            Err("Importing a harness file needs the desktop app; send the text over MCP instead.".into())
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (send, result) = std::sync::mpsc::sync_channel(1);
            let ctx = ctx.clone();
            let started = std::thread::Builder::new().name("harness-import".into()).spawn(move || {
                let _ = send.send(pick(kind));
                ctx.request_repaint();
            });
            started.map_err(|error| format!("Could not open the file chooser: {error}"))?;
            self.harness_import = Some(ImportJob { view, kind, result });
            Ok(())
        }
    }

    /// Run a finished file choice; a cancelled one does nothing and a failure shows in the status bar.
    pub(super) fn poll_harness_import(&mut self) {
        let Some(job) = &self.harness_import else { return };
        let picked = match job.result.try_recv() {
            Ok(picked) => picked,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("The file chooser stopped before reporting its result.".into()),
        };
        let Some(job) = self.harness_import.take() else { return };
        match picked {
            Ok(None) => {}
            Err(error) => self.message = Some(error),
            Ok(Some((file, text))) => self.run_harness_import(job.view, job.kind, &file, &text),
        }
    }

    /// Run the import command for `file`'s `text` in pane `view`, then show the imported harness.
    fn run_harness_import(&mut self, view: ViewId, kind: Import, file: &str, text: &str) {
        if kind == Import::FromTo {
            let header = text.lines().next().unwrap_or_default();
            let tabs = file.to_lowercase().ends_with(".tsv") || (header.contains('\t') && !header.contains(','));
            self.harness_command(view, IMPORT_FROMTO, json!({"text":text,"separator":if tabs { "\t" } else { "," }}));
            return;
        }
        let Some(project) = self.session.project() else { return };
        let taken: std::collections::BTreeSet<_> = project.harnesses().map(|harness| harness.name.to_lowercase()).collect();
        let stem = stem(file);
        let name = std::iter::once(stem.to_owned())
            .chain((2..).map(|n| format!("{stem} {n}")))
            .find(|name| !taken.contains(&name.to_lowercase()))
            .unwrap_or_default();
        let before: Vec<_> = project.harnesses().map(|harness| harness.id).collect();
        let params = json!({"name":name,"yaml":text,"expected_revision":self.session.revision()});
        if let Some(error) = self.run_project_command(IMPORT_WIREVIZ, &params, None) {
            self.message = Some(error.to_string());
            return;
        }
        let created = self.session.project().and_then(|project| project.harnesses().find(|harness| !before.contains(&harness.id)));
        let Some(created) = created else { return };
        let skipped = wireviz::parse(text, &name).map(|(_, warnings)| warnings.len()).unwrap_or_default();
        let mut message = format!("Imported {name}: {} plugs, {} wires.", created.plugs.len(), created.wires.len());
        if skipped > 0 {
            message.push_str(&format!(" {skipped} keys not imported (see harness.import_wireviz warnings)."));
        }
        let id = created.id;
        self.message = Some(message);
        if let Some(state) = self.views.view_mut(view).and_then(|view| view.harness.as_mut()) {
            (state.harness, state.selection, state.pending) = (Some(id), None, None);
        }
    }
}

/// The Board change review of harness pane `view`: the changes are read again each frame, so the
/// list always matches the project.
#[derive(Debug)]
pub(crate) struct BoardChanges {
    view: ViewId,
}

impl BoardChanges {
    /// The review for harness pane `view`.
    pub(crate) fn new(view: ViewId) -> Self {
        Self { view }
    }
}

impl PcbApp {
    /// Draw the Board change review: one row per change (kind, location, detail), then Apply,
    /// which runs `harness.sync_boards` as one undo step and closes, and Close. A refusal shows
    /// in the status bar.
    pub(crate) fn harness_board_changes_dialog(&mut self, ctx: &egui::Context, review: Box<BoardChanges>) {
        let harness = self.views.view(review.view).and_then(|view| view.harness.as_ref()).and_then(|state| state.harness);
        let reply = harness.map(|harness| self.session.execute(REVIEW_BOARDS, &json!({"harness":harness})));
        let (rows, error) = match reply {
            Some(Ok(reply)) => (reply["changes"].as_array().cloned().unwrap_or_default(), None),
            Some(Err(error)) => (Vec::new(), Some(error.to_string())),
            None => (Vec::new(), Some("The harness pane closed.".to_owned())),
        };
        let (mut apply, mut close) = (false, false);
        let closing = shell::dialog_width(ctx, "harness_board_changes", "Board change review", 560., |ui| {
            if rows.is_empty() && error.is_none() {
                ui.label("The mated plugs match their board headers.");
            }
            egui::Grid::new("harness_board_changes_rows").striped(true).show(ui, |ui| {
                for row in &rows {
                    let kind = match row["kind"].as_str() {
                        Some("net_renamed") => "Net renamed",
                        Some("pad_added") => "Pad added",
                        Some("pad_removed") => "Pad removed",
                        _ => "Pad removed, wired (kept)",
                    };
                    ui.label(kind);
                    ui.label(row["location"].as_str().unwrap_or_default());
                    ui.label(row["detail"].as_str().unwrap_or_default());
                    ui.end_row();
                }
            });
            if let Some(error) = &error {
                ui.label(shell::error(error));
            }
            ui.horizontal(|ui| {
                apply = controls::named_button(ui, !rows.is_empty(), "Apply", crate::dialog_target!("harness_board_changes", "apply")).clicked();
                close = controls::named_button(ui, true, "Close", crate::dialog_target!("harness_board_changes", "close")).clicked();
            });
        });
        if apply {
            self.harness_command(review.view, SYNC_BOARDS, json!({}));
            return;
        }
        if !close && !closing {
            self.dialog = Dialog::HarnessBoardChanges(review);
        }
    }
}
