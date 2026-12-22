//! KeyCode's colours, for both light and dark. The system setting picks one.

use eframe::egui::{self, Color32, FontId, Stroke};

pub fn style(ctx: &egui::Context) {
    use egui::{CornerRadius, Theme, Visuals};
    for theme in [Theme::Light, Theme::Dark] {
        let pick = |light: u32, dark: u32| {
            let [_, r, g, b] = (if theme == Theme::Light { light } else { dark }).to_be_bytes();
            Color32::from_rgb(r, g, b)
        };
        let (face, field) = (pick(0xffffff, 0x1c1c1e), pick(0xf6f6f4, 0x121213));
        let (button, over) = (pick(0xefefec, 0x2b2b2e), pick(0xe2e2de, 0x37373b));
        let (line, edge) = (pick(0xd3d3ce, 0x3a3a3e), pick(0x8b8b85, 0x74747b));
        let (ink, soft, accent) = (pick(0x18181a, 0xf1f1ef), pick(0x5d5d59, 0xa9a9a5), pick(0x2450e6, 0x3d68ff));
        let mut v = if theme == Theme::Light { Visuals::light() } else { Visuals::dark() };
        v.panel_fill = face;
        v.window_fill = face;
        v.window_stroke = Stroke::new(1.0, line);
        v.extreme_bg_color = field;
        v.text_edit_bg_color = Some(field);
        v.weak_text_color = Some(soft);
        v.error_fg_color = pick(0xb3261e, 0xff8a80);
        v.selection.bg_fill = accent;
        v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
        let w = &mut v.widgets;
        for (state, fill, border) in [
            (&mut w.noninteractive, face, line), (&mut w.inactive, button, edge), (&mut w.hovered, over, edge),
            (&mut w.active, over, accent), (&mut w.open, over, edge),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::new(1.0, border);
            state.fg_stroke = Stroke::new(1.0, ink);
            state.corner_radius = CornerRadius::same(6);
            state.expansion = 0.0;
        }
        ctx.set_visuals_of(theme, v);
        ctx.style_mut_of(theme, |s| {
            for font in s.text_styles.values_mut() { font.size = 13.0; }
            s.text_styles.insert(egui::TextStyle::Heading, FontId::proportional(17.0));
        });
    }
}
