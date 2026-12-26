//! Conversão de imagem/GIF para o formato da tela do teclado (240×135, RGB565, coluna por coluna).

use crate::protocol::{ScreenFrame, GIF_MAX_FRAMES, SCREEN_H, SCREEN_W};
use image::{imageops::FilterType, AnimationDecoder, RgbaImage};
use std::path::Path;

/// Uma imagem já encaixada na tela (240×135, RGB sem transparência).
#[derive(Clone)]
pub struct Canvas {
    pub rgb: Vec<[u8; 3]>, // SCREEN_W * SCREEN_H
}

impl Canvas {
    pub fn get(&self, x: u32, y: u32) -> [u8; 3] {
        self.rgb[(y * SCREEN_W + x) as usize]
    }
}

pub struct Loaded {
    pub frames: Vec<Canvas>,
    pub delays_ms: Vec<u32>,
    pub animated: bool,
    pub truncated: bool,
}

/// Encaixa mantendo a proporção e centraliza, igual a `ri.calculateAutoSize`.
fn fit(img: &RgbaImage) -> Canvas {
    let (n, a) = (img.width().max(1) as f64, img.height().max(1) as f64);
    let (i, r) = (SCREEN_W as f64, SCREEN_H as f64);
    let (w, h) = if i / r < n / a { (i, (i * (a / n)).ceil()) } else { ((r * (n / a)).ceil(), r) };
    let (w, h) = (w.max(1.0) as u32, h.max(1.0) as u32);
    let x0 = ((i - w as f64) / 2.0).round() as i64;
    let y0 = ((r - h as f64) / 2.0).round() as i64;
    let scaled = image::imageops::resize(img, w, h, FilterType::Triangle);
    let mut rgb = vec![[0u8; 3]; (SCREEN_W * SCREEN_H) as usize];
    for (x, y, p) in scaled.enumerate_pixels() {
        let (tx, ty) = (x as i64 + x0, y as i64 + y0);
        if tx < 0 || ty < 0 || tx >= SCREEN_W as i64 || ty >= SCREEN_H as i64 {
            continue;
        }
        // Fundo preto: a transparência vira preto, como no canvas do original.
        let al = p[3] as u32;
        let c = [(p[0] as u32 * al / 255) as u8, (p[1] as u32 * al / 255) as u8, (p[2] as u32 * al / 255) as u8];
        rgb[(ty as u32 * SCREEN_W + tx as u32) as usize] = c;
    }
    Canvas { rgb }
}

pub fn load(path: &Path) -> Result<Loaded, String> {
    let is_gif = path.extension().map(|e| e.eq_ignore_ascii_case("gif")).unwrap_or(false);
    if is_gif {
        let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let dec = image::codecs::gif::GifDecoder::new(std::io::BufReader::new(f)).map_err(|e| e.to_string())?;
        let mut frames = Vec::new();
        let mut delays = Vec::new();
        let mut truncated = false;
        for fr in dec.into_frames() {
            let fr = fr.map_err(|e| e.to_string())?;
            if frames.len() >= GIF_MAX_FRAMES {
                truncated = true;
                break;
            }
            let (num, den) = fr.delay().numer_denom_ms();
            delays.push(if den == 0 { 0 } else { num / den });
            frames.push(fit(fr.buffer()));
        }
        if frames.is_empty() {
            return Err("o GIF não tem quadros".into());
        }
        let animated = frames.len() > 1;
        return Ok(Loaded { frames, delays_ms: delays, animated, truncated });
    }
    let img = image::open(path).map_err(|e| e.to_string())?.to_rgba8();
    Ok(Loaded { frames: vec![fit(&img)], delays_ms: vec![0], animated: false, truncated: false })
}

/// Caixa dos pixels não pretos (direita/baixo exclusivos), igual a `ri.calculateDataPos`.
pub fn bbox(c: &Canvas) -> (u16, u16, u16, u16) {
    let (mut l, mut t, mut r, mut b) = (u32::MAX, u32::MAX, 0u32, 0u32);
    let mut any = false;
    for y in 0..SCREEN_H {
        for x in 0..SCREEN_W {
            if c.get(x, y) != [0, 0, 0] {
                any = true;
                l = l.min(x);
                t = t.min(y);
                r = r.max(x);
                b = b.max(y);
            }
        }
    }
    if !any {
        return (0, 0, 0, 0);
    }
    (l as u16, t as u16, (r + 1) as u16, (b + 1) as u16)
}

pub fn rgb565(p: [u8; 3]) -> u16 {
    ((p[0] as u16 >> 3) << 11) | ((p[1] as u16 >> 2) << 5) | (p[2] as u16 >> 3)
}

/// Pixels da caixa, coluna por coluna, RGB565 big-endian (`ri.cImageDataToScreenData`, "col").
pub fn encode(c: &Canvas, bx: (u16, u16, u16, u16)) -> Vec<u8> {
    let (l, t, r, b) = bx;
    let mut out = Vec::with_capacity((r - l) as usize * (b - t) as usize * 2);
    for x in l..r {
        for y in t..b {
            let v = rgb565(c.get(x as u32, y as u32));
            out.push((v >> 8) as u8);
            out.push((v & 0xFF) as u8);
        }
    }
    out
}

/// Imagem parada: um quadro com a sua própria caixa.
pub fn still_frame(c: &Canvas) -> ScreenFrame {
    let bx = bbox(c);
    ScreenFrame { left: bx.0, top: bx.1, right: bx.2, bottom: bx.3, data: encode(c, bx) }
}

/// Animação: a caixa é a união das caixas de todos os quadros.
pub fn gif_frames(frames: &[Canvas]) -> Vec<ScreenFrame> {
    let boxes: Vec<_> = frames.iter().map(bbox).collect();
    let u = (
        boxes.iter().map(|b| b.0).min().unwrap_or(0),
        boxes.iter().map(|b| b.1).min().unwrap_or(0),
        boxes.iter().map(|b| b.2).max().unwrap_or(0),
        boxes.iter().map(|b| b.3).max().unwrap_or(0),
    );
    frames
        .iter()
        .map(|c| ScreenFrame { left: u.0, top: u.1, right: u.2, bottom: u.3, data: encode(c, u) })
        .collect()
}

pub fn to_color_image(c: &Canvas) -> egui::ColorImage {
    let px: Vec<egui::Color32> = c.rgb.iter().map(|p| egui::Color32::from_rgb(p[0], p[1], p[2])).collect();
    egui::ColorImage::new([SCREEN_W as usize, SCREEN_H as usize], px)
}

/// Imagem de demonstração (gradiente com faixas), usada na foto de tela e quando nada foi carregado.
pub fn demo_canvas() -> Canvas {
    let mut rgb = vec![[0u8; 3]; (SCREEN_W * SCREEN_H) as usize];
    for y in 0..SCREEN_H {
        for x in 0..SCREEN_W {
            let fx = x as f32 / SCREEN_W as f32;
            let fy = y as f32 / SCREEN_H as f32;
            let r = (116.0 + 120.0 * fx) as u8;
            let g = (235.0 - 90.0 * fy) as u8;
            let b = (213.0 + 40.0 * fy) as u8;
            let stripe = ((x + y) / 18) % 2 == 0;
            rgb[(y * SCREEN_W + x) as usize] = if stripe { [r, g, b] } else { [r / 2 + 60, g / 2 + 60, b / 2 + 70] };
        }
    }
    Canvas { rgb }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bbox_and_order() {
        let mut c = Canvas { rgb: vec![[0; 3]; (SCREEN_W * SCREEN_H) as usize] };
        c.rgb[(5 * SCREEN_W + 10) as usize] = [255, 0, 0];
        c.rgb[(6 * SCREEN_W + 11) as usize] = [0, 0, 255];
        let f = still_frame(&c);
        assert_eq!((f.left, f.top, f.right, f.bottom), (10, 5, 12, 7));
        // coluna 10: (10,5)=vermelho, (10,6)=preto; coluna 11: (11,5)=preto, (11,6)=azul
        assert_eq!(f.data, vec![0xF8, 0x00, 0, 0, 0, 0, 0x00, 0x1F]);
    }
}
