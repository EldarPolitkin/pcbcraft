//! Harness production outputs, the files `harness.export` returns: the BOM, the loading tables,
//! the wire list, the 1:1 formboard and its geometry, the test netlist, the cut-and-strip list, the label sheet
//! and the Wiring and Layout drawing sheets. Every output
//! is built from one harness snapshot with fixed paper, ink and metadata, so the same harness
//! always gives the same bytes.
pub(crate) mod cutlist;
pub(crate) mod drawing;
pub(crate) mod formboard;
pub(crate) mod labels;
pub(crate) mod netlist;
pub(crate) mod tables;

use super::{Harness, edit::refuse};
use crate::{
    CommandError,
    board::assembly::bom::BomFile,
    library::sources::Catalog,
    schematic_pdf::{
        PdfError,
        pdf::{Document, Page},
    },
};
use serde_json::Value;

/// The grid formats a table output takes.
const TABLE_FORMATS: [&str; 4] = ["csv", "tsv", "xlsx", "html"];

/// Millimetres to PDF points.
pub(crate) const MM: f64 = 72. / 25.4;

/// One exported output: the file and, for a PDF, its page count.
pub(crate) struct Output {
    pub(crate) file: BomFile,
    pub(crate) pages: Option<usize>,
}

/// A PDF encoding failure as a command error.
fn pdf_error(error: PdfError) -> CommandError {
    CommandError::Unavailable(error.to_string())
}

/// Encode `pages` as one PDF named `title.pdf`.
fn pdf(title: String, pages: Result<Vec<Page>, PdfError>) -> Result<Output, CommandError> {
    let pages = pages.map_err(pdf_error)?;
    let count = pages.len();
    let mut document = Document::new();
    for page in pages {
        document.add_page(page);
    }
    let bytes = document.finish(&[]).map_err(pdf_error)?;
    Ok(Output { file: BomFile { name: format!("{title}.pdf"), bytes }, pages: Some(count) })
}

/// The `harness.export` output `kind` of `harness` in `params["format"]`, named
/// `<harness>[-<variant>]-<kind>.<format>`. A kind is refused with `harness.unknown_output` and a
/// format the kind does not take with `harness.unsupported_format`.
pub(crate) fn export(harness: &Harness, libraries: &Catalog, kind: &str, params: &Value) -> Result<Output, CommandError> {
    export_tagged(harness, libraries, kind, params, params["variant"].as_str())
}

/// [`export`] with the file name `<harness>[-<tag>]-<kind>.<format>`, such as a variant name or a
/// released revision `rev-A`.
pub(crate) fn export_tagged(harness: &Harness, libraries: &Catalog, kind: &str, params: &Value, tag: Option<&str>) -> Result<Output, CommandError> {
    let format = params["format"].as_str().unwrap_or_default();
    let stem = crate::board::assembly::stem(&harness.name, tag);
    let title = format!("{stem}-{}", kind.trim_end_matches("_pdf").replace('_', "-"));
    let formats: &[&str] = match kind {
        "bom" | "cut_list" | "wire_list" => &TABLE_FORMATS,
        "loading_tables" => &["csv", "tsv", "xlsx", "html", "pdf"],
        "formboard" | "labels" | "wiring_pdf" | "layout_pdf" => &["pdf"],
        "test_netlist" | "formboard_data" => &["csv"],
        _ => return Err(refuse("harness.unknown_output", format!("No harness output {kind}."))),
    };
    if !formats.contains(&format) {
        return Err(refuse("harness.unsupported_format", format!("The {kind} output is written as {}, not {format}.", formats.join(", "))));
    }
    let table = |grid: crate::board::assembly::Grid| grid.file(title.clone(), params, 0).map(|file| Output { file, pages: None });
    match (kind, format) {
        ("bom", _) => table(super::bom::grid(harness, libraries, params["grouped"].as_bool().unwrap_or(true), params["ppn"] == true)),
        ("cut_list", _) => table(cutlist::grid(harness)),
        ("wire_list", _) => table(tables::wire_grid(harness)),
        ("loading_tables", "pdf") => pdf(title, tables::pages(harness, libraries)),
        ("loading_tables", _) => table(tables::grid(harness, libraries)),
        ("formboard", _) => pdf(title, formboard::pages(harness, libraries)),
        ("labels", _) => pdf(title, labels::pages(harness)),
        ("wiring_pdf", _) => pdf(title, drawing::wiring_pages(harness, libraries)),
        ("layout_pdf", _) => pdf(title, drawing::layout_pages(harness)),
        ("formboard_data", _) => {
            let text = formboard::data(harness, libraries).map_err(pdf_error)?;
            Ok(Output { file: BomFile { name: format!("{title}.csv"), bytes: text.into_bytes() }, pages: None })
        }
        _ => Ok(Output { file: BomFile { name: format!("{title}.csv"), bytes: netlist::csv(harness).into_bytes() }, pages: None }),
    }
}

pub use crate::schematic_pdf::pdf::Stroke;

/// One page of a drawing output as strokes, for a preview on screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    /// The paper width and height in points.
    pub size: [f32; 2],
    /// The strokes in paint order, in points from the lower-left corner of the paper.
    pub strokes: Vec<Stroke>,
    /// The paper colour of the file: white, as a printed sheet.
    pub paper: [u8; 3],
}

/// The drawing outputs [`preview`] draws, and the loading tables in their PDF form.
pub const PREVIEWS: [&str; 5] = ["wiring_pdf", "layout_pdf", "formboard", "labels", "loading_tables"];

/// The pages of the drawing output `kind` of `harness` as strokes: the same pages
/// `harness.export` writes as a PDF, so the preview and the file cannot differ.
pub fn preview(harness: &Harness, libraries: &Catalog, kind: &str) -> Result<Vec<Sheet>, CommandError> {
    let pages = match kind {
        "wiring_pdf" => drawing::wiring_pages(harness, libraries),
        "layout_pdf" => drawing::layout_pages(harness),
        "formboard" => formboard::pages(harness, libraries),
        "labels" => labels::pages(harness),
        "loading_tables" => tables::pages(harness, libraries),
        _ => return Err(refuse("harness.unknown_output", format!("The harness output {kind} is not a drawing."))),
    };
    Ok(pages
        .map_err(pdf_error)?
        .into_iter()
        .map(|page| {
            let (size, strokes) = page.strokes();
            Sheet { size, strokes, paper: [255; 3] }
        })
        .collect())
}

impl crate::Session {
    /// The preview pages of the drawing output `kind` of harness `id`, or of its `variant`: what
    /// `harness.export` writes for the same parameters. It only reads.
    pub fn harness_preview(&self, id: uuid::Uuid, kind: &str, variant: Option<&str>) -> Result<Vec<Sheet>, CommandError> {
        let project = self.project().ok_or_else(|| CommandError::InvalidParams("Open a project first.".into()))?;
        let harness = project.inspected_harness(id).ok_or_else(|| CommandError::InvalidParams("Unknown harness.".into()))?;
        let harness = super::variant::chosen(harness, &serde_json::json!({"variant": variant}))?;
        preview(&harness, self.libraries(), kind)
    }
}
