//! Pure CPU slide-band fold splitting and WGSL vertex generation (port of AAO Editor `simBandGpu.ts`).
//!
//! Zero per-frame heap allocations: `split_band_at_folds` writes `(start, end)` index ranges into
//! a reusable scratch buffer rather than cloning `Vec<BandPoint>` runs.

use aao_chart::{CompiledPlayChart, SlideBand};
use bytemuck::{Pod, Zeroable};

use crate::config::RenderConfig;
use crate::geometry::{FieldMetrics, approach_a, approach_seconds};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BandPoint {
    pub x: f32,
    pub y: f32,
    pub half: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct BandVertex {
    pub position: [f32; 2],
    pub profile: [f32; 3],
    pub material: f32,
    pub segment: [f32; 4],
}

/// Splits `pts` into `y`-monotonic sub-slice index ranges `(start, end)` (half-open) whenever `dy`
/// reverses sign. Zero heap allocation when `out_ranges` has sufficient capacity.
pub fn split_band_at_folds(pts: &[BandPoint], out_ranges: &mut Vec<(usize, usize)>) {
    out_ranges.clear();
    let n = pts.len();
    if n < 3 {
        if n > 0 {
            out_ranges.push((0, n));
        }
        return;
    }

    let sign = |v: f32| -> i8 {
        if v > 1e-6 {
            1
        } else if v < -1e-6 {
            -1
        } else {
            0
        }
    };

    let mut start = 0usize;
    let mut dir: i8 = 0;

    for i in 1..n {
        let dy = pts[i].y - pts[i - 1].y;
        let s = sign(dy);
        if s == 0 {
            continue;
        }
        if dir != 0 && s != dir {
            out_ranges.push((start, i));
            start = i - 1;
            dir = s;
        } else if dir == 0 {
            dir = s;
        }
    }
    out_ranges.push((start, n));
}

#[derive(Debug, Default)]
pub struct BandBuilderScratch {
    pub chain: Vec<BandPoint>,
    pub run_ranges: Vec<(usize, usize)>,
}

impl BandBuilderScratch {
    pub fn with_capacity() -> Self {
        Self {
            chain: Vec::with_capacity(64),
            run_ranges: Vec::with_capacity(16),
        }
    }
}

pub fn build_slide_band_vertices(
    chart: &CompiledPlayChart,
    metrics: &FieldMetrics,
    config: RenderConfig,
    now_sec: f64,
    now_visual: f64,
    scratch: &mut BandBuilderScratch,
    out: &mut Vec<BandVertex>,
) {
    build_slide_band_vertices_filtered(chart, metrics, config, now_sec, now_visual, None, None, scratch, out);
}

#[allow(clippy::too_many_arguments)]
/// Computes the positive `delta_visual` past the judgement line at which `field_y(approach_a)`
/// reaches just past the bottom of the screen, staying below `approach_a`'s exponent clamp (`20`).
#[inline]
fn bottom_past_delta_visual(metrics: &FieldMetrics, duration: f64) -> f64 {
    let a_bottom = (f64::from(metrics.surface_h) / f64::from(metrics.lane_height.max(1.0))).clamp(1.05, 1.8) + 0.05;
    let exp_target = ((a_bottom - 0.05) / 0.95).ln() / 1.1f64.ln();
    (duration * exp_target / 50.0).clamp(0.02, duration * 0.35)
}

#[allow(clippy::too_many_arguments)]
pub fn build_slide_band_vertices_filtered(
    chart: &CompiledPlayChart,
    metrics: &FieldMetrics,
    config: RenderConfig,
    now_sec: f64,
    now_visual: f64,
    hidden_slides: Option<&[bool]>,
    held_slides: Option<&[bool]>,
    scratch: &mut BandBuilderScratch,
    out: &mut Vec<BandVertex>,
) {
    out.clear();
    let duration = approach_seconds(config.note_speed);
    let surface_h = metrics.surface_h.max(1.0) as i32;
    let max_past_d = bottom_past_delta_visual(metrics, duration);
    // Approaching notes satisfy `now_visual - v in [-duration, 0]` => `v in [now_visual, now_visual + duration]`.
    // Unheld manual slides also extend past `a = 1.0` (`v < now_visual`) down to `max_past_d`.
    let min_v = now_visual - max_past_d.max(duration * 0.25);
    let max_v = now_visual + duration;

    for (si, slide) in chart.slides.iter().enumerate() {
        if hidden_slides.and_then(|m| m.get(si).copied()).unwrap_or(false) {
            continue;
        }
        let clip_to_judgement = held_slides.is_none_or(|m| m.get(si).copied().unwrap_or(false));
        let start_idx = slide.bands_start as usize;
        let end_idx = start_idx.saturating_add(slide.bands_len as usize);
        let Some(bands) = chart.bands.get(start_idx..end_idx) else {
            continue;
        };
        if bands.is_empty() {
            continue;
        }

        let mut any_potentially_visible = false;
        for b in bands {
            let b_t_max = b.t0.max(b.t1);
            let b_v_min = b.v0.min(b.v1);
            let b_v_max = b.v0.max(b.v1);
            let time_ok = !clip_to_judgement || b_t_max >= now_sec;
            if time_ok && b_v_max >= min_v && b_v_min <= max_v {
                any_potentially_visible = true;
                break;
            }
        }
        if !any_potentially_visible {
            continue;
        }

        let skin = if slide.sp { 1.0f32 } else { 0.0f32 };
        scratch.chain.clear();

        for band in bands {
            if let Some((p0, p1)) = project_visible_segment(
                band,
                metrics,
                now_sec,
                now_visual,
                duration,
                max_past_d,
                clip_to_judgement,
            ) {
                if let Some(&prev) = scratch.chain.last() {
                    let contiguous = (prev.x - p0.x).abs() < 0.75 && (prev.y - p0.y).abs() < 0.75;
                    if contiguous {
                        scratch.chain.push(p1);
                    } else {
                        flush_chain(&scratch.chain, skin, surface_h, &mut scratch.run_ranges, out);
                        scratch.chain.clear();
                        scratch.chain.push(p0);
                        scratch.chain.push(p1);
                    }
                } else {
                    scratch.chain.push(p0);
                    scratch.chain.push(p1);
                }
            } else if !scratch.chain.is_empty() {
                flush_chain(&scratch.chain, skin, surface_h, &mut scratch.run_ranges, out);
                scratch.chain.clear();
            }
        }

        if !scratch.chain.is_empty() {
            flush_chain(&scratch.chain, skin, surface_h, &mut scratch.run_ranges, out);
            scratch.chain.clear();
        }
    }
}

fn project_visible_segment(
    band: &SlideBand,
    metrics: &FieldMetrics,
    now_sec: f64,
    now_visual: f64,
    duration: f64,
    max_past_d: f64,
    clip_to_judgement: bool,
) -> Option<(BandPoint, BandPoint)> {
    let (v0, lane0, v1, lane1) = if clip_to_judgement {
        if band.t0 < now_sec && band.t1 < now_sec {
            return None;
        }
        let (v0, lane0) = if band.t0 < now_sec {
            (now_visual, band.lane_at_time(now_sec))
        } else {
            (band.v0, band.lane0)
        };
        let (v1, lane1) = if band.t1 < now_sec {
            (now_visual, band.lane_at_time(now_sec))
        } else {
            (band.v1, band.lane1)
        };
        (v0, lane0, v1, lane1)
    } else {
        (band.v0, band.lane0, band.v1, band.lane1)
    };

    let d0 = now_visual - v0;
    let d1 = now_visual - v1;
    if (d0 < -duration && d1 < -duration) || (d0 > max_past_d && d1 > max_past_d) {
        return None;
    }

    let (d0, lane0) = if d0 < -duration && d1 >= -duration && (d1 - d0).abs() > 1e-9 {
        let frac = (-duration - d0) / (d1 - d0);
        (-duration, lane0 + (lane1 - lane0) * frac)
    } else if d0 > max_past_d && d1 <= max_past_d && (d1 - d0).abs() > 1e-9 {
        let frac = (max_past_d - d0) / (d1 - d0);
        (max_past_d, lane0 + (lane1 - lane0) * frac)
    } else {
        (d0, lane0)
    };
    let (d1, lane1) = if d1 < -duration && d0 >= -duration && (d0 - d1).abs() > 1e-9 {
        let frac = (-duration - d1) / (d0 - d1);
        (-duration, lane1 + (lane0 - lane1) * frac)
    } else if d1 > max_past_d && d0 <= max_past_d && (d0 - d1).abs() > 1e-9 {
        let frac = (max_past_d - d1) / (d0 - d1);
        (max_past_d, lane1 + (lane0 - lane1) * frac)
    } else {
        (d1, lane1)
    };

    let a0 = approach_a(d0, duration);
    let a1 = approach_a(d1, duration);
    let p0 = BandPoint {
        x: metrics.lane_center_x(lane0, a0),
        y: metrics.field_y(a0),
        half: metrics.band_half_width(a0),
    };
    let p1 = BandPoint {
        x: metrics.lane_center_x(lane1, a1),
        y: metrics.field_y(a1),
        half: metrics.band_half_width(a1),
    };
    Some((p0, p1))
}

fn flush_chain(
    chain: &[BandPoint],
    skin: f32,
    surface_h: i32,
    run_ranges: &mut Vec<(usize, usize)>,
    out: &mut Vec<BandVertex>,
) {
    if chain.len() < 2 {
        return;
    }
    split_band_at_folds(chain, run_ranges);

    for &(r_start, r_end) in run_ranges.iter() {
        let run = &chain[r_start..r_end];
        if run.len() < 2 {
            continue;
        }
        let reversed = run.last().unwrap().y < run.first().unwrap().y;
        let len = run.len();
        let low = if reversed { run[len - 1].y } else { run[0].y };
        let high = if reversed { run[0].y } else { run[len - 1].y };
        let span = (high - low).max(1e-5);

        for idx in 1..len {
            let (a, b) = if reversed {
                (run[len - idx], run[len - 1 - idx])
            } else {
                (run[idx - 1], run[idx])
            };
            let start = a.y;
            let end = b.y;
            let height = end - start;
            if height < 0.5 / 255.0 {
                continue;
            }

            let center_start = a.x;
            let center_end = b.x;
            let edge_delta = (center_end - center_start).abs() + (b.half - a.half).abs();
            let filtered = height < 2.0 || edge_delta > 2.0 * height;
            let (clip_start, clip_end) = if filtered { (start, end) } else { (0.0, 0.0) };

            let mut first = if filtered {
                start.floor() as i32
            } else {
                (start - 0.5).ceil() as i32
            };
            if !filtered && idx > 1 && ((first as f32) + 0.5 - start).abs() < 1e-5 {
                first += 1;
            }
            let last = (surface_h - 1).min(if filtered {
                (end.ceil() as i32) - 1
            } else {
                (end - 0.5).floor() as i32
            });
            first = first.max(0);
            if last < first {
                continue;
            }

            let ay = first as f32;
            let by = (last + 1) as f32;
            let single_row = first == last && (!filtered || height < 2.0);
            let one_row_sample = if filtered {
                0.5 * (start + end)
            } else {
                (first as f32) + 0.5
            };
            let sample_a = if single_row { one_row_sample } else { ay };
            let sample_b = if single_row { one_row_sample } else { by };
            let t0 = (sample_a - start) / height;
            let t1 = (sample_b - start) / height;

            let ax = a.x + (b.x - a.x) * t0;
            let bx = a.x + (b.x - a.x) * t1;
            let ah = a.half + (b.half - a.half) * t0;
            let bh = a.half + (b.half - a.half) * t1;
            let au = ((sample_a - low) / span).clamp(0.0, 1.0);
            let bu = ((sample_b - low) / span).clamp(0.0, 1.0);

            let margin = if filtered {
                0.5 + 0.5 * edge_delta / height
            } else {
                0.0
            };
            let (left_a, right_a, left_b, right_b) = if filtered && height < 2.0 {
                let l = (a.x - a.half).min(b.x - b.half) - 0.5;
                let r = (a.x + a.half).max(b.x + b.half) + 0.5;
                (l, r, l, r)
            } else {
                (
                    ax - ah.max(0.0) - margin,
                    ax + ah.max(0.0) + margin,
                    bx - bh.max(0.0) - margin,
                    bx + bh.max(0.0) + margin,
                )
            };

            let seg = [clip_start, clip_end, center_start, center_end];
            let v_tl = BandVertex { position: [left_a, ay], profile: [ax, ah, au], material: skin, segment: seg };
            let v_tr = BandVertex { position: [right_a, ay], profile: [ax, ah, au], material: skin, segment: seg };
            let v_bl = BandVertex { position: [left_b, by], profile: [bx, bh, bu], material: skin, segment: seg };
            let v_br = BandVertex { position: [right_b, by], profile: [bx, bh, bu], material: skin, segment: seg };
            out.extend_from_slice(&[v_tl, v_tr, v_bl, v_tr, v_br, v_bl]);
        }
    }
}
