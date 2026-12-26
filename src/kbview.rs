//! Desenho do teclado de 89 teclas (com tela e botão giratório) e clique/pintura nas teclas.

use crate::keys;
use crate::layout_data::{KeyPos, DEFAULT_FN_MATRIX, DEFAULT_MATRIX, LAYOUT, LAYOUT_H, LAYOUT_W};
use crate::model::KbState;
use crate::theme;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Mostra o que cada tecla faz (camada normal).
    Keys,
    /// Mostra a camada Fn.
    FnLayer,
    /// Mostra as cores por tecla e permite pintar.
    Colors,
}

pub struct KbResponse {
    pub clicked: Option<usize>,
    /// Tecla sob o ponteiro enquanto o botão está pressionado (para pintar arrastando).
    pub painting: Option<usize>,
}

fn default_code(fn_layer: bool, index: usize) -> [u8; 4] {
    let m: &[u8; 512] = if fn_layer { &DEFAULT_FN_MATRIX } else { &DEFAULT_MATRIX };
    let i = index * 4;
    [m[i], m[i + 1], m[i + 2], m[i + 3]]
}

fn key_rect(origin: egui::Pos2, s: f32, k: &KeyPos) -> Rect {
    Rect::from_min_size(pos2(origin.x + k.x * s, origin.y + k.y * s), vec2(k.w * s, k.h * s))
}

pub fn keyboard(
    ui: &mut egui::Ui,
    state: &KbState,
    mode: Mode,
    selected: Option<usize>,
    screen: Option<&egui::TextureHandle>,
) -> KbResponse {
    let pad = 18.0;
    let avail = ui.available_width().max(400.0);
    let s = ((avail - pad * 2.0) / LAYOUT_W).clamp(0.6, 1.12);
    let size = vec2(LAYOUT_W * s + pad * 2.0, LAYOUT_H * s + pad * 2.0);
    let (resp, painter) = ui.allocate_painter(size, Sense::click_and_drag());
    let case = resp.rect;
    // Corpo do teclado.
    painter.rect_filled(case.translate(vec2(0.0, 4.0)), CornerRadius::same(18), Color32::from_black_alpha(22));
    painter.rect_filled(case, CornerRadius::same(18), Color32::from_rgb(250, 251, 252));
    painter.rect_stroke(case, CornerRadius::same(18), Stroke::new(1.0, Color32::from_rgb(214, 222, 226)), StrokeKind::Inside);
    let origin = case.min + vec2(pad, pad);

    let pointer = resp.hover_pos();
    let mut hovered = None;
    let fn_layer = mode == Mode::FnLayer;

    // Tela (área livre à esquerda do botão giratório).
    let screen_rect = Rect::from_min_size(pos2(origin.x + 706.0 * s, origin.y + 6.0 * s), vec2(76.0 * s, 43.0 * s));
    painter.rect_filled(screen_rect.expand(3.0 * s), CornerRadius::same(5), Color32::from_rgb(40, 44, 52));
    if let Some(t) = screen {
        painter.image(t.id(), screen_rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    } else {
        painter.rect_filled(screen_rect, CornerRadius::same(2), Color32::from_rgb(18, 20, 26));
    }

    // Botão giratório.
    let knob_c = pos2(origin.x + 814.0 * s, origin.y + 26.0 * s);
    painter.circle_filled(knob_c + vec2(0.0, 2.0), 25.0 * s, Color32::from_black_alpha(30));
    painter.circle_filled(knob_c, 25.0 * s, Color32::from_rgb(226, 231, 235));
    painter.circle_stroke(knob_c, 25.0 * s, Stroke::new(1.0, Color32::from_rgb(190, 199, 205)));

    for k in LAYOUT {
        let r = key_rect(origin, s, k);
        let hot = pointer.map(|p| r.contains(p)).unwrap_or(false);
        if hot {
            hovered = Some(k.index);
        }
        let is_sel = selected == Some(k.index);
        let code = state.key(fn_layer, k.index);
        let changed = code != default_code(fn_layer, k.index);

        if k.knob {
            let label = match k.index {
                96 => "−",
                97 => "+",
                _ => "●",
            };
            let col = if is_sel {
                theme::ACCENT
            } else if hot {
                theme::ACCENT_LIGHT
            } else if changed && mode != Mode::Colors {
                theme::ACCENT_DARK
            } else {
                theme::TEXT_SOFT
            };
            painter.text(r.center(), Align2::CENTER_CENTER, label, FontId::proportional(13.0 * s), col);
            continue;
        }

        let mut fill = Color32::WHITE;
        if mode == Mode::Colors {
            let c = state.key_color(k.index);
            fill = Color32::from_rgb(c[0], c[1], c[2]);
        } else if changed {
            fill = Color32::from_rgb(228, 248, 243);
        }
        let rr = r.shrink(1.0);
        painter.rect_filled(rr.translate(vec2(0.0, 2.0 * s)), CornerRadius::same(6), Color32::from_black_alpha(18));
        painter.rect_filled(rr, CornerRadius::same(6), fill);
        let border = if is_sel {
            Stroke::new(2.5, theme::ACCENT)
        } else if hot {
            Stroke::new(1.5, theme::ACCENT_LIGHT)
        } else {
            Stroke::new(1.0, Color32::from_rgb(208, 215, 220))
        };
        painter.rect_stroke(rr, CornerRadius::same(6), border, StrokeKind::Inside);

        let text_col = if mode == Mode::Colors {
            let c = state.key_color(k.index);
            let lum = 0.3 * c[0] as f32 + 0.59 * c[1] as f32 + 0.11 * c[2] as f32;
            if lum > 140.0 { theme::TEXT } else { Color32::from_gray(235) }
        } else {
            theme::TEXT
        };
        match mode {
            Mode::Keys | Mode::Colors => {
                let font = FontId::proportional(if k.label.chars().count() > 5 { 9.5 * s } else { 11.5 * s });
                if changed && mode == Mode::Keys {
                    painter.text(rr.left_top() + vec2(4.0 * s, 3.0 * s), Align2::LEFT_TOP, k.label, FontId::proportional(8.5 * s), theme::TEXT_SOFT);
                    let d = short(&keys::describe(code), (k.w / 6.5) as usize);
                    painter.text(rr.center() + vec2(0.0, 5.0 * s), Align2::CENTER_CENTER, d, FontId::proportional(9.5 * s), theme::ACCENT_DARK);
                } else {
                    painter.text(rr.center(), Align2::CENTER_CENTER, k.label, font, text_col);
                }
            }
            Mode::FnLayer => {
                painter.text(rr.left_top() + vec2(4.0 * s, 3.0 * s), Align2::LEFT_TOP, k.label, FontId::proportional(8.5 * s), theme::TEXT_SOFT);
                if code != [0, 0, 0, 0] {
                    let d = short(&keys::describe(code), (k.w / 6.5) as usize);
                    let col = if changed { theme::ACCENT_DARK } else { theme::BLUE };
                    painter.text(rr.center() + vec2(0.0, 5.0 * s), Align2::CENTER_CENTER, d, FontId::proportional(9.0 * s), col);
                }
            }
        }
    }

    if hovered.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let painting = if resp.is_pointer_button_down_on() || resp.dragged() { hovered } else { None };
    let clicked = if resp.clicked() { hovered } else { None };
    if let Some(i) = hovered {
        let code = state.key(fn_layer, i);
        let tip = match mode {
            Mode::Colors => {
                let c = state.key_color(i);
                format!("{} — cor #{:02X}{:02X}{:02X}", label_of(i), c[0], c[1], c[2])
            }
            Mode::FnLayer if code == [0, 0, 0, 0] => format!("Fn + {}: nada", label_of(i)),
            Mode::FnLayer => format!("Fn + {}: {}", label_of(i), keys::describe(code)),
            Mode::Keys => format!("{}: {}", label_of(i), keys::describe(code)),
        };
        resp.on_hover_text_at_pointer(tip);
    }
    KbResponse { clicked, painting }
}

fn short(s: &str, max: usize) -> String {
    let max = max.max(5);
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(max - 1).collect();
        t.push('…');
        t
    }
}

/// Nome da tecla física (rótulo do desenho) para uma posição da matriz.
pub fn label_of(index: usize) -> &'static str {
    LAYOUT.iter().find(|k| k.index == index).map(|k| k.label).unwrap_or("?")
}
