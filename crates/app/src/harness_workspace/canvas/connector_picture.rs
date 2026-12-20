//! Connector photographs and mating-face diagrams used by both harness canvases.
use super::{Action, Overlay, draw_pins, face};
use egui::{Color32, Pos2, Rect, Sense, TextureHandle, Ui, Vec2, vec2};
use pcbcraft_engine::harness::{
    config::PlugLoads,
    model::Plug,
    wiring::{MAX_PHOTO_SIDE, MAX_PICTURE},
};
use std::{
    hash::{Hash, Hasher},
    io::Cursor,
    sync::{Arc, OnceLock},
};

/// A slot keeps the immutable source alive while its address is used as the frame-cache key.
/// Decode and upload outside egui's memory lock. Unused textures expire with their slot.
#[derive(Default)]
struct PhotoSlots;
#[derive(Clone, Copy)]
struct Source<'a>(&'a Arc<str>);
impl Hash for Source<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.as_ptr().hash(state);
    }
}
struct Slot {
    _source: Arc<str>,
    texture: OnceLock<Option<TextureHandle>>,
}
impl egui::cache::ComputerMut<Source<'_>, Arc<Slot>> for PhotoSlots {
    fn compute(&mut self, key: Source<'_>) -> Arc<Slot> {
        Arc::new(Slot { _source: key.0.clone(), texture: OnceLock::new() })
    }
}

/// Load a connector's normalized project PNG at most once while it is visible. Check its
/// dimensions before decoding in case a project contains an invalid image.
fn texture(ui: &Ui, source: &Arc<str>) -> Option<TextureHandle> {
    use base64::Engine as _;
    let ctx = ui.ctx();
    let slot = ctx.memory_mut(|memory| memory.caches.cache::<egui::cache::FrameCache<Arc<Slot>, PhotoSlots>>().get(Source(source)).clone());
    slot.texture
        .get_or_init(|| {
            if source.len() > MAX_PICTURE {
                return None;
            }
            let bytes = base64::engine::general_purpose::STANDARD.decode(source.as_bytes()).ok()?;
            let reader = || image::ImageReader::with_format(Cursor::new(&bytes), image::ImageFormat::Png);
            let (w, h) = reader().into_dimensions().ok()?;
            let limit = ctx.input(|input| input.max_texture_side).min(MAX_PHOTO_SIDE as usize);
            if w == 0 || h == 0 || w.max(h) as usize > limit {
                return None;
            }
            let rgba = reader().decode().ok()?.into_rgba8();
            let pixels = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw());
            Some(ctx.load_texture("harness connector photo", pixels, egui::TextureOptions::LINEAR))
        })
        .clone()
}

/// The photo and pin diagram are separate views. A photograph has no calibrated cavity positions.
pub(in crate::harness_workspace) struct ConnectorPicture<'a> {
    loads: &'a PlugLoads,
    photos: bool,
    texture: Option<TextureHandle>,
    pins: bool,
    /// The least cavity size that holds the longest cavity name of the face.
    side: f32,
}

impl<'a> ConnectorPicture<'a> {
    /// Resolve only enabled content. A missing photo retains its own marked slot.
    pub(in crate::harness_workspace) fn new(ui: &Ui, plug: &Plug, loads: &'a PlugLoads, overlay: &Overlay) -> Option<Self> {
        let photos = overlay.view.photos;
        let pins = overlay.view.pictures && loads.drawing.is_some();
        if !photos && !pins {
            return None;
        }
        let texture = if photos { plug.photo.as_ref().and_then(|source| texture(ui, source)) } else { None };
        let side = loads.drawing.as_ref().filter(|_| pins).map_or(0.0, |drawing| face::label_side(ui.painter(), drawing));
        Some(Self { loads, photos, texture, pins, side })
    }

    /// Place both representations side by side with a gap, preserving the photo and face aspect
    /// ratios. A face that needs more than its half to stay readable takes it.
    fn sizes(&self, max: Vec2) -> (Vec2, Vec2, f32) {
        let gap = if self.photos && self.pins { 6.0 } else { 0.0 };
        let width = if gap > 0.0 { (max.x - gap) * 0.5 } else { max.x };
        let photo = if self.photos {
            let native = self.texture.as_ref().map_or(vec2(66.0, 26.0), TextureHandle::size_vec2);
            native * (width / native.x).min(max.y / native.y)
        } else {
            Vec2::ZERO
        };
        let face = self.loads.drawing.as_ref().filter(|_| self.pins).map_or(Vec2::ZERO, |drawing| face::fit(drawing, self.side, width, max.y).size);
        (photo, face, gap)
    }

    /// Preferred display bounds inside the caller's maximum rectangle.
    pub(in crate::harness_workspace) fn size(&self, max: Vec2) -> Vec2 {
        let (photo, face, gap) = self.sizes(max);
        // With two representations reserve equal columns. Reusing this size in paint preserves the scale.
        let width = if gap > 0.0 { 2.0 * photo.x.max(face.x) + gap } else { photo.x + face.x };
        vec2(width, photo.y.max(face.y))
    }

    /// Render each requested representation. Only real pins respond to cavity actions; the photo
    /// selects the connector. The named targets are identical on both canvases apart from the prefix.
    pub(in crate::harness_workspace) fn paint(&self, ui: &Ui, rect: Rect, wires: &[&str], whole: bool, handle: &str) -> Option<Action> {
        let (photo, face, gap) = self.sizes(rect.size());
        let column = if gap > 0.0 { (rect.width() - gap) / 2.0 } else { rect.width() };
        let mut action = None;
        if self.photos {
            let center = Pos2::new(rect.left() + column / 2.0, rect.center().y);
            let area = Rect::from_center_size(center, photo);
            let kind = if let Some(texture) = &self.texture {
                ui.painter().image(texture.id(), area, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                "photo"
            } else {
                let tokens = pcbcraft_chrome::Tokens::get();
                ui.painter().rect_stroke(area, 3.0, egui::Stroke::new(1.0, tokens.border), egui::StrokeKind::Inside);
                ui.painter_at(area).text(center, egui::Align2::CENTER_CENTER, "No photo", super::super::style::small(), tokens.text_dim);
                "missing_photo"
            };
            let target = format!("{handle}.{}.{kind}", self.loads.designator);
            let response = ui.interact(area, ui.scope_id().with(&target), Sense::click());
            pcbcraft_chrome::automation::publish(ui, &response, target);
            if response.clicked() {
                action = Some(Action::Select(Some(self.loads.plug)));
            }
        }
        if let Some(drawing) = self.loads.drawing.as_ref().filter(|_| self.pins) {
            let center = Pos2::new(rect.right() - column / 2.0, rect.center().y);
            let area = Rect::from_center_size(center, face);
            let fit = face::fit(drawing, self.side, column, rect.height());
            action = draw_pins(ui, ui.painter(), area.min, &fit, self.loads, drawing, wires, whole, handle).or(action);
        }
        action
    }
}
