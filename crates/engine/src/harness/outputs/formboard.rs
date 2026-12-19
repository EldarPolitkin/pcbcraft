//! The formboard: the harness drawn at 1:1 so it can be laid on a nail board, on A3 landscape
//! panels. Segments lie straight at their nominal length, each in the direction its two node
//! positions give, so the drawing keeps the layout's shape but every length is true; wires with a
//! length but no route lie straight below it, one per row. Plugs sit beyond a cutline at each
//! plug end; coverings, clips and labels sit where they are on the harness, and each segment names
//! its minimum bend radius. The drawing is turned and shifted on the panel grid so the fewest
//! panels hold it, and only panels with harness content print, each named by its row letter and
//! column number. Every page has crop marks, join marks toward the panels that continue it, a key
//! map, a 100 mm scale bar and a title block.
use super::{
    super::{
        check::{fields, length},
        geometry::segment_bundle_um,
        library::BEND_RADIUS_MIN,
        model::{Harness, LabelOn, NodeAt, Segment, Um, natural},
    },
    MM,
};
use crate::{
    library::sources::Catalog,
    library_graphics::Fill,
    schematic::TextAlign,
    schematic_pdf::{PdfError, pdf::Page},
    sheets::template::row_letter,
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use uuid::Uuid;

/// A3 landscape, in points.
const PAPER: [f64; 2] = [1190.55, 841.89];
/// The paper margin and the title band under the frame, in millimetres.
const MARGIN_MM: f64 = 8.;
const TITLE_MM: f64 = 20.;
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
/// How far apart the drawing is sampled to find the panels it touches, in millimetres.
const SAMPLE_MM: f64 = 2.;
/// The turns tried, in degrees, and the grid shifts tried along each axis, in quarter panels.
const TURN_STEP: usize = 5;
const SHIFTS: usize = 4;
/// The length of a cutline across a plug end and the room between it and the plug, in millimetres.
const CUT_MM: f64 = 30.;
const CUT_GAP_MM: f64 = 6.;
/// The tightest bend of a bare bundle, in bundle diameters.
const BARE_BEND: Um = 10;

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

/// One geometry row of the formboard data: its kind, name, two points in drawing millimetres,
/// a length and a bend radius in millimetres where they apply, and a note.
struct Record {
    kind: &'static str,
    name: String,
    points: [[f64; 2]; 2],
    length: Option<f64>,
    radius: Option<f64>,
    note: String,
}

/// The whole drawing at 1:1, in millimetres.
#[derive(Default)]
struct Drawing {
    lines: Vec<Line>,
    texts: Vec<Text>,
    records: Vec<Record>,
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

    fn record(&mut self, kind: &'static str, name: String, points: [[f64; 2]; 2], length: Option<f64>, radius: Option<f64>, note: String) {
        self.records.push(Record { kind, name, points, length, radius, note });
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
pub(super) fn length_text(nominal: Um, plus: Um, minus: Um) -> String {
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

/// The tightest bend `segment` takes, in micrometres: the largest of its coverings' part bend
/// radius and ten bare bundle diameters.
fn bend_radius(harness: &Harness, libraries: &Catalog, segment: &Segment) -> Um {
    let parts = segment
        .coverings
        .iter()
        .filter_map(|covering| covering.item.part.as_ref())
        .filter_map(|part| fields(libraries, part))
        .filter_map(|fields| length(&fields, BEND_RADIUS_MIN));
    parts.fold(segment_bundle_um(harness, segment.id).saturating_mul(BARE_BEND), Um::max)
}

/// A dashed straight line from `a` to `b`: 4 mm dashes with 2 mm gaps.
fn dashed(drawing: &mut Drawing, a: [f64; 2], b: [f64; 2], width: f64) {
    let length = (b[0] - a[0]).hypot(b[1] - a[1]);
    let mut at = 0.;
    while at < length {
        let (start, _) = along(a, b, at);
        let (end, _) = along(a, b, (at + 4.).min(length));
        drawing.line(vec![start, end], width);
        at += 6.;
    }
}

/// A plug at `at`: on a plug end (one segment), a dashed cutline across the end with `CUT X1`
/// and the plug outline beyond it, away from the bundle; elsewhere the outline centred on `at`.
/// Each outline holds the designator and description, with the plug's labels under it.
fn plug(drawing: &mut Drawing, harness: &Harness, id: Uuid, at: [f64; 2], outward: Option<[f64; 2]>) {
    let Some(plug) = harness.plugs.iter().find(|plug| plug.id == id) else { return };
    let [w, h] = [PLUG_MM[0] / 2., PLUG_MM[1] / 2.];
    let centre = match outward {
        Some(unit) => {
            let normal = [-unit[1], unit[0]];
            let half = CUT_MM / 2.;
            let [a, b] = [[at[0] - normal[0] * half, at[1] - normal[1] * half], [at[0] + normal[0] * half, at[1] + normal[1] * half]];
            dashed(drawing, a, b, OUTLINE);
            let cut = format!("CUT {}", plug.designator);
            drawing.text([b[0] + normal[0] * 3., b[1] + normal[1] * 3.], SMALL, reading_angle(normal), TextAlign::Middle, cut.clone());
            drawing.record("cutline", plug.designator.clone(), [a, b], None, None, cut);
            let reach = CUT_GAP_MM + (w * unit[0].abs() + h * unit[1].abs());
            [at[0] + unit[0] * reach, at[1] + unit[1] * reach]
        }
        None => at,
    };
    let [x, y] = centre;
    drawing.outline(vec![[x - w, y - h], [x + w, y - h], [x + w, y + h], [x - w, y + h]], Fill::Background);
    drawing.text([x, y + 2.], TEXT, 0., TextAlign::Middle, plug.designator.clone());
    drawing.text([x, y - 3.], SMALL, 0., TextAlign::Middle, plug.item.description.clone());
    drawing.record("plug", plug.designator.clone(), [centre, centre], None, None, plug.item.description.clone());
    for (row, label) in harness.labels.iter().filter(|label| label.on == LabelOn::Plug(id)).enumerate() {
        drawing.text([x, y - h - 4. - 4. * row as f64], SMALL, 0., TextAlign::Middle, format!("{}: {}", label.designator, label.text));
    }
}

/// Lay out the whole formboard in millimetres.
fn drawing(harness: &Harness, libraries: &Catalog) -> Drawing {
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
        let radius = mm(bend_radius(harness, libraries, segment)).round();
        drawing.text(
            [middle[0] + normal[0] * 5., middle[1] + normal[1] * 5.],
            TEXT,
            angle,
            TextAlign::Middle,
            format!("{name}  {length}  R min {radius} mm"),
        );
        drawing.record("segment", name, [a, b], Some(mm(segment.length.nominal_um)), Some(radius), length);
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
            drawing.record("clip", clip.designator.clone(), [point, point], None, None, clip.item.description.clone());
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
                drawing.record("label", label.designator.clone(), [point, point], None, None, label.text.clone());
            }
        }
    }
    for node in &harness.nodes {
        let Some(&[x, y]) = at.get(&node.id) else { continue };
        drawing.record("node", node.name.clone(), [[x, y], [x, y]], None, None, String::new());
        match node.at {
            Some(NodeAt::Plug(id)) => {
                let mut ends = harness.segments.iter().filter(|segment| segment.from == node.id || segment.to == node.id);
                let outward = match (ends.next(), ends.next()) {
                    (Some(segment), None) => {
                        let other = if segment.from == node.id { segment.to } else { segment.from };
                        at.get(&other).map(|&from| along(from, [x, y], 1.).1)
                    }
                    _ => None,
                };
                plug(&mut drawing, harness, id, [x, y], outward);
            }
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

/// The estimated width of a text in millimetres.
fn text_mm(text: &Text) -> f64 {
    text.text.lines().map(|line| line.chars().count()).max().unwrap_or(0) as f64 * text.height * 0.6 / MM
}

/// The two ends of a text's baseline in millimetres, from its anchor, angle and alignment.
fn text_span(text: &Text) -> [[f64; 2]; 2] {
    let width = text_mm(text);
    let (sin, cos) = text.angle.sin_cos();
    let start = match text.align {
        TextAlign::Start => 0.,
        TextAlign::Middle => -width / 2.,
        TextAlign::End => -width,
    };
    let at = |t: f64| [text.at[0] + cos * t, text.at[1] + sin * t];
    [at(start), at(start + width)]
}

/// Points every [`SAMPLE_MM`] along every line and text of the drawing.
fn samples(drawing: &Drawing) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    let mut walk = |a: [f64; 2], b: [f64; 2]| {
        let steps = ((b[0] - a[0]).hypot(b[1] - a[1]) / SAMPLE_MM).ceil().max(1.) as usize;
        out.extend((0..=steps).map(|step| {
            let t = step as f64 / steps as f64;
            [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
        }));
    };
    for line in &drawing.lines {
        for pair in line.points.windows(2) {
            walk(pair[0], pair[1]);
        }
        if line.closed && line.points.len() > 2 {
            walk(line.points[line.points.len() - 1], line.points[0]);
        }
    }
    for text in &drawing.texts {
        let [a, b] = text_span(text);
        walk(a, b);
    }
    out
}

/// `point` turned by `angle` radians about the origin.
fn turn([x, y]: [f64; 2], (sin, cos): (f64, f64)) -> [f64; 2] {
    [x * cos - y * sin, x * sin + y * cos]
}

/// The drawing on its panel grid: turned by `turn` degrees, with panel (0, 0) whose lower-left
/// corner is `origin`; the printed panels as (row from the top, column from the left) in reading
/// order, with the grid's top row and left column at index 0.
struct Board {
    drawing: Drawing,
    turn: usize,
    origin: [f64; 2],
    rows: usize,
    columns: usize,
    panels: Vec<[usize; 2]>,
}

impl Board {
    /// The lower-left corner of panel `[row, column]` in drawing millimetres.
    fn corner(&self, [row, column]: [usize; 2]) -> [f64; 2] {
        [self.origin[0] + column as f64 * USABLE_MM[0], self.origin[1] + (self.rows - 1 - row) as f64 * USABLE_MM[1]]
    }

    /// The panel name: row letter and column number, such as `B3`.
    fn name(&self, [row, column]: [usize; 2]) -> String {
        format!("{}{}", row_letter(row), column + 1)
    }
}

/// One try of the panel grid: the turn in degrees, the grid origin and the panels the drawing falls in.
type Grid = (usize, [f64; 2], BTreeSet<[i64; 2]>);

/// Lay the formboard on the fewest panels: try each turn and each grid shift, count the panels the
/// drawing's samples fall in, keep the first with the fewest, and turn the drawing to match.
fn board(harness: &Harness, libraries: &Catalog) -> Result<Board, PdfError> {
    let mut drawing = drawing(harness, libraries);
    let points = samples(&drawing);
    let mut best: Option<Grid> = None;
    for turn_deg in (0..180).step_by(TURN_STEP) {
        let angle = (turn_deg as f64).to_radians().sin_cos();
        let turned: Vec<[f64; 2]> = points.iter().map(|&point| self::turn(point, angle)).collect();
        let low = turned.iter().fold([f64::MAX, f64::MAX], |low, p| [low[0].min(p[0]), low[1].min(p[1])]);
        let low = if turned.is_empty() { [0., 0.] } else { [low[0] - PAD_MM, low[1] - PAD_MM] };
        for shift in 0..SHIFTS * SHIFTS {
            let origin =
                [low[0] - (shift % SHIFTS) as f64 * USABLE_MM[0] / SHIFTS as f64, low[1] - (shift / SHIFTS) as f64 * USABLE_MM[1] / SHIFTS as f64];
            let tiles: BTreeSet<[i64; 2]> =
                turned.iter().map(|p| [0, 1].map(|axis| ((p[axis] - origin[axis]) / USABLE_MM[axis]).floor() as i64)).collect();
            if best.as_ref().is_none_or(|(_, _, kept)| tiles.len().max(1) < kept.len().max(1)) {
                best = Some((turn_deg, origin, tiles));
            }
        }
    }
    let (turn_deg, origin, mut tiles) = best.unwrap_or((0, [0., 0.], BTreeSet::new()));
    if tiles.is_empty() {
        tiles.insert([0, 0]);
    }
    if tiles.len() > MAX_PAGES {
        return Err(PdfError::DocumentTooLarge);
    }
    let angle = (turn_deg as f64).to_radians().sin_cos();
    for line in &mut drawing.lines {
        line.points.iter_mut().for_each(|point| *point = turn(*point, angle));
    }
    for text in &mut drawing.texts {
        text.at = turn(text.at, angle);
        text.angle += (turn_deg as f64).to_radians();
        if text.angle > std::f64::consts::FRAC_PI_2 + 1e-9 {
            text.angle -= std::f64::consts::PI;
            text.align = match text.align {
                TextAlign::Start => TextAlign::End,
                TextAlign::End => TextAlign::Start,
                TextAlign::Middle => TextAlign::Middle,
            };
        }
    }
    for record in &mut drawing.records {
        record.points = record.points.map(|point| turn(point, angle));
    }
    let [min_x, max_x] = [tiles.iter().map(|t| t[0]).min().unwrap_or(0), tiles.iter().map(|t| t[0]).max().unwrap_or(0)];
    let [min_y, max_y] = [tiles.iter().map(|t| t[1]).min().unwrap_or(0), tiles.iter().map(|t| t[1]).max().unwrap_or(0)];
    let [columns, rows] = [(max_x - min_x + 1) as usize, (max_y - min_y + 1) as usize];
    let mut panels: Vec<[usize; 2]> = tiles.iter().map(|t| [(max_y - t[1]) as usize, (t[0] - min_x) as usize]).collect();
    panels.sort();
    let origin = [origin[0] + min_x as f64 * USABLE_MM[0], origin[1] + min_y as f64 * USABLE_MM[1]];
    Ok(Board { drawing, turn: turn_deg, origin, rows, columns, panels })
}

/// Whether the box `low..high` meets the panel whose lower-left corner is `corner`, with a margin.
fn meets(low: [f64; 2], high: [f64; 2], corner: [f64; 2]) -> bool {
    let margin = 10.;
    low[0] <= corner[0] + USABLE_MM[0] + margin
        && high[0] >= corner[0] - margin
        && low[1] <= corner[1] + USABLE_MM[1] + margin
        && high[1] >= corner[1] - margin
}

/// The formboard pages, one per panel that holds harness content, in reading order. Each page
/// shows its panel of the drawing at 1:1, with only the lines and texts that reach it. More than
/// [`MAX_PAGES`] panels is refused as too large.
pub(crate) fn pages(harness: &Harness, libraries: &Catalog) -> Result<Vec<Page>, PdfError> {
    let board = board(harness, libraries)?;
    let margin = MARGIN_MM * MM;
    let frame = [[margin, margin + TITLE_MM * MM], [margin + USABLE_MM[0] * MM, margin + (TITLE_MM + USABLE_MM[1]) * MM]];
    let title = title(harness);
    let digest = harness.releases.iter().find(|release| release.revision == harness.revision).map(|release| format!("SHA-256 {}", release.digest));
    let count = board.panels.len();
    let printed: BTreeSet<[usize; 2]> = board.panels.iter().copied().collect();
    let mut pages = Vec::with_capacity(count);
    for (index, &panel) in board.panels.iter().enumerate() {
        let corner = board.corner(panel);
        let place = |[x, y]: [f64; 2]| [frame[0][0] + (x - corner[0]) * MM, frame[0][1] + (y - corner[1]) * MM];
        let mut page = Page::recorded(PAPER);
        page.clip_rect(frame[0], frame[1]);
        for line in &board.drawing.lines {
            let low = line.points.iter().fold([f64::MAX, f64::MAX], |low, p| [low[0].min(p[0]), low[1].min(p[1])]);
            let high = line.points.iter().fold([f64::MIN, f64::MIN], |high, p| [high[0].max(p[0]), high[1].max(p[1])]);
            if meets(low, high, corner) {
                page.path(line.points.iter().map(|&point| place(point)), line.width, line.closed, line.fill);
            }
        }
        for text in &board.drawing.texts {
            let [a, b] = text_span(text);
            let reach = text.height / MM;
            let (low, high) = ([a[0].min(b[0]) - reach, a[1].min(b[1]) - reach], [a[0].max(b[0]) + reach, a[1].max(b[1]) + reach]);
            if meets(low, high, corner) {
                page.text(place(text.at), text.height, text.angle, text.align, &text.text)?;
            }
        }
        page.restore();
        frame_marks(&mut page, frame, &board, panel, &printed)?;
        key_map(&mut page, &board, panel);
        let line = format!("page {} of {count} - panel {} - A3 landscape - scale 1:1", index + 1, board.name(panel));
        title_block(&mut page, &title, &line, digest.as_deref())?;
        pages.push(page);
    }
    Ok(pages)
}

/// Crop marks at the four frame corners and, on each edge that meets another printed panel, join
/// ticks and that panel's name.
fn frame_marks(
    page: &mut Page,
    [a, b]: [[f64; 2]; 2],
    board: &Board,
    [row, column]: [usize; 2],
    printed: &BTreeSet<[usize; 2]>,
) -> Result<(), PdfError> {
    let arm = 6. * MM;
    for (x, y, sx, sy) in [(a[0], a[1], -1., -1.), (b[0], a[1], 1., -1.), (b[0], b[1], 1., 1.), (a[0], b[1], -1., 1.)] {
        page.path([[x + sx * arm, y], [x + sx * 1.5, y]], THIN, false, Fill::None);
        page.path([[x, y + sy * arm], [x, y + sy * 1.5]], THIN, false, Fill::None);
    }
    let edges = [
        ([row, column + 1], [b[0], a[1]], [b[0], b[1]], [1., 0.]),
        ([row, column.wrapping_sub(1)], [a[0], a[1]], [a[0], b[1]], [-1., 0.]),
        ([row.wrapping_sub(1), column], [a[0], b[1]], [b[0], b[1]], [0., 1.]),
        ([row + 1, column], [a[0], a[1]], [b[0], a[1]], [0., -1.]),
    ];
    for (other, start, end, out) in edges.into_iter().filter(|(other, ..)| printed.contains(other)) {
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
        page.text(middle, SMALL, angle, TextAlign::Middle, &format!("join {}", board.name(other)))?;
    }
    Ok(())
}

/// The key map in the title band: the panel grid with a box per printed panel, this one filled.
fn key_map(page: &mut Page, board: &Board, here: [usize; 2]) {
    let margin = MARGIN_MM * MM;
    let room = [70. * MM, 16. * MM];
    let cell = (room[0] / board.columns as f64).min(room[1] / board.rows as f64 * USABLE_MM[0] / USABLE_MM[1]).min(8. * MM);
    let size = [cell, cell * USABLE_MM[1] / USABLE_MM[0]];
    let left = margin + 125. * MM;
    let top = margin + 18. * MM;
    for &panel in &board.panels {
        let [x, y] = [left + panel[1] as f64 * size[0], top - (panel[0] + 1) as f64 * size[1]];
        let fill = if panel == here { Fill::Solid } else { Fill::None };
        page.path([[x, y], [x + size[0], y], [x + size[0], y + size[1]], [x, y + size[1]]], THIN, true, fill);
    }
}

/// The title band under the frame: the 100 mm scale bar with its ticks, the print note, the
/// title line, the page line and, when released, the digest.
fn title_block(page: &mut Page, title: &str, line: &str, digest: Option<&str>) -> Result<(), PdfError> {
    let margin = MARGIN_MM * MM;
    let y = margin + 10. * MM;
    page.path([[margin, y], [margin + 100. * MM, y]], BAR_WIDTH, false, Fill::None);
    for tick in 0..=10 {
        let x = margin + f64::from(tick) * 10. * MM;
        let rise = if tick % 5 == 0 { 3. } else { 1.5 } * MM;
        page.path([[x, y - rise], [x, y + rise]], THIN, false, Fill::None);
    }
    page.text([margin, y - 7. * MM], SMALL, 0., TextAlign::Start, "100 mm - print at 100 % (actual size); this bar must measure 100 mm")?;
    let right = PAPER[0] - margin;
    page.text([right, margin + 16. * MM], 11., 0., TextAlign::End, title)?;
    page.text([right, margin + 9. * MM], TEXT, 0., TextAlign::End, line)?;
    if let Some(digest) = digest {
        page.text([right, margin + 3. * MM], SMALL, 0., TextAlign::End, digest)?;
    }
    Ok(())
}

/// A CSV field, quoted when it holds a comma, a quote or a line break.
fn field(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r']) { format!("\"{}\"", text.replace('"', "\"\"")) } else { text.to_owned() }
}

/// The formboard geometry as CSV, in millimetres from the lower-left corner of the panel grid:
/// the board, each printed panel, then segments at their set length, nodes, plugs, cutlines,
/// clips and labels.
pub(crate) fn data(harness: &Harness, libraries: &Catalog) -> Result<String, PdfError> {
    let board = board(harness, libraries)?;
    let number = |value: f64| {
        let text = format!("{value:.3}");
        if text == "-0.000" { "0.000".to_owned() } else { text }
    };
    let optional = |value: Option<f64>| value.map(number).unwrap_or_default();
    let mut out = String::from("kind,name,x1_mm,y1_mm,x2_mm,y2_mm,length_mm,bend_radius_mm,note\n");
    let size = [board.columns as f64 * USABLE_MM[0], board.rows as f64 * USABLE_MM[1]];
    let board_note = format!("{} - turned {} deg", title(harness), board.turn);
    let mut row = |kind: &str, name: &str, points: [[f64; 2]; 2], length: Option<f64>, radius: Option<f64>, note: &str| {
        let [a, b] = points.map(|point| [point[0] - board.origin[0], point[1] - board.origin[1]]);
        out.push_str(&format!(
            "{kind},{},{},{},{},{},{},{},{}\n",
            field(name),
            number(a[0]),
            number(a[1]),
            number(b[0]),
            number(b[1]),
            optional(length),
            optional(radius),
            field(note)
        ));
    };
    row("board", &harness.name, [board.origin, [board.origin[0] + size[0], board.origin[1] + size[1]]], None, None, &board_note);
    for (index, &panel) in board.panels.iter().enumerate() {
        let corner = board.corner(panel);
        row("panel", &board.name(panel), [corner, [corner[0] + USABLE_MM[0], corner[1] + USABLE_MM[1]]], None, None, &format!("page {}", index + 1));
    }
    for kind in ["segment", "node", "plug", "cutline", "clip", "label"] {
        for record in board.drawing.records.iter().filter(|record| record.kind == kind) {
            row(kind, &record.name, record.points, record.length, record.radius, &record.note);
        }
    }
    Ok(out)
}
