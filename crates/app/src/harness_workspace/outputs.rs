//! The outputs of the Outputs tab. **Drawings** (wiring, layout, formboard, labels) show as a
//! picture: one page at a time, whole and fitted to the preview area, with page buttons and
//! Export. The picture is the strokes of the same pages `harness.export` writes as a PDF
//! (`Session::harness_preview`), so a preview and its file cannot differ. **Data** (BOM, wire list, loading tables, test netlist, cut list, formboard
//! data) open in the BOM window (`assembly_export::Table::for_harness_output`); [`tables`] reads
//! their rows from the `harness.export` file.
use egui::{Rect, RichText, Stroke, Ui, pos2, vec2};
use pcbcraft_engine::harness::{commands::EXPORT, outputs::Sheet};
use serde_json::json;
use std::sync::Arc;

/// Each output: its `harness.export` kind, ribbon button, tooltip and formats, default first.
pub(super) const OUTPUTS: [(&str, &str, &str, &[&str]); 10] = [
    ("wiring_pdf", "Wiring", "Preview the wiring drawing and export it as an A3 PDF with its title block and connection tables", &["pdf"]),
    ("layout_pdf", "Layout", "Preview the layout drawing and export it as an A3 PDF with its title block", &["pdf"]),
    ("formboard", "Formboard", "Preview the 1:1 formboard and export it as a tiled A3 PDF", &["pdf"]),
    ("labels", "Labels", "Preview the label sheet and export it as a PDF", &["pdf"]),
    ("bom", "BOM", "Show the harness BOM and export it as CSV, TSV, XLSX or HTML", &["tsv", "csv", "xlsx", "html"]),
    ("wire_list", "Wire list", "Show the from-to wire list and export it as CSV, TSV, XLSX or HTML", &["tsv", "csv", "xlsx", "html"]),
    ("loading_tables", "Loading tables", "Show the cavity loading table of each plug and export it", &["tsv", "csv", "xlsx", "html", "pdf"]),
    ("test_netlist", "Test netlist", "Show the nets and continuity pairs for the tester and export them as CSV", &["csv"]),
    ("cut_list", "Cut list", "Show the cut-and-strip list in machine order and export it", &["csv", "tsv", "xlsx", "html"]),
    ("formboard_data", "Formboard data", "Show the formboard geometry in board millimetres and export it as CSV for a plotter", &["csv"]),
];
/// How many of [`OUTPUTS`] are drawings; the rest are data.
pub(super) const DRAWINGS: usize = 4;

/// The formats `kind` takes, default first.
pub(crate) fn formats(kind: &str) -> &'static [&'static str] {
    OUTPUTS.iter().find(|output| output.0 == kind).map_or(&[], |output| output.3)
}

/// The ribbon name of `kind`, which is also the title of its window.
pub(crate) fn title(kind: &str) -> &'static str {
    OUTPUTS.iter().find(|output| output.0 == kind).map_or("Output", |output| output.1)
}

/// The fields of one CSV line: a field in double quotes may hold commas, and two quotes are one.
fn csv_fields(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut characters = line.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '"' if quoted && characters.next_if_eq(&'"').is_some() => field.push('"'),
            '"' => quoted = !quoted,
            ',' if !quoted => fields.push(std::mem::take(&mut field)),
            other => field.push(other),
        }
    }
    fields.push(field);
    fields
}

/// One table of a data output: its headings and rows.
pub(crate) type Grid = (Vec<String>, Vec<Vec<String>>);

/// The tables of the data output `kind` of `harness`, or of its `variant`, read from its
/// `harness.export` file (TSV where the kind writes one, else CSV): one table per block of lines,
/// so the test netlist gives its nets and then its continuity pairs.
pub(crate) fn tables(session: &mut pcbcraft_engine::Session, harness: uuid::Uuid, kind: &str, variant: Option<&str>) -> Result<Vec<Grid>, String> {
    let format = if formats(kind).contains(&"tsv") { "tsv" } else { "csv" };
    let reply = session
        .execute(EXPORT, &json!({"harness": harness, "kind": kind, "format": format, "variant": variant}))
        .map_err(|error| error.to_string())?;
    let contents = reply["file"]["contents"].as_str().unwrap_or_default();
    let split = |line: &str| if format == "tsv" { line.split('\t').map(str::to_owned).collect() } else { csv_fields(line) };
    let mut grids: Vec<Grid> = Vec::new();
    let mut open = false;
    for line in contents.lines() {
        if line.is_empty() {
            open = false;
        } else if let Some(grid) = grids.last_mut().filter(|_| open) {
            grid.1.push(split(line));
        } else {
            grids.push((split(line), Vec::new()));
            open = true;
        }
    }
    Ok(grids)
}

/// The preview pages of one drawing output, or why there are none.
pub(super) type Pages = Arc<Result<Vec<Sheet>, String>>;

/// The preview pages of drawing `kind` for `key` (project revision, harness, variant), drawn
/// once and kept until the key changes.
pub(super) fn pages(ctx: &egui::Context, session: &pcbcraft_engine::Session, key: &(u64, uuid::Uuid, Option<String>), kind: &'static str) -> Pages {
    let id = egui::Id::unique(("harness_output_pages", kind));
    type Kept = ((u64, uuid::Uuid, Option<String>), Pages);
    if let Some((kept, pages)) = ctx.data(|data| data.get_temp::<Kept>(id))
        && kept == *key
    {
        return pages;
    }
    let pages: Pages = Arc::new(session.harness_preview(key.1, kind, key.2.as_deref()).map_err(|error| error.to_string()));
    ctx.data_mut(|data| data.insert_temp::<Kept>(id, (key.clone(), pages.clone())));
    pages
}

/// Paint `sheet` as white paper filling `rect` (which has the paper's proportions). Strokes
/// smaller than 0.4 points on screen are left out.
fn paint_sheet(painter: &egui::Painter, rect: Rect, sheet: &Sheet) {
    let t = pcbcraft_chrome::Tokens::get();
    // The file's own colours: a printed sheet, not the theme.
    let ink = |rgb: [u8; 3]| egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
    painter.rect(rect, 0.0, ink(sheet.paper), Stroke::new(1.0, t.border), egui::StrokeKind::Outside);
    let scale = rect.width() / sheet.size[0].max(1.0);
    // PDF points run up from the lower-left corner of the paper.
    let place = |point: &[f32; 2]| pos2(rect.left() + point[0] * scale, rect.bottom() - point[1] * scale);
    for stroke in &sheet.strokes {
        let points: Vec<egui::Pos2> = stroke.points.iter().map(place).collect();
        let bounds = Rect::from_points(&points);
        if bounds.width().max(bounds.height()) < 0.4 {
            continue;
        }
        let clip = stroke.clip.map_or(rect, |[l, b, r, top]| Rect::from_min_max(place(&[l, top]), place(&[r, b])).intersect(rect));
        let painter = painter.with_clip_rect(clip.intersect(painter.clip_rect()));
        let line = Stroke::new((stroke.width * scale).max(0.6), ink(stroke.rgb));
        match stroke.fill {
            Some(fill) if stroke.closed => {
                painter.add(egui::Shape::Path(egui::epaint::PathShape { points, closed: true, fill: ink(fill), stroke: line.into() }));
            }
            _ if stroke.closed => {
                painter.add(egui::Shape::closed_line(points, line));
            }
            _ => {
                painter.add(egui::Shape::line(points, line));
            }
        }
    }
}

/// The largest rect of the paper's proportions inside `area`, centred in it.
fn paper(area: Rect, sheet: &Sheet) -> Rect {
    let ratio = sheet.size[1].max(1.0) / sheet.size[0].max(1.0);
    let width = area.width().min(area.height() / ratio);
    Rect::from_center_size(area.center(), vec2(width, width * ratio))
}

/// Paint the preview of drawing `kind`: its title, Export and the page buttons
/// (`harness.<kind>.preview.previous|next`), then page `page` alone, whole and centred in the
/// rest of the pane (`harness.<kind>.preview.area`, `harness.<kind>.preview.page.<n>`), so it
/// fits again whenever the pane changes size. Returns whether Export was clicked.
pub(super) fn show(ui: &mut Ui, kind: &'static str, pages: &Pages, page: &mut usize) -> bool {
    let mut export = false;
    let count = pages.as_ref().as_ref().map_or(0, Vec::len);
    *page = (*page).min(count.saturating_sub(1));
    // A header wider than a narrow pane wraps; it must not widen the area the page fits in.
    let pane = ui.max_rect();
    ui.horizontal_wrapped(|ui| {
        let heading = ui.label(RichText::new(format!("Harness {}", title(kind))).strong());
        pcbcraft_chrome::automation::publish(ui, &heading, format!("harness.{kind}.preview"));
        let button = pcbcraft_chrome::controls::enabled_button(ui, pages.is_ok(), "Export PDF...");
        pcbcraft_chrome::automation::publish(ui, &button, format!("harness.{kind}.export"));
        export = button.clicked();
        if count > 0 {
            if pcbcraft_chrome::controls::named_button(ui, *page > 0, "Previous page", format!("harness.{kind}.preview.previous")).clicked() {
                *page -= 1;
            }
            ui.label(format!("Page {} of {count}", *page + 1));
            if pcbcraft_chrome::controls::named_button(ui, *page + 1 < count, "Next page", format!("harness.{kind}.preview.next")).clicked() {
                *page += 1;
            }
        }
        if kind == "formboard" {
            ui.label(pcbcraft_chrome::shell::dim("1:1 on A3 panels. Print at 100 % (actual size)."));
        }
    });
    let sheet = match pages.as_ref() {
        Ok(sheets) => sheets.get(*page),
        Err(error) => {
            ui.label(RichText::new(error).color(pcbcraft_chrome::Tokens::get().error));
            return export;
        }
    };
    let Some(sheet) = sheet else {
        ui.label(pcbcraft_chrome::shell::dim("This drawing has no pages yet."));
        return export;
    };
    ui.add_space(4.0);
    let area = Rect::from_min_max(pos2(pane.left(), ui.cursor().top().min(pane.bottom())), pane.max);
    let shown = ui.interact(area, ui.scope_id().with(("harness_output_area", kind)), egui::Sense::hover());
    pcbcraft_chrome::automation::publish(ui, &shown, format!("harness.{kind}.preview.area"));
    let rect = paper(area, sheet);
    let response = ui.interact(rect, ui.scope_id().with(("harness_output_page", kind)), egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, format!("{} page {}", title(kind), *page + 1)));
    pcbcraft_chrome::automation::publish(ui, &response, format!("harness.{kind}.preview.page.{}", *page));
    paint_sheet(ui.painter(), rect, sheet);
    export
}

#[cfg(test)]
mod tests {
    use super::csv_fields;

    #[test]
    fn csv_fields_read_quotes_and_commas() {
        assert_eq!(csv_fields(r#"a,"b, c","say ""hi""","#), ["a", "b, c", r#"say "hi""#, ""]);
    }
}
