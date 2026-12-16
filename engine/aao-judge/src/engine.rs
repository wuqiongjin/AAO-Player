//! Deterministic, zero-allocation 120Hz multi-touch judgement state machine (`ADR-0002`).

use std::sync::Arc;

use aao_audio::{ClockAnchor, KeySoundId};
use aao_chart::{
    CompiledNote, CompiledNoteKind, CompiledPlayChart, Direction, KeySoundKind, KeySoundSpec,
    SlideNodeRole, directional_covered_lanes,
};
use serde::{Deserialize, Serialize};

use crate::config::{
    ANTI_STEAL_CHORD_WINDOW_MS, Achievement, DIRECTIONAL_FORWARD_THRESHOLD_LANES,
    DIRECTIONAL_WRONG_DIR_THRESHOLD_LANES, FLICK_POST_DOWN_GRACE_SEC, FLICK_SWIPE_THRESHOLD_LANES,
    FlickSwipeMode, JudgeConfig, JudgeGrade, JudgePreset, JudgeRuleProfile, JudgeViewport,
    JudgeWindows, MAX_LIFE, SlideRuleMode, TimingBias,
};
use crate::touch::{ActiveTouchTracker, TouchEvent, TouchPhase};

/// Maximum hit burst events retained in `JudgeRenderSnapshot` (matches `aao-render` ring capacity).
pub const MAX_SNAPSHOT_HIT_EFFECTS: usize = 48;
/// Maximum simultaneous held slide visuals retained in `JudgeRenderSnapshot`.
pub const MAX_SNAPSHOT_ACTIVE_HOLDS: usize = 32;
/// Maximum empty-lane tap feedback events retained in `JudgeRenderSnapshot`.
pub const MAX_SNAPSHOT_EMPTY_TAPS: usize = 32;
/// Duration (seconds) a hit burst event remains in `JudgeRenderSnapshot`.
pub const HIT_EFFECT_RETENTION_SEC: f64 = 0.65;
/// Duration (seconds) an empty-lane tap feedback event remains in `JudgeRenderSnapshot`.
pub const EMPTY_TAP_RETENTION_SEC: f64 = 0.45;

/// One key-sound trigger emitted by `JudgeEngine::step` (consumed by `aao-audio`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JudgeAudioEvent {
    pub id: KeySoundId,
    pub gain: f32,
}

/// One recent non-MISS hit burst retained for `aao-render` (Ticket 16 layered effects).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HitEffectEvent {
    pub note_index: usize,
    pub lane: f64,
    pub kind: CompiledNoteKind,
    pub hit_time: f64,
    pub grade: JudgeGrade,
}

/// One recent unconsumed empty-lane tap retained for `aao-render` (Ticket 19: 0.2s lane flash + 0.4s slot glow).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EmptyTapEvent {
    /// Physical visual lane index (`0..=6`, already in screen space; must not be mirrored again).
    pub visual_lane: u8,
    pub tap_time: f64,
}

/// One actively held slide cap/ring visual retained for `aao-render` (Ticket 16 dual rotating rings).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActiveHoldVisual {
    pub slide_index: u32,
    pub lane: f64,
    pub hold_among: bool,
}

/// Most recent judgement displayed above the judgement line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LastJudgeDisplay {
    pub grade: JudgeGrade,
    pub timing_bias: Option<TimingBias>,
    pub hit_time: f64,
    pub stacked: bool,
}

/// Zero-allocation per-frame judgement state consumed by `aao-render`.
#[derive(Debug, Clone)]
pub struct JudgeRenderSnapshot {
    pub combo: u32,
    pub max_combo: u32,
    pub score: u32,
    pub life: u32,
    pub max_life: u32,
    pub is_practice: bool,
    pub show_fast_slow: bool,
    pub last_judge: Option<LastJudgeDisplay>,
    pub any_hold_active: bool,
    hit_effects: [Option<HitEffectEvent>; MAX_SNAPSHOT_HIT_EFFECTS],
    hit_effect_len: usize,
    active_holds: [Option<ActiveHoldVisual>; MAX_SNAPSHOT_ACTIVE_HOLDS],
    active_hold_len: usize,
    empty_taps: [Option<EmptyTapEvent>; MAX_SNAPSHOT_EMPTY_TAPS],
    empty_tap_len: usize,
}

impl Default for JudgeRenderSnapshot {
    fn default() -> Self {
        Self::new()
    }
}

impl JudgeRenderSnapshot {
    pub const fn new() -> Self {
        Self {
            combo: 0,
            max_combo: 0,
            score: 0,
            life: MAX_LIFE,
            max_life: MAX_LIFE,
            is_practice: false,
            show_fast_slow: true,
            last_judge: None,
            any_hold_active: false,
            hit_effects: [None; MAX_SNAPSHOT_HIT_EFFECTS],
            hit_effect_len: 0,
            active_holds: [None; MAX_SNAPSHOT_ACTIVE_HOLDS],
            active_hold_len: 0,
            empty_taps: [None; MAX_SNAPSHOT_EMPTY_TAPS],
            empty_tap_len: 0,
        }
    }

    pub fn hit_effects(&self) -> impl Iterator<Item = HitEffectEvent> + '_ {
        self.hit_effects[..self.hit_effect_len].iter().filter_map(|e| *e)
    }

    pub fn active_holds(&self) -> impl Iterator<Item = ActiveHoldVisual> + '_ {
        self.active_holds[..self.active_hold_len].iter().filter_map(|e| *e)
    }

    pub fn empty_taps(&self) -> impl Iterator<Item = EmptyTapEvent> + '_ {
        self.empty_taps[..self.empty_tap_len].iter().filter_map(|e| *e)
    }

    fn push_hit_effect(&mut self, ev: HitEffectEvent) {
        if self.hit_effect_len < MAX_SNAPSHOT_HIT_EFFECTS {
            self.hit_effects[self.hit_effect_len] = Some(ev);
            self.hit_effect_len += 1;
        } else {
            self.hit_effects.copy_within(1.., 0);
            self.hit_effects[MAX_SNAPSHOT_HIT_EFFECTS - 1] = Some(ev);
        }
    }

    fn prune_hit_effects(&mut self, now_sec: f64) {
        let mut write = 0usize;
        for read in 0..self.hit_effect_len {
            if let Some(ev) = self.hit_effects[read] {
                let age = now_sec - ev.hit_time;
                if (-0.05..=HIT_EFFECT_RETENTION_SEC).contains(&age) {
                    self.hit_effects[write] = Some(ev);
                    write += 1;
                }
            }
        }
        for slot in &mut self.hit_effects[write..self.hit_effect_len] {
            *slot = None;
        }
        self.hit_effect_len = write;
    }

    fn push_empty_tap(&mut self, ev: EmptyTapEvent) {
        if self.empty_tap_len < MAX_SNAPSHOT_EMPTY_TAPS {
            self.empty_taps[self.empty_tap_len] = Some(ev);
            self.empty_tap_len += 1;
        } else {
            self.empty_taps.copy_within(1.., 0);
            self.empty_taps[MAX_SNAPSHOT_EMPTY_TAPS - 1] = Some(ev);
        }
    }

    fn prune_empty_taps(&mut self, now_sec: f64) {
        let mut write = 0usize;
        for read in 0..self.empty_tap_len {
            if let Some(ev) = self.empty_taps[read] {
                let age = now_sec - ev.tap_time;
                if (-0.05..=EMPTY_TAP_RETENTION_SEC).contains(&age) {
                    self.empty_taps[write] = Some(ev);
                    write += 1;
                }
            }
        }
        for slot in &mut self.empty_taps[write..self.empty_tap_len] {
            *slot = None;
        }
        self.empty_tap_len = write;
    }

    fn clear_active_holds(&mut self) {
        for slot in &mut self.active_holds[..self.active_hold_len] {
            *slot = None;
        }
        self.active_hold_len = 0;
    }

    fn push_active_hold(&mut self, hold: ActiveHoldVisual) {
        if self.active_hold_len < MAX_SNAPSHOT_ACTIVE_HOLDS {
            self.active_holds[self.active_hold_len] = Some(hold);
            self.active_hold_len += 1;
        }
    }
}

/// Complete end-of-song session result & metadata contract (`ADR-0002 §6`, consumed by Ticket 07).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JudgeSessionResult {
    pub judge_preset: JudgePreset,
    pub rule_profile: JudgeRuleProfile,
    pub is_practice: bool,
    pub playback_rate: f64,
    pub start_seconds: f64,
    pub invincible: bool,
    pub adjacent_lane_anti_steal: bool,
    pub slide_rule_mode: SlideRuleMode,
    pub flick_swipe_mode: FlickSwipeMode,
    pub achievement: Achievement,
    pub total_notes: u32,
    pub perfect: u32,
    pub great: u32,
    pub good: u32,
    pub bad: u32,
    pub miss: u32,
    pub max_combo: u32,
    pub score: u32,
    pub life: u32,
    pub max_life: u32,
    pub fast_count: u32,
    pub slow_count: u32,
    pub mean_offset_ms: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum NoteState {
    Skipped,
    Pending,
    FlickArmed {
        pointer_id: u32,
        down_time: f64,
        down_x_px: f32,
        down_y_px: f32,
        deadline: f64,
        is_slide_end: bool,
        is_straight_long: bool,
    },
    Judged {
        grade: JudgeGrade,
        hit_time: f64,
    },
}

#[derive(Debug, Clone, Copy)]
struct SlideState {
    is_straight_long: bool,
    is_folded: bool,
    node_start: usize,
    node_len: usize,
    next_cursor: usize,
    bound_pointer: Option<u32>,
    end_flick_anchor: Option<(f32, f32)>,
    paused_hold: bool,
}

impl SlideState {
    #[inline]
    fn is_finished(&self) -> bool {
        self.next_cursor >= self.node_len
    }
}

#[derive(Debug, Clone, Copy)]
struct DownCandidate {
    note_idx: usize,
    real_seconds: f64,
    dt_real_ms: f64,
    lat_dist: f32,
    on_lane: bool,
    in_perfect: bool,
    is_late_residual: bool,
}

/// Core zero-allocation multi-touch judgement engine.
pub struct JudgeEngine {
    config: JudgeConfig,
    chart: Option<Arc<CompiledPlayChart>>,
    note_states: Vec<NoteState>,
    slide_states: Vec<SlideState>,
    slide_node_indices: Vec<usize>,
    finished_slides: Vec<bool>,
    slide_clip_times: Vec<f64>,
    hidden_bands: Vec<bool>,
    touches: ActiveTouchTracker,
    expire_cursor: usize,
    active_playable_count: u32,
    playback_rate: f64,

    perfect: u32,
    great: u32,
    good: u32,
    bad: u32,
    miss: u32,
    combo: u32,
    max_combo: u32,
    life: u32,
    weighted_score_sum: u64,
    fast_count: u32,
    slow_count: u32,
    offset_sum_ms: f64,
    hit_count: u32,
    last_judge_time: Option<f64>,
    has_paused_holds: bool,

    snapshot: JudgeRenderSnapshot,
}

impl JudgeEngine {
    pub fn new(config: JudgeConfig) -> Self {
        Self {
            config: config.sanitized(),
            chart: None,
            note_states: Vec::new(),
            slide_states: Vec::new(),
            slide_node_indices: Vec::new(),
            finished_slides: Vec::new(),
            slide_clip_times: Vec::new(),
            hidden_bands: Vec::new(),
            touches: ActiveTouchTracker::new(),
            expire_cursor: 0,
            active_playable_count: 0,
            playback_rate: 1.0,
            perfect: 0,
            great: 0,
            good: 0,
            bad: 0,
            miss: 0,
            combo: 0,
            max_combo: 0,
            life: MAX_LIFE,
            weighted_score_sum: 0,
            fast_count: 0,
            slow_count: 0,
            offset_sum_ms: 0.0,
            hit_count: 0,
            last_judge_time: None,
            has_paused_holds: false,
            snapshot: JudgeRenderSnapshot::new(),
        }
    }

    pub fn config(&self) -> JudgeConfig {
        self.config
    }

    pub fn set_config(&mut self, config: JudgeConfig) {
        let next = config.sanitized();
        let start_changed = (next.start_seconds - self.config.start_seconds).abs() > 1e-6;
        self.config = next;
        self.snapshot.show_fast_slow = self.config.show_fast_slow;
        self.snapshot.is_practice = self.config.is_practice(self.playback_rate);
        self.snapshot.score = if self.snapshot.is_practice {
            0
        } else {
            self.compute_normalized_score()
        };
        if start_changed && self.chart.is_some() {
            self.reset_for_start(self.config.start_seconds);
        }
    }

    pub fn load_chart(&mut self, chart: Option<Arc<CompiledPlayChart>>) {
        self.chart = chart;
        self.rebuild_state_tables(self.config.start_seconds);
    }

    pub fn reset_for_start(&mut self, start_seconds: f64) {
        let start = if start_seconds.is_finite() && start_seconds > 0.0 {
            start_seconds
        } else {
            0.0
        };
        self.config.start_seconds = start;
        self.rebuild_state_tables(start);
    }

    pub fn on_pause(&mut self) {
        self.touches.clear();
        for slide in &mut self.slide_states {
            if slide.bound_pointer.is_some() && !slide.is_finished() && !slide.is_folded {
                slide.paused_hold = true;
                self.has_paused_holds = true;
            }
            slide.bound_pointer = None;
            slide.end_flick_anchor = None;
        }
        for state in &mut self.note_states {
            if matches!(state, NoteState::FlickArmed { .. }) {
                *state = NoteState::Pending;
            }
        }
        self.snapshot.any_hold_active = false;
        self.snapshot.clear_active_holds();
    }

    #[inline]
    pub fn is_note_visible(&self, note_index: usize) -> bool {
        matches!(
            self.note_states.get(note_index),
            Some(NoteState::Pending | NoteState::FlickArmed { .. })
        )
    }

    #[inline]
    pub fn finished_slides(&self) -> &[bool] {
        &self.finished_slides
    }

    /// Per-slide consumed band cutoff in playback seconds (`NEG_INFINITY` when unheld/unconsumed).
    #[inline]
    pub fn slide_clip_times(&self) -> &[f64] {
        &self.slide_clip_times
    }

    /// Per-band visibility mask aligned with `CompiledPlayChart.bands`: `true` when that band's
    /// logical span has been invalidated (start node judged `MISS` or end node already judged).
    #[inline]
    pub fn hidden_bands(&self) -> &[bool] {
        &self.hidden_bands
    }

    #[inline]
    pub fn snapshot(&self) -> &JudgeRenderSnapshot {
        &self.snapshot
    }

    pub fn session_result(&self) -> JudgeSessionResult {
        let is_practice = self.config.is_practice(self.playback_rate);
        let score = if is_practice { 0 } else { self.compute_normalized_score() };
        let rule_profile = self
            .chart
            .as_ref()
            .map(|c| JudgeRuleProfile::from(c.options.rule_profile))
            .unwrap_or_default();
        let mean_offset_ms = if self.hit_count > 0 {
            self.offset_sum_ms / f64::from(self.hit_count)
        } else {
            0.0
        };
        let achievement = if self.life == 0 {
            Achievement::Fail
        } else if self.active_playable_count > 0
            && self.perfect == self.active_playable_count
            && self.great == 0
            && self.good == 0
            && self.bad == 0
            && self.miss == 0
        {
            Achievement::AllPerfect
        } else if self.active_playable_count > 0
            && self.perfect + self.great == self.active_playable_count
            && self.good == 0
            && self.bad == 0
            && self.miss == 0
        {
            Achievement::FullCombo
        } else {
            Achievement::Clear
        };

        JudgeSessionResult {
            judge_preset: self.config.preset,
            rule_profile,
            is_practice,
            playback_rate: self.playback_rate,
            start_seconds: self.config.start_seconds,
            invincible: self.config.invincible,
            adjacent_lane_anti_steal: self.config.adjacent_lane_anti_steal,
            slide_rule_mode: self.config.slide_rule_mode,
            flick_swipe_mode: self.config.flick_swipe_mode,
            achievement,
            total_notes: self.active_playable_count,
            perfect: self.perfect,
            great: self.great,
            good: self.good,
            bad: self.bad,
            miss: self.miss,
            max_combo: self.max_combo,
            score,
            life: self.life,
            max_life: MAX_LIFE,
            fast_count: self.fast_count,
            slow_count: self.slow_count,
            mean_offset_ms,
        }
    }

    pub fn step(
        &mut self,
        events: &[TouchEvent],
        anchor: ClockAnchor,
        now_sec: f64,
        viewport: JudgeViewport,
        out_audio: &mut Vec<JudgeAudioEvent>,
    ) {
        out_audio.clear();
        let rate = if anchor.playback_rate.is_finite() && anchor.playback_rate > 0.05 {
            anchor.playback_rate
        } else {
            1.0
        };
        self.playback_rate = rate;
        let is_practice = self.config.is_practice(rate);
        self.snapshot.is_practice = is_practice;
        self.snapshot.show_fast_slow = self.config.show_fast_slow;

        let Some(chart) = self.chart.clone() else {
            for &ev in events {
                self.touches.apply(ev);
            }
            self.snapshot.any_hold_active = false;
            self.snapshot.clear_active_holds();
            return;
        };

        let windows = self.config.preset.windows();

        if self.has_paused_holds && anchor.is_playing {
            self.resolve_paused_holds(&chart, now_sec, viewport, out_audio);
        }

        for &ev in events {
            self.touches.apply(ev);
            if !anchor.is_playing {
                continue;
            }
            let ev_time = anchor.song_time_at_host_ns(ev.host_time_ns);
            match ev.phase {
                TouchPhase::Down => {
                    self.handle_down(&chart, ev, ev_time, rate, windows, viewport, out_audio);
                }
                TouchPhase::Move => {
                    self.handle_move(&chart, ev, ev_time, rate, windows, viewport, out_audio);
                }
                TouchPhase::Up => {
                    self.handle_up(&chart, ev, ev_time, rate, windows, viewport, out_audio);
                }
                TouchPhase::Cancel => {
                    self.handle_cancel(ev.pointer_id);
                }
            }
        }

        if anchor.is_playing {
            self.check_held_slide_ticks(&chart, now_sec, rate, windows, viewport, out_audio);
            self.expire_armed_flicks(&chart, now_sec, out_audio);
            self.expire_overdue_notes(&chart, now_sec, rate, windows, out_audio);
        }

        let audio_n = out_audio.len();
        if audio_n > 1 {
            let scale = 1.0 / (audio_n as f32).sqrt();
            for ev in out_audio.iter_mut() {
                ev.gain *= scale;
            }
        }

        self.snapshot.prune_hit_effects(now_sec);
        self.snapshot.prune_empty_taps(now_sec);
        self.snapshot.clear_active_holds();
        let mut any_hold = false;
        for (si, slide) in self.slide_states.iter().enumerate() {
            let slide_idx = si as u32;
            let pre_start_auto_hold = !slide.is_folded && slide.node_len > 0 && {
                let first_nidx = self.slide_node_indices[slide.node_start];
                matches!(
                    chart.notes[first_nidx].kind,
                    CompiledNoteKind::SlideNode { role: SlideNodeRole::Start, .. }
                ) && self.note_states[first_nidx] == NoteState::Pending
                    && now_sec < chart.notes[first_nidx].real_seconds
            };
            let actively_held =
                !pre_start_auto_hold && slide.bound_pointer.is_some() && !slide.is_finished() && !slide.is_folded;
            let mut is_held = actively_held;
            if pre_start_auto_hold || actively_held {
                let mut emitted = false;
                for band in chart.slide_bands(slide_idx) {
                    let active = if pre_start_auto_hold {
                        band.t0 != band.t1 && now_sec > band.min_time() && now_sec <= band.max_time()
                    } else {
                        band.t0 != band.t1 && band.covers_time(now_sec)
                    };
                    if active {
                        is_held = true;
                        if anchor.is_playing {
                            any_hold = true;
                            emitted = true;
                            self.snapshot.push_active_hold(ActiveHoldVisual {
                                slide_index: slide_idx,
                                lane: band.lane_at_time(now_sec),
                                hold_among: band.hold_among,
                            });
                        }
                    }
                }
                if actively_held && anchor.is_playing {
                    any_hold = true;
                }
                if actively_held
                    && anchor.is_playing
                    && !emitted
                    && let Some(nidx) = self.slide_next_note_index(si)
                    && matches!(
                        chart.notes[nidx].kind,
                        CompiledNoteKind::SlideNode { role: SlideNodeRole::End, .. }
                    )
                    && now_sec > chart.notes[nidx].real_seconds
                {
                    self.snapshot.push_active_hold(ActiveHoldVisual {
                        slide_index: slide_idx,
                        lane: chart.notes[nidx].lane,
                        hold_among: false,
                    });
                }
            }
            if is_held {
                self.slide_clip_times[si] = self.slide_clip_times[si].max(now_sec);
            }
        }
        for (bi, band) in chart.bands.iter().enumerate() {
            let start_missed = band.start_note_index.is_some_and(|idx| {
                matches!(
                    self.note_states.get(idx as usize),
                    Some(NoteState::Judged {
                        grade: JudgeGrade::Miss,
                        ..
                    })
                )
            });
            let end_judged = band.end_note_index.is_some_and(|idx| {
                matches!(
                    self.note_states.get(idx as usize),
                    Some(NoteState::Judged { .. })
                )
            });
            self.hidden_bands[bi] = start_missed || end_judged;
        }
        self.snapshot.any_hold_active = any_hold;
        self.snapshot.combo = self.combo;
        self.snapshot.max_combo = self.max_combo;
        self.snapshot.life = self.life;
        self.snapshot.max_life = MAX_LIFE;
        self.snapshot.score = if is_practice {
            0
        } else {
            self.compute_normalized_score()
        };
    }

    fn rebuild_state_tables(&mut self, start_seconds: f64) {
        self.note_states.clear();
        self.slide_states.clear();
        self.slide_node_indices.clear();
        self.finished_slides.clear();
        self.slide_clip_times.clear();
        self.hidden_bands.clear();
        self.touches.clear();
        self.expire_cursor = 0;
        self.active_playable_count = 0;
        self.perfect = 0;
        self.great = 0;
        self.good = 0;
        self.bad = 0;
        self.miss = 0;
        self.combo = 0;
        self.max_combo = 0;
        self.life = MAX_LIFE;
        self.weighted_score_sum = 0;
        self.fast_count = 0;
        self.slow_count = 0;
        self.offset_sum_ms = 0.0;
        self.hit_count = 0;
        self.last_judge_time = None;
        self.has_paused_holds = false;
        self.snapshot = JudgeRenderSnapshot::new();
        self.snapshot.show_fast_slow = self.config.show_fast_slow;
        self.snapshot.is_practice = self.config.is_practice(self.playback_rate);

        let Some(ref chart) = self.chart else {
            return;
        };

        self.note_states.resize(chart.notes.len(), NoteState::Pending);
        for (i, note) in chart.notes.iter().enumerate() {
            if note.real_seconds < start_seconds - 1e-6 {
                self.note_states[i] = NoteState::Skipped;
            } else {
                self.active_playable_count += 1;
            }
        }
        while self.expire_cursor < self.note_states.len()
            && self.note_states[self.expire_cursor] == NoteState::Skipped
        {
            self.expire_cursor += 1;
        }

        let num_slides = chart.slides.len();
        let mut counts = vec![0usize; num_slides];
        for note in &chart.notes {
            if let CompiledNoteKind::SlideNode { slide_index, role, .. } = note.kind
                && role != SlideNodeRole::SingleEndpoint
                && (slide_index as usize) < num_slides
            {
                counts[slide_index as usize] += 1;
            }
        }
        let mut offsets = vec![0usize; num_slides];
        let mut total_nodes = 0usize;
        for si in 0..num_slides {
            offsets[si] = total_nodes;
            total_nodes += counts[si];
        }
        self.slide_node_indices.resize(total_nodes, 0);
        let mut cursors = offsets.clone();
        for (idx, note) in chart.notes.iter().enumerate() {
            if let CompiledNoteKind::SlideNode { slide_index, role, .. } = note.kind
                && role != SlideNodeRole::SingleEndpoint
                && (slide_index as usize) < num_slides
            {
                let si = slide_index as usize;
                self.slide_node_indices[cursors[si]] = idx;
                cursors[si] += 1;
            }
        }

        self.slide_states.reserve(num_slides);
        self.finished_slides.resize(num_slides, false);
        self.slide_clip_times.resize(num_slides, f64::NEG_INFINITY);
        self.hidden_bands.resize(chart.bands.len(), false);
        for (si, slide) in chart.slides.iter().enumerate() {
            let node_start = offsets[si];
            let node_len = counts[si];
            let slice = &self.slide_node_indices[node_start..node_start + node_len];

            // A slide is folded iff its visible nodes' role rank reverses in playback (`real_seconds`)
            // order. Slides whose `hidden` transition segments cross negative BPM (e.g. `150030`
            // opening) while visible `Start -> Tick* -> End` remain monotonic keep full finger-bound
            // slide tracking + pre-Start auto-hold visuals.
            let mut is_folded = false;
            if node_len >= 2 {
                let mut prev_rank = 0u8;
                for &nidx in slice {
                    let rank = match chart.notes[nidx].kind {
                        CompiledNoteKind::SlideNode { role: SlideNodeRole::Start, .. } => 1,
                        CompiledNoteKind::SlideNode { role: SlideNodeRole::Tick, .. } => 2,
                        CompiledNoteKind::SlideNode { role: SlideNodeRole::End, .. } => 3,
                        _ => prev_rank,
                    };
                    if rank < prev_rank {
                        is_folded = true;
                        break;
                    }
                    prev_rank = rank;
                }
            }

            let mut next_cursor = 0usize;
            while next_cursor < node_len
                && self.note_states[slice[next_cursor]] == NoteState::Skipped
            {
                next_cursor += 1;
            }
            self.finished_slides[si] = next_cursor >= node_len;
            self.slide_states.push(SlideState {
                is_straight_long: slide.is_straight_long,
                is_folded,
                node_start,
                node_len,
                next_cursor,
                bound_pointer: None,
                end_flick_anchor: None,
                paused_hold: false,
            });
        }
    }

    #[inline]
    fn compute_normalized_score(&self) -> u32 {
        let total = u64::from(self.active_playable_count);
        if total == 0 {
            return 0;
        }
        let max_weighted = total * 10;
        if self.weighted_score_sum >= max_weighted {
            1_000_000
        } else {
            ((self.weighted_score_sum * 1_000_000) / max_weighted) as u32
        }
    }

    #[inline]
    fn is_finger_bound_to_slide(&self, pointer_id: u32) -> bool {
        self.slide_states
            .iter()
            .any(|s| s.bound_pointer == Some(pointer_id))
    }

    #[inline]
    fn find_slide_for_finger(&self, pointer_id: u32) -> Option<usize> {
        self.slide_states
            .iter()
            .position(|s| s.bound_pointer == Some(pointer_id))
    }

    #[inline]
    fn slide_next_note_index(&self, slide_idx: usize) -> Option<usize> {
        let s = self.slide_states.get(slide_idx)?;
        if s.next_cursor < s.node_len {
            Some(self.slide_node_indices[s.node_start + s.next_cursor])
        } else {
            None
        }
    }

    fn advance_slide_cursor(&mut self, slide_idx: usize) {
        if let Some(s) = self.slide_states.get_mut(slide_idx) {
            while s.next_cursor < s.node_len {
                let nidx = self.slide_node_indices[s.node_start + s.next_cursor];
                if matches!(
                    self.note_states[nidx],
                    NoteState::Pending | NoteState::FlickArmed { .. }
                ) {
                    break;
                }
                s.next_cursor += 1;
            }
            if s.is_finished() {
                s.bound_pointer = None;
                s.end_flick_anchor = None;
                self.finished_slides[slide_idx] = true;
            }
        }
    }

    /// Resolves slides suspended by `on_pause()` on the first playing frame after resume (ADR-0002 §3.1(5) B1).
    /// Greedily matches each suspended slide to the nearest unbound active finger on its current band lane;
    /// any suspended slide without an active finger at resume immediately breaks as an early-release MISS.
    fn resolve_paused_holds(
        &mut self,
        chart: &CompiledPlayChart,
        now_sec: f64,
        viewport: JudgeViewport,
        out_audio: &mut Vec<JudgeAudioEvent>,
    ) {
        self.has_paused_holds = false;
        let mut suspended: [(usize, f64); 32] = [(0, 0.0); 32];
        let mut suspended_len = 0usize;

        for (si, slide) in self.slide_states.iter_mut().enumerate() {
            if !slide.paused_hold {
                continue;
            }
            slide.paused_hold = false;
            if slide.is_finished() || slide.is_folded {
                continue;
            }
            let mut target_lane: Option<f64> = None;
            for band in chart.slide_bands(si as u32) {
                if band.t0 != band.t1 && band.covers_time(now_sec) {
                    target_lane = Some(band.lane_at_time(now_sec));
                    break;
                }
            }
            if target_lane.is_none() && slide.next_cursor < slide.node_len {
                let nidx = self.slide_node_indices[slide.node_start + slide.next_cursor];
                target_lane = Some(chart.notes[nidx].lane);
            }
            if let Some(lane) = target_lane
                && suspended_len < suspended.len()
            {
                suspended[suspended_len] = (si, lane);
                suspended_len += 1;
            }
        }

        if suspended_len == 0 {
            return;
        }

        let mut matched_slide = [false; 32];
        let mut used_pointers: [u32; 32] = [0; 32];
        let mut used_ptr_len = 0usize;

        loop {
            let mut best: Option<(usize, u32, f32, f32, f32)> = None;
            for (idx, &(si, chart_lane)) in suspended[..suspended_len].iter().enumerate() {
                if matched_slide[idx] {
                    continue;
                }
                let eff_lane = viewport.effective_lane(chart_lane);
                for t in self.touches.active_touches() {
                    if !viewport.is_valid_down_y(t.y_px) {
                        continue;
                    }
                    if self.is_finger_bound_to_slide(t.pointer_id)
                        || used_pointers[..used_ptr_len].contains(&t.pointer_id)
                    {
                        continue;
                    }
                    let touch_lane = viewport.touch_lane(t.x_px);
                    let Some(dist) = viewport.hitbox_distance(touch_lane, eff_lane, eff_lane) else {
                        continue;
                    };
                    if best.is_none_or(|b| dist < b.4 || ((dist - b.4).abs() <= 1e-6 && si < suspended[b.0].0)) {
                        best = Some((idx, t.pointer_id, t.x_px, t.y_px, dist));
                    }
                }
            }
            let Some((idx, pid, tx, ty, _)) = best else {
                break;
            };
            let si = suspended[idx].0;
            matched_slide[idx] = true;
            if used_ptr_len < used_pointers.len() {
                used_pointers[used_ptr_len] = pid;
                used_ptr_len += 1;
            }
            self.slide_states[si].bound_pointer = Some(pid);
            self.slide_states[si].end_flick_anchor = Some((tx, ty));
        }

        for (idx, &(si, _)) in suspended[..suspended_len].iter().enumerate() {
            if matched_slide[idx] {
                continue;
            }
            if let Some(nidx) = self.slide_next_note_index(si)
                && self.note_states[nidx] == NoteState::Pending
            {
                self.record_judgement(chart, nidx, JudgeGrade::Miss, 0.0, now_sec, out_audio);
                self.advance_slide_cursor(si);
            }
        }
    }

    #[inline]
    fn note_lane_interval(note: &CompiledNote, viewport: JudgeViewport) -> (f32, f32) {
        let eff_lane = viewport.effective_lane(note.lane);
        match note.kind {
            CompiledNoteKind::Directional { direction, width } => {
                let eff_dir = viewport.effective_direction(direction);
                let mut min_l = f32::INFINITY;
                let mut max_l = f32::NEG_INFINITY;
                for l in directional_covered_lanes(f64::from(eff_lane), eff_dir, width) {
                    let lf = l as f32;
                    min_l = min_l.min(lf);
                    max_l = max_l.max(lf);
                }
                if min_l.is_finite() {
                    (min_l, max_l)
                } else {
                    (eff_lane, eff_lane)
                }
            }
            _ => (eff_lane, eff_lane),
        }
    }

    #[inline]
    fn hitbox_distance_for_note(
        note: &CompiledNote,
        x_px: f32,
        viewport: JudgeViewport,
    ) -> Option<f32> {
        let touch_lane = viewport.touch_lane(x_px);
        let (lo, hi) = Self::note_lane_interval(note, viewport);
        viewport.hitbox_distance(touch_lane, lo, hi)
    }

    #[inline]
    fn is_in_lane_hitbox(chart_lane: f64, x_px: f32, viewport: JudgeViewport) -> bool {
        let touch_lane = viewport.touch_lane(x_px);
        let eff = viewport.effective_lane(chart_lane);
        viewport.hitbox_distance(touch_lane, eff, eff).is_some()
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_down(
        &mut self,
        chart: &CompiledPlayChart,
        ev: TouchEvent,
        ev_time: f64,
        rate: f64,
        windows: JudgeWindows,
        viewport: JudgeViewport,
        out_audio: &mut Vec<JudgeAudioEvent>,
    ) {
        if !viewport.is_valid_down_y(ev.y_px) {
            return;
        }
        let finger_bound = self.is_finger_bound_to_slide(ev.pointer_id);
        let max_search_early = windows.bad_ms * 0.001 * rate + 0.01;
        let max_search_late = windows.slide_late_ms * 0.001 * rate + 0.01;

        let mut cands = [DownCandidate {
            note_idx: 0,
            real_seconds: 0.0,
            dt_real_ms: 0.0,
            lat_dist: 0.0,
            on_lane: false,
            in_perfect: false,
            is_late_residual: false,
        }; 32];
        let mut cand_len = 0usize;

        let lo_idx = chart
            .notes
            .partition_point(|n| n.real_seconds < ev_time - max_search_late);
        let hi_idx = chart
            .notes
            .partition_point(|n| n.real_seconds <= ev_time + max_search_early);

        for note_idx in lo_idx..hi_idx {
            if self.note_states[note_idx] != NoteState::Pending {
                continue;
            }
            let note = &chart.notes[note_idx];
            let dt_real_ms = (ev_time - note.real_seconds) / rate * 1000.0;

            let Some(lat_dist) = Self::hitbox_distance_for_note(note, ev.x_px, viewport) else {
                continue;
            };

            let (eligible, in_perfect, is_late_residual) = match note.kind {
                CompiledNoteKind::Single { .. }
                | CompiledNoteKind::Directional { .. }
                | CompiledNoteKind::SlideNode {
                    role: SlideNodeRole::SingleEndpoint,
                    ..
                } => {
                    let ok = dt_real_ms.abs() <= windows.bad_ms;
                    (
                        ok,
                        dt_real_ms.abs() <= windows.perfect_ms,
                        dt_real_ms > windows.perfect_ms,
                    )
                }
                CompiledNoteKind::SlideNode {
                    slide_index,
                    role: SlideNodeRole::Start,
                    ..
                } => {
                    let si = slide_index as usize;
                    let slide = self.slide_states.get(si);
                    if slide.is_some_and(|s| s.is_folded) {
                        let ok = dt_real_ms.abs() <= windows.bad_ms;
                        (
                            ok,
                            dt_real_ms.abs() <= windows.perfect_ms,
                            dt_real_ms > windows.perfect_ms,
                        )
                    } else {
                        let can_bind =
                            !finger_bound && slide.is_some_and(|s| s.bound_pointer.is_none());
                        let ok = can_bind && dt_real_ms.abs() <= windows.bad_ms;
                        (
                            ok,
                            dt_real_ms.abs() <= windows.perfect_ms,
                            dt_real_ms > windows.perfect_ms,
                        )
                    }
                }
                CompiledNoteKind::SlideNode {
                    slide_index,
                    role: SlideNodeRole::Tick,
                    ..
                } => {
                    let si = slide_index as usize;
                    let slide = self.slide_states.get(si);
                    if slide.is_some_and(|s| s.is_folded) {
                        let ok = dt_real_ms >= 0.0 && dt_real_ms <= windows.slide_late_ms;
                        (ok, ok, false)
                    } else {
                        let can_recatch = !finger_bound
                            && slide.is_some_and(|s| s.bound_pointer.is_none())
                            && self.slide_next_note_index(si) == Some(note_idx);
                        let ok = can_recatch
                            && dt_real_ms >= 0.0
                            && dt_real_ms <= windows.slide_late_ms;
                        (ok, ok, false)
                    }
                }
                CompiledNoteKind::SlideNode {
                    slide_index,
                    role: SlideNodeRole::End,
                    flick,
                    ..
                } => {
                    let si = slide_index as usize;
                    let slide = self.slide_states.get(si);
                    if slide.is_some_and(|s| s.is_folded) {
                        let ok = dt_real_ms.abs() <= windows.bad_ms;
                        (
                            ok,
                            dt_real_ms.abs() <= windows.perfect_ms,
                            dt_real_ms > windows.perfect_ms,
                        )
                    } else if flick {
                        let can_recatch = !finger_bound
                            && slide.is_some_and(|s| s.bound_pointer.is_none())
                            && self.slide_next_note_index(si) == Some(note_idx);
                        let is_long = slide.is_some_and(|s| s.is_straight_long);
                        if is_long {
                            let ok = can_recatch && dt_real_ms.abs() <= windows.bad_ms;
                            (
                                ok,
                                dt_real_ms.abs() <= windows.perfect_ms,
                                dt_real_ms > windows.perfect_ms,
                            )
                        } else {
                            let ok = can_recatch
                                && dt_real_ms >= 0.0
                                && dt_real_ms <= windows.slide_late_ms;
                            (ok, ok, false)
                        }
                    } else {
                        (false, false, false)
                    }
                }
            };

            if eligible && cand_len < cands.len() {
                cands[cand_len] = DownCandidate {
                    note_idx,
                    real_seconds: note.real_seconds,
                    dt_real_ms,
                    lat_dist,
                    on_lane: lat_dist <= 0.5,
                    in_perfect,
                    is_late_residual,
                };
                cand_len += 1;
            }
        }

        if cand_len > 0 {
            let chosen = self.select_best_candidate(&cands[..cand_len], rate);
            self.execute_down_candidate(chart, chosen, ev, ev_time, rate, windows, out_audio);
        } else {
            // Unconsumed fresh touch inside the 7-lane hitbox (`[-0.5, 6.5)`): emit one-shot
            // empty-lane stage SFX + transient visual feedback (ADR-0002 §6 / Ticket 19).
            let touch_lane = viewport.touch_lane(ev.x_px);
            if touch_lane.is_finite() && (-0.5..6.5).contains(&touch_lane) {
                let visual_lane = (touch_lane + 0.5).floor().clamp(0.0, 6.0) as u8;
                self.snapshot.push_empty_tap(EmptyTapEvent {
                    visual_lane,
                    tap_time: ev_time,
                });
                out_audio.push(JudgeAudioEvent {
                    id: KeySoundId::Stage,
                    gain: 1.0,
                });
            }
        }
    }

    fn select_best_candidate(&self, cands: &[DownCandidate], rate: f64) -> DownCandidate {
        if cands.len() == 1 {
            return cands[0];
        }
        if self.config.adjacent_lane_anti_steal {
            let has_on_lane_perfect = cands.iter().any(|c| c.on_lane && c.in_perfect);
            let mut min_time = f64::INFINITY;
            for c in cands {
                if has_on_lane_perfect && !c.on_lane && c.is_late_residual {
                    continue;
                }
                if c.real_seconds < min_time {
                    min_time = c.real_seconds;
                }
            }
            let mut best: Option<DownCandidate> = None;
            for &c in cands {
                if has_on_lane_perfect && !c.on_lane && c.is_late_residual {
                    continue;
                }
                let diff_ms = ((c.real_seconds - min_time) / rate) * 1000.0;
                if diff_ms > ANTI_STEAL_CHORD_WINDOW_MS {
                    continue;
                }
                if best.is_none_or(|b| is_better_candidate_tie_break(c, b)) {
                    best = Some(c);
                }
            }
            best.unwrap_or(cands[0])
        } else {
            let mut best = cands[0];
            for &c in &cands[1..] {
                if is_better_candidate_tie_break(c, best) {
                    best = c;
                }
            }
            best
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_down_candidate(
        &mut self,
        chart: &CompiledPlayChart,
        cand: DownCandidate,
        ev: TouchEvent,
        ev_time: f64,
        rate: f64,
        windows: JudgeWindows,
        out_audio: &mut Vec<JudgeAudioEvent>,
    ) {
        let note = &chart.notes[cand.note_idx];
        match note.kind {
            CompiledNoteKind::Single { flick: false, .. }
            | CompiledNoteKind::SlideNode {
                role: SlideNodeRole::SingleEndpoint,
                flick: false,
                ..
            } => {
                if let Some(grade) = windows.grade_five_tier(cand.dt_real_ms.abs()) {
                    self.record_judgement(
                        chart,
                        cand.note_idx,
                        grade,
                        cand.dt_real_ms,
                        ev_time,
                        out_audio,
                    );
                }
            }
            CompiledNoteKind::Single { flick: true, .. }
            | CompiledNoteKind::Directional { .. }
            | CompiledNoteKind::SlideNode {
                role: SlideNodeRole::SingleEndpoint,
                flick: true,
                ..
            } => {
                let deadline = (note.real_seconds + windows.bad_ms * 0.001 * rate)
                    .max(ev_time + FLICK_POST_DOWN_GRACE_SEC * rate);
                self.note_states[cand.note_idx] = NoteState::FlickArmed {
                    pointer_id: ev.pointer_id,
                    down_time: ev_time,
                    down_x_px: ev.x_px,
                    down_y_px: ev.y_px,
                    deadline,
                    is_slide_end: false,
                    is_straight_long: false,
                };
            }
            CompiledNoteKind::SlideNode {
                slide_index,
                role: SlideNodeRole::Start,
                ..
            } => {
                let si = slide_index as usize;
                if let Some(grade) = windows.grade_five_tier(cand.dt_real_ms.abs()) {
                    self.record_judgement(
                        chart,
                        cand.note_idx,
                        grade,
                        cand.dt_real_ms,
                        ev_time,
                        out_audio,
                    );
                    if let Some(slide) = self.slide_states.get_mut(si)
                        && !slide.is_folded
                    {
                        slide.bound_pointer = Some(ev.pointer_id);
                        slide.end_flick_anchor = Some((ev.x_px, ev.y_px));
                    }
                    self.advance_slide_cursor(si);
                }
            }
            CompiledNoteKind::SlideNode {
                slide_index,
                role: SlideNodeRole::Tick,
                ..
            } => {
                let si = slide_index as usize;
                self.record_judgement(
                    chart,
                    cand.note_idx,
                    JudgeGrade::Perfect,
                    cand.dt_real_ms,
                    ev_time,
                    out_audio,
                );
                if let Some(slide) = self.slide_states.get_mut(si)
                    && !slide.is_folded
                {
                    slide.bound_pointer = Some(ev.pointer_id);
                    slide.end_flick_anchor = Some((ev.x_px, ev.y_px));
                }
                self.advance_slide_cursor(si);
            }
            CompiledNoteKind::SlideNode {
                slide_index,
                role: SlideNodeRole::End,
                flick,
                ..
            } => {
                let si = slide_index as usize;
                let is_folded = self.slide_states.get(si).is_some_and(|s| s.is_folded);
                if is_folded && !flick {
                    if let Some(grade) = windows.grade_five_tier(cand.dt_real_ms.abs()) {
                        self.record_judgement(
                            chart,
                            cand.note_idx,
                            grade,
                            cand.dt_real_ms,
                            ev_time,
                            out_audio,
                        );
                        self.advance_slide_cursor(si);
                    }
                } else {
                    let is_straight_long =
                        self.slide_states.get(si).is_some_and(|s| s.is_straight_long);
                    let late_sec = slide_end_late_ms(windows, is_folded, is_straight_long) * 0.001 * rate;
                    let deadline = (note.real_seconds + late_sec)
                        .max(ev_time + FLICK_POST_DOWN_GRACE_SEC * rate);
                    self.note_states[cand.note_idx] = NoteState::FlickArmed {
                        pointer_id: ev.pointer_id,
                        down_time: ev_time,
                        down_x_px: ev.x_px,
                        down_y_px: ev.y_px,
                        deadline,
                        is_slide_end: !is_folded,
                        is_straight_long,
                    };
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_move(
        &mut self,
        chart: &CompiledPlayChart,
        ev: TouchEvent,
        ev_time: f64,
        rate: f64,
        windows: JudgeWindows,
        viewport: JudgeViewport,
        out_audio: &mut Vec<JudgeAudioEvent>,
    ) {
        if let Some(nidx) = self.find_armed_flick_for_pointer(ev.pointer_id) {
            self.evaluate_armed_flick_motion(
                chart, nidx, ev, ev_time, rate, windows, viewport, false, out_audio,
            );
        }

        let Some(si) = self.find_slide_for_finger(ev.pointer_id) else {
            return;
        };
        self.process_bound_slide_move(chart, si, ev, ev_time, rate, windows, viewport, out_audio);
    }

    #[allow(clippy::too_many_arguments)]
    fn process_bound_slide_move(
        &mut self,
        chart: &CompiledPlayChart,
        si: usize,
        ev: TouchEvent,
        ev_time: f64,
        rate: f64,
        windows: JudgeWindows,
        viewport: JudgeViewport,
        out_audio: &mut Vec<JudgeAudioEvent>,
    ) {
        let Some(nidx) = self.slide_next_note_index(si) else {
            return;
        };
        let note = &chart.notes[nidx];
        match note.kind {
            CompiledNoteKind::SlideNode {
                role: SlideNodeRole::Tick,
                ..
            } => {
                let dt_real_ms = (ev_time - note.real_seconds) / rate * 1000.0;
                if dt_real_ms >= 0.0
                    && dt_real_ms <= windows.slide_late_ms
                    && Self::is_in_lane_hitbox(note.lane, ev.x_px, viewport)
                {
                    self.record_judgement(
                        chart,
                        nidx,
                        JudgeGrade::Perfect,
                        dt_real_ms,
                        ev_time,
                        out_audio,
                    );
                    self.slide_states[si].end_flick_anchor = Some((ev.x_px, ev.y_px));
                    self.advance_slide_cursor(si);
                } else {
                    self.slide_states[si].end_flick_anchor = Some((ev.x_px, ev.y_px));
                }
            }
            CompiledNoteKind::SlideNode {
                role: SlideNodeRole::End,
                flick: true,
                ..
            } => {
                let is_straight = self.slide_states[si].is_straight_long;
                let dt_real_ms = (ev_time - note.real_seconds) / rate * 1000.0;
                let (win_start, win_end) = slide_end_flick_window(windows, is_straight);
                if dt_real_ms < win_start {
                    self.slide_states[si].end_flick_anchor = Some((ev.x_px, ev.y_px));
                } else if dt_real_ms <= win_end {
                    let (ax, ay) = self.slide_states[si]
                        .end_flick_anchor
                        .unwrap_or((ev.x_px, ev.y_px));
                    if self.slide_states[si].end_flick_anchor.is_none() {
                        self.slide_states[si].end_flick_anchor = Some((ax, ay));
                    }
                    let dist = (ev.x_px - ax).hypot(ev.y_px - ay);
                    let threshold = FLICK_SWIPE_THRESHOLD_LANES * viewport.lane_width;
                    let on_lane = Self::is_in_lane_hitbox(note.lane, ax, viewport)
                        || Self::is_in_lane_hitbox(note.lane, ev.x_px, viewport);
                    if dist >= threshold && on_lane {
                        let grade = grade_slide_end_flick(windows, is_straight, dt_real_ms);
                        self.record_judgement(chart, nidx, grade, dt_real_ms, ev_time, out_audio);
                        self.slide_states[si].bound_pointer = None;
                        self.slide_states[si].end_flick_anchor = None;
                        self.advance_slide_cursor(si);
                    }
                }
            }
            _ => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_up(
        &mut self,
        chart: &CompiledPlayChart,
        ev: TouchEvent,
        ev_time: f64,
        rate: f64,
        windows: JudgeWindows,
        viewport: JudgeViewport,
        out_audio: &mut Vec<JudgeAudioEvent>,
    ) {
        let mut consumed_by_flick = false;
        if let Some(nidx) = self.find_armed_flick_for_pointer(ev.pointer_id) {
            self.evaluate_armed_flick_motion(
                chart, nidx, ev, ev_time, rate, windows, viewport, true, out_audio,
            );
            consumed_by_flick = true;
        }

        let Some(si) = self.find_slide_for_finger(ev.pointer_id) else {
            if !consumed_by_flick {
                self.try_settle_unbound_slide_end_up(
                    chart, ev, ev_time, rate, windows, viewport, out_audio,
                );
            }
            return;
        };
        let Some(nidx) = self.slide_next_note_index(si) else {
            self.slide_states[si].bound_pointer = None;
            return;
        };
        let note = &chart.notes[nidx];
        let is_straight = self.slide_states[si].is_straight_long;
        let dt_real_ms = (ev_time - note.real_seconds) / rate * 1000.0;

        if let CompiledNoteKind::SlideNode {
            role: SlideNodeRole::Tick,
            ..
        } = note.kind
            && dt_real_ms >= 0.0
            && dt_real_ms <= windows.slide_late_ms
            && Self::is_in_lane_hitbox(note.lane, ev.x_px, viewport)
        {
            // Finger reached this Tick right before lifting: award Tick PERFECT, then apply
            // the release to the subsequent node.
            self.record_judgement(chart, nidx, JudgeGrade::Perfect, dt_real_ms, ev_time, out_audio);
            self.advance_slide_cursor(si);
            let Some(next_nidx) = self.slide_next_note_index(si) else {
                self.slide_states[si].bound_pointer = None;
                self.slide_states[si].end_flick_anchor = None;
                return;
            };
            let next_note = &chart.notes[next_nidx];
            let next_dt = (ev_time - next_note.real_seconds) / rate * 1000.0;
            self.resolve_bound_slide_up(
                chart, si, next_nidx, next_note, is_straight, next_dt, ev, ev_time, windows,
                viewport, out_audio,
            );
            return;
        }
        self.resolve_bound_slide_up(
            chart, si, nidx, note, is_straight, dt_real_ms, ev, ev_time, windows, viewport,
            out_audio,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn try_settle_unbound_slide_end_up(
        &mut self,
        chart: &CompiledPlayChart,
        ev: TouchEvent,
        ev_time: f64,
        rate: f64,
        windows: JudgeWindows,
        viewport: JudgeViewport,
        out_audio: &mut Vec<JudgeAudioEvent>,
    ) {
        struct UnboundSlideEndCandidate {
            slide_idx: usize,
            note_idx: usize,
            grade: JudgeGrade,
            dt_real_ms: f64,
            real_seconds: f64,
            lat_dist: f32,
        }

        let mut best: Option<UnboundSlideEndCandidate> = None;
        for (si, slide) in self.slide_states.iter().enumerate() {
            if slide.bound_pointer.is_some() || slide.is_finished() || slide.is_folded {
                continue;
            }
            let Some(nidx) = self.slide_next_note_index(si) else {
                continue;
            };
            if self.note_states[nidx] != NoteState::Pending {
                continue;
            }
            let note = &chart.notes[nidx];
            if !matches!(
                note.kind,
                CompiledNoteKind::SlideNode {
                    role: SlideNodeRole::End,
                    flick: false,
                    ..
                }
            ) {
                continue;
            }
            let Some(lat_dist) = Self::hitbox_distance_for_note(note, ev.x_px, viewport) else {
                continue;
            };
            let dt_real_ms = (ev_time - note.real_seconds) / rate * 1000.0;
            let Some(grade) = grade_slide_end_release(windows, slide.is_straight_long, dt_real_ms) else {
                continue;
            };
            let better = best.as_ref().is_none_or(|b| {
                note.real_seconds < b.real_seconds - 1e-6
                    || ((note.real_seconds - b.real_seconds).abs() <= 1e-6 && lat_dist < b.lat_dist)
            });
            if better {
                best = Some(UnboundSlideEndCandidate {
                    slide_idx: si,
                    note_idx: nidx,
                    grade,
                    dt_real_ms,
                    real_seconds: note.real_seconds,
                    lat_dist,
                });
            }
        }
        if let Some(chosen) = best {
            self.record_judgement(
                chart,
                chosen.note_idx,
                chosen.grade,
                chosen.dt_real_ms,
                ev_time,
                out_audio,
            );
            self.advance_slide_cursor(chosen.slide_idx);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn resolve_bound_slide_up(
        &mut self,
        chart: &CompiledPlayChart,
        si: usize,
        nidx: usize,
        note: &CompiledNote,
        is_straight: bool,
        dt_real_ms: f64,
        ev: TouchEvent,
        ev_time: f64,
        windows: JudgeWindows,
        viewport: JudgeViewport,
        out_audio: &mut Vec<JudgeAudioEvent>,
    ) {
        match note.kind {
            CompiledNoteKind::SlideNode {
                role: SlideNodeRole::Tick,
                ..
            } => {
                self.record_judgement(chart, nidx, JudgeGrade::Miss, dt_real_ms, ev_time, out_audio);
                self.slide_states[si].bound_pointer = None;
                self.slide_states[si].end_flick_anchor = None;
                self.advance_slide_cursor(si);
            }
            CompiledNoteKind::SlideNode {
                role: SlideNodeRole::End,
                flick: false,
                ..
            } => {
                let in_lane = Self::is_in_lane_hitbox(note.lane, ev.x_px, viewport);
                let grade = if !in_lane {
                    JudgeGrade::Miss
                } else {
                    grade_slide_end_release(windows, is_straight, dt_real_ms)
                        .unwrap_or(JudgeGrade::Miss)
                };
                self.record_judgement(chart, nidx, grade, dt_real_ms, ev_time, out_audio);
                self.slide_states[si].bound_pointer = None;
                self.slide_states[si].end_flick_anchor = None;
                self.advance_slide_cursor(si);
            }
            CompiledNoteKind::SlideNode {
                role: SlideNodeRole::End,
                flick: true,
                ..
            } => {
                let (win_start, win_end) = slide_end_flick_window(windows, is_straight);
                let (ax, ay) = self.slide_states[si]
                    .end_flick_anchor
                    .unwrap_or((ev.x_px, ev.y_px));
                let dist = (ev.x_px - ax).hypot(ev.y_px - ay);
                let threshold = FLICK_SWIPE_THRESHOLD_LANES * viewport.lane_width;
                let on_lane = Self::is_in_lane_hitbox(note.lane, ax, viewport)
                    || Self::is_in_lane_hitbox(note.lane, ev.x_px, viewport);
                let grade = if dt_real_ms >= win_start
                    && dt_real_ms <= win_end
                    && dist >= threshold
                    && on_lane
                {
                    grade_slide_end_flick(windows, is_straight, dt_real_ms)
                } else {
                    JudgeGrade::Miss
                };
                self.record_judgement(chart, nidx, grade, dt_real_ms, ev_time, out_audio);
                self.slide_states[si].bound_pointer = None;
                self.slide_states[si].end_flick_anchor = None;
                self.advance_slide_cursor(si);
            }
            _ => {
                self.slide_states[si].bound_pointer = None;
                self.slide_states[si].end_flick_anchor = None;
            }
        }
    }

    fn handle_cancel(&mut self, pointer_id: u32) {
        if let Some(si) = self.find_slide_for_finger(pointer_id) {
            self.slide_states[si].bound_pointer = None;
            self.slide_states[si].end_flick_anchor = None;
        }
        if let Some(nidx) = self.find_armed_flick_for_pointer(pointer_id) {
            self.note_states[nidx] = NoteState::Pending;
        }
    }

    #[inline]
    fn find_armed_flick_for_pointer(&self, pointer_id: u32) -> Option<usize> {
        let start = self.expire_cursor.min(self.note_states.len());
        for (i, state) in self.note_states.iter().enumerate().skip(start) {
            if let NoteState::FlickArmed { pointer_id: pid, .. } = *state
                && pid == pointer_id
            {
                return Some(i);
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn evaluate_armed_flick_motion(
        &mut self,
        chart: &CompiledPlayChart,
        nidx: usize,
        ev: TouchEvent,
        ev_time: f64,
        rate: f64,
        windows: JudgeWindows,
        viewport: JudgeViewport,
        is_up: bool,
        out_audio: &mut Vec<JudgeAudioEvent>,
    ) {
        let NoteState::FlickArmed {
            down_time,
            down_x_px,
            down_y_px,
            deadline,
            is_slide_end,
            is_straight_long,
            ..
        } = self.note_states[nidx]
        else {
            return;
        };

        let note = &chart.notes[nidx];
        let dt_down_ms = (down_time - note.real_seconds) / rate * 1000.0;

        if ev_time > deadline {
            self.record_judgement(chart, nidx, JudgeGrade::Miss, dt_down_ms, ev_time, out_audio);
            if let CompiledNoteKind::SlideNode { slide_index, .. } = note.kind {
                self.advance_slide_cursor(slide_index as usize);
            }
            return;
        }

        let dx = ev.x_px - down_x_px;
        let dy = ev.y_px - down_y_px;
        let lw = viewport.lane_width.max(1.0);

        match note.kind {
            CompiledNoteKind::Directional { direction, .. } => {
                let eff_dir = viewport.effective_direction(direction);
                let dir_sign = match eff_dir {
                    Direction::Right => 1.0f32,
                    Direction::Left => -1.0f32,
                };
                let proj = dx * dir_sign;
                if proj >= DIRECTIONAL_FORWARD_THRESHOLD_LANES * lw {
                    let grade = windows
                        .grade_five_tier(dt_down_ms.abs())
                        .unwrap_or(JudgeGrade::Miss);
                    self.record_judgement(chart, nidx, grade, dt_down_ms, ev_time, out_audio);
                } else if proj <= -DIRECTIONAL_WRONG_DIR_THRESHOLD_LANES * lw || is_up {
                    self.record_judgement(
                        chart,
                        nidx,
                        JudgeGrade::Miss,
                        dt_down_ms,
                        ev_time,
                        out_audio,
                    );
                }
            }
            _ => {
                let dist = dx.hypot(dy);
                if dist >= FLICK_SWIPE_THRESHOLD_LANES * lw {
                    let grade = if is_slide_end {
                        grade_slide_end_flick(windows, is_straight_long, dt_down_ms)
                    } else {
                        windows
                            .grade_five_tier(dt_down_ms.abs())
                            .unwrap_or(JudgeGrade::Miss)
                    };
                    self.record_judgement(chart, nidx, grade, dt_down_ms, ev_time, out_audio);
                    if let CompiledNoteKind::SlideNode { slide_index, .. } = note.kind {
                        self.advance_slide_cursor(slide_index as usize);
                    }
                } else if is_up {
                    self.record_judgement(
                        chart,
                        nidx,
                        JudgeGrade::Miss,
                        dt_down_ms,
                        ev_time,
                        out_audio,
                    );
                    if let CompiledNoteKind::SlideNode { slide_index, .. } = note.kind {
                        self.advance_slide_cursor(slide_index as usize);
                    }
                }
            }
        }
    }

    fn check_held_slide_ticks(
        &mut self,
        chart: &CompiledPlayChart,
        now_sec: f64,
        rate: f64,
        windows: JudgeWindows,
        viewport: JudgeViewport,
        out_audio: &mut Vec<JudgeAudioEvent>,
    ) {
        let num_slides = self.slide_states.len();
        for si in 0..num_slides {
            if self.slide_states[si].is_finished() || self.slide_states[si].is_folded {
                continue;
            }
            while let Some(nidx) = self.slide_next_note_index(si) {
                match self.note_states[nidx] {
                    NoteState::Skipped | NoteState::Judged { .. } => {
                        self.advance_slide_cursor(si);
                        continue;
                    }
                    // Armed end-flick is awaiting swipe/expiry (advance_slide_cursor intentionally stops at FlickArmed).
                    NoteState::FlickArmed { .. } => break,
                    NoteState::Pending => {}
                }
                let note = &chart.notes[nidx];
                let CompiledNoteKind::SlideNode {
                    role: SlideNodeRole::Tick,
                    ..
                } = note.kind
                else {
                    break;
                };
                let dt_real_ms = (now_sec - note.real_seconds) / rate * 1000.0;
                if dt_real_ms < 0.0 || dt_real_ms > windows.slide_late_ms {
                    break;
                }

                if let Some(pid) = self.slide_states[si].bound_pointer {
                    let hit_pos = self
                        .touches
                        .active_touches()
                        .find(|t| t.pointer_id == pid && Self::is_in_lane_hitbox(note.lane, t.x_px, viewport))
                        .map(|t| (t.x_px, t.y_px));
                    if let Some((tx, ty)) = hit_pos {
                        self.record_judgement(
                            chart,
                            nidx,
                            JudgeGrade::Perfect,
                            0.0,
                            now_sec,
                            out_audio,
                        );
                        self.slide_states[si].end_flick_anchor = Some((tx, ty));
                        self.advance_slide_cursor(si);
                        continue;
                    }
                    break;
                } else {
                    let mut recatch_finger: Option<(u32, f32, f32)> = None;
                    for t in self.touches.active_touches() {
                        if viewport.is_valid_down_y(t.y_px)
                            && !self.is_finger_bound_to_slide(t.pointer_id)
                            && Self::is_in_lane_hitbox(note.lane, t.x_px, viewport)
                        {
                            recatch_finger = Some((t.pointer_id, t.x_px, t.y_px));
                            break;
                        }
                    }
                    if let Some((pid, tx, ty)) = recatch_finger {
                        self.slide_states[si].bound_pointer = Some(pid);
                        self.slide_states[si].end_flick_anchor = Some((tx, ty));
                        self.record_judgement(
                            chart,
                            nidx,
                            JudgeGrade::Perfect,
                            0.0,
                            now_sec,
                            out_audio,
                        );
                        self.advance_slide_cursor(si);
                        continue;
                    }
                    break;
                }
            }
        }
    }

    fn expire_armed_flicks(
        &mut self,
        chart: &CompiledPlayChart,
        now_sec: f64,
        out_audio: &mut Vec<JudgeAudioEvent>,
    ) {
        let start = self.expire_cursor.min(self.note_states.len());
        for nidx in start..self.note_states.len() {
            if let NoteState::FlickArmed { deadline, .. } = self.note_states[nidx]
                && now_sec > deadline
            {
                self.record_judgement(chart, nidx, JudgeGrade::Miss, 0.0, now_sec, out_audio);
                if let CompiledNoteKind::SlideNode { slide_index, .. } = chart.notes[nidx].kind {
                    self.advance_slide_cursor(slide_index as usize);
                }
            }
        }
    }

    fn expire_overdue_notes(
        &mut self,
        chart: &CompiledPlayChart,
        now_sec: f64,
        rate: f64,
        windows: JudgeWindows,
        out_audio: &mut Vec<JudgeAudioEvent>,
    ) {
        let max_possible_late = windows.slide_late_ms * 0.001 * rate;
        let len = chart.notes.len();
        let mut i = self.expire_cursor;
        while i < len {
            let note = &chart.notes[i];
            if note.real_seconds > now_sec {
                break;
            }
            if self.note_states[i] == NoteState::Pending {
                let late_ms = match note.kind {
                    CompiledNoteKind::SlideNode {
                        role: SlideNodeRole::Tick,
                        ..
                    } => windows.slide_late_ms,
                    CompiledNoteKind::SlideNode {
                        role: SlideNodeRole::End,
                        slide_index,
                        ..
                    } => self
                        .slide_states
                        .get(slide_index as usize)
                        .map_or(windows.slide_late_ms, |s| {
                            slide_end_late_ms(windows, s.is_folded, s.is_straight_long)
                        }),
                    _ => windows.bad_ms,
                };
                let expire_at = note.real_seconds + late_ms * 0.001 * rate;
                if now_sec > expire_at {
                    self.record_judgement(chart, i, JudgeGrade::Miss, late_ms, now_sec, out_audio);
                    if let CompiledNoteKind::SlideNode { slide_index, role, .. } = note.kind {
                        let si = slide_index as usize;
                        if matches!(role, SlideNodeRole::Tick | SlideNodeRole::End)
                            && let Some(slide) = self.slide_states.get_mut(si)
                        {
                            slide.bound_pointer = None;
                            slide.end_flick_anchor = None;
                        }
                        self.advance_slide_cursor(si);
                    }
                }
            }
            if i == self.expire_cursor
                && (matches!(
                    self.note_states[i],
                    NoteState::Skipped | NoteState::Judged { .. }
                ) || note.real_seconds + max_possible_late < now_sec - 0.5)
            {
                self.expire_cursor += 1;
            }
            i += 1;
        }
    }

    fn record_judgement(
        &mut self,
        chart: &CompiledPlayChart,
        note_idx: usize,
        grade: JudgeGrade,
        dt_real_ms: f64,
        hit_time: f64,
        out_audio: &mut Vec<JudgeAudioEvent>,
    ) {
        if matches!(
            self.note_states[note_idx],
            NoteState::Judged { .. } | NoteState::Skipped
        ) {
            return;
        }
        let note = &chart.notes[note_idx];
        self.note_states[note_idx] = NoteState::Judged { grade, hit_time };

        match grade {
            JudgeGrade::Perfect => self.perfect += 1,
            JudgeGrade::Great => self.great += 1,
            JudgeGrade::Good => self.good += 1,
            JudgeGrade::Bad => self.bad += 1,
            JudgeGrade::Miss => self.miss += 1,
        }

        if grade.keeps_combo() {
            self.combo += 1;
            if self.combo > self.max_combo {
                self.max_combo = self.combo;
            }
        } else {
            self.combo = 0;
        }

        if !self.config.invincible {
            self.life = self.life.saturating_sub(grade.life_penalty());
        }
        self.weighted_score_sum += grade.score_weight_tenths();

        let timing_bias = match grade {
            JudgeGrade::Great | JudgeGrade::Good | JudgeGrade::Bad => {
                if dt_real_ms < 0.0 {
                    self.fast_count += 1;
                    Some(TimingBias::Fast)
                } else if dt_real_ms > 0.0 {
                    self.slow_count += 1;
                    Some(TimingBias::Slow)
                } else {
                    None
                }
            }
            JudgeGrade::Perfect | JudgeGrade::Miss => None,
        };

        if grade.is_hit() {
            self.offset_sum_ms += dt_real_ms;
            self.hit_count += 1;
            self.snapshot.push_hit_effect(HitEffectEvent {
                note_index: note_idx,
                lane: note.lane,
                kind: note.kind,
                hit_time,
                grade,
            });
        }

        let stacked = self
            .last_judge_time
            .is_some_and(|prev| (hit_time - prev).abs() <= 1.0);
        self.last_judge_time = Some(hit_time);
        self.snapshot.last_judge = Some(LastJudgeDisplay {
            grade,
            timing_bias,
            hit_time,
            stacked,
        });

        let ks_id = key_sound_for_grade(note.key_sound, grade);
        out_audio.push(JudgeAudioEvent { id: ks_id, gain: 1.0 });
    }
}

/// Maps a note's `KeySoundSpec` + `JudgeGrade` to the `aao-audio` `KeySoundId` (`ADR-0002 §6`).
#[inline]
pub fn key_sound_for_grade(spec: KeySoundSpec, grade: JudgeGrade) -> KeySoundId {
    match grade {
        JudgeGrade::Bad | JudgeGrade::Miss => KeySoundId::Miss,
        JudgeGrade::Great => match spec.kind {
            KeySoundKind::Tap | KeySoundKind::Slide => KeySoundId::Great,
            KeySoundKind::Flick => KeySoundId::Flick,
            KeySoundKind::Skill => KeySoundId::Skill,
            KeySoundKind::Directional => directional_key_sound_id(spec.tier),
        },
        JudgeGrade::Good => match spec.kind {
            KeySoundKind::Tap | KeySoundKind::Slide => KeySoundId::Good,
            KeySoundKind::Flick => KeySoundId::Flick,
            KeySoundKind::Skill => KeySoundId::Skill,
            KeySoundKind::Directional => directional_key_sound_id(spec.tier),
        },
        JudgeGrade::Perfect => match spec.kind {
            KeySoundKind::Tap => KeySoundId::Tap,
            KeySoundKind::Slide => KeySoundId::Slide,
            KeySoundKind::Flick => KeySoundId::Flick,
            KeySoundKind::Skill => KeySoundId::Skill,
            KeySoundKind::Directional => directional_key_sound_id(spec.tier),
        },
    }
}

#[inline]
fn directional_key_sound_id(tier: u8) -> KeySoundId {
    match tier {
        2 => KeySoundId::Directional2,
        3 => KeySoundId::Directional3,
        _ => KeySoundId::Directional1,
    }
}

#[inline]
fn is_better_candidate_tie_break(c: DownCandidate, best: DownCandidate) -> bool {
    if (c.lat_dist - best.lat_dist).abs() > 1e-4 {
        c.lat_dist < best.lat_dist
    } else if (c.real_seconds - best.real_seconds).abs() > 1e-9 {
        c.real_seconds < best.real_seconds
    } else {
        c.note_idx < best.note_idx
    }
}

#[inline]
fn slide_end_late_ms(windows: JudgeWindows, is_folded: bool, is_straight_long: bool) -> f64 {
    if is_folded || is_straight_long {
        windows.bad_ms
    } else {
        windows.slide_late_ms
    }
}

#[inline]
fn slide_end_flick_window(windows: JudgeWindows, is_straight_long: bool) -> (f64, f64) {
    if is_straight_long {
        (-windows.bad_ms, windows.bad_ms)
    } else {
        (0.0, windows.slide_late_ms)
    }
}

#[inline]
fn grade_slide_end_release(
    windows: JudgeWindows,
    is_straight: bool,
    dt_real_ms: f64,
) -> Option<JudgeGrade> {
    if is_straight {
        windows.grade_five_tier(dt_real_ms.abs())
    } else if dt_real_ms >= -windows.perfect_ms && dt_real_ms <= windows.slide_late_ms {
        Some(JudgeGrade::Perfect)
    } else {
        None
    }
}

#[inline]
fn grade_slide_end_flick(windows: JudgeWindows, is_straight_long: bool, dt_real_ms: f64) -> JudgeGrade {
    if is_straight_long {
        windows
            .grade_five_tier(dt_real_ms.abs())
            .unwrap_or(JudgeGrade::Miss)
    } else {
        JudgeGrade::Perfect
    }
}
