//! Pacotes do protocolo do K86 (variante yc3121). Veja MECHANICS.md para as fontes.

use serde::{Deserialize, Serialize};

pub const VID: u16 = 0x3151;
pub const PID_YC3121: u16 = 0x4015;
pub const PID_YC3123: u16 = 0x5002;
pub const USAGE_PAGE: u16 = 0xFFFF;
pub const USAGE: u16 = 0x0002;
/// Interface USB de configuração exigida pelo original (interface_number 2 na tabela em 0x8d996c, conferida por sub_5ae910).
pub const CONFIG_INTERFACE: i32 = 2;

/// Bluetooth: o original procura a coleção de configuração pelo vid, pid, usage 0x202 e usage page
/// (lista `ch` do index.js com `ble:!0`, passada ao iot_driver.exe; conferida em sub_5ae910 sem o
/// número da interface). Estes são os pares (pid, usage page) da lista para o vid 0x3151.
pub const BLE_USAGE: u16 = 0x0202;
pub const BLE_IDS: &[(u16, u16)] = &[
    (0x5027, 0xFF55), (0x5004, 0xFF55), (0x4037, 0xFF55), (0x4013, 0xFF55), (0x4012, 0xFF66),
    (0x402C, 0xFF55), (0x401C, 0xFF55), (0x401D, 0xFF66), (0x401F, 0xFF55), (0x4020, 0xFF66),
    (0x4023, 0xFF55), (0x4024, 0xFF66), (0x4028, 0xFF55), (0x503C, 0xFF55), (0x5051, 0xFF55),
];
/// Pelo Bluetooth cada pacote vai num relatório de saída de id 6 (sub_558da0, hid_ble.rs)
/// precedido de 0x55 (sub_55ea30, ble_hid.rs): `[6, 0x55, pacote de 64 bytes]`.
pub const BLE_REPORT_ID: u8 = 0x06;
pub const BLE_PREFIX: u8 = 0x55;
/// A resposta chega como relatório de entrada `[6, 0x55, resposta de 64 bytes]`; o original a
/// procura a cada 10 ms, no máximo 50 vezes (sub_559180 e o laço de leitura sub_5a0760).
pub const BLE_READ_TRIES: u32 = 50;
/// Resposta `[6, 0x88, eco do pedido]` = "ble is sleeping!" (sub_55ec90 confere o byte 1 = 0x88).
/// Antes de cada pedido o original espera o teclado acordar: até 15 tentativas a cada 100 ms
/// (sub_55c940, que pergunta o estado com o comando 0xFB lido de 0x8e5964).
pub const BLE_SLEEPING: u8 = 0x88;
pub const BLE_WAKE_TRIES: u32 = 15;
/// Primeiro byte de um aviso do teclado pelo Bluetooth ('f'; leitor do original 0x5a0760).
pub const BLE_NOTICE: u8 = 0x66;
/// Aviso de gravação: o byte seguinte é 1 (gravando) ou 0 (pronto) (original 0x5a0e59).
pub const BLE_NOTICE_SAVE: u8 = 0x0F;
/// Quanto esperar o aviso "gravando" depois de uma gravação (medido: chega em 60–105 ms).
pub const BLE_BUSY_START: std::time::Duration = std::time::Duration::from_millis(250);
/// Quanto esperar no máximo pelo aviso "pronto" (medido: ≈ 1,05–1,10 s; margem de 3 s, estimada).
pub const BLE_BUSY_MAX: std::time::Duration = std::time::Duration::from_millis(3000);
pub const ID_K86_YC3121: u32 = 1168;
#[allow(dead_code)]
pub const ID_K86_YC3123: u32 = 2730;

pub const REPORT_LEN: usize = 64;
pub const MATRIX_LEN: usize = 512;
pub const USERPIC_LEN: usize = 384;
pub const MACRO_LEN: usize = 256;
pub const MAX_MACROS: usize = 50;
pub const PROFILES: u8 = 3;

pub const SCREEN_W: u32 = 240;
pub const SCREEN_H: u32 = 135;
pub const SCREEN_LAYERS: u8 = 5;
pub const GIF_DEFAULT_DELAY: u8 = 50;
pub const GIF_MAX_FRAMES: usize = 100; // estimado (7 MB / 64.800 B por quadro)

// Comandos de gravação.
pub const CMD_RESET: u8 = 2;
pub const CMD_SET_PROFILE: u8 = 5;
pub const CMD_SET_LED: u8 = 7;
pub const CMD_SET_KEYMATRIX: u8 = 9;
pub const CMD_SET_USERPIC: u8 = 12;
pub const CMD_SET_FN: u8 = 16;
pub const CMD_SET_DEBOUNCE: u8 = 17;
pub const CMD_SET_SLEEP: u8 = 18;
pub const CMD_SET_MACRO: u8 = 22;
pub const CMD_SCREEN_DATA: u8 = 37;
pub const CMD_SCREEN_CLOCK: u8 = 40;
// Comandos de leitura.
pub const CMD_GET_REV: u8 = 0x80;
pub const CMD_GET_PROFILE: u8 = 0x85;
pub const CMD_GET_LED: u8 = 0x87;
pub const CMD_GET_KEYMATRIX: u8 = 0x89;
pub const CMD_GET_MACRO: u8 = 0x8B;
pub const CMD_GET_USERPIC: u8 = 0x8C;
pub const CMD_GET_DEVICE_ID: u8 = 0x8F;
pub const CMD_GET_FN: u8 = 0x90;
pub const CMD_GET_DEBOUNCE: u8 = 0x91;
pub const CMD_GET_SLEEP: u8 = 0x92;
pub const CMD_SCREEN_PREPARE: u8 = 165;
pub const CMD_SCREEN_ERASE: u8 = 172;
pub const CMD_GET_SCREEN_VERSION: u8 = 0xAD;

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checksum {
    Bit7,
    Bit8,
    None,
}

/// Completa o pacote com zeros até 64 bytes e grava o checksum.
pub fn finalize(cmd: &[u8], cs: Checksum) -> [u8; REPORT_LEN] {
    let mut a = [0u8; REPORT_LEN];
    let n = cmd.len().min(REPORT_LEN);
    a[..n].copy_from_slice(&cmd[..n]);
    let sum_of = |s: &[u8]| s.iter().fold(0u32, |acc, b| acc + *b as u32);
    match cs {
        Checksum::Bit7 => a[7] = 255 - (sum_of(&a[0..7]) & 0xFF) as u8,
        Checksum::Bit8 => a[8] = 255 - (sum_of(&a[0..8]) & 0xFF) as u8,
        Checksum::None => {}
    }
    a
}

pub fn simple(cmd: &[u8]) -> [u8; REPORT_LEN] {
    finalize(cmd, Checksum::Bit7)
}

fn u16le(b: &[u8], i: usize) -> u16 {
    b.get(i).copied().unwrap_or(0) as u16 | (b.get(i + 1).copied().unwrap_or(0) as u16) << 8
}

pub fn parse_device_id(r: &[u8]) -> Option<u32> {
    if r.first() != Some(&CMD_GET_DEVICE_ID) || r.len() < 5 {
        return None;
    }
    Some(u32::from_le_bytes([r[1], r[2], r[3], r[4]]))
}

pub fn parse_version(r: &[u8]) -> u16 {
    u16le(r, 1)
}

pub fn version_text(v: u16) -> String {
    format!("{}.{:02X}", v >> 8, v & 0xFF)
}

// ---------------------------------------------------------------- Iluminação

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Effect {
    pub id: u8,
    pub name: &'static str,
    pub options: &'static [&'static str],
    pub color: bool,
    pub speed: bool,
}

/// Efeitos mostrados para o K86 (lista `Be`), na mesma ordem do original.
pub const EFFECTS: &[Effect] = &[
    Effect { id: 4, name: "Onda", options: &["Para a direita", "Para a esquerda", "Para baixo", "Para cima"], color: true, speed: true },
    Effect { id: 5, name: "Ondulação", options: &[], color: true, speed: true },
    Effect { id: 6, name: "Luz estelar", options: &[], color: true, speed: true },
    Effect { id: 7, name: "Fluxo", options: &["Zigue-zague", "Circular"], color: true, speed: true },
    Effect { id: 8, name: "Sombra", options: &[], color: true, speed: true },
    Effect { id: 9, name: "Onda de montanha", options: &[], color: true, speed: true },
    Effect { id: 10, name: "Senoide", options: &[], color: true, speed: true },
    Effect { id: 11, name: "Primavera de cores", options: &["Para fora", "Para dentro"], color: true, speed: true },
    Effect { id: 19, name: "Rastro de neve", options: &[], color: true, speed: true },
    Effect { id: 12, name: "Onda floral", options: &["Para a direita", "Para a esquerda"], color: true, speed: true },
    Effect { id: 14, name: "Laser", options: &[], color: true, speed: true },
    Effect { id: 15, name: "Onda circular", options: &["Anti-horário", "Horário"], color: true, speed: true },
    Effect { id: 16, name: "Cruz colorida", options: &[], color: true, speed: true },
    Effect { id: 17, name: "Neve caindo", options: &[], color: true, speed: true },
    Effect { id: 18, name: "Meteoro", options: &[], color: true, speed: true },
    Effect { id: 1, name: "Sempre aceso", options: &[], color: true, speed: false },
    Effect { id: 2, name: "Respiração", options: &[], color: true, speed: true },
    Effect { id: 3, name: "Ciclo de cores", options: &[], color: false, speed: true },
    Effect { id: 13, name: "Personalizado", options: &["Padrão 1", "Padrão 2", "Padrão 3"], color: false, speed: false },
    Effect { id: 22, name: "Segue a música", options: &["Vertical", "Separado", "Cruzado"], color: true, speed: false },
    Effect { id: 21, name: "Sombra de luz", options: &[], color: false, speed: false },
];

pub const EFFECT_CUSTOM: u8 = 13;
pub const EFFECT_MUSIC: u8 = 22;
pub const EFFECT_SCREEN: u8 = 21;

pub fn effect_by_id(id: u8) -> Option<&'static Effect> {
    EFFECTS.iter().find(|e| e.id == id)
}

/// Nome de qualquer id que o firmware conhece (inclusive os que o original não mostra para o K86).
pub fn effect_name(id: u8) -> String {
    if let Some(e) = effect_by_id(id) {
        return e.name.to_string();
    }
    match id {
        0 => "Desligado".into(),
        20 => "Segue a música 3".into(),
        23 => "Trem".into(),
        24 => "Fogos".into(),
        _ => format!("Efeito {id}"),
    }
}

pub const MAX_SPEED_CONST: u8 = 5;
pub const MAX_BRIGHT: u8 = 4;
pub const MAX_SPEED: u8 = 4;
pub const MODE_DAZZLE: u8 = 8;
pub const MODE_NORMAL: u8 = 7;
pub const WHITE: u32 = 0xFFFFFF;
pub const WHITE_WIRE: u32 = 0xFAFFFA;

/// Cores predefinidas do firmware (nibble 0..6).
pub const PRESET_COLORS: [u32; 7] = [0xFF0000, 0xFF8000, 0xFFFF00, 0x00FF00, 0x00FFFF, 0x0000FF, 0xFF00FF];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LightSetting {
    pub effect: u8,
    pub option: u8,
    pub brightness: u8,
    pub speed: u8,
    pub rgb: u32,
    pub colorful: bool,
}

impl Default for LightSetting {
    fn default() -> Self {
        Self { effect: 2, option: 0, brightness: 4, speed: 3, rgb: WHITE, colorful: true }
    }
}

pub fn led_packet(l: &LightSetting) -> [u8; REPORT_LEN] {
    let mode = if l.colorful { MODE_DAZZLE } else { MODE_NORMAL };
    let mut opt = (l.option << 4) | mode;
    if l.effect == EFFECT_CUSTOM {
        opt = l.option << 4;
    }
    if l.effect == EFFECT_MUSIC || l.effect == 20 {
        opt = (l.option << 4) | if l.colorful { 0 } else { 4 };
    }
    if l.effect == EFFECT_SCREEN {
        opt = 0;
    }
    let speed = MAX_SPEED_CONST.saturating_sub(l.speed.min(MAX_SPEED));
    let mut rgb = l.rgb;
    if rgb == WHITE {
        rgb = WHITE_WIRE;
    }
    let (mut r, mut g, mut b) = ((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
    if l.effect == EFFECT_CUSTOM {
        (r, g, b) = (0, 200, 200);
    }
    finalize(&[CMD_SET_LED, l.effect, speed, l.brightness.min(MAX_BRIGHT), opt, r, g, b], Checksum::Bit8)
}

pub fn parse_led(e: &[u8]) -> Option<LightSetting> {
    if e.len() < 8 {
        return None;
    }
    let effect = e[1];
    let speed = MAX_SPEED_CONST.saturating_sub(e[2]).min(MAX_SPEED);
    let opt = e[4] >> 4;
    let mode = e[4] & 0x0F;
    let mut rgb = (e[5] as u32) << 16 | (e[6] as u32) << 8 | e[7] as u32;
    if mode != MODE_DAZZLE && mode != MODE_NORMAL {
        if let Some(c) = PRESET_COLORS.get(mode as usize) {
            rgb = *c;
        }
    }
    if rgb == WHITE_WIRE {
        rgb = WHITE;
    }
    let colorful = if effect == EFFECT_MUSIC || effect == 20 { mode == 0 } else { mode == MODE_DAZZLE };
    Some(LightSetting { effect, option: opt, brightness: e[3].min(MAX_BRIGHT), speed, rgb, colorful })
}

// ---------------------------------------------------------------- Matrizes

/// Pacotes para gravar a matriz de teclas (cmd 9) ou a camada Fn (cmd 16): 9 blocos de 56 bytes.
pub fn matrix_write_packets(cmd: u8, profile: u8, m: &[u8]) -> Vec<[u8; REPORT_LEN]> {
    (0..9u8)
        .map(|chunk| {
            let mut p = vec![cmd, profile, 248, 1, chunk, 0, 0, 0];
            let start = chunk as usize * 56;
            for i in 0..56 {
                p.push(m.get(start + i).copied().unwrap_or(0));
            }
            finalize(&p, Checksum::Bit7)
        })
        .collect()
}

pub fn userpic_write_packets(colors: &[u8]) -> Vec<[u8; REPORT_LEN]> {
    let size = 64 * ((MATRIX_LEN / 4 * 3) / 64); // 384
    (0..7u8)
        .map(|chunk| {
            let mut p = vec![CMD_SET_USERPIC, 0, (size & 0xFF) as u8, (size >> 8) as u8, chunk, 0, 0, 0];
            let start = chunk as usize * 56;
            for i in 0..56 {
                p.push(colors.get(start + i).copied().unwrap_or(0));
            }
            finalize(&p, Checksum::Bit7)
        })
        .collect()
}

pub fn sleep_packet(s: &SleepTimes) -> [u8; REPORT_LEN] {
    let mut p = [0u8; 16];
    p[0] = CMD_SET_SLEEP;
    p[8..10].copy_from_slice(&s.sleep_bt.to_le_bytes());
    p[10..12].copy_from_slice(&s.sleep_24.to_le_bytes());
    p[12..14].copy_from_slice(&s.deep_bt.to_le_bytes());
    p[14..16].copy_from_slice(&s.deep_24.to_le_bytes());
    finalize(&p, Checksum::Bit7)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SleepTimes {
    pub sleep_bt: u16,
    pub sleep_24: u16,
    pub deep_bt: u16,
    pub deep_24: u16,
}

impl Default for SleepTimes {
    fn default() -> Self {
        Self { sleep_bt: 120, sleep_24: 120, deep_bt: 28 * 60, deep_24: 28 * 60 }
    }
}

pub const SLEEP_RANGE: (u16, u16) = (60, 3600);
pub const DEEP_RANGE: (u16, u16) = (600, 3600);
pub const DEBOUNCE_RANGE: (u8, u8) = (1, 10);

pub fn parse_sleep(e: &[u8]) -> SleepTimes {
    SleepTimes { sleep_bt: u16le(e, 1), sleep_24: u16le(e, 3), deep_bt: u16le(e, 5), deep_24: u16le(e, 7) }
}

// ---------------------------------------------------------------- Macros

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MacroEvent {
    Key { hid: u8, down: bool, delay: u16 },
    Mouse { button: u8, down: bool, delay: u16 },
    Move { dx: i8, dy: i8, delay: u16 },
}

impl MacroEvent {
    pub fn delay(&self) -> u16 {
        match *self {
            MacroEvent::Key { delay, .. } | MacroEvent::Mouse { delay, .. } | MacroEvent::Move { delay, .. } => delay,
        }
    }
    pub fn set_delay(&mut self, d: u16) {
        match self {
            MacroEvent::Key { delay, .. } | MacroEvent::Mouse { delay, .. } | MacroEvent::Move { delay, .. } => *delay = d,
        }
    }
}

/// Modo de repetição gravado no código da tecla `[9, modo, índice, 0]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MacroMode {
    RepeatTimes,
    Toggle,
    WhileHeld,
}

impl MacroMode {
    pub fn byte(self) -> u8 {
        match self {
            MacroMode::RepeatTimes => 0,
            MacroMode::Toggle => 1,
            MacroMode::WhileHeld => 2,
        }
    }
    pub fn from_byte(b: u8) -> Self {
        match b {
            1 => MacroMode::Toggle,
            2 => MacroMode::WhileHeld,
            _ => MacroMode::RepeatTimes,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            MacroMode::RepeatTimes => "Repetir N vezes",
            MacroMode::Toggle => "Liga/desliga com a tecla",
            MacroMode::WhileHeld => "Repetir enquanto segurar",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Macro {
    pub name: String,
    pub repeat: u16,
    pub events: Vec<MacroEvent>,
}

impl Default for Macro {
    fn default() -> Self {
        Self { name: String::new(), repeat: 1, events: Vec::new() }
    }
}

fn push_delay(out: &mut Vec<u8>, down: bool, d: u16) {
    if d <= 127 {
        out.push(if down { d as u8 + 128 } else { d as u8 });
    } else {
        out.push(if down { 128 } else { 0 });
        out.extend_from_slice(&d.to_le_bytes());
    }
}

pub fn encode_event(ev: &MacroEvent) -> Vec<u8> {
    let mut out = Vec::new();
    match *ev {
        MacroEvent::Key { hid, down, delay } => {
            out.push(hid);
            push_delay(&mut out, down, delay.max(1));
        }
        MacroEvent::Mouse { button, down, delay } => {
            out.push(240 + button.min(4));
            push_delay(&mut out, down, delay.max(1));
        }
        MacroEvent::Move { dx, dy, delay } => {
            let d = delay.max(1);
            out.push(249);
            out.push(if d <= 127 { d as u8 } else { 0 });
            out.push(dx as u8);
            out.push(dy as u8);
            if d > 127 {
                out.extend_from_slice(&d.to_le_bytes());
            }
        }
    }
    out
}

/// Bytes usados pela macro (inclui os 2 bytes de repetição).
pub fn macro_size(m: &Macro) -> usize {
    2 + m.events.iter().map(|e| encode_event(e).len()).sum::<usize>()
}

pub fn encode_macro(m: &Macro) -> Option<[u8; MACRO_LEN]> {
    let mut buf = [0u8; MACRO_LEN];
    buf[0..2].copy_from_slice(&m.repeat.to_le_bytes());
    let mut pos = 2;
    for ev in &m.events {
        let b = encode_event(ev);
        if pos + b.len() > MACRO_LEN {
            return None;
        }
        buf[pos..pos + b.len()].copy_from_slice(&b);
        pos += b.len();
    }
    Some(buf)
}

pub fn macro_write_packets(index: u8, data: &[u8; MACRO_LEN]) -> Vec<[u8; REPORT_LEN]> {
    let used = (0..5).filter(|s| data[s * 56..((s + 1) * 56).min(MACRO_LEN)].iter().any(|b| *b != 0)).count();
    let used = used.max(1);
    (0..used)
        .map(|s| {
            let mut p = vec![CMD_SET_MACRO, index, s as u8, 56, (s == used - 1) as u8, 0, 0, 0];
            for i in 0..56 {
                p.push(data.get(s * 56 + i).copied().unwrap_or(0));
            }
            finalize(&p, Checksum::Bit7)
        })
        .collect()
}

pub fn decode_macro(t: &[u8]) -> Macro {
    let mut m = Macro { repeat: u16le(t, 0), ..Default::default() };
    let mut i = 2usize;
    while i + 4 <= t.len() {
        let s = &t[i..i + 4];
        if s == [0, 0, 0, 0] {
            break;
        }
        if s[0] == 249 {
            let mut used = 4;
            let delay = if s[1] != 0 {
                (s[1] >> 1) as u16
            } else {
                used = 6;
                u16le(t, i + 4)
            };
            m.events.push(MacroEvent::Move { dx: s[2] as i8, dy: s[3] as i8, delay });
            i += used;
        } else {
            let down = s[1] > 127;
            let (delay, used) = if s[1] & 127 != 0 { ((s[1] & 127) as u16, 2) } else { (u16le(s, 2), 4) };
            if (4..=239).contains(&s[0]) {
                m.events.push(MacroEvent::Key { hid: s[0], down, delay });
            } else if (240..=244).contains(&s[0]) {
                m.events.push(MacroEvent::Mouse { button: s[0] - 240, down, delay });
            }
            i += used;
        }
    }
    m
}

// ---------------------------------------------------------------- Ações de tecla

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    Combo { modifier: u8, key: u8, key2: u8 },
    Disabled,
    Mouse { code: u8, extra: u8 },
    Media(u16),
    System(u8),
    Fn,
    Macro { mode: MacroMode, index: u8 },
    Raw([u8; 4]),
}

impl KeyAction {
    pub fn to_bytes(self) -> [u8; 4] {
        match self {
            KeyAction::Combo { modifier, key, key2 } => [0, modifier, key, key2],
            KeyAction::Disabled => [0, 0, 0, 0],
            KeyAction::Mouse { code, extra } => [1, 0, code, extra],
            KeyAction::Media(u) => [3, 0, (u & 0xFF) as u8, (u >> 8) as u8],
            KeyAction::System(c) => [2, 0, c, 0],
            KeyAction::Fn => [10, 1, 0, 0],
            KeyAction::Macro { mode, index } => [9, mode.byte(), index, 0],
            KeyAction::Raw(b) => b,
        }
    }
    pub fn from_bytes(b: [u8; 4]) -> Self {
        match b {
            [0, 0, 0, 0] => KeyAction::Disabled,
            [0, m, k, k2] => KeyAction::Combo { modifier: m, key: k, key2: k2 },
            [1, 0, c, x] => KeyAction::Mouse { code: c, extra: x },
            [3, 0, lo, hi] => KeyAction::Media(lo as u16 | (hi as u16) << 8),
            [2, 0, c, 0] => KeyAction::System(c),
            [10, 1, 0, 0] => KeyAction::Fn,
            [9, mode, idx, _] => KeyAction::Macro { mode: MacroMode::from_byte(mode), index: idx },
            other => KeyAction::Raw(other),
        }
    }
}

// ---------------------------------------------------------------- Tela

#[derive(Clone, Debug)]
pub struct ScreenFrame {
    pub left: u16,
    pub top: u16,
    pub right: u16,
    pub bottom: u16,
    pub data: Vec<u8>,
}

pub fn screen_prepare_packet(current: u8, frames: u8, delay: u8, f: &ScreenFrame) -> [u8; REPORT_LEN] {
    let s = f.data.len() as u32;
    let mut i = [0u8; 19];
    i[0] = CMD_SCREEN_PREPARE;
    i[1] = current;
    i[2] = frames;
    i[3] = delay;
    i[4] = (s & 0xFF) as u8;
    i[5] = ((s & 0xFFFF) >> 8) as u8;
    i[8] = (f.left & 0xFF) as u8;
    i[9] = (f.top & 0xFF) as u8;
    i[10] = (f.right & 0xFF) as u8;
    i[11] = (f.bottom & 0xFF) as u8;
    i[12] = (f.left >> 8) as u8;
    i[13] = (f.top >> 8) as u8;
    i[14] = (f.right >> 8) as u8;
    i[15] = (f.bottom >> 8) as u8;
    i[16] = ((s & 0xFF_FFFF) >> 16) as u8;
    i[17] = (s >> 24) as u8;
    i[18] = 0;
    finalize(&i, Checksum::Bit7)
}

pub fn screen_data_packets(current: u8, frames: u8, delay: u8, data: &[u8]) -> Vec<[u8; REPORT_LEN]> {
    let n = data.len().div_ceil(56);
    (0..n)
        .map(|c| {
            let chunk = &data[c * 56..((c + 1) * 56).min(data.len())];
            let mut p = vec![CMD_SCREEN_DATA, current, frames, delay, (c & 0xFF) as u8, (c >> 8) as u8, chunk.len() as u8, 0];
            p.extend_from_slice(chunk);
            p.resize(64, 0);
            finalize(&p, Checksum::Bit7)
        })
        .collect()
}

pub fn clock_packet(year: u16, month: u8, day: u8, h: u8, m: u8, s: u8) -> [u8; REPORT_LEN] {
    let mut p = [0u8; 15];
    p[0] = CMD_SCREEN_CLOCK;
    p[8] = (year >> 8) as u8;
    p[9] = (year & 0xFF) as u8;
    p[10] = month;
    p[11] = day;
    p[12] = h;
    p[13] = m;
    p[14] = s;
    finalize(&p, Checksum::Bit7)
}

pub fn erase_ok(r: &[u8]) -> bool {
    r.len() >= 5 && r[0] == CMD_SCREEN_ERASE && r[1] == 170 && r[2] == 170 && r[3] == 85 && r[4] == 85
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksum_matches_real_keyboard() {
        // O teclado devolve no byte 7 o checksum do pedido: "8f .. 70", "80 .. 7f", "91 .. 6e".
        assert_eq!(simple(&[0x8f])[7], 0x70);
        assert_eq!(simple(&[0x80])[7], 0x7f);
        assert_eq!(simple(&[0x91])[7], 0x6e);
    }

    #[test]
    fn led_roundtrip_real_reply() {
        let r = [0x87, 0x02, 0x02, 0x04, 0x08, 0xff, 0xff, 0xff];
        let l = parse_led(&r).unwrap();
        assert_eq!(l.effect, 2);
        assert_eq!(l.speed, 3);
        assert_eq!(l.brightness, 4);
        assert!(l.colorful);
        let p = led_packet(&LightSetting { rgb: 0xFF0000, ..l });
        assert_eq!(&p[0..8], &[7, 2, 2, 4, 8, 255, 0, 0]);
        assert_eq!(p[8], 255 - ((7u32 + 2 + 2 + 4 + 8 + 255) & 255) as u8);
    }

    #[test]
    fn macro_roundtrip() {
        let m = Macro {
            name: "x".into(),
            repeat: 3,
            events: vec![
                MacroEvent::Key { hid: 4, down: true, delay: 20 },
                MacroEvent::Key { hid: 4, down: false, delay: 300 },
                MacroEvent::Mouse { button: 0, down: true, delay: 10 },
                MacroEvent::Mouse { button: 0, down: false, delay: 10 },
            ],
        };
        let b = encode_macro(&m).unwrap();
        let d = decode_macro(&b);
        assert_eq!(d.repeat, 3);
        assert_eq!(d.events, m.events);
    }

    #[test]
    fn mouse_move_matches_original_encoder() {
        // Ca.macroEventToByte: [249, atraso (<=127) ou 0, dx, dy, (lo, hi se >127)].
        assert_eq!(encode_event(&MacroEvent::Move { dx: -3, dy: 5, delay: 40 }), vec![249, 40, 253, 5]);
        assert_eq!(encode_event(&MacroEvent::Move { dx: 1, dy: 0, delay: 300 }), vec![249, 0, 1, 0, 44, 1]);
        // K.buffToMacroEvents lê o atraso curto como byte >> 1 (peculiaridade do próprio original, copiada igual).
        let mut buf = vec![1, 0];
        buf.extend(encode_event(&MacroEvent::Move { dx: -3, dy: 5, delay: 40 }));
        buf.extend(encode_event(&MacroEvent::Move { dx: 1, dy: 0, delay: 300 }));
        buf.resize(MACRO_LEN, 0);
        let d = decode_macro(&buf);
        assert_eq!(d.events, vec![MacroEvent::Move { dx: -3, dy: 5, delay: 20 }, MacroEvent::Move { dx: 1, dy: 0, delay: 300 }]);
    }

    #[test]
    fn real_sleep_reply() {
        let s = parse_sleep(&[0x92, 0xb4, 0, 0xb4, 0, 0x54, 6, 0x54, 6]);
        assert_eq!(s.sleep_bt, 180);
        assert_eq!(s.deep_24, 1620);
    }
}
