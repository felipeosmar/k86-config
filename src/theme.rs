//! Visual: tema claro, fundo em gradiente pastel e cor de destaque verde-água (como o original).

use egui::{epaint::Mesh, pos2, Color32, CornerRadius, Margin, Rect, Stroke};

pub const ACCENT: Color32 = Color32::from_rgb(0x58, 0xBA, 0xA8);
pub const ACCENT_LIGHT: Color32 = Color32::from_rgb(0x74, 0xEB, 0xD5);
pub const ACCENT_DARK: Color32 = Color32::from_rgb(0x2F, 0x8C, 0x7B);
pub const TEXT: Color32 = Color32::from_rgb(0x3E, 0x3E, 0x3E);
pub const TEXT_SOFT: Color32 = Color32::from_rgb(0x8A, 0x93, 0x99);
pub const BLUE: Color32 = Color32::from_rgb(0x4A, 0x7F, 0xC9);
pub const DANGER: Color32 = Color32::from_rgb(0xD9, 0x5C, 0x5C);
pub const CARD: Color32 = Color32::from_rgba_premultiplied(255, 255, 255, 228);

pub fn apply(ctx: &egui::Context) {
    let mut v = egui::Visuals::light();
    v.override_text_color = Some(TEXT);
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = Color32::WHITE;
    v.selection.bg_fill = ACCENT;
    v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    v.hyperlink_color = ACCENT_DARK;
    v.widgets.inactive.bg_fill = Color32::from_rgb(240, 244, 246);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(240, 244, 246);
    v.widgets.inactive.corner_radius = CornerRadius::same(8);
    v.widgets.hovered.corner_radius = CornerRadius::same(8);
    v.widgets.active.corner_radius = CornerRadius::same(8);
    v.widgets.noninteractive.corner_radius = CornerRadius::same(8);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(222, 246, 240);
    v.widgets.hovered.bg_fill = Color32::from_rgb(222, 246, 240);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    v.widgets.active.weak_bg_fill = ACCENT_LIGHT;
    v.widgets.active.bg_fill = ACCENT_LIGHT;
    v.slider_trailing_fill = true;
    v.extreme_bg_color = Color32::from_rgb(234, 240, 242);
    v.text_edit_bg_color = Some(Color32::from_rgb(244, 248, 249));
    ctx.set_visuals_of(egui::Theme::Light, v);
    ctx.set_theme(egui::ThemePreference::Light);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.interact_size.y = 28.0;
        s.spacing.slider_width = 220.0;
        use egui::{FontFamily::Proportional, FontId, TextStyle};
        s.text_styles.insert(TextStyle::Body, FontId::new(14.5, Proportional));
        s.text_styles.insert(TextStyle::Button, FontId::new(14.5, Proportional));
        s.text_styles.insert(TextStyle::Heading, FontId::new(22.0, Proportional));
        s.text_styles.insert(TextStyle::Small, FontId::new(12.0, Proportional));
    });
}

/// Fundo em gradiente: verde-menta no alto à esquerda, azul em cima, rosa/lilás à direita, amarelo embaixo.
pub fn paint_background(painter: &egui::Painter, rect: Rect) {
    let cols = [
        [Color32::from_rgb(205, 245, 233), Color32::from_rgb(214, 230, 251), Color32::from_rgb(240, 219, 244)],
        [Color32::from_rgb(226, 244, 238), Color32::from_rgb(238, 242, 250), Color32::from_rgb(246, 224, 236)],
        [Color32::from_rgb(250, 244, 210), Color32::from_rgb(244, 240, 232), Color32::from_rgb(232, 224, 246)],
    ];
    let mut mesh = Mesh::default();
    for (row, line) in cols.iter().enumerate() {
        for (col, c) in line.iter().enumerate() {
            let x = rect.left() + rect.width() * col as f32 / 2.0;
            let y = rect.top() + rect.height() * row as f32 / 2.0;
            mesh.colored_vertex(pos2(x, y), *c);
        }
    }
    for row in 0..2u32 {
        for col in 0..2u32 {
            let i = row * 3 + col;
            mesh.add_triangle(i, i + 1, i + 3);
            mesh.add_triangle(i + 1, i + 4, i + 3);
        }
    }
    painter.add(mesh);
}

pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(CARD)
        .corner_radius(CornerRadius::same(16))
        .inner_margin(Margin::same(18))
        .stroke(Stroke::new(1.0, Color32::from_rgba_premultiplied(255, 255, 255, 255)))
        .shadow(egui::epaint::Shadow { offset: [0, 4], blur: 18, spread: 0, color: Color32::from_black_alpha(18) })
}

pub fn accent_button(text: &str) -> egui::Button<'_> {
    egui::Button::new(egui::RichText::new(text).color(Color32::WHITE).strong()).fill(ACCENT).corner_radius(CornerRadius::same(10))
}

pub fn danger_button(text: &str) -> egui::Button<'_> {
    egui::Button::new(egui::RichText::new(text).color(Color32::WHITE).strong()).fill(DANGER).corner_radius(CornerRadius::same(10))
}

pub fn section_title(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).size(17.0).strong().color(TEXT));
}

pub fn hint(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).size(12.5).color(TEXT_SOFT));
}
