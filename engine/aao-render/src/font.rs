//! Lightweight procedural GPU atlas packing 1x1 white, 64x64 soft radial circle, beam ramp,
//! two-tone life gauge strip, smooth SDF-outlined rank letters (C/B/A/S + tick), and 5x7 glyphs.

pub const PROC_ATLAS_W: u32 = 256;
pub const PROC_ATLAS_H: u32 = 256;

const GLYPH_W: u32 = 5;
const GLYPH_H: u32 = 7;
const CELL_W: u32 = 8;
const CELL_H: u32 = 10;
const GLYPH_COLS: u32 = 16;

const GLYPH_CHARS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ+-.:/% ()!v";

const RANK_CELL_STRIDE: u32 = 44;
const RANK_GLYPH_W: u32 = 36;
const RANK_GLYPH_H: u32 = 44;
const RANK_ROW_Y: u32 = 132;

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
/// Vertical two-tone green life gauge ramp (`#6eff69` top 46% -> `#47aa43` bottom 46%).
pub const LIFE_GAUGE_UV: UvRect = UvRect::pixel_rect(149.5, 0.5, 3.0, 63.0);
/// Smooth anti-aliased downward tick triangle (`▽`).
pub const RANK_TICK_UV: UvRect = UvRect::pixel_rect(4.0 + 4.0 * 44.0, 132.0, 36.0, 44.0);

/// Returns smooth pre-outlined UV cell for score tier letters (`C`, `B`, `A`, `S`), if available.
pub fn rank_letter_uv(ch: u8) -> Option<UvRect> {
    let idx = match ch {
        b'C' | b'c' => 0,
        b'B' | b'b' => 1,
        b'A' | b'a' => 2,
        b'S' | b's' => 3,
        _ => return None,
    };
    let x = 4 + (idx as u32) * RANK_CELL_STRIDE;
    Some(UvRect::pixel_rect(
        x as f32,
        RANK_ROW_Y as f32,
        RANK_GLYPH_W as f32,
        RANK_GLYPH_H as f32,
    ))
}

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

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let vx = bx - ax;
    let vy = by - ay;
    let wx = px - ax;
    let wy = py - ay;
    let len2 = (vx * vx + vy * vy).max(1e-8);
    let h = ((wx * vx + wy * vy) / len2).clamp(0.0, 1.0);
    let dx = wx - vx * h;
    let dy = wy - vy * h;
    (dx * dx + dy * dy).sqrt()
}

#[inline]
fn sd_arc(px: f32, py: f32, cx: f32, cy: f32, r: f32, mid_rad: f32, half_span_rad: f32) -> f32 {
    let rx = px - cx;
    let ry = py - cy;
    let (ms, mc) = mid_rad.sin_cos();
    let lx = rx * mc + ry * ms;
    let ly = (-rx * ms + ry * mc).abs();
    let (ss, cs) = half_span_rad.sin_cos();
    if cs * ly > ss * lx {
        let ex = lx - r * cs;
        let ey = ly - r * ss;
        (ex * ex + ey * ey).sqrt()
    } else {
        ((lx * lx + ly * ly).sqrt() - r).abs()
    }
}

#[inline]
fn sd_triangle(p: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> f32 {
    let d0 = sd_segment(p[0], p[1], a[0], a[1], b[0], b[1]);
    let d1 = sd_segment(p[0], p[1], b[0], b[1], c[0], c[1]);
    let d2 = sd_segment(p[0], p[1], c[0], c[1], a[0], a[1]);
    let d = d0.min(d1).min(d2);
    let c0 = (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
    let c1 = (c[0] - b[0]) * (p[1] - b[1]) - (c[1] - b[1]) * (p[0] - b[0]);
    let c2 = (a[0] - c[0]) * (p[1] - c[1]) - (a[1] - c[1]) * (p[0] - c[0]);
    let inside = (c0 >= 0.0 && c1 >= 0.0 && c2 >= 0.0) || (c0 <= 0.0 && c1 <= 0.0 && c2 <= 0.0);
    if inside { -d } else { d }
}

fn rank_glyph_sdf(idx: usize, x: f32, y: f32) -> f32 {
    use std::f32::consts::{FRAC_PI_2, PI};
    let r = 0.082f32;
    match idx {
        // 'C': smooth open rounded spine + top/bottom bowls
        0 => {
            let d_spine = sd_segment(x, y, -0.175, -0.095, -0.175, 0.095);
            let d_top = sd_arc(x, y, 0.0, -0.095, 0.175, -FRAC_PI_2 - 0.15, FRAC_PI_2 - 0.20);
            let d_bot = sd_arc(x, y, 0.0, 0.095, 0.175, FRAC_PI_2 + 0.15, FRAC_PI_2 - 0.20);
            d_spine.min(d_top).min(d_bot) - r
        }
        // 'B': bold spine + upper & lower rounded bowls
        1 => {
            let d_stem = sd_segment(x, y, -0.17, -0.26, -0.17, 0.26);
            let d_tbar = sd_segment(x, y, -0.17, -0.26, 0.03, -0.26);
            let d_mbar = sd_segment(x, y, -0.17, -0.005, 0.04, -0.005);
            let d_bbar = sd_segment(x, y, -0.17, 0.26, 0.04, 0.26);
            let d_up = sd_arc(x, y, 0.03, -0.1325, 0.1275, 0.0, FRAC_PI_2);
            let d_lo = sd_arc(x, y, 0.04, 0.1275, 0.1325, 0.0, FRAC_PI_2);
            d_stem.min(d_tbar).min(d_mbar).min(d_bbar).min(d_up).min(d_lo) - r
        }
        // 'A': clean diagonal apex legs + crossbar
        2 => {
            let d_l = sd_segment(x, y, 0.0, -0.26, -0.18, 0.26);
            let d_r = sd_segment(x, y, 0.0, -0.26, 0.18, 0.26);
            let d_c = sd_segment(x, y, -0.105, 0.095, 0.105, 0.095);
            d_l.min(d_r).min(d_c) - r
        }
        // 'S': upper counter-clockwise arc + slanted waist + lower clockwise arc
        3 => {
            let d_top = sd_arc(x, y, 0.0, -0.135, 0.135, -FRAC_PI_2 - 0.25, PI * 0.52);
            let d_mid = sd_segment(x, y, -0.115, -0.06, 0.115, 0.06);
            let d_bot = sd_arc(x, y, 0.0, 0.135, 0.135, FRAC_PI_2 - 0.25, PI * 0.52);
            d_top.min(d_mid).min(d_bot) - r
        }
        _ => 1.0,
    }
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
            let alpha = ((1.0 - dist).powf(2.0) * 255.0).round() as u8;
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

    // Two-tone life gauge strip (top 46% #6eff69 -> 46..54% transition -> bottom 46% #47aa43).
    for y in 0..64 {
        let ty = (y as f32) / 63.0;
        let mix = ((ty - 0.46) / 0.08).clamp(0.0, 1.0);
        let r = (110.0 + (71.0 - 110.0) * mix).round() as u8;
        let g = (255.0 + (170.0 - 255.0) * mix).round() as u8;
        let b = (105.0 + (67.0 - 105.0) * mix).round() as u8;
        for x in 148..154 {
            set_px(x, y, r, g, b, 255);
        }
    }

    // Embedded 5x7 bitmap glyphs.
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

    // High-resolution SDF bold outlined rank glyphs (`C`, `B`, `A`, `S`) + crisp `▽` tick.
    let aa = 0.030f32;
    let halo_w = 0.068f32;
    let halo_alpha_peak = 0.56f32;
    for idx in 0..4usize {
        let ox = 4 + (idx as u32) * RANK_CELL_STRIDE;
        let oy = RANK_ROW_Y;
        for py in 0..RANK_GLYPH_H {
            for px in 0..RANK_GLYPH_W {
                let ux = (px as f32 + 0.5 - (RANK_GLYPH_W as f32) * 0.5) / (RANK_GLYPH_H as f32);
                let uy = (py as f32 + 0.5 - (RANK_GLYPH_H as f32) * 0.5) / (RANK_GLYPH_H as f32);
                let d = rank_glyph_sdf(idx, ux, uy);
                let fill_cov = 1.0 - smoothstep(-aa, aa, d);
                let halo_cov = 1.0 - smoothstep(halo_w - aa, halo_w + aa, d);
                let halo_a = halo_alpha_peak * halo_cov;
                let out_a = fill_cov + halo_a * (1.0 - fill_cov);
                if out_a <= 0.002 {
                    continue;
                }
                let inv_a = 1.0 / out_a;
                let r = ((fill_cov * 255.0 + (1.0 - fill_cov) * halo_a * 40.0) * inv_a).round() as u8;
                let g = ((fill_cov * 255.0 + (1.0 - fill_cov) * halo_a * 46.0) * inv_a).round() as u8;
                let b = ((fill_cov * 255.0 + (1.0 - fill_cov) * halo_a * 58.0) * inv_a).round() as u8;
                let a = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
                set_px(ox + px, oy + py, r, g, b, a);
            }
        }
    }

    // Crisp anti-aliased `▽` triangle at slot 4.
    let ox_tick = 4 + 4 * RANK_CELL_STRIDE;
    for py in 0..RANK_GLYPH_H {
        for px in 0..RANK_GLYPH_W {
            let ux = (px as f32 + 0.5 - (RANK_GLYPH_W as f32) * 0.5) / (RANK_GLYPH_H as f32);
            let uy = (py as f32 + 0.5 - (RANK_GLYPH_H as f32) * 0.5) / (RANK_GLYPH_H as f32);
            let d = sd_triangle([ux, uy], [-0.30, -0.18], [0.30, -0.18], [0.0, 0.26]);
            let cov = 1.0 - smoothstep(-0.025, 0.025, d);
            if cov > 0.002 {
                set_px(ox_tick + px, RANK_ROW_Y + py, 255, 255, 255, (cov * 255.0).round() as u8);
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
