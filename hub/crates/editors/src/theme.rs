//! Colours and text sizes, the same as `theme.css`.

use egui::{Color32, Context, Stroke, Theme, Ui, Visuals};

/// Behind paper and boards.
pub fn desk(ui: &Ui) -> Color32 {
    if ui.visuals().dark_mode {
        Color32::from_rgb(43, 43, 43)
    } else {
        Color32::from_rgb(230, 230, 230)
    }
}

pub fn accent(ui: &Ui) -> Color32 {
    ui.visuals().selection.stroke.color
}

fn visuals(dark: bool) -> Visuals {
    let gray = Color32::from_rgb;
    let (mut visuals, surface, content, code, text, quiet, accent, selected) = if dark {
        (
            Visuals::dark(),
            gray(31, 31, 31),
            gray(26, 26, 26),
            gray(41, 41, 41),
            gray(230, 230, 230),
            gray(157, 157, 163),
            gray(165, 168, 245),
            gray(58, 62, 110),
        )
    } else {
        (
            Visuals::light(),
            gray(255, 255, 255),
            gray(250, 250, 250),
            gray(246, 247, 249),
            gray(35, 36, 37),
            gray(107, 112, 121),
            gray(79, 82, 178),
            gray(196, 214, 252),
        )
    };
    visuals.panel_fill = surface;
    visuals.window_fill = surface;
    visuals.extreme_bg_color = surface;
    visuals.faint_bg_color = content;
    visuals.code_bg_color = code;
    visuals.override_text_color = Some(text);
    visuals.weak_text_color = Some(quiet);
    visuals.hyperlink_color = accent;
    visuals.selection.bg_fill = selected;
    visuals.selection.stroke = Stroke::new(1.5, accent);
    visuals.text_cursor.stroke = Stroke::new(1.5, text);
    visuals
}

pub fn apply(ctx: &Context) {
    ctx.set_visuals_of(Theme::Light, visuals(false));
    ctx.set_visuals_of(Theme::Dark, visuals(true));
}
