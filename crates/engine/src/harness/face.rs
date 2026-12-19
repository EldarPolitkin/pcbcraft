//! The connector picture: the mating face of a plug, as a housing outline and its cavities.
//! The part's own drawing comes first. A plug mated to a board header with no drawing takes the
//! header footprint: each mapped pad is a cavity, the courtyard is the outline, and x is mirrored
//! because the plug is seen from its mating side. Any other plug gets a grid of its cavities.
use super::{
    catalog::{self, FaceSource},
    config::{Drawing, FaceCavity, harness_part},
    model::Plug,
};
use crate::{Project, board::definition::GraphicPurpose, library::sources::Catalog};

/// The mating face of `plug` and where it comes from. Its cavities carry the plug's cavity names.
pub fn of(project: &Project, libraries: &Catalog, plug: &Plug) -> (Drawing, FaceSource) {
    if let Some(drawing) = plug.item.part.as_ref().and_then(harness_part).and_then(|sidecar| sidecar.drawing.clone()) {
        return (drawing, FaceSource::Part);
    }
    if let Some(drawing) = from_footprint(project, plug) {
        return (drawing, FaceSource::Footprint);
    }
    let count = plug.cavities.len();
    let part = plug.item.part.as_ref().and_then(|part| libraries.resolve_part(&super::edit::part_key(part)).ok());
    let mut drawing = match part.map(catalog::face) {
        Some((drawing, _)) if drawing.cavities.len() == count => drawing,
        // No part to say the rows: one row, two for a long plug so the cavities stay readable.
        _ => catalog::grid(count, if count > 10 { 2 } else { 1 }, catalog::DEFAULT_PITCH_UM),
    };
    for (face, cavity) in drawing.cavities.iter_mut().zip(&plug.cavities) {
        face.name.clone_from(&cavity.name);
    }
    (drawing, FaceSource::Grid)
}

/// The face made from the mated board footprint; `None` with no mate, no footprint or no mapped pad.
fn from_footprint(project: &Project, plug: &Plug) -> Option<Drawing> {
    let mate = plug.mates.as_ref()?;
    let definition = project.board_view(mate.board)?.footprint_definition(&mate.footprint)?;
    let pads: Vec<_> = plug
        .cavities
        .iter()
        .filter_map(|cavity| {
            let number = mate.pin_map.get(&cavity.name)?;
            definition.pads.iter().find(|pad| pad.number == *number).map(|pad| (cavity.name.as_str(), pad))
        })
        .collect();
    if pads.is_empty() {
        return None;
    }
    // The outline box in board nanometres: the courtyard, else the pads with half a pad around.
    let boxes: Vec<[i64; 4]> = definition
        .graphics
        .iter()
        .filter(|graphic| graphic.purpose == GraphicPurpose::Courtyard)
        .map(|graphic| {
            let (width, height) =
                if graphic.rotation % 180 == 90 { (graphic.height_nm, graphic.width_nm) } else { (graphic.width_nm, graphic.height_nm) };
            [graphic.center.x_nm - width / 2, graphic.center.y_nm - height / 2, graphic.center.x_nm + width / 2, graphic.center.y_nm + height / 2]
        })
        .collect();
    let boxes = if boxes.is_empty() {
        pads.iter()
            .map(|(_, pad)| {
                [pad.center.x_nm - pad.width_nm, pad.center.y_nm - pad.height_nm, pad.center.x_nm + pad.width_nm, pad.center.y_nm + pad.height_nm]
            })
            .collect()
    } else {
        boxes
    };
    let [left, top, right, bottom] =
        boxes.into_iter().reduce(|all, next| [all[0].min(next[0]), all[1].min(next[1]), all[2].max(next[2]), all[3].max(next[3])])?;
    let (width, height) = ((right - left) / 1000, (bottom - top) / 1000);
    Some(Drawing {
        outline_um: vec![[0, 0], [width, 0], [width, height], [0, height]],
        cavities: pads
            .into_iter()
            .map(|(name, pad)| FaceCavity {
                name: name.to_owned(),
                // Mirrored: the pad's distance from the right edge is the cavity's from the left.
                at_um: [(right - pad.center.x_nm) / 1000, (pad.center.y_nm - top) / 1000],
                d_um: pad.drill_nm.unwrap_or_else(|| pad.width_nm.min(pad.height_nm)) / 1000,
                size: String::new(),
            })
            .collect(),
    })
}
