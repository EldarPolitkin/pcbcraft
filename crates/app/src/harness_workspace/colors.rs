//! Wire colours as people read them: the colour codes the pickers offer, the full name of a
//! code (`WH/BU` reads White / Blue) and the two-tone swatch of a wire with a stripe.
use egui::{Color32, Rect, Stroke};

/// The colours the pickers offer: the DIN IEC 60757 code and its name.
pub(super) const WIRE_COLORS: [(&str, &str); 14] = [
    ("BK", "Black"),
    ("BN", "Brown"),
    ("RD", "Red"),
    ("OG", "Orange"),
    ("YE", "Yellow"),
    ("GN", "Green"),
    ("BU", "Blue"),
    ("VT", "Violet"),
    ("GY", "Grey"),
    ("WH", "White"),
    ("PK", "Pink"),
    ("TQ", "Turquoise"),
    ("GD", "Gold"),
    ("SR", "Silver"),
];

/// The parts of a colour code, split at `/`, `-` and `+`, without blanks.
fn parts(code: &str) -> impl Iterator<Item = &str> {
    code.split(['/', '-', '+']).map(str::trim).filter(|part| !part.is_empty())
}

/// The name of one colour word: `Red` for `RD` or `red`; a word that is no colour stays as typed.
pub(super) fn name(word: &str) -> String {
    let found = WIRE_COLORS.iter().find(|(code, name)| code.eq_ignore_ascii_case(word.trim()) || name.eq_ignore_ascii_case(word.trim()));
    found.map_or_else(|| word.trim().to_owned(), |(_, name)| (*name).to_owned())
}

/// The full name of a wire's colour: its base (each part of a code such as `GN/YE`) and then its
/// stripe, joined by ` / `. Empty for no colour.
pub(super) fn full_name(color: &str, stripe: &str) -> String {
    parts(color).chain(parts(stripe)).map(name).collect::<Vec<_>>().join(" / ")
}

/// The base colour and the second colour of a wire: the stripe, else the second part of a code
/// such as `WH/BU`.
pub(super) fn tones(color: &str, stripe: &str) -> (Color32, Option<Color32>) {
    let second = parts(stripe).next().or_else(|| parts(color).nth(1));
    (super::canvas::wire_color(color), second.map(super::canvas::wire_color))
}

/// Paint a colour swatch in `rect`: one colour, or two tones split corner to corner, base at the
/// top left and the stripe at the bottom right.
pub(super) fn swatch(painter: &egui::Painter, rect: Rect, (base, second): (Color32, Option<Color32>), edge: Color32) {
    painter.rect_filled(rect, 2.0, base);
    if let Some(second) = second {
        painter.add(egui::Shape::convex_polygon(vec![rect.right_top(), rect.right_bottom(), rect.left_bottom()], second, Stroke::NONE));
    }
    painter.rect_stroke(rect, 2.0, Stroke::new(1.0, edge), egui::StrokeKind::Outside);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_read_as_full_names_and_two_tones() {
        assert_eq!(full_name("WH", "BU"), "White / Blue");
        assert_eq!(full_name("gn/ye", ""), "Green / Yellow");
        assert_eq!(full_name("BLE", ""), "BLE", "a code that is no colour stays as typed");
        assert_eq!(full_name("", ""), "");
        let wire = super::super::canvas::wire_color;
        assert_eq!(tones("WH", "BU"), (wire("WH"), Some(wire("BU"))));
        assert_eq!(tones("GN/YE", ""), (wire("GN"), Some(wire("YE"))));
        assert_eq!(tones("RD", ""), (wire("RD"), None));
        for (code, _) in WIRE_COLORS {
            assert!(pcbcraft_engine::harness::wiring::known_rgb(code).is_some(), "{code} is a colour the engine knows");
        }
    }
}
