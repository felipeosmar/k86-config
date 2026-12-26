//! Nomes de teclas (códigos de uso HID), funções multimídia/mouse e descrição de ações.

use crate::protocol::{KeyAction, MacroMode};

/// (código HID, nome curto)
pub const HID_KEYS: &[(u8, &str)] = &[
    (4, "A"), (5, "B"), (6, "C"), (7, "D"), (8, "E"), (9, "F"), (10, "G"), (11, "H"), (12, "I"), (13, "J"),
    (14, "K"), (15, "L"), (16, "M"), (17, "N"), (18, "O"), (19, "P"), (20, "Q"), (21, "R"), (22, "S"), (23, "T"),
    (24, "U"), (25, "V"), (26, "W"), (27, "X"), (28, "Y"), (29, "Z"),
    (30, "1"), (31, "2"), (32, "3"), (33, "4"), (34, "5"), (35, "6"), (36, "7"), (37, "8"), (38, "9"), (39, "0"),
    (40, "Enter"), (41, "Esc"), (42, "Backspace"), (43, "Tab"), (44, "Espaço"), (45, "-"), (46, "="), (47, "["),
    (48, "]"), (49, "\\"), (50, "# (ISO)"), (51, ";"), (52, "'"), (53, "`"), (54, ","), (55, "."), (56, "/"),
    (57, "Caps Lock"), (58, "F1"), (59, "F2"), (60, "F3"), (61, "F4"), (62, "F5"), (63, "F6"), (64, "F7"), (65, "F8"),
    (66, "F9"), (67, "F10"), (68, "F11"), (69, "F12"), (70, "Print Screen"), (71, "Scroll Lock"), (72, "Pause"),
    (73, "Insert"), (74, "Home"), (75, "Page Up"), (76, "Delete"), (77, "End"), (78, "Page Down"), (79, "→"),
    (80, "←"), (81, "↓"), (82, "↑"), (83, "Num Lock"), (84, "Num /"), (85, "Num *"), (86, "Num -"), (87, "Num +"),
    (88, "Num Enter"), (89, "Num 1"), (90, "Num 2"), (91, "Num 3"), (92, "Num 4"), (93, "Num 5"), (94, "Num 6"),
    (95, "Num 7"), (96, "Num 8"), (97, "Num 9"), (98, "Num 0"), (99, "Num ."), (100, "\\ (ISO)"), (101, "Menu"),
    (104, "F13"), (105, "F14"), (106, "F15"), (107, "F16"), (108, "F17"), (109, "F18"), (110, "F19"), (111, "F20"),
    (112, "F21"), (113, "F22"), (114, "F23"), (115, "F24"),
    (224, "Ctrl esq."), (225, "Shift esq."), (226, "Alt esq."), (227, "Win esq."),
    (228, "Ctrl dir."), (229, "Shift dir."), (230, "Alt dir."), (231, "Win dir."),
];

pub const MODIFIERS: &[(u8, &str)] = &[
    (0, "(nenhum)"), (224, "Ctrl"), (225, "Shift"), (226, "Alt"), (227, "Win"),
    (228, "Ctrl dir."), (229, "Shift dir."), (230, "Alt dir."), (231, "Win dir."),
];

pub fn hid_name(code: u8) -> String {
    if code == 0 {
        return String::new();
    }
    HID_KEYS
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, n)| n.to_string())
        .unwrap_or_else(|| format!("0x{code:02X}"))
}

/// Funções multimídia (uso de consumidor) — tabela de funções do original.
pub const MEDIA: &[(u16, &str)] = &[
    (205, "Tocar/Pausar"), (182, "Faixa anterior"), (181, "Próxima faixa"), (183, "Parar"),
    (226, "Mudo"), (234, "Volume −"), (233, "Volume +"), (0x183, "Player de mídia"),
    (0x192, "Calculadora"), (0x18A, "E-mail"), (0x194, "Meu computador"), (0x221, "Pesquisar"),
    (0x223, "Página inicial"), (0x224, "Voltar (navegador)"), (0x227, "Atualizar"),
    (112, "Brilho da tela −"), (111, "Brilho da tela +"),
];

pub const SYSTEM: &[(u8, &str)] = &[(129, "Desligar"), (130, "Suspender"), (131, "Acordar")];

/// Botões do mouse: (código, extra, nome)
pub const MOUSE: &[(u8, u8, &str)] = &[
    (240, 0, "Botão esquerdo"), (241, 0, "Botão direito"), (242, 0, "Botão do meio"),
    (243, 0, "Voltar"), (244, 0, "Avançar"), (245, 1, "Rolar para cima"), (245, 255, "Rolar para baixo"),
];

/// Atalhos prontos do original (códigos de combinação).
pub const SHORTCUTS: &[([u8; 4], &str)] = &[
    ([0, 0, 227, 7], "Mostrar área de trabalho (Win+D)"),
    ([0, 0, 227, 15], "Bloquear tela (Win+L)"),
    ([0, 224, 44, 0], "Trocar idioma de entrada"),
    ([0, 0, 227, 45], "Diminuir zoom"),
    ([0, 0, 227, 46], "Aumentar zoom"),
    ([0, 0, 229, 38], "("),
    ([0, 0, 229, 39], ")"),
    ([0, 225, 47, 0], "{"),
    ([0, 225, 48, 0], "}"),
    ([0, 227, 225, 114], "Assistente de IA (Win+Shift+F23)"),
];

/// Funções especiais do teclado (aparecem na camada Fn de fábrica).
pub const SPECIALS: &[([u8; 4], &str)] = &[
    ([10, 1, 0, 0], "Fn"),
    ([10, 2, 0, 0], "Restaurar padrão (segurar)"),
    ([10, 3, 0, 0], "Trava da tecla Win"),
    ([10, 8, 0, 0], "Nível da bateria"),
    ([10, 12, 0, 0], "Trocar sistema (Win/Mac)"),
    ([14, 0, 0, 0], "Bluetooth 1"),
    ([14, 0, 1, 0], "Bluetooth 2"),
    ([14, 0, 2, 0], "Bluetooth 3"),
    ([14, 0, 5, 0], "2.4G"),
    ([13, 1, 0, 0], "Luz: próximo efeito"),
    ([13, 5, 1, 0], "Luz: próxima cor"),
    ([13, 3, 1, 0], "Luz: velocidade −"),
    ([13, 3, 2, 0], "Luz: velocidade +"),
    ([13, 2, 1, 0], "Luz: brilho +"),
    ([13, 2, 2, 0], "Luz: brilho −"),
    ([13, 8, 0, 0], "Luz lateral: efeito"),
    ([13, 8, 1, 0], "Luz lateral: cor"),
    ([13, 8, 2, 0], "Luz lateral: brilho"),
    ([13, 8, 3, 0], "Luz lateral: velocidade"),
    ([19, 3, 0, 0], "Tela: menu"),
    ([8, 0, 1, 0], "Perfil +"),
    ([8, 0, 2, 0], "Perfil −"),
    ([8, 0, 3, 0], "Perfil em ciclo"),
];

pub fn special_name(b: [u8; 4]) -> Option<String> {
    SPECIALS.iter().find(|(c, _)| *c == b).map(|(_, n)| n.to_string())
}

pub fn describe(b: [u8; 4]) -> String {
    if let Some(s) = special_name(b) {
        return s;
    }
    if let Some((_, n)) = SHORTCUTS.iter().find(|(c, _)| *c == b) {
        return n.to_string();
    }
    match KeyAction::from_bytes(b) {
        KeyAction::Disabled => "Desativada".into(),
        KeyAction::Combo { modifier, key, key2 } => {
            let mut parts = Vec::new();
            if modifier != 0 {
                parts.push(hid_name(modifier));
            }
            if key != 0 {
                parts.push(hid_name(key));
            }
            if key2 != 0 {
                parts.push(hid_name(key2));
            }
            if parts.is_empty() { "Desativada".into() } else { parts.join(" + ") }
        }
        KeyAction::Mouse { code, extra } => MOUSE
            .iter()
            .find(|(c, x, _)| *c == code && (*x == extra || code < 245))
            .map(|(_, _, n)| format!("Mouse: {n}"))
            .unwrap_or_else(|| format!("Mouse {code}")),
        KeyAction::Media(u) => MEDIA
            .iter()
            .find(|(c, _)| *c == u)
            .map(|(_, n)| n.to_string())
            .unwrap_or_else(|| format!("Mídia 0x{u:X}")),
        KeyAction::System(c) => SYSTEM
            .iter()
            .find(|(x, _)| *x == c)
            .map(|(_, n)| format!("Sistema: {n}"))
            .unwrap_or_else(|| format!("Sistema {c}")),
        KeyAction::Fn => "Fn".into(),
        KeyAction::Macro { mode, index } => format!("Macro {} ({})", index + 1, short_mode(mode)),
        KeyAction::Raw(r) => format!("Função {:02X} {:02X} {:02X} {:02X}", r[0], r[1], r[2], r[3]),
    }
}

fn short_mode(m: MacroMode) -> &'static str {
    match m {
        MacroMode::RepeatTimes => "N vezes",
        MacroMode::Toggle => "liga/desliga",
        MacroMode::WhileHeld => "segurar",
    }
}

/// Converte uma tecla do egui (usada na gravação de macros) para o código HID.
pub fn egui_key_to_hid(k: egui::Key) -> Option<u8> {
    use egui::Key::*;
    Some(match k {
        A => 4, B => 5, C => 6, D => 7, E => 8, F => 9, G => 10, H => 11, I => 12, J => 13, K => 14, L => 15, M => 16,
        N => 17, O => 18, P => 19, Q => 20, R => 21, S => 22, T => 23, U => 24, V => 25, W => 26, X => 27, Y => 28, Z => 29,
        Num1 => 30, Num2 => 31, Num3 => 32, Num4 => 33, Num5 => 34, Num6 => 35, Num7 => 36, Num8 => 37, Num9 => 38, Num0 => 39,
        Enter => 40, Escape => 41, Backspace => 42, Tab => 43, Space => 44, Minus => 45, Equals => 46,
        OpenBracket => 47, CloseBracket => 48, Backslash => 49, Semicolon => 51, Quote => 52, Backtick => 53,
        Comma => 54, Period => 55, Slash => 56,
        F1 => 58, F2 => 59, F3 => 60, F4 => 61, F5 => 62, F6 => 63, F7 => 64, F8 => 65, F9 => 66, F10 => 67, F11 => 68, F12 => 69,
        Insert => 73, Home => 74, PageUp => 75, Delete => 76, End => 77, PageDown => 78,
        ArrowRight => 79, ArrowLeft => 80, ArrowDown => 81, ArrowUp => 82,
        _ => return None,
    })
}
