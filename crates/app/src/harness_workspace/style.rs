//! The text sizes of the Harness canvases, from the shared theme: the Harness workspace paints
//! its text in the sizes the Schematic and the chrome use, never in sizes of its own.
use egui::FontId;
use pcbcraft_chrome::Tokens;

/// Small print: part pills, segment names, tags and captions.
pub(super) fn small() -> FontId {
    FontId::proportional(Tokens::get().font_small)
}

/// Body text: wire and group names, notes.
pub(super) fn body() -> FontId {
    FontId::proportional(Tokens::get().font_body)
}

/// A card title.
pub(super) fn title() -> FontId {
    FontId::proportional(Tokens::get().font_button)
}

/// A hint on an empty canvas.
pub(super) fn heading() -> FontId {
    FontId::proportional(Tokens::get().font_heading)
}

/// Cavity numbers and signals, in columns.
pub(super) fn mono() -> FontId {
    FontId::monospace(Tokens::get().font_body)
}

/// Text printed on a wire.
pub(super) fn mono_small() -> FontId {
    FontId::monospace(Tokens::get().font_small)
}
