//! Modos de luz "ao vivo": o teclado acende conforme o som do computador ("Segue a música")
//! ou conforme a cor da tela ("Cor da tela"). As contas seguem o programa auxiliar do original
//! (iot_driver.exe); os endereços de cada regra estão em MECHANICS.md.

use crate::protocol::REPORT_LEN;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Comando que leva as barras de som ao teclado (FEA_CMD_SET_AUDIO, tabela CMDList em 0x8e50b0).
pub const CMD_SET_AUDIO: u8 = 0x0D;
/// Comando que leva a cor da tela ao teclado (FEA_CMD_SET_WINDOS, usado por sub_5633b0).
pub const CMD_SET_SCREEN_COLOR: u8 = 0x0E;
/// Intervalo do modo música: 20 ms (sub_4f5330, espera de 20 000 000 ns).
pub const MUSIC_INTERVAL: Duration = Duration::from_millis(20);
/// Intervalo do modo cor da tela: 30 ms (sub_4f5170, espera de 30 000 000 ns).
pub const SCREEN_INTERVAL: Duration = Duration::from_millis(30);
/// Depois de uma falha ao ler a tela o original espera 300 ms (sub_5af170).
pub const SCREEN_RETRY: Duration = Duration::from_millis(300);
/// Amostras guardadas (0x800, sub_5a1d70) e amostras analisadas (as últimas 0x400, sub_5b2860).
pub const RING_LEN: usize = 2048;
pub const FFT_LEN: usize = 1024;
/// Quantidade de barras mandadas ao teclado (vetor de 0x20 posições criado em sub_5a1d70).
pub const BANDS: usize = 32;
const GAIN: f32 = 5000.0; // 0x8e8cd8
const DECAY: f64 = 0.84; // 0x8e8cd0
const LEVELS: f64 = 6.0; // 0x8e6360
const LEVEL_DIV: f64 = 200.0; // 0x8e6368
/// A tela é lida num quadrado central de lado min(largura, altura) − 100 (sub_5b01d0).
const SCREEN_MARGIN: u32 = 100;

/// Qual modo ao vivo cada efeito de luz pede (tabela em 0x8e628c usada por sub_5640c0):
/// efeito 20 → Music1, 21 → Screen, 22 → Music2; os outros param a transmissão.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveMode {
    Music,
    Screen,
}

pub fn mode_for_effect(effect: u8) -> Option<LiveMode> {
    match effect {
        20 | 22 => Some(LiveMode::Music),
        21 => Some(LiveMode::Screen),
        _ => None,
    }
}

// ---------------------------------------------------------------- Som → barras

/// Janela de Hann: w(i) = 0,5 · (1 − cos(2π·i/N)) (sub_6ef790).
fn hann(samples: &[f32]) -> Vec<f32> {
    let n = samples.len() as f32;
    samples
        .iter()
        .enumerate()
        .map(|(i, s)| (1.0 - (i as f32 * std::f32::consts::TAU / n).cos()) * 0.5 * s)
        .collect()
}

/// Módulo de cada faixa de frequência (0..=N/2) de uma FFT de N pontos (N potência de 2),
/// sem nenhuma escala, como samples_fft_to_spectrum sem função de escala (sub_6f137c).
fn magnitudes(samples: &[f32]) -> Vec<f32> {
    let n = samples.len();
    debug_assert!(n.is_power_of_two());
    let mut re: Vec<f32> = samples.to_vec();
    let mut im = vec![0f32; n];
    // Reordenação por bits invertidos.
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -std::f64::consts::TAU / len as f64;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = (ang * k as f64).sin_cos();
                let (wr, wi) = (c as f32, s as f32);
                let (a, b) = (start + k, start + k + len / 2);
                let tr = re[b] * wr - im[b] * wi;
                let ti = re[b] * wi + im[b] * wr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len <<= 1;
    }
    (0..=n / 2).map(|k| (re[k] * re[k] + im[k] * im[k]).sqrt()).collect()
}

/// Barras do modo música com o "pico que cai devagar" do original (sub_5b2860).
pub struct MusicBands {
    prev: [f64; BANDS],
}

impl Default for MusicBands {
    fn default() -> Self {
        Self { prev: [0.0; BANDS] }
    }
}

impl MusicBands {
    /// Recebe as últimas 1024 amostras (mono, −1..1) e devolve 32 barras de 0 a 6.
    pub fn update(&mut self, samples: &[f32]) -> [u8; BANDS] {
        let mags = magnitudes(&hann(samples));
        // O original passa a escala `divide_by_N` (sub_5a3560, chamada por sub_6f1350 com a tabela
        // 0x8ea794): cada valor do espectro é dividido pelo número de amostras (1,0 se for zero).
        let n = if samples.is_empty() { 1.0 } else { samples.len() as f32 };
        let mut out = [0u8; BANDS];
        for i in 0..BANDS.min(mags.len()) {
            // nível = máx(atual / N × 5000, anterior × 0,84)
            let now = mags[i] / n * GAIN;
            let fall = (self.prev[i] * DECAY) as f32;
            let level = if now <= fall { fall } else { now } as f64;
            self.prev[i] = level;
            out[i] = level_byte(level);
        }
        out
    }
}

/// round(nível × 6 / 200), no máximo 6.
fn level_byte(level: f64) -> u8 {
    let v = (level * LEVELS / LEVEL_DIV).round();
    if v < LEVELS {
        v.clamp(0.0, 255.0) as u8
    } else {
        6
    }
}

/// Pacote das barras: [0x0D, 7 bytes zero, 32 barras] (sub_5638f0, caminho do teclado comum).
pub fn audio_packet(bands: &[u8; BANDS]) -> [u8; REPORT_LEN] {
    let mut p = [0u8; REPORT_LEN];
    p[0] = CMD_SET_AUDIO;
    p[8..8 + BANDS].copy_from_slice(bands);
    p
}

// ---------------------------------------------------------------- Tela → cor

/// Cor média da tela como o original calcula (sub_5b01d0). `bgra`: pixels B,G,R,A linha a linha.
/// Lê quatro linhas dentro do quadrado central de lado min(l, a) − 100: a diagonal, a mesma
/// diagonal lida pelo outro lado da imagem, a coluna do meio e a linha do meio. A cor final é a
/// média das quatro (soma >> 2).
pub fn screen_color(bgra: &[u8], w: u32, h: u32) -> Option<[u8; 3]> {
    let (w, h) = (w as usize, h as usize);
    if bgra.len() < w * h * 4 {
        return None;
    }
    let m = w.min(h);
    if m <= SCREEN_MARGIN as usize {
        return None;
    }
    let mx = (w - m) + SCREEN_MARGIN as usize;
    let my = (h - m) + SCREEN_MARGIN as usize;
    let side = m - SCREEN_MARGIN as usize;
    let (x0, y0) = (mx / 2, my / 2);
    let last = w * h - 1;
    let px = |i: usize| -> [u64; 3] {
        let o = i * 4;
        [bgra[o + 2] as u64, bgra[o + 1] as u64, bgra[o] as u64]
    };
    let avg = |sum: [u64; 3]| -> [u32; 3] {
        let f = |v: u64| ((v as f32) / side as f32).clamp(0.0, 255.0) as u8 as u32;
        [f(sum[0]), f(sum[1]), f(sum[2])]
    };
    let mut lines = [[0u64; 3]; 4];
    for i in 0..side {
        let diag = (y0 + i) * w + x0 + i;
        let col = (y0 + i) * w + w / 2;
        let row = (w * h) / 2 + x0 + i;
        for (k, idx) in [diag, last.saturating_sub(diag), col, row].into_iter().enumerate() {
            let p = px(idx.min(last));
            for c in 0..3 {
                lines[k][c] += p[c];
            }
        }
    }
    let a: Vec<[u32; 3]> = lines.iter().map(|s| avg(*s)).collect();
    Some([0, 1, 2].map(|c| ((a[0][c] + a[1][c] + a[2][c] + a[3][c]) >> 2) as u8))
}

/// Pacote da cor: [0x0E, R, G, B] (sub_5633b0 junta o comando aos 3 bytes da cor).
pub fn screen_packet(rgb: [u8; 3]) -> [u8; REPORT_LEN] {
    let mut p = [0u8; REPORT_LEN];
    p[0] = CMD_SET_SCREEN_COLOR;
    p[1..4].copy_from_slice(&rgb);
    p
}

// ---------------------------------------------------------------- Captura do som

/// Escuta o som do computador. No Windows grava o que sai nos alto-falantes (como o original);
/// no Linux e no macOS escuta a entrada de som padrão do sistema.
pub struct AudioTap {
    _stream: cpal::Stream,
    ring: Arc<Mutex<VecDeque<f32>>>,
}

impl AudioTap {
    pub fn start() -> Result<Self, String> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        let host = cpal::default_host();
        let (device, config) = if cfg!(target_os = "windows") {
            let d = host.default_output_device().ok_or("nenhuma saída de som encontrada")?;
            let c = d.default_output_config().map_err(|e| e.to_string())?;
            (d, c)
        } else {
            let d = host.default_input_device().ok_or("nenhuma entrada de som encontrada")?;
            let c = d.default_input_config().map_err(|e| e.to_string())?;
            (d, c)
        };
        let channels = config.channels().max(1) as usize;
        let ring = Arc::new(Mutex::new(VecDeque::from(vec![0f32; RING_LEN])));
        let push = {
            let ring = ring.clone();
            move |mono: &mut dyn Iterator<Item = f32>| {
                if let Ok(mut r) = ring.lock() {
                    for s in mono {
                        if r.len() == RING_LEN {
                            r.pop_front();
                        }
                        r.push_back(s);
                    }
                }
            }
        };
        let err = |e| eprintln!("som: {e}");
        let cfg: cpal::StreamConfig = config.clone().into();
        let stream = match config.sample_format() {
            cpal::SampleFormat::F32 => device.build_input_stream(
                &cfg,
                move |d: &[f32], _: &_| push(&mut d.chunks(channels).map(|f| f.iter().sum::<f32>() / f.len() as f32)),
                err,
                None,
            ),
            cpal::SampleFormat::I16 => device.build_input_stream(
                &cfg,
                move |d: &[i16], _: &_| {
                    push(&mut d.chunks(channels).map(|f| f.iter().map(|s| *s as f32 / 32768.0).sum::<f32>() / f.len() as f32))
                },
                err,
                None,
            ),
            cpal::SampleFormat::U16 => device.build_input_stream(
                &cfg,
                move |d: &[u16], _: &_| {
                    push(&mut d.chunks(channels).map(|f| {
                        f.iter().map(|s| (*s as f32 - 32768.0) / 32768.0).sum::<f32>() / f.len() as f32
                    }))
                },
                err,
                None,
            ),
            other => return Err(format!("formato de som não suportado: {other:?}")),
        }
        .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Self { _stream: stream, ring })
    }

    /// As últimas 1024 amostras.
    pub fn last_samples(&self) -> Vec<f32> {
        let r = self.ring.lock().map(|r| r.clone()).unwrap_or_default();
        let skip = r.len().saturating_sub(FFT_LEN);
        let mut v: Vec<f32> = r.into_iter().skip(skip).collect();
        v.resize(FFT_LEN, 0.0);
        v
    }
}

// ---------------------------------------------------------------- Captura da tela

/// Lê a tela principal como pixels B,G,R,A.
pub fn grab_screen() -> Result<(Vec<u8>, u32, u32), String> {
    grab_impl()
}

#[cfg(target_os = "linux")]
fn grab_impl() -> Result<(Vec<u8>, u32, u32), String> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ConnectionExt, ImageFormat};
    let (conn, screen_num) = x11rb::connect(None).map_err(|e| format!("tela (X11): {e}"))?;
    let screen = &conn.setup().roots[screen_num];
    let (w, h) = (screen.width_in_pixels, screen.height_in_pixels);
    let img = conn
        .get_image(ImageFormat::Z_PIXMAP, screen.root, 0, 0, w, h, !0)
        .map_err(|e| e.to_string())?
        .reply()
        .map_err(|e| format!("tela (X11): {e}"))?;
    if img.depth < 24 || img.data.len() < w as usize * h as usize * 4 {
        return Err("formato de tela não suportado".into());
    }
    Ok((img.data, w as u32, h as u32))
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn grab_impl() -> Result<(Vec<u8>, u32, u32), String> {
    let monitors = xcap::Monitor::all().map_err(|e| e.to_string())?;
    let m = monitors
        .iter()
        .find(|m| m.is_primary().unwrap_or(false))
        .or(monitors.first())
        .ok_or("nenhuma tela encontrada")?;
    let img = m.capture_image().map_err(|e| e.to_string())?;
    let (w, h) = img.dimensions();
    let mut data = img.into_raw();
    for px in data.chunks_mut(4) {
        px.swap(0, 2); // RGBA → BGRA
    }
    Ok((data, w, h))
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
fn grab_impl() -> Result<(Vec<u8>, u32, u32), String> {
    Err("captura de tela indisponível neste sistema".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effects_map_like_original_table() {
        assert_eq!(mode_for_effect(20), Some(LiveMode::Music));
        assert_eq!(mode_for_effect(21), Some(LiveMode::Screen));
        assert_eq!(mode_for_effect(22), Some(LiveMode::Music));
        assert_eq!(mode_for_effect(7), None);
    }

    #[test]
    fn level_bytes_round_and_cap_at_six() {
        assert_eq!(level_byte(0.0), 0);
        assert_eq!(level_byte(16.0), 0); // 0,48 → 0
        assert_eq!(level_byte(17.0), 1); // 0,51 → 1
        assert_eq!(level_byte(100.0), 3);
        assert_eq!(level_byte(183.0), 5); // 5,49 → 5
        assert_eq!(level_byte(184.0), 6);
        assert_eq!(level_byte(1e9), 6);
    }

    #[test]
    fn fft_finds_a_pure_tone() {
        // Seno exatamente na faixa 8: o módulo da faixa 8 deve ser N/2 (sem janela).
        let n = FFT_LEN;
        let s: Vec<f32> = (0..n).map(|i| (std::f32::consts::TAU * 8.0 * i as f32 / n as f32).sin()).collect();
        let m = magnitudes(&s);
        assert_eq!(m.len(), n / 2 + 1);
        assert!((m[8] - n as f32 / 2.0).abs() < 0.5, "{}", m[8]);
        assert!(m[20] < 0.01);
    }

    #[test]
    fn silence_gives_zero_bars_and_peaks_fall_by_084() {
        let mut b = MusicBands::default();
        assert_eq!(b.update(&vec![0.0; FFT_LEN]), [0; BANDS]);
        let n = FFT_LEN;
        let tone: Vec<f32> = (0..n).map(|i| 0.5 * (std::f32::consts::TAU * 4.0 * i as f32 / n as f32).sin()).collect();
        let loud = b.update(&tone);
        assert_eq!(loud[4], 6);
        let before = b.prev[4];
        b.update(&vec![0.0; FFT_LEN]);
        assert!((b.prev[4] - before * 0.84).abs() / before < 1e-5);
    }

    #[test]
    fn audio_packet_layout() {
        let mut bands = [0u8; BANDS];
        bands[0] = 3;
        bands[31] = 6;
        let p = audio_packet(&bands);
        assert_eq!(p[0], 0x0D);
        assert_eq!(&p[1..8], &[0; 7]);
        assert_eq!(p[8], 3);
        assert_eq!(p[39], 6);
        assert!(p[40..].iter().all(|b| *b == 0));
    }

    #[test]
    fn solid_screen_gives_its_colour() {
        let (w, h) = (320u32, 200u32);
        let mut img = Vec::new();
        for _ in 0..w * h {
            img.extend_from_slice(&[30, 120, 200, 255]); // B, G, R, A
        }
        assert_eq!(screen_color(&img, w, h), Some([200, 120, 30]));
        assert_eq!(screen_packet([200, 120, 30])[..4], [0x0E, 200, 120, 30]);
        assert_eq!(screen_color(&img, 100, 100), None);
    }
}

#[cfg(test)]
mod scale_tests {
    /// Com a escala divide_by_N do original, um tom de amplitude 0,1 dá uma barra média (≈125 → 4)
    /// e um chiado baixo não acende nada; sem a escala tudo ficaria no máximo (6).
    #[test]
    fn levels_use_divide_by_n_scaling() {
        let mut b = super::MusicBands::default();
        let tone: Vec<f32> = (0..1024).map(|i| 0.1 * (2.0 * std::f32::consts::PI * 8.0 * i as f32 / 1024.0).sin()).collect();
        let bars = b.update(&tone);
        assert_eq!(bars[8], 4, "{bars:?}");
        assert!(bars.iter().enumerate().all(|(i, v)| i == 7 || i == 8 || i == 9 || *v == 0), "{bars:?}");
        let mut b = super::MusicBands::default();
        let mut x: u32 = 12345;
        let hiss: Vec<f32> = (0..1024)
            .map(|_| {
                x = x.wrapping_mul(1664525).wrapping_add(1013904223);
                ((x >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0) * 0.01
            })
            .collect();
        assert!(b.update(&hiss).iter().all(|v| *v == 0));
    }
}
