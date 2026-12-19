//! The label sheet: one printed label per label item, in designator order, on A4 pages of
//! 60 x 20 mm boxes. Each label shows its text large, with its designator and what it is fixed
//! to (a wire, a plug, or a point on a segment) small underneath.
use super::{
    super::model::{Harness, LabelOn},
    MM,
};
use crate::{
    library_graphics::Fill,
    schematic::TextAlign,
    schematic_pdf::{PdfError, pdf::Page},
};

/// A4 portrait, in points.
const PAPER: [f64; 2] = [595.28, 841.89];
/// The label box and the sheet margin, in millimetres.
const LABEL_MM: [f64; 2] = [60., 20.];
const MARGIN_MM: f64 = 15.;
/// The box outline width in points; only label boxes use it.
pub(crate) const LABEL_WIDTH: f64 = 0.33;

/// Where a label is fixed, as the sheet prints it: `on W1`, `on X1` or `on N1-N2 at 150 mm`.
fn placement(harness: &Harness, on: LabelOn) -> String {
    let wire = |id| harness.wires.iter().find(|wire| wire.id == id).map(|wire| wire.designator.clone());
    let plug = |id| harness.plugs.iter().find(|plug| plug.id == id).map(|plug| plug.designator.clone());
    match on {
        LabelOn::Wire(id) => format!("on {}", wire(id).unwrap_or_default()),
        LabelOn::Plug(id) => format!("on {}", plug(id).unwrap_or_default()),
        LabelOn::Segment(id, at) => {
            let name = harness.segments.iter().find(|segment| segment.id == id).map(|segment| harness.segment_name(segment)).unwrap_or_default();
            format!("on {name} at {} mm", at as f64 / 1000.)
        }
    }
}

/// The label sheet pages, filled left to right, top to bottom. No labels give one empty page.
pub(crate) fn pages(harness: &Harness) -> Result<Vec<Page>, PdfError> {
    let [width, height] = LABEL_MM.map(|mm| mm * MM);
    let margin = MARGIN_MM * MM;
    let columns = ((PAPER[0] - 2. * margin) / width).floor().max(1.) as usize;
    let rows = ((PAPER[1] - 2. * margin) / height).floor().max(1.) as usize;
    let mut pages = Vec::new();
    let mut page = Page::recorded(PAPER);
    for (index, label) in harness.labels.iter().enumerate() {
        let slot = index % (columns * rows);
        if index > 0 && slot == 0 {
            pages.push(std::mem::replace(&mut page, Page::recorded(PAPER)));
        }
        let left = margin + (slot % columns) as f64 * width;
        let top = PAPER[1] - margin - (slot / columns) as f64 * height;
        page.path([[left, top], [left + width, top], [left + width, top - height], [left, top - height]], LABEL_WIDTH, true, Fill::None);
        page.text([left + width / 2., top - height * 0.38], 14., 0., TextAlign::Middle, &label.text)?;
        let detail = format!("{} {}", label.designator, placement(harness, label.on));
        page.text([left + width / 2., top - height * 0.8], 6., 0., TextAlign::Middle, &detail)?;
    }
    pages.push(page);
    Ok(pages)
}
