//! Decoupled visual flow timeline (`realSeconds -> visualDistance`).
//!
//! By default (`TimeScaleTimeline::constant_one()`), visual distance equals real seconds (`1.0×`
//! everywhere), completely decoupled from normal BPM changes. Explicit keyframes allow unit tests
//! and future AAO extension rules (speed changes, `0.0` true time-stops) to integrate smoothly
//! without refactoring the renderer.

/// Piecewise-constant visual scroll speed multiplier starting at `time` (in `real_seconds`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimeScaleKeyframe {
    pub time: f64,
    pub speed: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct TimeScaleSegment {
    time_start: f64,
    speed: f64,
    visual_offset: f64,
}

/// Piecewise-linear integral curve mapping `real_seconds -> visual_distance`.
///
/// Always anchored so `visual_distance_at(0.0) == 0.0`.
#[derive(Debug, Clone, PartialEq)]
pub struct TimeScaleTimeline {
    /// Empty means constant `1.0×` everywhere (`visual_distance_at(t) == t`).
    segments: Vec<TimeScaleSegment>,
    /// Visual distance at `segments[0].time_start` (used for `t < segments[0].time_start` with `1.0×`).
    pre_origin_offset: f64,
}

impl Default for TimeScaleTimeline {
    fn default() -> Self {
        Self::constant_one()
    }
}

impl TimeScaleTimeline {
    /// Default constant `1.0×` visual timeline (zero keyframes; identity mapping).
    #[inline]
    pub const fn constant_one() -> Self {
        Self {
            segments: Vec::new(),
            pre_origin_offset: 0.0,
        }
    }

    /// Constructs a piecewise-constant speed timeline from explicit keyframes.
    ///
    /// Unsorted inputs are stably sorted by `time` ascending; on equal timestamps the later entry
    /// wins. Before the first keyframe, visual speed defaults to `1.0×`. All offsets are anchored so
    /// `visual_distance_at(0.0) == 0.0`.
    pub fn from_keyframes(keyframes: &[TimeScaleKeyframe]) -> Self {
        let mut sorted: Vec<TimeScaleKeyframe> = keyframes
            .iter()
            .copied()
            .filter(|k| k.time.is_finite() && k.speed.is_finite())
            .collect();
        if sorted.is_empty() {
            return Self::constant_one();
        }
        sorted.sort_by(|a, b| a.time.total_cmp(&b.time));

        let mut segments = Vec::with_capacity(sorted.len());
        let first_time = sorted[0].time;
        // Integrate starting from `first_time` assuming `1.0×` for `t < first_time`, so `v(first_time) = first_time` initially.
        let mut offset = first_time;
        for i in 0..sorted.len() {
            let cur = sorted[i];
            segments.push(TimeScaleSegment {
                time_start: cur.time,
                speed: cur.speed,
                visual_offset: offset,
            });
            if let Some(next) = sorted.get(i + 1) {
                offset += (next.time - cur.time) * cur.speed;
            }
        }

        let mut timeline = Self {
            segments,
            pre_origin_offset: first_time,
        };

        // Re-anchor so `visual_distance_at(0.0) == 0.0` (matters when `first_time < 0.0`).
        let v0 = timeline.visual_distance_at(0.0);
        if v0 != 0.0 {
            timeline.pre_origin_offset -= v0;
            for seg in &mut timeline.segments {
                seg.visual_offset -= v0;
            }
        }

        timeline
    }

    /// Evaluates `visual_distance` at `real_seconds` in O(log N) (O(1) for `constant_one()`).
    #[inline]
    pub fn visual_distance_at(&self, real_seconds: f64) -> f64 {
        if self.segments.is_empty() {
            return real_seconds;
        }
        let first_time = self.segments[0].time_start;
        if real_seconds < first_time {
            return self.pre_origin_offset + (real_seconds - first_time);
        }
        // Largest index with `segments[idx].time_start <= real_seconds` (guaranteed >= 1 since `real_seconds >= first_time`).
        let idx = self.segments.partition_point(|s| s.time_start <= real_seconds) - 1;
        let seg = self.segments[idx];
        let v = seg.visual_offset + (real_seconds - seg.time_start) * seg.speed;
        if v == 0.0 { 0.0 } else { v }
    }

    /// Exact `(min_visual_distance, max_visual_distance)` over `[time_a, time_b]`.
    pub fn visual_distance_range(&self, time_a: f64, time_b: f64) -> (f64, f64) {
        let lo = time_a.min(time_b);
        let hi = time_a.max(time_b);
        if self.segments.is_empty() {
            return (lo, hi);
        }
        let mut min_v = f64::INFINITY;
        let mut max_v = f64::NEG_INFINITY;

        let mut sample = |t: f64| {
            if !t.is_finite() || t < lo || t > hi {
                return;
            }
            let v = self.visual_distance_at(t);
            if v < min_v {
                min_v = v;
            }
            if v > max_v {
                max_v = v;
            }
        };

        sample(lo);
        sample(hi);
        for seg in &self.segments {
            sample(seg.time_start);
        }

        if min_v > max_v {
            let v = self.visual_distance_at(lo);
            (v, v)
        } else {
            (min_v, max_v)
        }
    }

    /// Returns `true` if this timeline has no keyframes (constant `1.0×`).
    #[inline]
    pub fn is_constant_one(&self) -> bool {
        self.segments.is_empty()
    }
}
