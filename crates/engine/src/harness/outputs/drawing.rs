//! The drawing sheets: the Wiring and Layout views on A3 landscape inside the zone border and
//! title block of the default sheet template, filled from the release record, and the per-plug
//! connection tables. Each view is laid out as the workspace draws it, then scaled to fit the
//! sheet's drawing area.
use super::{
    super::{
        config::plug_loads,
        drawing::{drawn_um, off_scale},
        geometry::{drawn_width_pt, segment_bundle_um},
        model::{End, Harness, LabelOn, NodeAt, PlugKind, Um},
        wiring::{right_connectors, wire_rgb},
    },
    MM, tables,
};
use crate::{
    library::sources::Catalog,
    library_graphics::Fill,
    parameters::Resolved,
    schematic::{Point, TextAlign},
    schematic_pdf::{PdfError, pdf::Page},
    sheets::{
        page::{Orientation, Page as Paper, Paper as Size},
        template::{self, Align},
    },
};
use std::collections::BTreeMap;
use uuid::Uuid;

/// A3 landscape, in points.
const PAPER: [f64; 2] = [1190.55, 841.89];
/// The drawing area of a sheet in millimetres from the paper's top-left corner: inside the zone
/// band, above the title block.
const AREA_MM: [[f64; 2]; 2] = [[15., 15.], [405., 254.]];
const BLACK: [u8; 3] = [0, 0, 0];
const GREY: [u8; 3] = [150, 150, 150];
const BUNDLE: [u8; 3] = [70, 70, 70];

/// Wiring view sizes in view points, as the workspace canvas draws them.
const BOX_WIDTH: f64 = 150.;
const HEADER: f64 = 24.;
const ROW: f64 = 20.;
const GAP: f64 = 18.;
const MARGIN: f64 = 20.;
const PILL: f64 = 18.;
const FRAME_BAR: f64 = 22.;
const OPEN_REACH: f64 = 70.;
const NOTE_WIDTH: f64 = 180.;
/// The width of the wiring view the cards are placed in, before it is scaled to the sheet.
const VIEW_WIDTH: f64 = 900.;

/// Connection table text height and row pitch, in points.
const TABLE_TEXT: f64 = 7.;
const TABLE_ROW: f64 = 11.;

/// A sheet coordinate (millimetres from the paper's top-left, y down) in PDF points.
fn sheet_point(at: Point) -> [f64; 2] {
    [at.x_nm as f64 / 1e6 * MM, PAPER[1] - at.y_nm as f64 / 1e6 * MM]
}

/// A new sheet with the frame of the default template, its title block filled from `harness`
/// and its release record (Status, Rev, Date and, when released, the SHA-256 digest above it),
/// and the drawing area as lower-left and upper-right corners in points.
fn sheet(harness: &Harness, name: &str, number: usize, count: usize) -> Result<(Page, [[f64; 2]; 2]), PdfError> {
    let paper = Paper::new(Size::A3, Orientation::Landscape, Point { x_nm: 0, y_nm: 0 })
        .unwrap_or_else(|_| Paper::new_sheet())
        .with_template(template::default_template());
    let release = harness.releases.iter().find(|release| release.revision == harness.revision);
    let resolve = |text: &str| {
        let text = match text {
            "@sheet.Title" => format!("{} - {name}", harness.name),
            "@project.Name" => harness.name.clone(),
            "@sheet.Name" => name.to_owned(),
            "@sheet.Company" => String::new(),
            "@instance.Page of @instance.Pages" => format!("{number} of {count}"),
            "Drawn by" => "Status".to_owned(),
            "@sheet.DrawnBy" => if release.is_some() { "released" } else { "draft" }.to_owned(),
            "@sheet.Revision" => harness.revision.clone(),
            "@sheet.Date" => release.map(|release| release.date.clone()).unwrap_or_default(),
            other => other.to_owned(),
        };
        Resolved { text, ..Resolved::default() }
    };
    let frame = paper.frame(&resolve);
    let mut page = Page::recorded(PAPER);
    for [a, b] in frame.lines {
        page.path([sheet_point(a), sheet_point(b)], 0.5, false, Fill::None);
    }
    for text in frame.texts.iter().filter(|text| !text.text.is_empty()) {
        let align = match text.align {
            Align::Left => TextAlign::Start,
            Align::Center => TextAlign::Middle,
            Align::Right => TextAlign::End,
        };
        page.text(sheet_point(text.at), text.size_nm as f64 / 1e6 * MM, 0., align, &text.text)?;
    }
    // The digest ends at the block's right edge, so it stays inside the frame.
    if let (Some(release), Some([low, high])) = (release, paper.template().and_then(|template| template.items_bounds(paper))) {
        page.text(
            sheet_point(Point { x_nm: high.x_nm, y_nm: low.y_nm - 3_000_000 }),
            6.,
            0.,
            TextAlign::End,
            &format!("SHA-256 {}", release.digest),
        )?;
    }
    let area = [[AREA_MM[0][0] * MM, PAPER[1] - AREA_MM[1][1] * MM], [AREA_MM[1][0] * MM, PAPER[1] - AREA_MM[0][1] * MM]];
    Ok((page, area))
}

/// Maps view coordinates (y down) into the sheet's drawing area, keeping the aspect ratio.
struct Fit {
    origin: [f64; 2],
    scale: f64,
    at: [f64; 2],
}

impl Fit {
    /// Fit the view rectangle `low..high` centred into `area`, enlarging at most `most` times.
    fn new([low, high]: [[f64; 2]; 2], area: [[f64; 2]; 2], most: f64) -> Self {
        let size = [(high[0] - low[0]).max(1.), (high[1] - low[1]).max(1.)];
        let room = [area[1][0] - area[0][0], area[1][1] - area[0][1]];
        let scale = (room[0] / size[0]).min(room[1] / size[1]).min(most);
        let at = [area[0][0] + (room[0] - size[0] * scale) / 2., area[1][1] - (room[1] - size[1] * scale) / 2.];
        Self { origin: low, scale, at }
    }

    fn point(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        [self.at[0] + (x - self.origin[0]) * self.scale, self.at[1] - (y - self.origin[1]) * self.scale]
    }
}

/// A polyline cut into dashes of `on` points with gaps of `off` points.
fn dashes(points: &[[f64; 2]], on: f64, off: f64) -> Vec<Vec<[f64; 2]>> {
    let mut out = Vec::new();
    let mut current: Vec<[f64; 2]> = Vec::new();
    let (mut drawing, mut left) = (true, on);
    for pair in points.windows(2) {
        let [a, b] = [pair[0], pair[1]];
        let length = (b[0] - a[0]).hypot(b[1] - a[1]);
        let mut done = 0.;
        while done < length {
            let step = left.min(length - done);
            let at = |t: f64| [a[0] + (b[0] - a[0]) * t / length, a[1] + (b[1] - a[1]) * t / length];
            if drawing {
                if current.is_empty() {
                    current.push(at(done));
                }
                current.push(at(done + step));
            }
            done += step;
            left -= step;
            if left <= 1e-9 {
                if drawing {
                    out.push(std::mem::take(&mut current));
                }
                drawing = !drawing;
                left = if drawing { on } else { off };
            }
        }
    }
    if current.len() > 1 {
        out.push(current);
    }
    out
}

/// A closed circle of `radius` around `at`.
fn circle(at: [f64; 2], radius: f64) -> Vec<[f64; 2]> {
    (0..16).map(|step| f64::from(step) * std::f64::consts::PI / 8.).map(|turn| [at[0] + radius * turn.cos(), at[1] + radius * turn.sin()]).collect()
}

/// A closed rectangle between two corners.
fn rect(a: [f64; 2], b: [f64; 2]) -> Vec<[f64; 2]> {
    vec![a, [b[0], a[1]], b, [a[0], b[1]]]
}

/// A plug card in view points: its top-left corner, size, whether its wires leave to the left
/// (the right column), and its part pills.
struct Card {
    at: [f64; 2],
    size: [f64; 2],
    left: bool,
    pills: Vec<String>,
}

/// The part pills of a plug: one per part, its count and part number (or description).
fn pills(harness: &Harness, libraries: &Catalog, plug: &super::super::model::Plug) -> Vec<String> {
    let loads = plug_loads(harness, libraries, plug);
    let mut groups: Vec<(String, u32)> = Vec::new();
    for load in loads.accessories.iter().chain(loads.cavities.iter().flat_map(|cavity| cavity.loads.iter())) {
        let name = tables::part_name(&load.item).to_owned();
        match groups.iter_mut().find(|(text, _)| *text == name) {
            Some(group) => group.1 += load.qty,
            None => groups.push((name, load.qty)),
        }
    }
    groups.into_iter().map(|(name, count)| format!("{count} x {name}")).collect()
}

/// Where each plug card stands: connectors in the left column, terminals and connectors wired to
/// the left column in the right column, in designator order.
fn cards(harness: &Harness, libraries: &Catalog) -> BTreeMap<Uuid, Card> {
    let right = right_connectors(harness);
    let top = MARGIN + if harness.frames.is_empty() { 0. } else { FRAME_BAR + 6. };
    let mut cards = BTreeMap::new();
    for column in [false, true] {
        let mut y = top;
        for plug in harness.plugs.iter().filter(|plug| (plug.kind == PlugKind::Terminal || right.contains(&plug.id)) == column) {
            let pills = pills(harness, libraries, plug);
            let width = plug.card_width.map_or(BOX_WIDTH, f64::from);
            let size = [width, HEADER + ROW * plug.cavities.len() as f64 + 6. + PILL * pills.len() as f64];
            let x = if column { VIEW_WIDTH - MARGIN - width } else { MARGIN };
            cards.insert(plug.id, Card { at: [x, y], size, left: column, pills });
            y += size[1] + GAP;
        }
    }
    cards
}

/// A cubic wire curve from `a` to `b`, leaving along `a_out` and arriving along `b_out`.
fn curve(a: [f64; 2], b: [f64; 2], a_out: [f64; 2], b_out: [f64; 2]) -> Vec<[f64; 2]> {
    let reach = ((b[0] - a[0]).hypot(b[1] - a[1]) * 0.5).max(40.);
    let (c1, c2) = ([a[0] + a_out[0] * reach, a[1] + a_out[1] * reach], [b[0] + b_out[0] * reach, b[1] + b_out[1] * reach]);
    (0..=24)
        .map(|step| {
            let t = f64::from(step) / 24.;
            let u = 1. - t;
            let mix = |p: f64, q: f64, r: f64, s: f64| u * u * u * p + 3. * u * u * t * q + 3. * u * t * t * r + t * t * t * s;
            [mix(a[0], c1[0], c2[0], b[0]), mix(a[1], c1[1], c2[1], b[1])]
        })
        .collect()
}

/// The Wiring sheet: plug cards with their cavities and part pills, splices, wires in their
/// colours (dashed when spare), inline parts, frames and
/// notes.
fn wiring_page(harness: &Harness, libraries: &Catalog, count: usize) -> Result<Page, PdfError> {
    let (mut page, area) = sheet(harness, "Wiring", 1, count)?;
    let cards = cards(harness, libraries);
    let height = cards.values().map(|card| card.at[1] + card.size[1]).fold(2. * MARGIN, f64::max) + MARGIN;
    let step = (height - 2. * MARGIN) / (harness.splices.len() as f64 + 1.);
    let splices: BTreeMap<Uuid, [f64; 2]> =
        harness.splices.iter().enumerate().map(|(index, splice)| (splice.id, [VIEW_WIDTH / 2., MARGIN + step * (index as f64 + 1.)])).collect();
    let mut high = [VIEW_WIDTH, height];
    for note in &harness.notes {
        let at = [note.position[0] as f64 / 1000., note.position[1] as f64 / 1000.];
        high = [high[0].max(at[0] + NOTE_WIDTH), high[1].max(at[1] + 40.)];
    }
    let fit = Fit::new([[0., 0.], high], area, 1.5);
    let k = fit.scale;
    let end = |end: &End| -> Option<([f64; 2], [f64; 2])> {
        match end {
            End::Cavity { plug, cavity } => {
                let card = cards.get(plug)?;
                let index = harness.plugs.iter().find(|item| item.id == *plug)?.cavities.iter().position(|item| item.name == *cavity)?;
                let y = card.at[1] + HEADER + ROW * (index as f64 + 0.5);
                Some(if card.left { ([card.at[0], y], [-1., 0.]) } else { ([card.at[0] + card.size[0], y], [1., 0.]) })
            }
            End::Splice { splice } => splices.get(splice).map(|&at| (at, [0., 0.])),
            End::Open => None,
        }
    };
    let mut middles: BTreeMap<Uuid, [f64; 2]> = BTreeMap::new();
    for wire in &harness.wires {
        let line: Vec<[f64; 2]> = match (end(&wire.from), end(&wire.to)) {
            (Some((a, a_out)), Some((b, b_out))) if wire.waypoints.is_empty() => curve(a, b, a_out, b_out),
            (Some((a, _)), Some((b, _))) => std::iter::once(a)
                .chain(wire.waypoints.iter().map(|point| [point[0] as f64 / 1000., point[1] as f64 / 1000.]))
                .chain(std::iter::once(b))
                .collect(),
            (Some((a, out)), None) | (None, Some((a, out))) => vec![a, [a[0] + out[0] * OPEN_REACH, a[1] + out[1] * OPEN_REACH]],
            (None, None) => continue,
        };
        let points: Vec<[f64; 2]> = line.iter().map(|&point| fit.point(point)).collect();
        // Dashes mean a spare wire, and nothing else.
        let pieces = if wire.spare { dashes(&points, 6. * k, 4. * k) } else { vec![points.clone()] };
        let code = wire.color.split(['/', '-', '+']).next().unwrap_or_default().trim().to_ascii_uppercase();
        if matches!(code.as_str(), "WH" | "WHITE" | "BK" | "BLACK") {
            page.set_ink(GREY);
            for piece in &pieces {
                page.path(piece.iter().copied(), 3.2 * k, false, Fill::None);
            }
        }
        page.set_ink(wire_rgb(&wire.color));
        for piece in &pieces {
            page.path(piece.iter().copied(), 2.2 * k, false, Fill::None);
        }
        page.set_ink(BLACK);
        if matches!(wire.from, End::Open) != matches!(wire.to, End::Open) {
            page.path(circle(points[points.len() - 1], 3. * k), 0.6, true, Fill::Background);
        }
        let middle = line[line.len() / 2];
        middles.insert(wire.id, middle);
        page.text(fit.point([middle[0], middle[1] - 6.]), 7. * k, 0., TextAlign::Middle, &wire.designator)?;
    }
    for inline in &harness.inlines {
        let Some(&at) = middles.get(&inline.wire) else { continue };
        let at = [at[0], at[1] + 8.];
        page.path(rect(fit.point([at[0] - 12., at[1] - 6.]), fit.point([at[0] + 12., at[1] + 6.])), 0.6, true, Fill::Background);
        page.text(fit.point(at), 6. * k, 0., TextAlign::Middle, &inline.designator)?;
    }
    for plug in &harness.plugs {
        let Some(card) = cards.get(&plug.id) else { continue };
        let [x, y] = card.at;
        let [w, h] = card.size;
        page.path(rect(fit.point([x, y]), fit.point([x + w, y + h])), 0.8, true, Fill::Background);
        page.path([fit.point([x, y + HEADER]), fit.point([x + w, y + HEADER])], 0.5, false, Fill::None);
        page.text(fit.point([x + 6., y + HEADER / 2.]), 9. * k, 0., TextAlign::Start, &plug.designator)?;
        let description = &plug.item.description;
        page.text(fit.point([x + w - 6., y + HEADER / 2.]), 6. * k, 0., TextAlign::End, description)?;
        for (index, cavity) in plug.cavities.iter().enumerate() {
            let top = y + HEADER + ROW * index as f64;
            if index > 0 {
                page.path([fit.point([x, top]), fit.point([x + w, top])], 0.2, false, Fill::None);
            }
            let (name, label) = if card.left { (TextAlign::Start, TextAlign::End) } else { (TextAlign::End, TextAlign::Start) };
            let [near, far] = if card.left { [x + 6., x + w - 6.] } else { [x + w - 6., x + 6.] };
            page.text(fit.point([near, top + ROW / 2.]), 7. * k, 0., name, &cavity.name)?;
            page.text(fit.point([far, top + ROW / 2.]), 6. * k, 0., label, &cavity.label)?;
            // A cavity that holds several wires says how many.
            let held = harness.wires_on(plug.id, &cavity.name).count();
            if held > 1 {
                page.text(fit.point([x + w / 2., top + ROW / 2.]), 6. * k, 0., TextAlign::Middle, &format!("x{held}"))?;
            }
        }
        for (index, pill) in card.pills.iter().enumerate() {
            let top = y + HEADER + ROW * plug.cavities.len() as f64 + 3. + PILL * index as f64;
            page.text(fit.point([x + 6., top + PILL / 2.]), 6. * k, 0., TextAlign::Start, pill)?;
        }
    }
    for splice in &harness.splices {
        let Some(&at) = splices.get(&splice.id) else { continue };
        page.path(circle(fit.point(at), 4. * k), 0.6, true, Fill::Solid);
        page.text(fit.point([at[0], at[1] - 12.]), 7. * k, 0., TextAlign::Middle, &splice.designator)?;
    }
    for frame in &harness.frames {
        let members: Vec<&Card> = frame.members.iter().filter_map(|member| cards.get(member)).collect();
        let Some(first) = members.first() else { continue };
        let mut low = first.at;
        let mut high = [first.at[0] + first.size[0], first.at[1] + first.size[1]];
        for card in &members {
            low = [low[0].min(card.at[0]), low[1].min(card.at[1])];
            high = [high[0].max(card.at[0] + card.size[0]), high[1].max(card.at[1] + card.size[1])];
        }
        let [a, b] = [[low[0] - 10., low[1] - FRAME_BAR - 6.], [high[0] + 10., high[1] + 10.]];
        page.path(rect(fit.point(a), fit.point(b)), 0.6, true, Fill::None);
        page.text(fit.point([a[0] + 6., a[1] + FRAME_BAR / 2.]), 7. * k, 0., TextAlign::Start, &format!("{} {}", frame.designator, frame.name))?;
    }
    for note in &harness.notes {
        let at = [note.position[0] as f64 / 1000., note.position[1] as f64 / 1000.];
        let lines = note.text.lines().count().max(1) as f64;
        page.path(rect(fit.point(at), fit.point([at[0] + NOTE_WIDTH, at[1] + 12. + 11. * lines])), 0.4, true, Fill::None);
        page.text(fit.point([at[0] + 6., at[1] + 10.]), 7. * k, 0., TextAlign::Start, &note.text)?;
    }
    Ok(page)
}

/// A connection table: its columns with their widths in points, its rows and its title.
type Table = (Vec<(String, f64)>, Vec<Vec<String>>, String);

/// The connection tables, one per plug in designator order: a `X1 <description>` title, then
/// Cavity, Label, Wire, Gauge, Color, Contact, Seal and To, each column as wide as its widest cell.
fn connection_tables(harness: &Harness, libraries: &Catalog) -> Result<Vec<Table>, PdfError> {
    let header: Vec<String> = tables::COLUMNS[1..].iter().map(|&column| column.to_owned()).collect();
    let mut measure = Page::recorded(PAPER);
    let mut out = Vec::new();
    for plug in &harness.plugs {
        let rows = tables::plug_rows(harness, libraries, plug);
        let mut widths = Vec::with_capacity(header.len());
        for (index, column) in header.iter().enumerate() {
            let mut width = measure.text_width(TABLE_TEXT, column)?;
            for row in &rows {
                width = width.max(measure.text_width(TABLE_TEXT, &row[index])?);
            }
            widths.push((column.clone(), width + 8.));
        }
        out.push((widths, rows, format!("{} {}", plug.designator, plug.item.description)));
    }
    Ok(out)
}

/// The connection tables flowed down columns on as many sheets as they need, numbered from 2 of
/// `count`.
fn draw_tables(harness: &Harness, tables: &[Table], count: usize) -> Result<Vec<Page>, PdfError> {
    let mut pages = Vec::new();
    let mut current: Option<(Page, [[f64; 2]; 2])> = None;
    let mut cursor = [0., 0.];
    let mut column_width: f64 = 0.;
    for (widths, rows, title) in tables {
        let width: f64 = widths.iter().map(|(_, width)| width).sum();
        let height = TABLE_ROW * (rows.len() as f64 + 3.);
        loop {
            let Some((_, area)) = &current else {
                let made = sheet(harness, "Connection tables", pages.len() + 2, count)?;
                cursor = [made.1[0][0], made.1[1][1]];
                column_width = 0.;
                current = Some(made);
                continue;
            };
            let area = *area;
            if cursor[1] - height < area[0][1] && cursor[1] < area[1][1] {
                cursor = [cursor[0] + column_width + 20., area[1][1]];
                column_width = 0.;
            }
            if cursor[0] + width > area[1][0] && cursor[0] > area[0][0] {
                if let Some((page, _)) = current.take() {
                    pages.push(page);
                }
                continue;
            }
            break;
        }
        let Some((page, _)) = current.as_mut() else { continue };
        let mut y = cursor[1] - TABLE_ROW;
        page.text([cursor[0], y], 9., 0., TextAlign::Start, title)?;
        y -= TABLE_ROW * 1.2;
        let header: Vec<String> = widths.iter().map(|(column, _)| column.clone()).collect();
        for (index, row) in std::iter::once(&header).chain(rows.iter()).enumerate() {
            let mut x = cursor[0];
            for ((_, width), text) in widths.iter().zip(row) {
                page.text([x + 2., y], TABLE_TEXT, 0., TextAlign::Start, text)?;
                x += width;
            }
            let rule = y - TABLE_ROW / 2.;
            page.path([[cursor[0], rule], [x, rule]], if index == 0 { 0.8 } else { 0.2 }, false, Fill::None);
            y -= TABLE_ROW;
        }
        cursor[1] = y - TABLE_ROW;
        column_width = column_width.max(width);
    }
    pages.extend(current.map(|(page, _)| page));
    Ok(pages)
}

/// The Wiring sheet followed by the connection table sheets.
pub(crate) fn wiring_pages(harness: &Harness, libraries: &Catalog) -> Result<Vec<Page>, PdfError> {
    let tables = connection_tables(harness, libraries)?;
    // Lay the tables out once to count the sheets, then again with the right page numbers.
    let count = 1 + draw_tables(harness, &tables, 0)?.len();
    let mut pages = vec![wiring_page(harness, libraries, count)?];
    pages.extend(draw_tables(harness, &tables, count)?);
    Ok(pages)
}

/// The point at `distance` micrometres along a polyline of micrometre points, and the unit
/// direction of the piece it falls on.
fn along(points: &[[f64; 2]], distance: f64) -> ([f64; 2], [f64; 2]) {
    let mut left = distance.max(0.);
    for (index, pair) in points.windows(2).enumerate() {
        let [a, b] = [pair[0], pair[1]];
        let length = (b[0] - a[0]).hypot(b[1] - a[1]);
        if left <= length || index + 2 == points.len() {
            let unit = if length > 0. { [(b[0] - a[0]) / length, (b[1] - a[1]) / length] } else { [1., 0.] };
            let t = left.min(length);
            return ([a[0] + unit[0] * t, a[1] + unit[1] * t], unit);
        }
        left -= length;
    }
    (points.first().copied().unwrap_or([0., 0.]), [1., 0.])
}

/// The text angle along a sheet direction, turned so text never reads upside down.
fn reading_angle(unit: [f64; 2]) -> f64 {
    let angle = unit[1].atan2(unit[0]);
    if angle.abs() > std::f64::consts::FRAC_PI_2 { angle + std::f64::consts::PI } else { angle }
}

/// The Layout sheet: segments as bundles as wide as the workspace draws them (dashed when no wire
/// runs on them), coverings, clips, labels, plug boxes and node dots, each segment named with its
/// set length and, when drawn off scale, its drawn length.
pub(crate) fn layout_pages(harness: &Harness) -> Result<Vec<Page>, PdfError> {
    let (mut page, area) = sheet(harness, "Layout", 1, 1)?;
    let drawn = |segment: &super::super::model::Segment| -> Vec<[f64; 2]> {
        let position = |id: Uuid| harness.nodes.iter().find(|node| node.id == id).map_or([0., 0.], |node| node.position.map(|v| v as f64));
        std::iter::once(position(segment.from))
            .chain(segment.waypoints.iter().map(|point| point.map(|v| v as f64)))
            .chain(std::iter::once(position(segment.to)))
            .collect()
    };
    let points: Vec<[f64; 2]> = harness
        .nodes
        .iter()
        .map(|node| node.position.map(|v| v as f64))
        .chain(harness.segments.iter().flat_map(|segment| segment.waypoints.iter().map(|point| point.map(|v| v as f64))))
        .collect();
    let low = points.iter().fold([f64::MAX, f64::MAX], |low, p| [low[0].min(p[0]), low[1].min(p[1])]);
    let high = points.iter().fold([f64::MIN, f64::MIN], |high, p| [high[0].max(p[0]), high[1].max(p[1])]);
    let inner = [[area[0][0] + 60., area[0][1] + 40.], [area[1][0] - 60., area[1][1] - 40.]];
    let fit = if points.is_empty() { Fit::new([[0., 0.], [1., 1.]], inner, 1.) } else { Fit::new([low, high], inner, MM / 1000.) };
    for segment in &harness.segments {
        let line = drawn(segment);
        let sheet: Vec<[f64; 2]> = line.iter().map(|&point| fit.point(point)).collect();
        let bundle = segment_bundle_um(harness, segment.id);
        page.set_ink(BUNDLE);
        if bundle == 0 {
            for dash in dashes(&sheet, 6., 4.) {
                page.path(dash, 1.5, false, Fill::None);
            }
        } else {
            page.path(sheet.iter().copied(), f64::from(drawn_width_pt(bundle)), false, Fill::None);
        }
        page.set_ink(BLACK);
        let nominal = segment.length.nominal_um as f64;
        let total = drawn_um(harness, segment) as f64;
        let place = |um: Um| {
            let (at, unit) = along(&line, if nominal > 0. { um as f64 / nominal * total } else { 0. });
            let point = fit.point(at);
            let unit = [unit[0], -unit[1]];
            (point, unit, [-unit[1], unit[0]])
        };
        for covering in &segment.coverings {
            let half = f64::from(drawn_width_pt(bundle)) / 2. + 3.;
            let (start, _, normal) = place(covering.start_um);
            let (end, _, _) = place(covering.end_um);
            let side = |p: [f64; 2], s: f64| [p[0] + normal[0] * half * s, p[1] + normal[1] * half * s];
            page.path([side(start, 1.), side(end, 1.), side(end, -1.), side(start, -1.)], 0.6, true, Fill::None);
        }
        for clip in harness.clips.iter().filter(|clip| clip.segment == segment.id) {
            let (at, unit, normal) = place(clip.at_um);
            page.path([[at[0] - normal[0] * 8., at[1] - normal[1] * 8.], [at[0] + normal[0] * 8., at[1] + normal[1] * 8.]], 1., false, Fill::None);
            page.text([at[0] - normal[0] * 14., at[1] - normal[1] * 14.], 6., reading_angle(unit), TextAlign::Middle, &clip.designator)?;
        }
        for label in &harness.labels {
            if let LabelOn::Segment(on, at_um) = label.on
                && on == segment.id
            {
                let (at, unit, normal) = place(at_um);
                page.path([at, [at[0] - normal[0] * 14., at[1] - normal[1] * 14.]], 0.3, false, Fill::None);
                page.text([at[0] - normal[0] * 19., at[1] - normal[1] * 19.], 6., reading_angle(unit), TextAlign::Middle, &label.text)?;
            }
        }
        let (middle, unit, normal) = place(segment.length.nominal_um / 2);
        let normal = if normal[1] < 0. { [-normal[0], -normal[1]] } else { normal };
        let mut text = format!(
            "{}  {}",
            harness.segment_name(segment),
            super::formboard::length_text(segment.length.nominal_um, segment.length.plus_um, segment.length.minus_um)
        );
        if off_scale(harness, segment) {
            text.push_str(&format!(" (drawn {} mm, not to scale)", (total / 1000.).round()));
        }
        page.text([middle[0] + normal[0] * 10., middle[1] + normal[1] * 10.], 7., reading_angle(unit), TextAlign::Middle, &text)?;
    }
    for node in &harness.nodes {
        let at = fit.point(node.position.map(|v| v as f64));
        match node.at {
            Some(NodeAt::Plug(id)) => {
                let Some(plug) = harness.plugs.iter().find(|plug| plug.id == id) else { continue };
                page.path(rect([at[0] - 18., at[1] - 8.], [at[0] + 18., at[1] + 8.]), 0.8, true, Fill::Background);
                page.text(at, 8., 0., TextAlign::Middle, &plug.designator)?;
            }
            _ => {
                page.path(circle(at, 2.5), 0.5, true, Fill::Solid);
                page.text([at[0] + 5., at[1] - 7.], 6., 0., TextAlign::Start, &node.name)?;
            }
        }
    }
    Ok(vec![page])
}
