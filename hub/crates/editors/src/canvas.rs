//! Pan and zoom shared by the mind map and the whiteboard.

use egui::{Color32, Pos2, Rect, Response, Ui, Vec2};

pub struct View {
    pub offset: Vec2,
    pub zoom: f32,
    size: Vec2,
    /// Nobody moved the view since it was fitted, so it follows the size of the window.
    fitted: bool,
}

impl Default for View {
    fn default() -> Self {
        Self {
            offset: Vec2::ZERO,
            zoom: 1.0,
            size: Vec2::ZERO,
            fitted: false,
        }
    }
}

impl View {
    pub fn to_screen(&self, area: Rect, point: Pos2) -> Pos2 {
        area.min + self.offset + point.to_vec2() * self.zoom
    }

    pub fn to_world(&self, area: Rect, point: Pos2) -> Pos2 {
        ((point - area.min - self.offset) / self.zoom).to_pos2()
    }

    pub fn rect(&self, area: Rect, rect: Rect) -> Rect {
        Rect::from_min_max(
            self.to_screen(area, rect.min),
            self.to_screen(area, rect.max),
        )
    }

    /// Wheel moves, Ctrl+wheel and pinch zoom around the pointer, the middle button drags.
    pub fn handle(&mut self, ui: &Ui, area: Rect, response: &Response) {
        self.size = area.size();
        if response.dragged_by(egui::PointerButton::Middle) {
            self.pan(response.drag_delta());
        }
        let Some(pointer) = response.hover_pos() else {
            return;
        };
        let (zoom, scroll) = ui.input(|input| (input.zoom_delta(), input.smooth_scroll_delta()));
        if zoom != 1.0 {
            self.zoom_at(area, pointer, zoom);
        } else if scroll != Vec2::ZERO {
            self.pan(scroll);
        }
    }

    pub fn pan(&mut self, by: Vec2) {
        self.offset += by;
        self.fitted = false;
    }

    /// Whether to call [`Self::fit`] again: the window changed and the view did not.
    pub fn outgrown(&self, area: Rect) -> bool {
        self.fitted && self.size != area.size()
    }

    pub fn zoom_at(&mut self, area: Rect, pointer: Pos2, factor: f32) {
        let world = self.to_world(area, pointer);
        self.zoom = (self.zoom * factor).clamp(0.1, 8.0);
        self.fitted = false;
        self.offset = pointer - area.min - world.to_vec2() * self.zoom;
    }

    pub fn zoom_middle(&mut self, factor: f32) {
        let area = Rect::from_min_size(Pos2::ZERO, self.size);
        self.zoom_at(area, area.center(), factor);
    }

    /// Shows all of `content` in the middle of the area.
    pub fn fit(&mut self, area: Rect, content: Rect) {
        let scale = (area.width() / content.width().max(1.0))
            .min(area.height() / content.height().max(1.0))
            * 0.9;
        self.fitted = true;
        self.zoom = scale.clamp(0.1, 1.25);
        self.offset = area.size() / 2.0 - content.center().to_vec2() * self.zoom;
    }
}

/// `#RGB`, `#RRGGBB` or `#RRGGBBAA`.
pub fn color(text: &str) -> Option<Color32> {
    Color32::from_hex(text.trim()).ok()
}

pub fn hex(color: Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", color.r(), color.g(), color.b())
}

/// Black or white, whichever reads better on `fill`.
pub fn ink_on(fill: Color32) -> Color32 {
    let light =
        0.299 * f32::from(fill.r()) + 0.587 * f32::from(fill.g()) + 0.114 * f32::from(fill.b());
    if light > 140.0 {
        Color32::from_gray(25)
    } else {
        Color32::WHITE
    }
}
