//! Signed piecewise-linear beat ↔ real-seconds timeline (aligned with AAO Editor `BpmTimeline.ts`).
//!
//! - **Time origin**: the first effective BPM event (minimum `beat`; on beat ties, the last entry in
//!   array order) maps to `0.0` seconds. Beats before the origin extrapolate linearly to negative seconds.
//! - **Backflow regions** (`bpm < 0`): signed accumulation (`Δt = Δbeat * 60 / bpm`) naturally folds
//!   time backwards; reverse lookup (`seconds -> beat`) exposes all layer solutions and the default
//!   max-beat rule (ADR-0010 §5).

/// One BPM change event at an author-axis beat.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BpmEvent {
    pub beat: f64,
    pub bpm: f64,
}

/// One reverse-lookup solution: author-axis beat plus the owning BPM segment index ("layer").
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BpmBeatSolution {
    pub beat: f64,
    pub segment_index: usize,
}

/// Closed-interval representation of a half-open beat range returned by range reverse lookup.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BpmBeatRange {
    pub start: f64,
    pub end: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct BpmSegment {
    beat_start: f64,
    bpm: f64,
    seconds_per_beat: f64,
    offset_seconds: f64,
}

/// Piecewise-linear signed BPM timeline with O(log N) forward lookup and backflow-aware reverse lookup.
#[derive(Debug, Clone, PartialEq)]
pub struct BpmTimeline {
    segments: Vec<BpmSegment>,
    first_effective_segment_index: usize,
}

impl BpmTimeline {
    /// Builds a timeline from BPM events (unsorted input is stably sorted by `beat` ascending).
    ///
    /// On beat ties, array order is preserved so the later entry becomes effective from that beat
    /// onward (matching AAO Editor `BpmPredecessor` & `BpmTimeline`).
    pub fn from_events(events: &[BpmEvent]) -> Self {
        let mut sorted: Vec<BpmEvent> = events
            .iter()
            .copied()
            .filter(|e| e.beat.is_finite() && e.bpm.is_finite() && e.bpm != 0.0)
            .collect();
        // Rust's `sort_by` is guaranteed stable, preserving array order on equal beats.
        sorted.sort_by(|a, b| a.beat.total_cmp(&b.beat));

        let mut segments = Vec::with_capacity(sorted.len());
        let mut offset = 0.0;
        for i in 0..sorted.len() {
            let cur = sorted[i];
            let seconds_per_beat = 60.0 / cur.bpm;
            segments.push(BpmSegment {
                beat_start: cur.beat,
                bpm: cur.bpm,
                seconds_per_beat,
                offset_seconds: offset,
            });
            if let Some(next) = sorted.get(i + 1) {
                offset += (next.beat - cur.beat) * seconds_per_beat;
            }
        }

        let mut first_eff = 0;
        if let Some(first) = segments.first() {
            let first_beat = first.beat_start;
            while first_eff + 1 < segments.len()
                && segments[first_eff + 1].beat_start == first_beat
            {
                first_eff += 1;
            }
        }

        Self {
            segments,
            first_effective_segment_index: first_eff,
        }
    }

    /// Number of BPM segments (layers).
    #[inline]
    pub fn segment_count(&self) -> usize {
        self.segments.len()
    }

    /// Author-axis beat of the time origin (`t = 0`), or `0.0` if empty.
    #[inline]
    pub fn origin_beat(&self) -> f64 {
        self.segments
            .get(self.first_effective_segment_index)
            .map_or(0.0, |s| s.beat_start)
    }

    /// Segment index ("layer") active at `beat`.
    #[inline]
    pub fn segment_index_at_beat(&self, beat: f64) -> usize {
        if self.segments.is_empty() {
            return 0;
        }
        let count = self.segments.partition_point(|s| s.beat_start <= beat);
        if count == 0 {
            self.first_effective_segment_index
        } else {
            count - 1
        }
    }

    #[inline]
    fn segment_beat_bounds(&self, index: usize) -> (f64, f64) {
        let lower = if index == self.first_effective_segment_index {
            f64::NEG_INFINITY
        } else {
            self.segments[index].beat_start
        };
        let upper = self
            .segments
            .get(index + 1)
            .map_or(f64::INFINITY, |next| next.beat_start);
        (lower, upper)
    }

    /// Effective BPM at `beat` (or `0.0` if empty).
    #[inline]
    pub fn bpm_at_beat(&self, beat: f64) -> f64 {
        self.segments
            .get(self.segment_index_at_beat(beat))
            .map_or(0.0, |s| s.bpm)
    }

    /// Converts an author-axis `beat` to signed `real_seconds` in O(log N).
    #[inline]
    pub fn beat_to_seconds(&self, beat: f64) -> f64 {
        let Some(seg) = self.segments.get(self.segment_index_at_beat(beat)) else {
            return 0.0;
        };
        let seconds = seg.offset_seconds + (beat - seg.beat_start) * seg.seconds_per_beat;
        if seconds == 0.0 { 0.0 } else { seconds }
    }

    /// Converts `seconds` back to a beat anchored within a specific segment (extrapolating linearly).
    #[inline]
    pub fn beat_in_segment(&self, segment_index: usize, seconds: f64) -> f64 {
        if self.segments.is_empty() {
            return 0.0;
        }
        let clamped = segment_index.min(self.segments.len() - 1);
        let seg = self.segments[clamped];
        if !is_usable_per_beat(seg.seconds_per_beat) || !seconds.is_finite() {
            return seg.beat_start;
        }
        seg.beat_start + (seconds - seg.offset_seconds) / seg.seconds_per_beat
    }

    /// Reverse lookup: returns all `(beat, segment_index)` solutions for `seconds`, in segment order.
    ///
    /// Segment domains are half-open `[beat_start, next_beat_start)` so exact segment boundaries
    /// belong to the later segment (matching `beat_to_seconds`). The first effective segment extends
    /// to `-inf` and the last segment extends to `+inf`.
    pub fn seconds_to_beat_solutions(&self, seconds: f64) -> Vec<BpmBeatSolution> {
        let mut out = Vec::new();
        if !seconds.is_finite() {
            return out;
        }
        for (i, seg) in self.segments.iter().enumerate() {
            if !is_usable_per_beat(seg.seconds_per_beat) {
                continue;
            }
            let beat = seg.beat_start + (seconds - seg.offset_seconds) / seg.seconds_per_beat;
            if !beat.is_finite() {
                continue;
            }
            let (lower, upper) = self.segment_beat_bounds(i);
            if beat < lower || beat >= upper {
                continue;
            }
            out.push(BpmBeatSolution {
                beat,
                segment_index: i,
            });
        }
        out
    }

    /// Default single-value reverse lookup (maximum beat solution; ADR-0010 §5).
    pub fn max_beat_solution(&self, seconds: f64) -> BpmBeatSolution {
        let sols = self.seconds_to_beat_solutions(seconds);
        if let Some(&last) = sols.last() {
            return last;
        }
        if self.segments.is_empty() {
            return BpmBeatSolution {
                beat: 0.0,
                segment_index: 0,
            };
        }
        let last = self.segments.len() - 1;
        BpmBeatSolution {
            beat: self.beat_in_segment(last, seconds),
            segment_index: last,
        }
    }

    /// Exact `(min_seconds, max_seconds)` covered by the author-axis beat interval `[beat_a, beat_b]`.
    ///
    /// Samples both endpoints and all internal BPM segment boundaries so backflow extrema are captured.
    pub fn seconds_range_of_beats(&self, beat_a: f64, beat_b: f64) -> (f64, f64) {
        if self.segments.is_empty() {
            return (0.0, 0.0);
        }
        let lo = beat_a.min(beat_b);
        let hi = beat_a.max(beat_b);
        let mut min_s = f64::INFINITY;
        let mut max_s = f64::NEG_INFINITY;

        let mut sample = |b: f64| {
            if !b.is_finite() || b < lo || b > hi {
                return;
            }
            let s = self.beat_to_seconds(b);
            if s < min_s {
                min_s = s;
            }
            if s > max_s {
                max_s = s;
            }
        };

        sample(lo);
        sample(hi);
        for seg in &self.segments {
            sample(seg.beat_start);
        }

        if min_s > max_s {
            let s = self.beat_to_seconds(lo);
            (s, s)
        } else {
            (min_s, max_s)
        }
    }

    /// Reverse range lookup: all author-axis beat intervals whose time falls inside `[sec_a, sec_b]`.
    pub fn beat_ranges_for_seconds_range(&self, sec_a: f64, sec_b: f64) -> Vec<BpmBeatRange> {
        let lo = sec_a.min(sec_b);
        let hi = sec_a.max(sec_b);
        let mut out = Vec::new();
        for (i, seg) in self.segments.iter().enumerate() {
            if !is_usable_per_beat(seg.seconds_per_beat) {
                continue;
            }
            let a = seg.beat_start + (lo - seg.offset_seconds) / seg.seconds_per_beat;
            let b = seg.beat_start + (hi - seg.offset_seconds) / seg.seconds_per_beat;
            let (lower, upper) = self.segment_beat_bounds(i);
            let start = a.min(b).max(lower);
            let eps = if i + 1 < self.segments.len() {
                1e-9
            } else {
                0.0
            };
            let end = a.max(b).min(upper) - eps;
            if end >= start {
                out.push(BpmBeatRange { start, end });
            }
        }
        out
    }
}

#[inline]
fn is_usable_per_beat(per_beat: f64) -> bool {
    per_beat.is_finite() && per_beat != 0.0
}
