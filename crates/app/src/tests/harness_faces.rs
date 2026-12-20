//! Connector pictures with Pictures on: every cavity number of every picture kind (the part's own
//! drawing, the catalog grid, the board footprint, the fallback grid) is painted whole, at a
//! readable size, inside its cavity and inside the picture, multi-digit numbers included.
use super::{
    assembly_export::{command, live_click},
    harness_workspace::{enter, handles, harness_edit, project, rect_of},
    *,
};

/// The smallest cavity number a person reads at default zoom, in points.
const READABLE: f32 = 8.0;

/// An empty `Cable A` in a window with room for several cards.
fn cable() -> Harness<'static, PcbApp> {
    let mut h = project();
    h.set_size(egui::vec2(1800.0, 1400.0));
    enter(&mut h);
    let revision = h.state().session.revision();
    command(&mut h, "harness.create", json!({"name":"Cable A","expected_revision":revision})).unwrap();
    h.run();
    h
}

/// What is wrong with the picture of `plug` under `handle`: it has `count` cavities, each with
/// its number painted once, unclipped, at a readable size, inside its own cavity; the cavities are
/// apart from each other and inside the picture; the picture is inside `within` when given.
fn face_faults(h: &mut Harness<'_, PcbApp>, handle: &str, plug: &str, count: usize, within: Option<&str>) -> Vec<String> {
    let prefix = format!("{handle}.{plug}.");
    let names: Vec<String> =
        handles(h, &prefix).into_iter().map(|name| name[prefix.len()..].to_owned()).filter(|name| !name.contains("photo")).collect();
    assert_eq!(names.len(), count, "{handle} {plug}: one target per cavity, got {names:?}");
    let area = rect_of(h, &format!("{handle}_area.{plug}"));
    let mut faults = Vec::new();
    if let Some(within) = within {
        let outer = rect_of(h, within);
        // A Capture card publishes its header: the picture stays between the card's sides.
        let outer = if within.contains(".card.X") { egui::Rect::from_x_y_ranges(outer.x_range(), outer.top()..=f32::MAX) } else { outer };
        if !outer.expand(0.5).contains_rect(area) {
            faults.push(format!("{handle} {plug}: picture {area:?} leaves {within} {outer:?}"));
        }
    }
    faults.extend(number_faults(h, &prefix, &names, area));
    faults
}

/// What is wrong with the cavities `names` published as `<prefix><name>`: they are apart from each
/// other and inside `area`, each with its number painted once, unclipped, at a readable size,
/// inside the cavity.
fn number_faults(h: &mut Harness<'_, PcbApp>, prefix: &str, names: &[String], area: egui::Rect) -> Vec<String> {
    let mut faults = Vec::new();
    let mut pins: Vec<egui::Rect> = Vec::new();
    for name in names {
        let pin = rect_of(h, &format!("{prefix}{name}"));
        if !area.expand(0.5).contains_rect(pin) {
            faults.push(format!("{prefix}{name} cavity {pin:?} leaves its picture {area:?}"));
        }
        if pins.iter().any(|other| other.shrink(0.5).intersects(pin.shrink(0.5))) {
            faults.push(format!("{prefix}{name} cavity overlaps another"));
        }
        pins.push(pin);
        let labels: Vec<_> = h
            .output()
            .shapes
            .iter()
            .filter_map(|clipped| {
                let egui::Shape::Text(text) = &clipped.shape else { return None };
                let bounds = egui::Rect::from_min_size(text.pos, text.galley.size());
                (text.galley.text() == name && pin.contains(bounds.center()))
                    .then(|| (bounds, clipped.clip_rect, text.galley.job.sections[0].format.font_id.size))
            })
            .collect();
        let [(bounds, clip, size)] = labels[..] else {
            faults.push(format!("{prefix}{name} label painted {} times", labels.len()));
            continue;
        };
        if size < READABLE {
            faults.push(format!("{prefix}{name} label is {size:.1} pt, under {READABLE} pt"));
        }
        if !clip.contains_rect(bounds) {
            faults.push(format!("{prefix}{name} label {bounds:?} is clipped by {clip:?}"));
        }
        if !pin.expand(0.5).contains_rect(bounds) {
            faults.push(format!("{prefix}{name} label {bounds:?} leaves its cavity {pin:?}"));
        }
    }
    faults
}

/// Check `plugs` (designator, cavity count) on the Capture cards, then with the photo beside the
/// pin face (which halves the room of each), then as Layout chips, then on the pinout card.
fn assert_everywhere(h: &mut Harness<'_, PcbApp>, plugs: &[(&str, usize)]) {
    h.run();
    let mut faults = Vec::new();
    live_click(h, "harness.view.pictures");
    for (plug, count) in plugs {
        faults.extend(face_faults(h, "harness.canvas.face", plug, *count, Some(&format!("harness.canvas.card.{plug}"))));
    }
    live_click(h, "harness.view.photos");
    for (plug, count) in plugs {
        let with_photo = face_faults(h, "harness.canvas.face", plug, *count, Some(&format!("harness.canvas.card.{plug}")));
        faults.extend(with_photo.into_iter().map(|fault| format!("beside the photo: {fault}")));
    }
    live_click(h, "harness.view.photos");
    live_click(h, "tab:Layout");
    h.run();
    for (plug, count) in plugs {
        faults.extend(face_faults(h, "harness.layout.face", plug, *count, None));
    }
    live_click(h, "tab:Capture");
    h.run();
    for (plug, count) in plugs {
        live_click(h, &format!("harness.canvas.card.{plug}"));
        h.run();
        faults.extend(face_faults(h, "harness.pinout", plug, *count, Some("harness.pinout.card")));
    }
    assert!(faults.is_empty(), "{} faults:\n{}", faults.len(), faults.join("\n"));
}

#[test]
fn fallback_faces_number_every_cavity_readably() {
    let mut h = cable();
    // No part and no footprint: a drawn grid. 24 and 40 have two-digit numbers in two rows.
    let plugs = [("X1", 2), ("X2", 8), ("X3", 24), ("X4", 40)];
    for (_, cavities) in plugs {
        harness_edit(&mut h, "harness.add_plug", json!({"kind":"connector","cavities":cavities}));
    }
    assert_everywhere(&mut h, &plugs);
}

#[test]
fn catalog_faces_number_every_cavity_readably() {
    let mut h = cable();
    // The catalog's rows and pitch give the face; the sealed housing has its own drawing.
    let parts = [
        ("X1", 2, "connectors", "xh-xhp-2"),
        ("X2", 8, "connectors", "micro-fit-43025-0800"),
        ("X3", 12, "connectors", "micro-fit-43025-1200"),
        ("X4", 12, "connectors", "dt-dt06-12sa"),
        ("X5", 8, "connectors", "micro-lock-plus-5055650801"),
        ("X6", 4, "harness-basics", "housing-sealed-4"),
    ];
    for (_, cavities, library, id) in parts {
        let part = json!({"library":library,"id":id,"revision":1});
        harness_edit(&mut h, "harness.add_plug", json!({"kind":"connector","cavities":cavities,"part":part}));
    }
    assert_everywhere(&mut h, &parts.map(|(plug, cavities, ..)| (plug, cavities)));
}

#[test]
fn footprint_faces_number_every_cavity_readably() {
    let mut h = harness();
    h.state_mut().run("project.new", &json!({"create_board":true}));
    let ctx = h.ctx.clone();
    h.state_mut().live_control = Some(crate::live_control::LiveControl::start(&ctx).unwrap());
    h.state_mut().automation.observing = true;
    h.set_size(egui::vec2(1800.0, 1400.0));
    h.run();
    let edit = |h: &mut Harness<'_, PcbApp>, id: &str, mut params: Value| {
        params["expected_revision"] = json!(h.state().session.revision());
        command(h, id, params).unwrap();
    };
    // A single row seen end on (a tall, narrow face) and a 2x3 header.
    let headers = [("header-8", "header-1x08-254", 8), ("header-2x3", "header-2x03-254", 6)];
    for (index, (symbol, _, _)) in headers.iter().enumerate() {
        edit(&mut h, "schematic.place_symbol", json!({"definition":symbol,"x_nm":20_000_000 * index as i64,"y_nm":0}));
    }
    let symbols: Vec<_> = h.state().session.project().unwrap().symbols().iter().map(|symbol| symbol.id()).collect();
    for (index, (_, footprint, pads)) in headers.iter().enumerate() {
        let mapping: serde_json::Map<String, Value> = (1..=*pads).map(|pad| (pad.to_string(), json!(pad.to_string()))).collect();
        let x = 20_000_000 * index as i64;
        edit(&mut h, "pcb.place_footprint", json!({"symbol":symbols[index],"definition":footprint,"mapping":mapping,"x_nm":x,"y_nm":0}));
    }
    enter(&mut h);
    edit(&mut h, "harness.create", json!({"name":"Cable A"}));
    for reference in ["J1", "J2"] {
        edit(&mut h, "harness.plug_from_board", json!({"harness":"Cable A","footprint":reference}));
    }
    h.run();
    let loads = command(&mut h, "harness.cavity_loads", json!({"harness":"Cable A"})).unwrap();
    assert!(loads.to_string().contains(r#""source":"footprint""#), "the pictures come from the footprints: {loads}");
    assert_everywhere(&mut h, &[("X1", 8), ("X2", 6)]);
}

#[test]
fn catalog_preview_numbers_every_cavity_readably() {
    let mut h = cable();
    live_click(&mut h, "toolbar:Place:Plug");
    // The 2x6 Micro-Fit: cavities 10, 11 and 12 have two digits.
    live_click(&mut h, "catalog:search");
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Search parts").type_text("Micro-Fit 2x6");
    h.run();
    live_click(&mut h, r#"catalog:item:part:["connectors","micro-fit-43025-1200",1]"#);
    h.run();
    let prefix = "catalog:face:";
    let names: Vec<String> = handles(&mut h, prefix).into_iter().map(|name| name[prefix.len()..].to_owned()).collect();
    assert_eq!(names.len(), 12, "{names:?}");
    let area = egui::Rect::EVERYTHING;
    let faults = number_faults(&mut h, prefix, &names, area);
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}
