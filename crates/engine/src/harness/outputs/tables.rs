//! Loading tables: for every plug, one row per cavity with the wire it takes, what is crimped on
//! it, its seal and where the wire goes, as a table (all plugs, a Plug column first) or as a PDF
//! with one A4 page per plug.
use super::super::model::{End, Harness, ItemPart, Plug, PlugKind, Qty};
use crate::{
    board::assembly::Grid,
    library::sources::Catalog,
    schematic::TextAlign,
    schematic_pdf::{PdfError, pdf::Page},
};

/// The loading table columns.
pub(crate) const COLUMNS: [&str; 9] = ["Plug", "Cavity", "Label", "Wire", "Gauge", "Color", "Contact", "Seal", "To"];

/// The wire list columns: a from-to table `harness.import_fromto` reads back.
pub(crate) const WIRE_COLUMNS: [&str; 7] = ["Wire", "From", "To", "Gauge", "Color", "Length_mm", "Net"];

/// The wire list of `harness`: one row per wire in designator order, with its ends, gauge,
/// colour (`BK/WH` with a stripe), length in millimetres (its own, else its layout path) and net.
pub(crate) fn wire_grid(harness: &Harness) -> Grid {
    let mut wires: Vec<_> = harness.wires.iter().collect();
    wires.sort_by(|a, b| super::super::model::natural(&a.designator, &b.designator));
    let rows = wires
        .into_iter()
        .map(|wire| {
            let color = if wire.stripe.is_empty() { wire.color.clone() } else { format!("{}/{}", wire.color, wire.stripe) };
            let length = super::super::bom::wire_mm(harness, wire);
            vec![
                wire.designator.clone(),
                harness.end_text(&wire.from),
                harness.end_text(&wire.to),
                wire.gauge.to_string(),
                color,
                if length > 0 { length.to_string() } else { String::new() },
                wire.net.clone().unwrap_or_default(),
            ]
        })
        .collect();
    Grid { header: WIRE_COLUMNS.iter().map(|&column| column.to_owned()).collect(), rows }
}

/// A4 portrait in points, its margin, text height and row pitch.
const PAPER: [f64; 2] = [595.28, 841.89];
const MARGIN: f64 = 40.;
const TEXT: f64 = 9.;
const ROW: f64 = 15.;
/// The most cavity rows one page holds; a larger plug continues on the next page.
const ROWS_PER_PAGE: usize = 46;

/// An item's part number, or its description when it has none.
pub(crate) fn part_name(item: &ItemPart) -> &str {
    if item.mpn.is_empty() { &item.description } else { &item.mpn }
}

/// What is crimped on a wire at `end`: the cavity's own contact, the terminal itself, or the
/// plug's per-populated-cavity accessory (the WireViz crimp); empty for a splice or open end.
pub(crate) fn contact(harness: &Harness, end: &End) -> String {
    let End::Cavity { plug, cavity } = end else { return String::new() };
    let Some(plug) = harness.plugs.iter().find(|item| item.id == *plug) else { return String::new() };
    if let Some(item) = plug.cavities.iter().find(|item| item.name == *cavity).and_then(|item| item.contact.as_ref()) {
        return part_name(item).to_owned();
    }
    if plug.kind == PlugKind::Terminal {
        return part_name(&plug.item).to_owned();
    }
    plug.accessories
        .iter()
        .find(|accessory| accessory.qty == Qty::PerPopulated)
        .map(|accessory| part_name(&accessory.item).to_owned())
        .unwrap_or_default()
}

/// The rows of one plug, without the Plug column: cavity, label, wire, gauge, colour, contact,
/// seal (the housing's cavity plug on a plugged cavity) and the wire's far end. A cavity that
/// holds several wires has one row per wire.
pub(super) fn plug_rows(harness: &Harness, libraries: &Catalog, plug: &Plug) -> Vec<Vec<String>> {
    plug.cavities
        .iter()
        .flat_map(|cavity| {
            let seal =
                if cavity.plugged { super::super::bom::cavity_plug(libraries, plug).unwrap_or_else(|| "cavity plug".into()) } else { String::new() };
            let start = vec![cavity.name.clone(), cavity.label.clone()];
            let here = End::Cavity { plug: plug.id, cavity: cavity.name.clone() };
            let mut rows: Vec<Vec<String>> = harness
                .wires_on(plug.id, &cavity.name)
                .map(|wire| {
                    let far = if wire.from == here { &wire.to } else { &wire.from };
                    let cells = [
                        wire.designator.clone(),
                        wire.gauge.to_string(),
                        wire.color.clone(),
                        contact(harness, &here),
                        seal.clone(),
                        harness.end_text(far),
                    ];
                    start.iter().cloned().chain(cells).collect()
                })
                .collect();
            if rows.is_empty() {
                rows.push(start.into_iter().chain([String::new(), String::new(), String::new(), String::new(), seal, String::new()]).collect());
            }
            rows
        })
        .collect()
}

/// Every plug's loading table in one grid, plugs in designator order.
pub(crate) fn grid(harness: &Harness, libraries: &Catalog) -> Grid {
    let rows = harness
        .plugs
        .iter()
        .flat_map(|plug| plug_rows(harness, libraries, plug).into_iter().map(|row| std::iter::once(plug.designator.clone()).chain(row).collect()))
        .collect();
    Grid { header: COLUMNS.iter().map(|&column| column.to_owned()).collect(), rows }
}

/// One A4 page per plug (more for a plug with many cavities): a title with the harness, its
/// revision and the plug, then the table with ruled rows. Columns are as wide as their widest
/// cell; a table wider than the page prints smaller.
pub(crate) fn pages(harness: &Harness, libraries: &Catalog) -> Result<Vec<Page>, PdfError> {
    let mut pages = Vec::new();
    let header: Vec<String> = COLUMNS[1..].iter().map(|&column| column.to_owned()).collect();
    for plug in &harness.plugs {
        let rows = plug_rows(harness, libraries, plug);
        let mut measure = Page::recorded(PAPER);
        let mut widths = vec![0.; header.len()];
        for row in std::iter::once(&header).chain(&rows) {
            for (width, text) in widths.iter_mut().zip(row) {
                *width = f64::max(*width, measure.text_width(TEXT, text)? + 12.);
            }
        }
        let scale = ((PAPER[0] - 2. * MARGIN) / widths.iter().sum::<f64>()).min(1.);
        let chunks: Vec<&[Vec<String>]> = if rows.is_empty() { vec![&[]] } else { rows.chunks(ROWS_PER_PAGE).collect() };
        for (index, chunk) in chunks.iter().enumerate() {
            let mut page = Page::recorded(PAPER);
            let mut y = PAPER[1] - MARGIN;
            let title = format!("{} rev {} - loading table {} {}", harness.name, harness.revision, plug.designator, plug.item.description);
            page.text([MARGIN, y], 14., 0., TextAlign::Start, title.trim_end())?;
            if chunks.len() > 1 {
                page.text([PAPER[0] - MARGIN, y], TEXT, 0., TextAlign::End, &format!("{}/{}", index + 1, chunks.len()))?;
            }
            y -= 2. * ROW;
            for row in std::iter::once(&header).chain(chunk.iter()) {
                let mut x = MARGIN;
                for (width, text) in widths.iter().zip(row) {
                    page.text([x + 3., y], TEXT * scale, 0., TextAlign::Start, text)?;
                    x += width * scale;
                }
                let rule = y - ROW / 2.;
                page.path([[MARGIN, rule], [x, rule]], if std::ptr::eq(row, &header) { 1. } else { 0.3 }, false, crate::library_graphics::Fill::None);
                y -= ROW;
            }
            pages.push(page);
        }
    }
    Ok(pages)
}
