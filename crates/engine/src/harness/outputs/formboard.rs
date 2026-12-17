//! The formboard: the harness drawn at 1:1 so it can be laid on a nail board, tiled on A3
//! landscape pages. Segments lie straight at their nominal length, each in the direction its two
//! node positions give, so the drawing keeps the layout's shape but every length is true; wires
//! with a length but no route lie straight below it, one per row. Plugs, coverings, clips and
//! labels sit where they are on the harness. Every page has crop marks at its frame corners, join
//! marks on each edge that meets another page, a 100 mm scale bar and a title block.
use super::{
    super::model::{Harness, LabelOn, NodeAt, Um, natural},
    MM,
};
use crate::{
    library_graphics::Fill,
    schematic::TextAlign,
    schematic_pdf::{PdfError, pdf::Page},
};
use std::collections::{BTreeMap, VecDeque};
use uuid::Uuid;

/// A3 landscape, in points.
const PAPER: [f64; 2] = [1190.55, 841.89];
/// The paper margin and the title band under the frame, in millimetres.
const MARGIN_MM: f64 = 12.;
const TITLE_MM: f64 = 25.;
/// The drawing area of one page in millimetres: A3 less the margins and the title band.
pub(crate) const USABLE_MM: [f64; 2] = [420. - 2. * MARGIN_MM, 297. - 2. * MARGIN_MM - TITLE_MM];
/// Line widths in points. The scale bar and the join marks use their own widths only, so a
/// reader (or a test) can find them in the content stream.
pub(crate) const BAR_WIDTH: f64 = 1.41;
pub(crate) const JOIN_WIDTH: f64 = 0.71;
const BUNDLE_WIDTH: f64 = 2.;
const WIRE_WIDTH: f64 = 1.;
const THIN: f64 = 0.3;
const OUTLINE: f64 = 0.6;
/// Text heights in points.
const TEXT: f64 = 8.;
const SMALL: f64 = 6.5;
/// Room left around the drawing, in millimetres.
const PAD_MM: f64 = 10.;
/// A plug outline, in millimetres.
const PLUG_MM: [f64; 2] = [24., 12.];
/// The gap between unconnected parts of the drawing and between unrouted wire rows, in millimetres.
const GAP_MM: f64 = 40.;
/// The most pages one formboard has; a larger one is refused as too large.
const MAX_PAGES: usize = 2000;

/// A drawn polyline in drawing millimetres (y up), its width in points and whether it is closed.
struct Line {
    points: Vec<[f64; 2]>,
    width: f64,
    closed: bool,
    fill: Fill,
}

/// A text in drawing millimetres, its height in points, its angle and its alignment.
struct Text {
    at: [f64; 2],
    height: f64,
    angle: f64,
    align: TextAlign,
    text: String,
}

/// The whole drawing at 1:1, in millimetres.
#[derive(Default)]
struct Drawing {
    lines: Vec<Line>,
    texts: Vec<Text>,
}

impl Drawing {
    fn line(&mut self, points: Vec<[f64; 2]>, width: f64) {
        self.lines.push(Line { points, width, closed: false, fill: Fill::None });
    }

    fn outline(&mut self, points: Vec<[f64; 2]>, fill: Fill) {
        self.lines.push(Line { points, width: OUTLINE, closed: true, fill });
    }

    fn text(&mut self, at: [f64; 2], height: f64, angle: f64, align: TextAlign, text: String) {
        if !text.is_empty() {
            self.texts.push(Text { at, height, angle, align, text });
        }
    }

    /// The lower-left and upper-right corners around every line point and text anchor.
    fn bounds(&self) -> Option<[[f64; 2]; 2]> {
        let points = self.lines.iter().flat_map(|line| line.points.iter().copied()).chain(self.texts.iter().map(|text| text.at));
        points.fold(None, |bounds, [x, y]| match bounds {
            None => Some([[x, y], [x, y]]),
            Some([low, high]) => Some([[low[0].min(x), low[1].min(y)], [high[0].max(x), high[1].max(y)]]),
        })
    }
}

/// A length in micrometres as millimetres.
fn mm(um: Um) -> f64 {
    um as f64 / 1000.
}

/// `1200 mm`, with ` +a/-b` when the length has a tolerance.
fn length_text(nominal: Um, plus: Um, minus: Um) -> String {
    let number = |um: Um| {
        let text = format!("{:.1}", mm(um));
        text.trim_end_matches(".0").to_owned()
    };
    if plus == 0 && minus == 0 { format!("{} mm", number(nominal)) } else { format!("{} mm +{}/-{}", number(nominal), number(plus), number(minus)) }
}

/// The point `distance` millimetres from `a` toward `b`, and the unit direction.
fn along(a: [f64; 2], b: [f64; 2], distance: f64) -> ([f64; 2], [f64; 2]) {
    let [dx, dy] = [b[0] - a[0], b[1] - a[1]];
    let length = dx.hypot(dy);
    let unit = if length > 0. { [dx / length, dy / length] } else { [1., 0.] };
    ([a[0] + unit[0] * distance, a[1] + unit[1] * distance], unit)
}

/// The text angle along `unit`, turned so text never reads upside down.
fn reading_angle(unit: [f64; 2]) -> f64 {
    let angle = unit[1].atan2(unit[0]);
    if angle > std::f64::consts::FRAC_PI_2 || angle < -std::f64::consts::FRAC_PI_2 { angle + std::f64::consts::PI } else { angle }
}

/// Drawing positions of every node on a segment: each tree starts at its first node, and each
/// segment runs at its nominal length in the direction of its node positions (layout y down,
/// drawing y up). Trees are stacked downward with a gap.
fn positions(harness: &Harness) -> BTreeMap<Uuid, [f64; 2]> {
    let mut placed: BTreeMap<Uuid, [f64; 2]> = BTreeMap::new();
    let mut floor = 0.;
    for start in &harness.nodes {
        if placed.contains_key(&start.id) || !harness.segments.iter().any(|segment| segment.from == start.id || segment.to == start.id) {
            continue;
        }
        let mut tree = BTreeMap::from([(start.id, [0., 0.])]);
        let mut queue = VecDeque::from([start.id]);
        while let Some(id) = queue.pop_front() {
            let here = tree.get(&id).copied().unwrap_or_default();
            for segment in harness.segments.iter().filter(|segment| segment.from == id || segment.to == id) {
                let other = if segment.from == id { segment.to } else { segment.from };
                if tree.contains_key(&other) {
                    continue;
                }
                let node =
                    |id: Uuid| harness.nodes.iter().find(|node| node.id == id).map_or([0., 0.], |node| [mm(node.position[0]), -mm(node.position[1])]);
                let (_, unit) = along(node(id), node(other), 1.);
                let length = mm(segment.length.nominal_um);
                tree.insert(other, [here[0] + unit[0] * length, here[1] + unit[1] * length]);
                queue.push_back(other);
            }
        }
        let top = tree.values().map(|point| point[1]).fold(f64::MIN, f64::max);
        let bottom = tree.values().map(|point| point[1]).fold(f64::MAX, f64::min);
        let shift = if placed.is_empty() { 0. } else { floor - GAP_MM - top };
        floor = bottom + shift;
        placed.extend(tree.into_iter().map(|(id, [x, y])| (id, [x, y + shift])));
    }
    placed
}

/// A plug outline centred on `at` with its designator and description.
fn plug(drawing: &mut Drawing, harness: &Harness, id: Uuid, at: [f64; 2]) {
    let Some(plug) = harness.plugs.iter().find(|plug| plug.id == id) else { return };
    let [w, h] = [PLUG_MM[0] / 2., PLUG_MM[1] / 2.];
    drawing.outline(vec![[at[0] - w, at[1] - h], [at[0] + w, at[1] - h], [at[0] + w, at[1] + h], [at[0] - w, at[1] + h]], Fill::Background);
    drawing.text([at[0], at[1] + 2.], TEXT, 0., TextAlign::Middle, plug.designator.clone());
    drawing.text([at[0], at[1] - 3.], SMALL, 0., TextAlign::Middle, plug.item.description.clone());
    for (row, label) in harness.labels.iter().filter(|label| label.on == LabelOn::Plug(id)).enumerate() {
        drawing.text([at[0], at[1] - h - 4. - 4. * row as f64], SMALL, 0., TextAlign::Middle, format!("{}: {}", label.designator, label.text));
    }
}

/// Lay out the whole formboard in millimetres.
fn drawing(harness: &Harness) -> Drawing {
    let mut drawing = Drawing::default();
    let at = positions(harness);
    for segment in &harness.segments {
        let (Some(&a), Some(&b)) = (at.get(&segment.from), at.get(&segment.to)) else { continue };
        drawing.line(vec![a, b], BUNDLE_WIDTH);
        let (middle, unit) = along(a, b, mm(segment.length.nominal_um) / 2.);
        let normal = [-unit[1], unit[0]];
        let angle = reading_angle(unit);
        let name = harness.segment_name(segment);
        let length = length_text(segment.length.nominal_um, segment.length.plus_um, segment.length.minus_um);
        drawing.text([middle[0] + normal[0] * 5., middle[1] + normal[1] * 5.], TEXT, angle, TextAlign::Middle, format!("{name}  {length}"));
        for covering in &segment.coverings {
            let half = (mm(covering.inner_d_um) / 2.).max(2.);
            let (start, _) = along(a, b, mm(covering.start_um));
            let (end, _) = along(a, b, mm(covering.end_um));
            let offset = |p: [f64; 2], side: f64| [p[0] + normal[0] * half * side, p[1] + normal[1] * half * side];
            drawing.outline(vec![offset(start, 1.), offset(end, 1.), offset(end, -1.), offset(start, -1.)], Fill::None);
            let (centre, _) = along(a, b, mm(covering.start_um + covering.end_um) / 2.);
            let text = format!("{} {}", covering.item.description, length_text(covering.end_um - covering.start_um, 0, 0));
            drawing.text([centre[0] - normal[0] * (half + 4.), centre[1] - normal[1] * (half + 4.)], SMALL, angle, TextAlign::Middle, text);
        }
        for clip in harness.clips.iter().filter(|clip| clip.segment == segment.id) {
            let (point, _) = along(a, b, mm(clip.at_um));
            drawing
                .line(vec![[point[0] - normal[0] * 5., point[1] - normal[1] * 5.], [point[0] + normal[0] * 5., point[1] + normal[1] * 5.]], OUTLINE);
            drawing.text([point[0] - normal[0] * 9., point[1] - normal[1] * 9.], SMALL, angle, TextAlign::Middle, clip.designator.clone());
        }
        for label in &harness.labels {
            if let LabelOn::Segment(on, at_um) = label.on
                && on == segment.id
            {
                let (point, _) = along(a, b, mm(at_um));
                drawing.line(vec![point, [point[0] + normal[0] * 8., point[1] + normal[1] * 8.]], THIN);
                drawing.text(
                    [point[0] + normal[0] * 11., point[1] + normal[1] * 11.],
                    SMALL,
                    angle,
                    TextAlign::Middle,
                    format!("{}: {}", label.designator, label.text),
                );
            }
        }
    }
    for node in &harness.nodes {
        let Some(&[x, y]) = at.get(&node.id) else { continue };
        match node.at {
            Some(NodeAt::Plug(id)) => plug(&mut drawing, harness, id, [x, y]),
            _ => {
                let dot: Vec<[f64; 2]> = (0..8)
                    .map(|step| f64::from(step) * std::f64::consts::FRAC_PI_4)
                    .map(|turn| [x + 1.5 * turn.cos(), y + 1.5 * turn.sin()])
                    .collect();
                drawing.outline(dot, Fill::Solid);
                drawing.text([x + 3., y - 4.], SMALL, 0., TextAlign::Start, node.name.clone());
            }
        }
    }
    // Wires with a length but no route lie straight below the topology, one per row.
    let mut wires: Vec<_> = harness.wires.iter().filter(|wire| wire.path.is_empty() && wire.length.is_some()).collect();
    wires.sort_by(|a, b| natural(&a.designator, &b.designator));
    let mut y = drawing.bounds().map_or(0., |[low, _]| low[1] - GAP_MM);
    for wire in wires {
        let Some(length) = wire.length else { continue };
        let end = mm(length.nominal_um);
        drawing.line(vec![[0., y], [end, y]], WIRE_WIDTH);
        for (x, align, side) in [(-2., TextAlign::End, &wire.from), (end + 2., TextAlign::Start, &wire.to)] {
            drawing.text([x, y], TEXT, 0., align, harness.end_text(side));
        }
        let text = format!("{} {} {} {}", wire.designator, wire.gauge, wire.color, length_text(length.nominal_um, length.plus_um, length.minus_um));
        drawing.text([end / 2., y + 4.], TEXT, 0., TextAlign::Middle, text);
        let labels: Vec<String> = harness
            .labels
            .iter()
            .filter(|label| label.on == LabelOn::Wire(wire.id))
            .map(|label| format!("{}: {}", label.designator, label.text))
            .collect();
        drawing.text([end / 2., y - 4.], SMALL, 0., TextAlign::Middle, labels.join("  "));
        y -= GAP_MM;
    }
    drawing
}

/// The title block line: harness name, revision and `released <date>` or `draft`.
pub(crate) fn title(harness: &Harness) -> String {
    let status = match harness.releases.iter().find(|release| release.revision == harness.revision) {
        Some(release) if !release.date.is_empty() => format!("released {}", release.date),
        Some(_) => "released".to_owned(),
        None => "draft".to_owned(),
    };
    format!("{} - formboard 1:1 - Rev {} - {status}", harness.name, harness.revision)
}

/// The formboard pages, row by row from the top left. Each page shows one frame-sized tile of the
/// drawing at 1:1. More than [`MAX_PAGES`] tiles is refused as too large.
pub(crate) fn pages(harness: &Harness) -> Result<Vec<Page>, PdfError> {
    let drawing = drawing(harness);
    let [low, high] = drawing.bounds().unwrap_or([[0., 0.], [0., 0.]]);
    let [low, high] = [[low[0] - PAD_MM, low[1] - PAD_MM], [high[0] + PAD_MM, high[1] + PAD_MM]];
    let [columns, rows] = [0, 1].map(|axis| (((high[axis] - low[axis]) / USABLE_MM[axis]).ceil() as usize).max(1));
    if columns.saturating_mul(rows) > MAX_PAGES {
        return Err(PdfError::DocumentTooLarge);
    }
    let margin = MARGIN_MM * MM;
    let frame = [[margin, margin + TITLE_MM * MM], [margin + USABLE_MM[0] * MM, margin + (TITLE_MM + USABLE_MM[1]) * MM]];
    let title = title(harness);
    let count = columns * rows;
    let mut pages = Vec::with_capacity(count);
    for row in 0..rows {
        for column in 0..columns {
            let number = row * columns + column + 1;
            let origin = [low[0] + column as f64 * USABLE_MM[0], high[1] - (row + 1) as f64 * USABLE_MM[1]];
            let place = |[x, y]: [f64; 2]| [frame[0][0] + (x - origin[0]) * MM, frame[0][1] + (y - origin[1]) * MM];
            let mut page = Page::new(PAPER);
            page.clip_rect(frame[0], frame[1]);
            for line in &drawing.lines {
                page.path(line.points.iter().map(|&point| place(point)), line.width, line.closed, line.fill);
            }
            for text in &drawing.texts {
                page.text(place(text.at), text.height, text.angle, text.align, &text.text)?;
            }
            page.restore();
            frame_marks(&mut page, frame, [row, column], [rows, columns])?;
            title_block(&mut page, &title, number, count)?;
            pages.push(page);
        }
    }
    Ok(pages)
}

/// Crop marks at the four frame corners and, on each edge that meets another page, join ticks
/// and the number of the page that continues there.
fn frame_marks(page: &mut Page, [a, b]: [[f64; 2]; 2], [row, column]: [usize; 2], [rows, columns]: [usize; 2]) -> Result<(), PdfError> {
    let arm = 6. * MM;
    for (x, y, sx, sy) in [(a[0], a[1], -1., -1.), (b[0], a[1], 1., -1.), (b[0], b[1], 1., 1.), (a[0], b[1], -1., 1.)] {
        page.path([[x + sx * arm, y], [x + sx * 1.5, y]], THIN, false, Fill::None);
        page.path([[x, y + sy * arm], [x, y + sy * 1.5]], THIN, false, Fill::None);
    }
    let neighbour = |r: usize, c: usize| r * columns + c + 1;
    let edges = [
        (column + 1 < columns).then(|| ([b[0], a[1]], [b[0], b[1]], [1., 0.], neighbour(row, column + 1))),
        (column > 0).then(|| ([a[0], a[1]], [a[0], b[1]], [-1., 0.], neighbour(row, column - 1))),
        (row > 0).then(|| ([a[0], b[1]], [b[0], b[1]], [0., 1.], neighbour(row - 1, column))),
        (row + 1 < rows).then(|| ([a[0], a[1]], [b[0], a[1]], [0., -1.], neighbour(row + 1, column))),
    ];
    for (start, end, out, other) in edges.into_iter().flatten() {
        for step in 1..10 {
            let t = f64::from(step) / 10.;
            let point = [start[0] + (end[0] - start[0]) * t, start[1] + (end[1] - start[1]) * t];
            page.path(
                [[point[0] - out[0] * 3. * MM, point[1] - out[1] * 3. * MM], [point[0] + out[0] * 3. * MM, point[1] + out[1] * 3. * MM]],
                JOIN_WIDTH,
                false,
                Fill::None,
            );
        }
        let middle = [(start[0] + end[0]) / 2. + out[0] * 6. * MM, (start[1] + end[1]) / 2. + out[1] * 6. * MM];
        let angle = if out[0] == 0. { 0. } else { std::f64::consts::FRAC_PI_2 };
        page.text(middle, SMALL, angle, TextAlign::Middle, &format!("join page {other}"))?;
    }
    Ok(())
}

/// The title band under the frame: the 100 mm scale bar with its ticks, the print note, the
/// title line and the page number.
fn title_block(page: &mut Page, title: &str, number: usize, count: usize) -> Result<(), PdfError> {
    let margin = MARGIN_MM * MM;
    let y = margin + 9. * MM;
    page.path([[margin, y], [margin + 100. * MM, y]], BAR_WIDTH, false, Fill::None);
    for tick in 0..=10 {
        let x = margin + f64::from(tick) * 10. * MM;
        let rise = if tick % 5 == 0 { 3. } else { 1.5 } * MM;
        page.path([[x, y - rise], [x, y + rise]], THIN, false, Fill::None);
    }
    page.text([margin, y - 6. * MM], SMALL, 0., TextAlign::Start, "100 mm - print at 100 % (actual size); this bar must measure 100 mm")?;
    let right = PAPER[0] - margin;
    page.text([right, margin + 16. * MM], 11., 0., TextAlign::End, title)?;
    page.text([right, margin + 8. * MM], TEXT, 0., TextAlign::End, &format!("page {number} of {count} - A3 landscape - scale 1:1"))?;
    Ok(())
}
