//! Chart compile pass, BPM timeline, and decoupled visual time-scale timeline.

pub mod bpm;
pub mod compile;
pub mod parse;
pub mod time_scale;

pub use bpm::{BpmBeatRange, BpmBeatSolution, BpmEvent, BpmTimeline};
pub use compile::{
    AutoKeySoundEvent, BAND_BLOCK_SIZE, BandBlock, CompileOptions, CompiledNote, CompiledNoteKind,
    CompiledPlayChart, CompiledSlide, KeySoundDedupMode, KeySoundKind, KeySoundSpec, RuleProfile,
    SimultaneousLine, SlideBand, SlideNodeRole, compile_chart, compile_chart_with_time_scale,
    directional_covered_lanes,
};
pub use parse::{
    Direction, ExtraFields, ParsedBpm, ParsedChart, ParsedDirectional, ParsedNote, ParsedSingle,
    ParsedSlide, ParsedSlideConnection, ParsedSystem, SlideSourceType, ValidationError,
    ValidationErrorKind, parse_chart_json, parse_chart_value,
};
pub use time_scale::{TimeScaleKeyframe, TimeScaleTimeline};

pub const CRATE_NAME: &str = "aao-chart";
