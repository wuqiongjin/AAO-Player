//! Lightweight procedural GPU atlas packing 1x1 white, 64x64 soft radial circle, beam ramp,
//! and embedded 5x7 bitmap glyphs for top-bar HUD digits and M0 debug counters.

pub const PROC_ATLAS_W: u32 = 256;
pub const PROC_ATLAS_H: u32 = 128;

const GLYPH_W: u32 = 5;
const GLYPH_H: u32 = 7;
const CELL_W: u32 = 8;
const CELL_H: u32 = 10;
const GLYPH_COLS: u32 = 16;

const GLYPH_CHARS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ+-.:/% ()!v";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UvRect {
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
}

impl UvRect {
    #[inline]
    pub const fn pixel_rect(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            u0: x / (PROC_ATLAS_W as f32),
            v0: y / (PROC_ATLAS_H as f32),
            u1: (x + w) / (PROC_ATLAS_W as f32),
            v1: (y + h) / (PROC_ATLAS_H as f32),
        }
    }
}

pub const WHITE_UV: UvRect = UvRect::pixel_rect(1.5, 1.5, 1.0, 1.0);
pub const RADIAL_CIRCLE_UV: UvRect = UvRect::pixel_rect(8.0, 0.0, 64.0, 64.0);
pub const SOFT_BEAM_UV: UvRect = UvRect::pixel_rect(80.0, 2.0, 64.0, 4.0);

pub fn glyph_uv(ch: u8) -> UvRect {
    let upper = ch.to_ascii_uppercase();
    let idx = GLYPH_CHARS
        .iter()
        .position(|&c| c == upper)
        .unwrap_or_else(|| GLYPH_CHARS.iter().position(|&c| c == b' ').unwrap_or(0)) as u32;
    let col = idx % GLYPH_COLS;
    let row = idx / GLYPH_COLS;
    let x = (col * CELL_W) as f32;
    let y = (64 + row * CELL_H) as f32;
    UvRect::pixel_rect(x + 1.0, y + 1.0, GLYPH_W as f32, GLYPH_H as f32)
}

pub fn tick_triangle_uv() -> UvRect {
    let idx = GLYPH_CHARS.len() as u32 - 1;
    let col = idx % GLYPH_COLS;
    let row = idx / GLYPH_COLS;
    let x = (col * CELL_W) as f32;
    let y = (64 + row * CELL_H) as f32;
    UvRect::pixel_rect(x + 1.0, y + 1.0, GLYPH_W as f32, GLYPH_H as f32)
}

pub fn build_procedural_atlas_rgba() -> Vec<u8> {
    let mut pixels = vec![0u8; (PROC_ATLAS_W * PROC_ATLAS_H * 4) as usize];

    let mut set_px = |x: u32, y: u32, r: u8, g: u8, b: u8, a: u8| {
        if x < PROC_ATLAS_W && y < PROC_ATLAS_H {
            let idx = ((y * PROC_ATLAS_W + x) * 4) as usize;
            pixels[idx] = r;
            pixels[idx + 1] = g;
            pixels[idx + 2] = b;
            pixels[idx + 3] = a;
        }
    };

    for y in 0..4 {
        for x in 0..4 {
            set_px(x, y, 255, 255, 255, 255);
        }
    }

    for y in 0..64 {
        for x in 0..64 {
            let dx = ((x as f32) + 0.5 - 32.0) / 31.0;
            let dy = ((y as f32) + 0.5 - 32.0) / 31.0;
            let dist = (dx * dx + dy * dy).sqrt().clamp(0.0, 1.0);
            let alpha = ((1.0 - dist * dist).powf(1.6) * 255.0).round() as u8;
            set_px(8 + x, y, 255, 255, 255, alpha);
        }
    }

    for y in 0..8 {
        for x in 0..64 {
            let t = (x as f32) / 63.0;
            let alpha = (t * t * 255.0).round() as u8;
            set_px(80 + x, y, 255, 255, 255, alpha);
        }
    }

    for (i, &ch) in GLYPH_CHARS.iter().enumerate() {
        let col = (i as u32) % GLYPH_COLS;
        let row = (i as u32) / GLYPH_COLS;
        let ox = col * CELL_W + 1;
        let oy = 64 + row * CELL_H + 1;
        let rows = glyph_bitmap(ch);
        for (ry, &bits) in rows.iter().enumerate() {
            for rx in 0..GLYPH_W {
                if ((bits >> (GLYPH_W - 1 - rx)) & 1) != 0 {
                    set_px(ox + rx, oy + (ry as u32), 255, 255, 255, 255);
                }
            }
        }
    }

    pixels
}

const fn glyph_bitmap(ch: u8) -> [u8; 7] {
    match ch {
        b'0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        b'1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        b'2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        b'3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        b'4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        b'5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        b'6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        b'7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        b'8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        b'9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        b'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        b'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        b'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        b'D' => [0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100],
        b'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        b'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        b'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        b'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        b'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        b'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        b'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        b'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        b'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        b'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        b'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        b'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        b'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        b'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        b'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        b'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        b'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        b'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        b'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        b'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        b'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        b'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        b'+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
        b'-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        b'.' => [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100],
        b':' => [0b00000, 0b01100, 0b01100, 0b00000, 0b01100, 0b01100, 0b00000],
        b'/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        b'%' => [0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011],
        b'(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        b')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        b'!' => [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100],
        b'v' => [0b00000, 0b11111, 0b01110, 0b00100, 0b00000, 0b00000, 0b00000],
        _ => [0; 7],
    }
}
