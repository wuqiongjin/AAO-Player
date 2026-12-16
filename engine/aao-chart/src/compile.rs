//! Chart compile pass producing a flat, zero-`Value`, zero-`HashMap` [`CompiledPlayChart`].
//!
//! Consumes a temporary [`ParsedChart`] and pre-derives everything needed by 120Hz rendering
//! (`aao-render`), multi-touch judgement (`aao-judge`), and audio key-sound playback (`aao-audio`).

use crate::bpm::{BpmEvent, BpmTimeline};
use crate::parse::{Direction, ParsedChart, ParsedNote, ParsedSlideConnection};
use crate::time_scale::TimeScaleTimeline;

/// Number of slide band sub-segments indexed per [`BandBlock`] (matches AAO Editor `BAND_TIME_BLOCK_SIZE`).
pub const BAND_BLOCK_SIZE: usize = 64;

/// Rule set selection for chart compilation.
///
/// In M0, both profiles compile with identical Bestdori standard semantics; extension rules
/// (slide-tail directional, custom speed/time-stop JSON fields) are deferred until ticket 12.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RuleProfile {
    #[default]
    Aao,
    BestdoriStandard,
}

/// Equivalence rule used when deduplicating simultaneous events in `auto_key_sound_events`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum KeySoundDedupMode {
    /// Default 6-class equivalence aligned with AAO Editor `AudioTiming.ts`:
    /// `Tap ≡ Slide`, `Flick`, `Skill`, `Directional(1/2/3)`.
    #[default]
    MergedTapSlide,
    /// Keeps every `(kind, tier)` distinct (does not merge `Tap` with `Slide`).
    DistinctKindAndTier,
}

/// Options controlling the chart compile pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CompileOptions {
    pub rule_profile: RuleProfile,
    pub mirror: bool,
    pub key_sound_dedup: KeySoundDedupMode,
}

/// Key-sound sample family (aligned with AAO Editor `KeySoundKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeySoundKind {
    Tap,
    Flick,
    Skill,
    Slide,
    Directional,
}

/// Entity-level key-sound specification used for real-time manual hit audio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeySoundSpec {
    pub kind: KeySoundKind,
    /// `1..=3` for [`KeySoundKind::Directional`], `0` for all other kinds.
    pub tier: u8,
}

/// One pre-computed auto-play / preview key-sound trigger event.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AutoKeySoundEvent {
    pub real_seconds: f64,
    pub spec: KeySoundSpec,
    /// Loudness normalization factor (`1.0 / sqrt(N)` for `N > 1` distinct simultaneous samples, `1.0` for single).
    pub gain: f64,
}

/// Role of a visible node inside a normalized slide/long.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SlideNodeRole {
    /// Degenerate 1-visible-point slide (treated like a single endpoint; `flick` and `skill` active).
    SingleEndpoint,
    /// First visible node of a multi-point slide (`skill` active, `flick` ignored).
    Start,
    /// Interior visible node of a multi-point slide (`flick` and `skill` ignored).
    Tick,
    /// Last visible node of a multi-point slide (`flick` and `skill` active).
    End,
}

/// Playable note subtype stored on [`CompiledNote`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CompiledNoteKind {
    Single {
        flick: bool,
        skill: bool,
    },
    Directional {
        direction: Direction,
        width: f64,
    },
    SlideNode {
        slide_index: u32,
        role: SlideNodeRole,
        flick: bool,
        skill: bool,
    },
}

/// One playable hittable entity (`real_seconds >= 0.0`) in playback clock order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CompiledNote {
    pub beat: f64,
    pub real_seconds: f64,
    pub visual_distance: f64,
    pub lane: f64,
    pub kind: CompiledNoteKind,
    pub key_sound: KeySoundSpec,
}

/// Metadata for one non-empty normalized slide in chart array order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompiledSlide {
    pub slide_index: u32,
    /// SP band material flag: `true` if ANY raw connection (before trimming leading/trailing hidden) was `hidden`.
    pub sp: bool,
    /// True iff this slide has exactly 2 projected visible nodes (`Start` + `End`) AND every
    /// projected connection (including interior `hidden` points) lies on the exact same lane.
    /// Used by `aao-judge` to distinguish straight long tails (`LongEnd`) from curved/multi-node slides (`SlideEnd`).
    pub is_straight_long: bool,
    pub bands_start: u32,
    pub bands_len: u32,
}

/// One contiguous straight band sub-segment between two adjacent projected slide connections.
///
/// Stored in chart array order so later-placed slides naturally render on top of earlier ones.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlideBand {
    pub slide_index: u32,
    pub t0: f64,
    pub lane0: f64,
    pub v0: f64,
    pub t1: f64,
    pub lane1: f64,
    pub v1: f64,
    pub sp: bool,
    /// Hold-cap style for the logical span: `true` if the playback-earlier visible endpoint of this
    /// logical span is a middle node (`Tick`), `false` if it is a slide endpoint (`Start`/`End`).
    pub hold_among: bool,
    /// Final sorted `CompiledPlayChart.notes` index of the logical span's start visible node
    /// (`None` if that endpoint was pre-origin skipped at `real_seconds < 0`).
    pub start_note_index: Option<u32>,
    /// Final sorted `CompiledPlayChart.notes` index of the logical span's end visible node
    /// (`None` if that endpoint was pre-origin skipped at `real_seconds < 0`).
    pub end_note_index: Option<u32>,
}

impl SlideBand {
    /// Continuous lane interpolation at `real_seconds` (matches AAO Editor `bandLaneAt`).
    ///
    /// Returns `lane0` without dividing by zero when `t1 == t0`.
    #[inline]
    pub fn lane_at_time(&self, real_seconds: f64) -> f64 {
        let span = self.t1 - self.t0;
        if span == 0.0 {
            return self.lane0;
        }
        self.lane0 + (self.lane1 - self.lane0) * ((real_seconds - self.t0) / span)
    }

    /// Returns `true` if `real_seconds` lies within `[min(t0, t1), max(t0, t1)]` (backflow-safe).
    #[inline]
    pub fn covers_time(&self, real_seconds: f64) -> bool {
        let lo = self.t0.min(self.t1);
        let hi = self.t0.max(self.t1);
        real_seconds >= lo && real_seconds <= hi
    }

    #[inline]
    pub fn min_time(&self) -> f64 {
        self.t0.min(self.t1)
    }

    #[inline]
    pub fn max_time(&self) -> f64 {
        self.t0.max(self.t1)
    }
}

/// Coarse bounding block over a contiguous slice `bands[start..end]` for O(1) window culling
/// while preserving chart array draw order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BandBlock {
    pub start: usize,
    pub end: usize,
    pub min_time: f64,
    pub max_time: f64,
    pub min_visual_distance: f64,
    pub max_visual_distance: f64,
}

/// Simultaneous click-line group for endpoints sharing the same quantized beat (`1e-6`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SimultaneousLine {
    pub beat: f64,
    pub real_seconds: f64,
    pub visual_distance: f64,
    pub min_lane: f64,
    pub max_lane: f64,
    pub lanes_start: u32,
    pub lanes_len: u32,
}

/// Flat, read-only compiled chart consumed with zero allocations on the 120Hz gameplay hot path.
///
/// Contains zero `serde_json::Value` and zero `HashMap`.
#[derive(Debug, Clone, PartialEq)]
pub struct CompiledPlayChart {
    pub options: CompileOptions,
    pub bpm_timeline: BpmTimeline,
    pub time_scale_timeline: TimeScaleTimeline,
    /// All playable hittables (`real_seconds >= 0.0`), sorted by `real_seconds` ascending.
    pub notes: Vec<CompiledNote>,
    /// Non-empty normalized slides in chart array order.
    pub slides: Vec<CompiledSlide>,
    /// All surviving slide band sub-segments in chart array order (later-placed slides draw on top).
    pub bands: Vec<SlideBand>,
    /// Block bounding index over `bands` (both `real_seconds` and `visual_distance`).
    pub band_blocks: Vec<BandBlock>,
    /// Simultaneous click-line groups sorted by `real_seconds` ascending.
    pub simultaneous_lines: Vec<SimultaneousLine>,
    /// Flat lane pool indexed by [`SimultaneousLine::lanes_start`] and `lanes_len`.
    pub simultaneous_lanes_pool: Vec<f64>,
    /// Parallel `CompiledPlayChart::notes` indices for each lane in `simultaneous_lanes_pool`.
    pub simultaneous_note_indices_pool: Vec<u32>,
    /// Deduplicated and `1/sqrt(N)`-normalized auto key-sound events sorted by `real_seconds` ascending.
    pub auto_key_sound_events: Vec<AutoKeySoundEvent>,
    /// Total playable note count (equals `notes.len()`; excludes `time < 0` pre-origin hittables).
    pub playable_note_count: usize,
    /// Diagnostic count of hittables skipped because `real_seconds < 0.0` (before first effective BPM).
    pub pre_origin_skipped_count: usize,
    /// Maximum `real_seconds` across playable entities, surviving bands, and BPM events (`>= 0.0`).
    pub end_seconds: f64,
}

impl CompiledPlayChart {
    /// Contiguous slice of band sub-segments belonging to `slide_index`.
    #[inline]
    pub fn slide_bands(&self, slide_index: u32) -> &[SlideBand] {
        let Some(slide) = self.slides.get(slide_index as usize) else {
            return &[];
        };
        let start = slide.bands_start as usize;
        let end = start + slide.bands_len as usize;
        &self.bands[start..end]
    }

    /// Interpolated lane position of `slide_index` at `real_seconds`, if any band covers that time.
    ///
    /// For backflow slides that fold over the same `real_seconds` multiple times, use
    /// [`Self::slide_lanes_at_time`] to inspect every active fold.
    #[inline]
    pub fn slide_lane_at_time(&self, slide_index: u32, real_seconds: f64) -> Option<f64> {
        self.slide_lanes_at_time(slide_index, real_seconds).next()
    }

    /// Zero-allocation iterator over all interpolated lane positions of `slide_index` active at `real_seconds`.
    #[inline]
    pub fn slide_lanes_at_time(
        &self,
        slide_index: u32,
        real_seconds: f64,
    ) -> impl Iterator<Item = f64> + '_ {
        self.slide_bands(slide_index)
            .iter()
            .filter(move |b| b.covers_time(real_seconds))
            .map(move |b| b.lane_at_time(real_seconds))
    }

    /// Zero-allocation iterator over bands intersecting `[time_lo, time_hi]`, preserving chart array order.
    pub fn bands_in_time_window(
        &self,
        time_a: f64,
        time_b: f64,
    ) -> impl Iterator<Item = &SlideBand> + '_ {
        let lo = time_a.min(time_b);
        let hi = time_a.max(time_b);
        self.band_blocks
            .iter()
            .filter(move |blk| blk.max_time >= lo && blk.min_time <= hi)
            .flat_map(move |blk| {
                self.bands[blk.start..blk.end]
                    .iter()
                    .filter(move |b| b.max_time() >= lo && b.min_time() <= hi)
            })
    }

    /// Zero-allocation iterator over bands intersecting `[vis_lo, vis_hi]`, preserving chart array order.
    pub fn bands_in_visual_window(
        &self,
        vis_a: f64,
        vis_b: f64,
    ) -> impl Iterator<Item = &SlideBand> + '_ {
        let lo = vis_a.min(vis_b);
        let hi = vis_a.max(vis_b);
        self.band_blocks
            .iter()
            .filter(move |blk| blk.max_visual_distance >= lo && blk.min_visual_distance <= hi)
            .flat_map(move |blk| {
                self.bands[blk.start..blk.end].iter().filter(move |b| {
                    let (b_lo, b_hi) = self.time_scale_timeline.visual_distance_range(b.t0, b.t1);
                    b_hi >= lo && b_lo <= hi
                })
            })
    }

    /// Sorted slice of lanes participating in `line`.
    #[inline]
    pub fn simultaneous_lanes(&self, line: &SimultaneousLine) -> &[f64] {
        let start = line.lanes_start as usize;
        let end = start + line.lanes_len as usize;
        &self.simultaneous_lanes_pool[start..end]
    }

    /// Parallel slice of `CompiledPlayChart::notes` indices participating in `line`.
    #[inline]
    pub fn simultaneous_note_indices(&self, line: &SimultaneousLine) -> &[u32] {
        let start = line.lanes_start as usize;
        let end = start + line.lanes_len as usize;
        self.simultaneous_note_indices_pool.get(start..end).unwrap_or(&[])
    }
}

/// Zero-allocation iterator over lanes covered by a `Directional` note (aligned with ADR-0014 §3).
///
/// Body count is `ceil(width)` when `width > 0`, and `0` when `width <= 0`.
#[inline]
pub fn directional_covered_lanes(
    anchor_lane: f64,
    direction: Direction,
    width: f64,
) -> impl Iterator<Item = f64> {
    let sign = match direction {
        Direction::Left => -1.0,
        Direction::Right => 1.0,
    };
    let count = if width.is_finite() && width > 0.0 {
        width.ceil() as usize
    } else {
        0
    };
    (0..count).map(move |k| anchor_lane + sign * (k as f64))
}

/// Compiles a validated [`ParsedChart`] using the default constant `1.0×` [`TimeScaleTimeline`].
pub fn compile_chart(parsed: &ParsedChart, options: CompileOptions) -> CompiledPlayChart {
    compile_chart_with_time_scale(parsed, options, TimeScaleTimeline::constant_one())
}

/// Compiles a validated [`ParsedChart`] with an explicit [`TimeScaleTimeline`].
pub fn compile_chart_with_time_scale(
    parsed: &ParsedChart,
    options: CompileOptions,
    time_scale_timeline: TimeScaleTimeline,
) -> CompiledPlayChart {
    let bpm_events: Vec<BpmEvent> = parsed
        .notes
        .iter()
        .filter_map(|n| match n {
            ParsedNote::Bpm(b) => Some(BpmEvent {
                beat: b.beat,
                bpm: b.bpm,
            }),
            _ => None,
        })
        .collect();
    let bpm_timeline = BpmTimeline::from_events(&bpm_events);

    let mut notes = Vec::new();
    let mut slides = Vec::new();
    let mut bands = Vec::new();
    let mut pre_origin_skipped_count = 0usize;
    let mut end_seconds = 0.0_f64;

    for bpm in &bpm_events {
        let t = bpm_timeline.beat_to_seconds(bpm.beat);
        if t.is_finite() && t > end_seconds {
            end_seconds = t;
        }
    }

    for parsed_note in &parsed.notes {
        match parsed_note {
            ParsedNote::Bpm(_) | ParsedNote::System(_) => {}
            ParsedNote::Single(s) => {
                let real_seconds = bpm_timeline.beat_to_seconds(s.beat);
                if real_seconds < 0.0 {
                    pre_origin_skipped_count += 1;
                    continue;
                }
                let visual_distance = time_scale_timeline.visual_distance_at(real_seconds);
                let lane = apply_mirror_lane(s.lane, options.mirror);
                let key_sound = KeySoundSpec {
                    kind: if s.flick {
                        KeySoundKind::Flick
                    } else if s.skill {
                        KeySoundKind::Skill
                    } else {
                        KeySoundKind::Tap
                    },
                    tier: 0,
                };
                notes.push(CompiledNote {
                    beat: s.beat,
                    real_seconds,
                    visual_distance,
                    lane,
                    kind: CompiledNoteKind::Single {
                        flick: s.flick,
                        skill: s.skill,
                    },
                    key_sound,
                });
                if real_seconds > end_seconds {
                    end_seconds = real_seconds;
                }
            }
            ParsedNote::Directional(d) => {
                let real_seconds = bpm_timeline.beat_to_seconds(d.beat);
                if real_seconds < 0.0 {
                    pre_origin_skipped_count += 1;
                    continue;
                }
                let visual_distance = time_scale_timeline.visual_distance_at(real_seconds);
                let lane = apply_mirror_lane(d.lane, options.mirror);
                let direction = if options.mirror {
                    d.direction.mirrored()
                } else {
                    d.direction
                };
                let key_sound = KeySoundSpec {
                    kind: KeySoundKind::Directional,
                    tier: directional_sound_tier(d.width),
                };
                notes.push(CompiledNote {
                    beat: d.beat,
                    real_seconds,
                    visual_distance,
                    lane,
                    kind: CompiledNoteKind::Directional {
                        direction,
                        width: d.width,
                    },
                    key_sound,
                });
                if real_seconds > end_seconds {
                    end_seconds = real_seconds;
                }
            }
            ParsedNote::Slide(slide) => {
                let mut ctx = SlideCompileCtx {
                    bpm_timeline: &bpm_timeline,
                    time_scale_timeline: &time_scale_timeline,
                    mirror: options.mirror,
                    notes: &mut notes,
                    slides: &mut slides,
                    bands: &mut bands,
                    pre_origin_skipped_count: &mut pre_origin_skipped_count,
                    end_seconds: &mut end_seconds,
                };
                compile_slide(&slide.connections, &mut ctx);
            }
        }
    }

    // Sort playable notes by playback clock (`real_seconds`) ascending (stable),
    // and remap each `SlideBand`'s logical-span endpoint indices to final sorted note indices.
    let mut indexed_notes: Vec<(usize, CompiledNote)> = notes.into_iter().enumerate().collect();
    indexed_notes.sort_by(|(_, a), (_, b)| a.real_seconds.total_cmp(&b.real_seconds));
    let mut note_remap = vec![0u32; indexed_notes.len()];
    let mut notes = Vec::with_capacity(indexed_notes.len());
    for (new_idx, (old_idx, note)) in indexed_notes.into_iter().enumerate() {
        note_remap[old_idx] = new_idx as u32;
        notes.push(note);
    }
    for band in &mut bands {
        if let Some(ref mut idx) = band.start_note_index {
            *idx = note_remap[*idx as usize];
        }
        if let Some(ref mut idx) = band.end_note_index {
            *idx = note_remap[*idx as usize];
        }
    }

    let mut sim_participants: Vec<SimParticipant> = notes
        .iter()
        .enumerate()
        .filter_map(|(note_idx, note)| {
            let participates = match note.kind {
                CompiledNoteKind::Single { .. } | CompiledNoteKind::Directional { .. } => true,
                CompiledNoteKind::SlideNode { role, .. } => {
                    role != SlideNodeRole::Tick
                }
            };
            participates.then_some(SimParticipant {
                beat_key: quantize_beat_key(note.beat),
                beat: note.beat,
                real_seconds: note.real_seconds,
                visual_distance: note.visual_distance,
                lane: note.lane,
                note_index: note_idx as u32,
            })
        })
        .collect();
    let (simultaneous_lines, simultaneous_lanes_pool, simultaneous_note_indices_pool) =
        build_simultaneous_lines(&mut sim_participants);

    // Build band block index (bands stay in chart array order!).
    let band_blocks = build_band_blocks(&bands, &time_scale_timeline);

    // Build deduplicated and 1/sqrt(N)-normalized auto key-sound events.
    let auto_key_sound_events = build_auto_key_sound_events(&notes, options.key_sound_dedup);

    let playable_note_count = notes.len();

    CompiledPlayChart {
        options,
        bpm_timeline,
        time_scale_timeline,
        notes,
        slides,
        bands,
        band_blocks,
        simultaneous_lines,
        simultaneous_lanes_pool,
        simultaneous_note_indices_pool,
        auto_key_sound_events,
        playable_note_count,
        pre_origin_skipped_count,
        end_seconds,
    }
}

struct SimParticipant {
    beat_key: i128,
    beat: f64,
    real_seconds: f64,
    visual_distance: f64,
    lane: f64,
    note_index: u32,
}

struct SlideCompileCtx<'a> {
    bpm_timeline: &'a BpmTimeline,
    time_scale_timeline: &'a TimeScaleTimeline,
    mirror: bool,
    notes: &'a mut Vec<CompiledNote>,
    slides: &'a mut Vec<CompiledSlide>,
    bands: &'a mut Vec<SlideBand>,
    pre_origin_skipped_count: &'a mut usize,
    end_seconds: &'a mut f64,
}

fn compile_slide(raw_connections: &[ParsedSlideConnection], ctx: &mut SlideCompileCtx<'_>) {
    // SP contagion is evaluated on raw connections BEFORE trimming leading/trailing hidden.
    let sp = raw_connections.iter().any(|c| c.hidden);
    let projected = project_slide_connections(raw_connections);
    if projected.is_empty() {
        return;
    }

    let slide_index = ctx.slides.len() as u32;
    let last_idx = projected.len() - 1;
    let is_single_point = projected.len() == 1;

    let proj_times: Vec<f64> = projected
        .iter()
        .map(|c| ctx.bpm_timeline.beat_to_seconds(c.beat))
        .collect();
    let mut projected_note_indices: Vec<Option<u32>> = vec![None; projected.len()];

    for (i, conn) in projected.iter().enumerate() {
        if conn.hidden {
            continue;
        }
        let real_seconds = proj_times[i];
        if real_seconds < 0.0 {
            *ctx.pre_origin_skipped_count += 1;
            continue;
        }
        let visual_distance = ctx.time_scale_timeline.visual_distance_at(real_seconds);
        let lane = apply_mirror_lane(conn.lane, ctx.mirror);

        let is_start = i == 0;
        let is_end = i == last_idx;
        let is_endpoint = is_start || is_end;

        let role = if is_single_point {
            SlideNodeRole::SingleEndpoint
        } else if is_start {
            SlideNodeRole::Start
        } else if is_end {
            SlideNodeRole::End
        } else {
            SlideNodeRole::Tick
        };

        // Degenerate 1-point slide: flick & skill both active (i == last_idx == 0).
        // Multi-point slide: flick only on tail (i == last_idx); skill only on endpoints.
        let flick = conn.flick && is_end;
        let skill = conn.skill && is_endpoint;
        let key_sound = KeySoundSpec {
            kind: if flick {
                KeySoundKind::Flick
            } else if skill {
                KeySoundKind::Skill
            } else {
                KeySoundKind::Slide
            },
            tier: 0,
        };

        projected_note_indices[i] = Some(ctx.notes.len() as u32);
        ctx.notes.push(CompiledNote {
            beat: conn.beat,
            real_seconds,
            visual_distance,
            lane,
            kind: CompiledNoteKind::SlideNode {
                slide_index,
                role,
                flick,
                skill,
            },
            key_sound,
        });

        if real_seconds > *ctx.end_seconds {
            *ctx.end_seconds = real_seconds;
        }
    }

    // Emit bands per logical span (visible -> [hidden*] -> visible), preserving array order.
    let bands_start = ctx.bands.len() as u32;
    let mut prev_visible: Option<usize> = None;
    for i in 0..projected.len() {
        if projected[i].hidden {
            continue;
        }
        if let Some(span_start) = prev_visible {
            let span_end = i;
            let lead_idx = if proj_times[span_start] <= proj_times[span_end] {
                span_start
            } else {
                span_end
            };
            let hold_among = lead_idx != 0 && lead_idx != last_idx;
            let start_note_index = projected_note_indices[span_start];
            let end_note_index = projected_note_indices[span_end];

            for j in span_start..span_end {
                let t0 = proj_times[j];
                let t1 = proj_times[j + 1];
                // Skip bands completely before t = 0; retain bands crossing t = 0.
                if t0 < 0.0 && t1 < 0.0 {
                    continue;
                }
                let a = projected[j];
                let b = projected[j + 1];
                let v0 = ctx.time_scale_timeline.visual_distance_at(t0);
                let v1 = ctx.time_scale_timeline.visual_distance_at(t1);
                ctx.bands.push(SlideBand {
                    slide_index,
                    t0,
                    lane0: apply_mirror_lane(a.lane, ctx.mirror),
                    v0,
                    t1,
                    lane1: apply_mirror_lane(b.lane, ctx.mirror),
                    v1,
                    sp,
                    hold_among,
                    start_note_index,
                    end_note_index,
                });
                if t0 > *ctx.end_seconds {
                    *ctx.end_seconds = t0;
                }
                if t1 > *ctx.end_seconds {
                    *ctx.end_seconds = t1;
                }
            }
        }
        prev_visible = Some(i);
    }
    let bands_len = ctx.bands.len() as u32 - bands_start;

    let visible_count = projected.iter().filter(|c| !c.hidden).count();
    let base_lane = projected[0].lane;
    let all_same_lane = projected
        .iter()
        .all(|c| (c.lane - base_lane).abs() <= 1e-6);
    let is_straight_long = visible_count == 2 && all_same_lane;

    ctx.slides.push(CompiledSlide {
        slide_index,
        sp,
        is_straight_long,
        bands_start,
        bands_len,
    });
}

fn build_simultaneous_lines(
    sim_participants: &mut [SimParticipant],
) -> (Vec<SimultaneousLine>, Vec<f64>, Vec<u32>) {
    sim_participants.sort_by(|a, b| {
        a.beat_key
            .cmp(&b.beat_key)
            .then_with(|| a.lane.total_cmp(&b.lane))
            .then_with(|| a.note_index.cmp(&b.note_index))
    });
    let mut lines = Vec::new();
    let mut lanes_pool = Vec::new();
    let mut note_indices_pool = Vec::new();
    let mut idx = 0;
    while idx < sim_participants.len() {
        let key = sim_participants[idx].beat_key;
        let mut end = idx + 1;
        while end < sim_participants.len() && sim_participants[end].beat_key == key {
            end += 1;
        }
        if end - idx >= 2 {
            let lanes_start = lanes_pool.len() as u32;
            let mut min_lane = f64::INFINITY;
            let mut max_lane = f64::NEG_INFINITY;
            for p in &sim_participants[idx..end] {
                lanes_pool.push(p.lane);
                note_indices_pool.push(p.note_index);
                if p.lane < min_lane {
                    min_lane = p.lane;
                }
                if p.lane > max_lane {
                    max_lane = p.lane;
                }
            }
            let first = &sim_participants[idx];
            lines.push(SimultaneousLine {
                beat: first.beat,
                real_seconds: first.real_seconds,
                visual_distance: first.visual_distance,
                min_lane,
                max_lane,
                lanes_start,
                lanes_len: (end - idx) as u32,
            });
        }
        idx = end;
    }
    lines.sort_by(|a, b| a.real_seconds.total_cmp(&b.real_seconds));
    (lines, lanes_pool, note_indices_pool)
}

#[inline]
fn apply_mirror_lane(lane: f64, mirror: bool) -> f64 {
    if mirror { 6.0 - lane } else { lane }
}

#[inline]
fn quantize_beat_key(beat: f64) -> i128 {
    (beat * 1_000_000.0).round() as i128
}

#[inline]
fn directional_sound_tier(width: f64) -> u8 {
    if !width.is_finite() || width <= 1.0 {
        1
    } else {
        (width.ceil() as i64).clamp(1, 3) as u8
    }
}

/// Display projection (ADR-0009 §2.2 / `SlideSegments.ts` `displayConnections`):
/// 1. Stably sort by `beat` ascending (preserving array order on beat ties).
/// 2. Trim leading and trailing `hidden` connections.
fn project_slide_connections(conns: &[ParsedSlideConnection]) -> Vec<&ParsedSlideConnection> {
    if conns.is_empty() {
        return Vec::new();
    }
    let mut ordered: Vec<&ParsedSlideConnection> = conns.iter().collect();
    ordered.sort_by(|a, b| a.beat.total_cmp(&b.beat));

    let mut lo = 0usize;
    let mut hi = ordered.len();
    while lo < hi && ordered[lo].hidden {
        lo += 1;
    }
    while hi > lo && ordered[hi - 1].hidden {
        hi -= 1;
    }
    ordered.drain(hi..);
    ordered.drain(..lo);
    ordered
}

fn build_band_blocks(bands: &[SlideBand], time_scale: &TimeScaleTimeline) -> Vec<BandBlock> {
    let mut blocks = Vec::with_capacity(bands.len().div_ceil(BAND_BLOCK_SIZE));
    let mut start = 0usize;
    while start < bands.len() {
        let end = (start + BAND_BLOCK_SIZE).min(bands.len());
        let mut min_time = f64::INFINITY;
        let mut max_time = f64::NEG_INFINITY;
        let mut min_vis = f64::INFINITY;
        let mut max_vis = f64::NEG_INFINITY;
        for b in &bands[start..end] {
            min_time = min_time.min(b.t0).min(b.t1);
            max_time = max_time.max(b.t0).max(b.t1);
            let (v_lo, v_hi) = time_scale.visual_distance_range(b.t0, b.t1);
            min_vis = min_vis.min(v_lo);
            max_vis = max_vis.max(v_hi);
        }
        blocks.push(BandBlock {
            start,
            end,
            min_time,
            max_time,
            min_visual_distance: min_vis,
            max_visual_distance: max_vis,
        });
        start = end;
    }
    blocks
}

fn build_auto_key_sound_events(
    sorted_notes: &[CompiledNote],
    mode: KeySoundDedupMode,
) -> Vec<AutoKeySoundEvent> {
    let mut plan = Vec::with_capacity(sorted_notes.len());
    let mut group_time = f64::NAN;
    let mut seen_mask: u8 = 0;

    for note in sorted_notes {
        if note.real_seconds != group_time {
            group_time = note.real_seconds;
            seen_mask = 0;
        }
        let bit = equivalence_bit(note.key_sound, mode);
        if (seen_mask & bit) != 0 {
            continue;
        }
        seen_mask |= bit;
        plan.push(AutoKeySoundEvent {
            real_seconds: note.real_seconds,
            spec: note.key_sound,
            gain: 1.0,
        });
    }

    // Apply 1/sqrt(N) loudness normalization per strict-timestamp group with N > 1.
    let mut i = 0usize;
    while i < plan.len() {
        let mut j = i + 1;
        while j < plan.len() && plan[j].real_seconds == plan[i].real_seconds {
            j += 1;
        }
        let count = j - i;
        if count > 1 {
            let gain = 1.0 / (count as f64).sqrt();
            for evt in &mut plan[i..j] {
                evt.gain = gain;
            }
        }
        i = j;
    }

    plan
}

#[inline]
fn equivalence_bit(spec: KeySoundSpec, mode: KeySoundDedupMode) -> u8 {
    match spec.kind {
        KeySoundKind::Tap => 1 << 0,
        KeySoundKind::Slide => match mode {
            KeySoundDedupMode::MergedTapSlide => 1 << 0,
            KeySoundDedupMode::DistinctKindAndTier => 1 << 1,
        },
        KeySoundKind::Flick => 1 << 2,
        KeySoundKind::Skill => 1 << 3,
        KeySoundKind::Directional => match spec.tier {
            1 => 1 << 4,
            2 => 1 << 5,
            _ => 1 << 6,
        },
    }
}
