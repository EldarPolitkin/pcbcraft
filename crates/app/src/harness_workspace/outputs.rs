//! The outputs of the Outputs tab. **Drawings** (wiring, layout, formboard, labels) show as
//! pictures: a strip of thumbnails (`harness.outputs.thumb.<kind>`) and, for the chosen one, its
//! pages at full width with a format choice and Export. The pictures are the strokes of the same
//! pages `harness.export` writes as a PDF (`Session::harness_preview`), so a preview and its file
//! cannot differ. **Data** (BOM, wire list, loading tables, test netlist, cut list, formboard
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
/// The size of one thumbnail picture in the strip, in points (A3 landscape).
const THUMB: egui::Vec2 = vec2(150.0, 106.0);
/// The height the thumbnail strip takes at the top of the Outputs page.
pub(super) const STRIP: f32 = THUMB.y + 40.0;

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
/// smaller than `skip` points on screen are left out, so a thumbnail stays cheap.
fn paint_sheet(painter: &egui::Painter, rect: Rect, sheet: &Sheet, skip: f32) {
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
        if bounds.width().max(bounds.height()) < skip {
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

/// The largest rect of the paper's proportions inside `area`, from its top left.
fn paper(area: Rect, sheet: &Sheet) -> Rect {
    let ratio = sheet.size[1].max(1.0) / sheet.size[0].max(1.0);
    let width = area.width().min(area.height() / ratio);
    Rect::from_min_size(area.min, vec2(width, width * ratio))
}

/// Paint the thumbnail strip in `strip`: one card per drawing with the first page of its
/// preview, the chosen one lit. Returns the drawing clicked.
pub(super) fn show_strip(ui: &mut Ui, strip: Rect, previews: &[(&'static str, Pages)], chosen: Option<&str>) -> Option<&'static str> {
    let t = pcbcraft_chrome::Tokens::get();
    let mut clicked = None;
    ui.painter().rect(strip, 6.0, t.panel, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    for (index, (kind, pages)) in previews.iter().enumerate() {
        let card = Rect::from_min_size(strip.min + vec2(8.0 + index as f32 * (THUMB.x + 12.0), 6.0), THUMB + vec2(0.0, 26.0));
        if card.right() > strip.right() {
            break;
        }
        let response = ui.interact(card, ui.scope_id().with(("harness_output_thumb", kind)), egui::Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} preview", title(kind))));
        pcbcraft_chrome::automation::publish(ui, &response, format!("harness.outputs.thumb.{kind}"));
        let lit = chosen == Some(*kind);
        if lit || response.hovered() {
            ui.painter().rect_filled(card.expand(3.0), 4.0, if lit { t.accent_soft } else { t.hover });
        }
        let picture = Rect::from_min_size(card.min, THUMB);
        match pages.as_ref() {
            Ok(sheets) if !sheets.is_empty() => paint_sheet(&ui.painter().with_clip_rect(picture), paper(picture, &sheets[0]), &sheets[0], 0.8),
            _ => {
                ui.painter().rect(picture, 0.0, t.canvas, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
                ui.painter().text(picture.center(), egui::Align2::CENTER_CENTER, "No drawing", super::style::small(), t.text_dim);
            }
        }
        let count = pages.as_ref().as_ref().map_or(0, Vec::len);
        let caption = if count > 1 { format!("{} · {count} pages", title(kind)) } else { title(kind).to_owned() };
        ui.painter().text(pos2(card.left(), picture.bottom() + 5.0), egui::Align2::LEFT_TOP, caption, super::style::small(), t.text);
        if response.on_hover_text(format!("Show the {} drawing", title(kind).to_lowercase())).clicked() {
            clicked = Some(*kind);
        }
    }
    clicked
}

/// Paint the large preview of drawing `kind`: its title and Export, then every page at the
/// width of the pane (`harness.<kind>.preview.page.<n>`). Returns whether Export was clicked.
pub(super) fn show(ui: &mut Ui, kind: &'static str, pages: &Pages) -> bool {
    let mut export = false;
    ui.horizontal(|ui| {
        let heading = ui.label(RichText::new(format!("Harness {}", title(kind))).strong());
        pcbcraft_chrome::automation::publish(ui, &heading, format!("harness.{kind}.preview"));
        let button = pcbcraft_chrome::controls::enabled_button(ui, pages.is_ok(), "Export PDF...");
        pcbcraft_chrome::automation::publish(ui, &button, format!("harness.{kind}.export"));
        export = button.clicked();
        if kind == "formboard" {
            ui.label(pcbcraft_chrome::shell::dim("1:1 on A3 panels. Print at 100 % (actual size)."));
        }
    });
    let sheets = match pages.as_ref() {
        Ok(sheets) => sheets,
        Err(error) => {
            ui.label(RichText::new(error).color(pcbcraft_chrome::Tokens::get().error));
            return export;
        }
    };
    if sheets.is_empty() {
        ui.label(pcbcraft_chrome::shell::dim("This drawing has no pages yet."));
    }
    egui::ScrollArea::vertical().id_salt(("harness_output", kind)).auto_shrink([false, false]).show(ui, |ui| {
        let width = (ui.available_width() - 8.0).max(120.0);
        for (number, sheet) in sheets.iter().enumerate() {
            let size = vec2(width, width * sheet.size[1].max(1.0) / sheet.size[0].max(1.0));
            let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, format!("{} page {}", title(kind), number + 1)));
            pcbcraft_chrome::automation::publish(ui, &response, format!("harness.{kind}.preview.page.{number}"));
            if ui.is_rect_visible(rect) {
                paint_sheet(ui.painter(), rect, sheet, 0.4);
            }
            ui.add_space(8.0);
        }
    });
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
