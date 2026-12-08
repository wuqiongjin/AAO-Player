//! Metadata-driven visual asset descriptors and slide-band LUT extraction.
//!
//! Per Ticket 13 & Ticket 04 engineering redlines:
//! - Rust NEVER scans directories or parses `pack.json` directly on its own in production;
//!   RN/TS `PackLoader` resolves all paths & sprite/judge metadata and passes [`VisualPackBundle`]
//!   as JSON across FFI.
//! - Zero hardcoded sprite/judge pixel rectangles live in Rust.

use std::path::Path;

use serde::{Deserialize, Serialize};

pub const BAND_CROSS_LUT_SIZE: usize = 1025;
pub const BAND_LONGITUDINAL_LUT_SIZE: usize = 257;
pub const BAND_LUT_ROWS: usize = 6;
const BAND_PROFILE_POINTS: usize = 17;

const DEFAULT_NORMAL_PROFILE: [f32; BAND_PROFILE_POINTS] = [
    0.38, 0.38, 0.38, 0.38, 0.38, 0.38, 0.38, 0.38, 0.38, 0.38, 0.38, 0.38, 0.38, 0.78, 0.95, 0.62,
    0.25,
];
const DEFAULT_SP_PROFILE: [f32; BAND_PROFILE_POINTS] = [
    0.38, 0.38, 0.39, 0.40, 0.41, 0.43, 0.45, 0.48, 0.52, 0.56, 0.61, 0.67, 0.74, 0.82, 0.89, 0.62,
    0.25,
];
const DEFAULT_NORMAL_LONGITUDINAL: [f32; 9] = [0.75, 0.67, 0.55, 0.44, 0.38, 0.42, 0.54, 0.66, 0.75];
const DEFAULT_SP_LONGITUDINAL: [f32; 9] = [0.38; 9];
const DEFAULT_NORMAL_RGB: [f32; 3] = [0.22, 0.86, 0.47];
const DEFAULT_SP_RGB: [f32; 3] = [0.30, 0.92, 0.55];

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl PackRect {
    pub fn is_within(&self, atlas_w: u32, atlas_h: u32) -> bool {
        self.w > 0.0
            && self.h > 0.0
            && self.x >= 0.0
            && self.y >= 0.0
            && (self.x + self.w) <= (atlas_w as f32 + 0.5)
            && (self.y + self.h) <= (atlas_h as f32 + 0.5)
    }

    pub fn uv_bounds(&self, atlas_w: u32, atlas_h: u32) -> (f32, f32, f32, f32) {
        let aw = (atlas_w.max(1)) as f32;
        let ah = (atlas_h.max(1)) as f32;
        (
            self.x / aw,
            self.y / ah,
            (self.x + self.w) / aw,
            (self.y + self.h) / ah,
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectionalInk {
    #[serde(default)]
    pub ink_left: f32,
    #[serde(default)]
    pub ink_right: f32,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteSkinSpritesDesc {
    #[serde(default)]
    pub tap: Vec<Option<PackRect>>,
    #[serde(default)]
    pub tap_virtual: Vec<Option<PackRect>>,
    #[serde(default)]
    pub flick: Vec<Option<PackRect>>,
    #[serde(default)]
    pub skill: Vec<Option<PackRect>>,
    #[serde(default)]
    pub long: Vec<Option<PackRect>>,
    #[serde(default)]
    pub flick_top: Option<PackRect>,
    #[serde(default)]
    pub slide_among: Option<PackRect>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteSkinBundle {
    #[serde(default)]
    pub atlas_path: Option<String>,
    #[serde(default)]
    pub atlas_width: u32,
    #[serde(default)]
    pub atlas_height: u32,
    #[serde(default)]
    pub sprites: NoteSkinSpritesDesc,
    #[serde(default)]
    pub band_path: Option<String>,
    #[serde(default)]
    pub band_sp_path: Option<String>,
    #[serde(default)]
    pub simultaneous_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectionalFlickSpritesDesc {
    #[serde(default)]
    pub dir_l: Vec<Option<PackRect>>,
    #[serde(default)]
    pub dir_r: Vec<Option<PackRect>>,
    #[serde(default)]
    pub flick_top_l: Option<PackRect>,
    #[serde(default)]
    pub flick_top_r: Option<PackRect>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectionalFlickBundle {
    #[serde(default)]
    pub atlas_path: Option<String>,
    #[serde(default)]
    pub atlas_width: u32,
    #[serde(default)]
    pub atlas_height: u32,
    #[serde(default)]
    pub sprites: DirectionalFlickSpritesDesc,
    #[serde(default)]
    pub ink_l: Option<DirectionalInk>,
    #[serde(default)]
    pub ink_r: Option<DirectionalInk>,
    #[serde(default)]
    pub dir_l_ink: Vec<DirectionalInk>,
    #[serde(default)]
    pub dir_r_ink: Vec<DirectionalInk>,
}

impl DirectionalFlickBundle {
    pub fn ink_for(&self, is_right: bool, lane: usize) -> DirectionalInk {
        let per_lane = if is_right { &self.dir_r_ink } else { &self.dir_l_ink };
        if let Some(&ink) = per_lane.get(lane) {
            return ink;
        }
        if is_right {
            self.ink_r.unwrap_or_default()
        } else {
            self.ink_l.unwrap_or_default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldSkinBundle {
    #[serde(default)]
    pub field_path: Option<String>,
    #[serde(default)]
    pub play_line_path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundSkinBundle {
    #[serde(default)]
    pub background_path: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JudgeKind {
    Perfect,
    Great,
    Good,
    Bad,
    Miss,
    Slow,
    Fast,
    Auto,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JudgeRegionsDesc {
    pub perfect: Option<PackRect>,
    pub great: Option<PackRect>,
    pub good: Option<PackRect>,
    pub bad: Option<PackRect>,
    pub miss: Option<PackRect>,
    pub slow: Option<PackRect>,
    pub fast: Option<PackRect>,
    pub auto: Option<PackRect>,
}

impl JudgeRegionsDesc {
    pub fn get(&self, kind: JudgeKind) -> Option<PackRect> {
        match kind {
            JudgeKind::Perfect => self.perfect,
            JudgeKind::Great => self.great,
            JudgeKind::Good => self.good,
            JudgeKind::Bad => self.bad,
            JudgeKind::Miss => self.miss,
            JudgeKind::Slow => self.slow,
            JudgeKind::Fast => self.fast,
            JudgeKind::Auto => self.auto,
        }
    }

    pub fn all_eight_present_and_within(&self, atlas_w: u32, atlas_h: u32) -> bool {
        [
            JudgeKind::Perfect,
            JudgeKind::Great,
            JudgeKind::Good,
            JudgeKind::Bad,
            JudgeKind::Miss,
            JudgeKind::Slow,
            JudgeKind::Fast,
            JudgeKind::Auto,
        ]
        .into_iter()
        .all(|k| self.get(k).is_some_and(|r| r.is_within(atlas_w, atlas_h)))
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameUiJudgeBundle {
    #[serde(default)]
    pub atlas_path: Option<String>,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default)]
    pub regions: JudgeRegionsDesc,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameUiBundle {
    #[serde(default)]
    pub score_bar_path: Option<String>,
    #[serde(default)]
    pub score_fill_path: Option<String>,
    #[serde(default)]
    pub star_flow_path: Option<String>,
    #[serde(default)]
    pub life_bar_path: Option<String>,
    #[serde(default)]
    pub pause_path: Option<String>,
    #[serde(default)]
    pub auto_live_path: Option<String>,
    #[serde(default)]
    pub combo_path: Option<String>,
    #[serde(default)]
    pub digits_path: Option<String>,
    #[serde(default)]
    pub particles_path: Option<String>,
    #[serde(default)]
    pub judge: GameUiJudgeBundle,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisualPackBundle {
    #[serde(default)]
    pub note_skin: NoteSkinBundle,
    #[serde(default)]
    pub directional_flick: DirectionalFlickBundle,
    #[serde(default)]
    pub field_skin: FieldSkinBundle,
    #[serde(default)]
    pub bg_skin: BackgroundSkinBundle,
    #[serde(default)]
    pub game_ui: GameUiBundle,
}

#[derive(Debug, Clone)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub fn load_rgba_image(path: &Path) -> Result<DecodedImage, String> {
    let img = image::open(path)
        .map_err(|e| format!("failed to decode image {}: {e}", path.display()))?;
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    Ok(DecodedImage {
        width,
        height,
        rgba: rgba.into_raw(),
    })
}

#[derive(Debug, Clone)]
pub struct BandMaterialLut {
    pub cross: [f32; BAND_CROSS_LUT_SIZE],
    pub longitudinal: [f32; BAND_LONGITUDINAL_LUT_SIZE],
    pub rgb: [f32; 3],
}

#[derive(Debug, Clone)]
pub struct BandLutTextureData {
    pub texels: Vec<f32>,
    pub normal_rgb: [f32; 3],
    pub sp_rgb: [f32; 3],
}

fn sample_series_linear(series: &[f32], u: f32) -> f32 {
    if series.is_empty() {
        return 1.0;
    }
    if series.len() == 1 {
        return series[0];
    }
    let max_idx = (series.len() - 1) as f32;
    let x = u.clamp(0.0, 1.0) * max_idx;
    let i = (x.floor() as usize).min(series.len() - 2);
    let t = x - (i as f32);
    series[i] * (1.0 - t) + series[i + 1] * t
}

fn normalize_longitudinal(raw: &[f32]) -> Vec<f32> {
    if raw.is_empty() {
        return vec![1.0];
    }
    let mean = raw.iter().copied().sum::<f32>() / (raw.len() as f32);
    if mean > 1e-6 {
        raw.iter().map(|&v| v / mean).collect()
    } else {
        vec![1.0; raw.len()]
    }
}

pub fn extract_band_material_from_rgba(img: &DecodedImage, sp: bool) -> BandMaterialLut {
    let w = img.width as usize;
    let h = img.height as usize;
    if w < 2 || h < 2 || img.rgba.len() < w * h * 4 {
        return BandMaterialLut::fallback(sp);
    }

    let col_avg_alpha = |x: usize| -> f32 {
        let xx = x.min(w - 1);
        let mut sum = 0.0f32;
        for y in 0..h {
            sum += f32::from(img.rgba[(y * w + xx) * 4 + 3]) / 255.0;
        }
        sum / (h as f32)
    };

    let mid = w / 2;
    let mut profile = [0.0f32; BAND_PROFILE_POINTS];
    let half_span = (w as f32) * 0.5;
    for (i, slot) in profile.iter_mut().enumerate() {
        let frac = (i as f32) / ((BAND_PROFILE_POINTS - 1) as f32);
        let offset = (frac * half_span).round() as isize;
        let xl = (mid as isize - offset).clamp(0, (w - 1) as isize) as usize;
        let xr = (mid as isize + offset).clamp(0, (w - 1) as isize) as usize;
        *slot = 0.5 * (col_avg_alpha(xl) + col_avg_alpha(xr));
    }

    let mut raw_long = Vec::with_capacity(BAND_PROFILE_POINTS);
    for i in 0..BAND_PROFILE_POINTS {
        let y = (((i as f32) / ((BAND_PROFILE_POINTS - 1) as f32)) * ((h - 1) as f32)).round()
            as usize;
        let alpha = f32::from(img.rgba[(y * w + mid) * 4 + 3]) / 255.0;
        raw_long.push(alpha);
    }
    let norm_long = normalize_longitudinal(&raw_long);

    let mut r_sum = 0.0f32;
    let mut g_sum = 0.0f32;
    let mut b_sum = 0.0f32;
    let mut a_sum = 0.0f32;
    let x_lo = mid.saturating_sub(w / 6);
    let x_hi = (mid + w / 6).min(w - 1);
    for y in 0..h {
        for x in x_lo..=x_hi {
            let idx = (y * w + x) * 4;
            let a = f32::from(img.rgba[idx + 3]) / 255.0;
            if a > 0.05 {
                r_sum += (f32::from(img.rgba[idx]) / 255.0) * a;
                g_sum += (f32::from(img.rgba[idx + 1]) / 255.0) * a;
                b_sum += (f32::from(img.rgba[idx + 2]) / 255.0) * a;
                a_sum += a;
            }
        }
    }
    let rgb = if a_sum > 1e-4 {
        [r_sum / a_sum, g_sum / a_sum, b_sum / a_sum]
    } else if sp {
        DEFAULT_SP_RGB
    } else {
        DEFAULT_NORMAL_RGB
    };

    BandMaterialLut::from_samples(&profile, &norm_long, rgb)
}

impl BandMaterialLut {
    pub fn fallback(sp: bool) -> Self {
        let profile = if sp { &DEFAULT_SP_PROFILE } else { &DEFAULT_NORMAL_PROFILE };
        let norm_long = normalize_longitudinal(if sp {
            &DEFAULT_SP_LONGITUDINAL
        } else {
            &DEFAULT_NORMAL_LONGITUDINAL
        });
        let rgb = if sp { DEFAULT_SP_RGB } else { DEFAULT_NORMAL_RGB };
        Self::from_samples(profile, &norm_long, rgb)
    }

    pub fn from_samples(profile: &[f32], longitudinal: &[f32], rgb: [f32; 3]) -> Self {
        let mut cross = [0.0f32; BAND_CROSS_LUT_SIZE];
        for (i, slot) in cross.iter_mut().enumerate() {
            *slot = sample_series_linear(profile, (i as f32) / ((BAND_CROSS_LUT_SIZE - 1) as f32));
        }
        let mut along = [1.0f32; BAND_LONGITUDINAL_LUT_SIZE];
        for (i, slot) in along.iter_mut().enumerate() {
            *slot = sample_series_linear(
                longitudinal,
                (i as f32) / ((BAND_LONGITUDINAL_LUT_SIZE - 1) as f32),
            );
        }
        Self { cross, longitudinal: along, rgb }
    }
}

impl BandLutTextureData {
    pub fn build(normal: &BandMaterialLut, sp: &BandMaterialLut) -> Self {
        let mut texels = vec![0.0f32; BAND_CROSS_LUT_SIZE * BAND_LUT_ROWS];
        texels[0..BAND_CROSS_LUT_SIZE].copy_from_slice(&normal.cross);
        texels[BAND_CROSS_LUT_SIZE..BAND_CROSS_LUT_SIZE + BAND_LONGITUDINAL_LUT_SIZE]
            .copy_from_slice(&normal.longitudinal);
        texels[BAND_CROSS_LUT_SIZE * 2..BAND_CROSS_LUT_SIZE * 3].copy_from_slice(&sp.cross);
        texels[BAND_CROSS_LUT_SIZE * 3..BAND_CROSS_LUT_SIZE * 3 + BAND_LONGITUDINAL_LUT_SIZE]
            .copy_from_slice(&sp.longitudinal);

        write_integrated_profile(&mut texels, BAND_CROSS_LUT_SIZE * 4, &normal.cross);
        write_integrated_profile(&mut texels, BAND_CROSS_LUT_SIZE * 5, &sp.cross);

        Self {
            texels,
            normal_rgb: normal.rgb,
            sp_rgb: sp.rgb,
        }
    }

    pub fn load_from_paths(normal_path: Option<&str>, sp_path: Option<&str>) -> Self {
        let normal = normal_path
            .filter(|p| !p.is_empty())
            .and_then(|p| load_rgba_image(Path::new(p)).ok())
            .map(|img| extract_band_material_from_rgba(&img, false))
            .unwrap_or_else(|| BandMaterialLut::fallback(false));
        let sp = sp_path
            .filter(|p| !p.is_empty())
            .and_then(|p| load_rgba_image(Path::new(p)).ok())
            .map(|img| extract_band_material_from_rgba(&img, true))
            .unwrap_or_else(|| {
                let mut cloned = normal.clone();
                cloned.longitudinal.fill(1.0);
                cloned
            });
        Self::build(&normal, &sp)
    }
}

fn write_integrated_profile(
    texels: &mut [f32],
    row_offset: usize,
    cross: &[f32; BAND_CROSS_LUT_SIZE],
) {
    let mut integral = 0.0f32;
    texels[row_offset] = 0.0;
    let inv_2n = 1.0 / (2.0 * ((BAND_CROSS_LUT_SIZE - 1) as f32));
    for i in 1..BAND_CROSS_LUT_SIZE {
        integral += (cross[i - 1] + cross[i]) * inv_2n;
        texels[row_offset + i] = integral;
    }
}
