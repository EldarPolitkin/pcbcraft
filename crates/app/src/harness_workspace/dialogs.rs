//! Harness imports from a file. The file chooser runs off the editor loop; the chosen text then
//! runs `harness.import_wireviz` (a new harness named after the file) or `harness.import_fromto`
//! (into the pane's harness), one undo step each, like the same commands over MCP. The Board
//! change review lists `harness.review_boards` and applies it with `harness.sync_boards`. The
//! Release revision dialog shows the `harness.check` errors of the harness and its variants and
//! runs `harness.release`, then saves the released output set as one ZIP.
use crate::{Dialog, PcbApp, ViewId};
use pcbcraft_chrome::{controls, shell};
use pcbcraft_engine::harness::{
    commands::{CHECK, IMPORT_FROMTO, IMPORT_WIREVIZ, RELEASE, REVIEW_BOARDS, SYNC_BOARDS},
    import::wireviz,
};
use serde_json::json;
use std::sync::mpsc::{Receiver, TryRecvError};

/// Which import a chosen file runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Import {
    WireViz,
    FromTo,
    /// Attach the chosen photo to the original harness and plug, even if selection changes.
    Photo {
        harness: uuid::Uuid,
        plug: uuid::Uuid,
    },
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
        Import::Photo { .. } => rfd::FileDialog::new().set_title("Choose connector photo").add_filter("PNG or JPEG", &["png", "jpg", "jpeg"]),
        Import::FromTo => rfd::FileDialog::new().set_title("Import from-to table").add_filter("From-to table (CSV, TSV)", &["csv", "tsv", "txt"]),
    };
    let Some(path) = dialog.pick_file() else { return Ok(None) };
    if matches!(kind, Import::Photo { .. }) {
        return super::photo_file::read_photo(&path).map(|photo| Some((String::new(), photo)));
    }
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
            if self.harness_import.is_some() {
                return Err("Finish the current file selection first.".into());
            }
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
        if let Import::Photo { harness, plug } = kind {
            let target = self.views.view(view).and_then(|v| v.harness.as_ref()).and_then(|s| s.harness);
            if target != Some(harness)
                || !self.session.project().and_then(|p| p.harness(harness)).is_some_and(|h| h.plugs.iter().any(|p| p.id == plug))
            {
                self.message = Some("The connector is no longer open. Choose its photo again.".into());
                return;
            }
            let params = json!({"harness":harness, "item":plug, "fields":{"photo":text}, "expected_revision":self.session.revision()});
            if let Some(error) = self.run_project_command(pcbcraft_engine::harness::commands::SET_ITEM, &params, None) {
                self.message = Some(error.to_string());
            } else if let Some(state) = self.views.view_mut(view).and_then(|v| v.harness.as_mut()) {
                state.view.photos = true;
            }
            return;
        }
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

/// The Release revision dialog of harness pane `view`, with the note being typed. The check runs
/// again each frame, so the dialog always matches the project.
#[derive(Debug)]
pub(crate) struct Release {
    view: ViewId,
    note: String,
}

impl Release {
    /// The dialog for harness pane `view`, with an empty note.
    pub(crate) fn new(view: ViewId) -> Self {
        Self { view, note: String::new() }
    }
}

/// The check errors of the harness `harness` and of each of its variants, as `(build, message)`
/// rows; `build` is empty for the full harness. A refused check is one row with its reason.
fn release_errors(session: &mut pcbcraft_engine::Session, harness: uuid::Uuid) -> Vec<(String, String)> {
    let variants: Vec<String> = session
        .project()
        .and_then(|project| project.harness(harness))
        .map(|found| found.variants.iter().map(|variant| variant.name.clone()).collect())
        .unwrap_or_default();
    let mut rows = Vec::new();
    for variant in std::iter::once(None).chain(variants.into_iter().map(Some)) {
        match session.execute(CHECK, &json!({"harness":harness,"variant":variant})) {
            Ok(report) => rows.extend(
                report["findings"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|finding| finding["severity"] == "error")
                    .map(|finding| (variant.clone().unwrap_or_default(), finding["message"].as_str().unwrap_or_default().to_owned())),
            ),
            Err(error) => rows.push((variant.clone().unwrap_or_default(), error.to_string())),
        }
    }
    rows
}

impl PcbApp {
    /// Draw the Release revision dialog: the harness and the revision it releases, the check
    /// errors of the harness and each variant (Release stays disabled while there are any), the
    /// note, then Release, which runs `harness.release` as one undo step and saves the released
    /// output set as one ZIP, and Close.
    pub(crate) fn harness_release_dialog(&mut self, ctx: &egui::Context, mut release: Box<Release>) {
        let harness = self.views.view(release.view).and_then(|view| view.harness.as_ref()).and_then(|state| state.harness);
        let found = harness.and_then(|harness| self.session.project()?.harness(harness).cloned());
        let errors = harness.map(|harness| release_errors(&mut self.session, harness)).unwrap_or_default();
        let (mut confirm, mut close) = (false, false);
        let closing = shell::dialog_width(ctx, "harness_release", "Release revision", 520., |ui| {
            let Some(found) = &found else {
                ui.label(shell::error("The harness pane closed."));
                close = controls::named_button(ui, true, "Close", crate::dialog_target!("harness_release", "close")).clicked();
                return;
            };
            let next = pcbcraft_engine::harness::release::next_revision(&found.revision);
            ui.label(format!("Release {} revision {}; the harness then moves to revision {next}.", found.name, found.revision));
            let summary = if errors.is_empty() {
                ui.label("Check: no errors. The release saves the BOM, loading tables, formboard, test netlist, cut list, labels and the Wiring and Layout sheets.")
            } else {
                ui.label(shell::error(format!("Check: {} error(s). Fix them, then release.", errors.len())))
            };
            pcbcraft_chrome::automation::publish(ui, &summary, "harness.release.check");
            egui::ScrollArea::vertical().max_height(180.).show(ui, |ui| {
                egui::Grid::new("harness_release_errors").striped(true).show(ui, |ui| {
                    for (build, message) in &errors {
                        ui.label(if build.is_empty() { "Full harness" } else { build.as_str() });
                        ui.label(message);
                        ui.end_row();
                    }
                });
            });
            pcbcraft_chrome::properties::named_text(ui, "Note", &mut release.note, crate::dialog_target!("harness_release", "note"));
            ui.horizontal(|ui| {
                confirm = controls::named_button(ui, errors.is_empty(), "Release", crate::dialog_target!("harness_release", "release")).clicked();
                close = controls::named_button(ui, true, "Close", crate::dialog_target!("harness_release", "close")).clicked();
            });
        });
        if confirm && let Some(harness) = harness {
            let params = json!({"harness":harness,"note":release.note.trim(),"expected_revision":self.session.revision()});
            if self.run_project_command(RELEASE, &params, None).is_some() {
                self.dialog = Dialog::HarnessRelease(release);
                return;
            }
            self.save_harness_release(ctx, harness);
            return;
        }
        if !close && !closing {
            self.dialog = Dialog::HarnessRelease(release);
        }
    }

    /// Save the output set of the last release of `harness` as one ZIP through the shared output
    /// save. A failure shows in the status bar; the release itself stays.
    fn save_harness_release(&mut self, ctx: &egui::Context, harness: uuid::Uuid) {
        let saved = self.session.release_archive(&json!({"harness":harness})).map_err(|error| error.to_string()).and_then(|archive| {
            let (name, bytes) = archive.ok_or("The harness has no release.")?;
            let directory = self.files.project_directory(&self.session).map(std::path::Path::to_owned);
            self.fabrication_exports.start_file(ctx, crate::board_outputs::Kind::HarnessRelease, name, bytes, directory)
        });
        self.message = saved.err();
    }
}
