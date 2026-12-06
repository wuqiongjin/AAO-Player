//! Bestdori-compatible JSON parser and validation gate (aligned with AAO Editor ADR-0014 & ADR-0010 §7).
//!
//! Produces a temporary [`ParsedChart`] that preserves unknown custom fields (including `charge`)
//! and loose source values; [`crate::compile_chart`] consumes it to build a flat, zero-`Value`
//! [`crate::CompiledPlayChart`].

use std::fmt;

use serde_json::{Map, Value};

/// Unknown custom fields preserved on parsed notes and slide connections.
pub type ExtraFields = Map<String, Value>;

const KNOWN_BPM_KEYS: &[&str] = &["beat", "type", "bpm"];
const KNOWN_SINGLE_KEYS: &[&str] = &["beat", "lane", "type", "flick", "skill", "charge"];
const KNOWN_DIRECTIONAL_KEYS: &[&str] = &[
    "beat",
    "lane",
    "type",
    "direction",
    "width",
    "flick",
    "skill",
    "charge",
];
const KNOWN_SLIDE_KEYS: &[&str] = &["type", "connections"];
const KNOWN_CONN_KEYS: &[&str] = &["beat", "lane", "hidden", "flick", "skill", "charge"];
const KNOWN_SYSTEM_KEYS: &[&str] = &["beat", "type", "data"];

/// Semantic swipe direction for a `Directional` note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    Left,
    Right,
}

impl Direction {
    /// Returns the mirrored direction (`Left <-> Right`).
    #[inline]
    pub const fn mirrored(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }
}

/// Preserves whether a slide came from `"Slide"` or `"Long"` in source JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SlideSourceType {
    Slide,
    Long,
}

/// Temporary parsed representation of a validated Bestdori chart JSON array.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedChart {
    pub notes: Vec<ParsedNote>,
}

/// One top-level element of a Bestdori chart JSON array.
#[derive(Debug, Clone, PartialEq)]
pub enum ParsedNote {
    Bpm(ParsedBpm),
    Single(ParsedSingle),
    Directional(ParsedDirectional),
    Slide(ParsedSlide),
    System(ParsedSystem),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedBpm {
    pub beat: f64,
    pub bpm: f64,
    pub extra: ExtraFields,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedSingle {
    pub beat: f64,
    pub lane: f64,
    pub flick: bool,
    pub skill: bool,
    pub charge: bool,
    pub extra: ExtraFields,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedDirectional {
    pub beat: f64,
    pub lane: f64,
    /// Semantic direction (`"Left"` -> `Left`, everything else -> `Right`).
    pub direction: Direction,
    /// Original `direction` string preserved from JSON.
    pub raw_direction: String,
    pub width: f64,
    pub flick: bool,
    pub skill: bool,
    pub charge: bool,
    pub extra: ExtraFields,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedSlide {
    pub source_type: SlideSourceType,
    pub connections: Vec<ParsedSlideConnection>,
    pub extra: ExtraFields,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedSlideConnection {
    pub beat: f64,
    pub lane: f64,
    pub hidden: bool,
    pub flick: bool,
    pub skill: bool,
    pub charge: bool,
    pub extra: ExtraFields,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedSystem {
    pub beat: Option<f64>,
    pub data: Option<String>,
    pub extra: ExtraFields,
}

/// Machine-readable category for hard validation rejections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationErrorKind {
    InvalidJson,
    RootNotArray,
    NoteNotObject,
    MissingType,
    UnknownType(String),
    InvalidBeat,
    InvalidLane,
    InvalidBpm,
    ZeroBpm,
    InvalidDirection,
    InvalidWidth,
    UnexpectedConnections,
    InvalidConnections,
    ConnectionNotObject,
    MissingBpmEvent,
    FirstBpmNegative,
    LastBpmNegative,
}

/// Structured validation error with exact location path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationError {
    pub note_index: Option<usize>,
    pub conn_index: Option<usize>,
    pub field: Option<&'static str>,
    pub kind: ValidationErrorKind,
    pub message: String,
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.note_index {
            Some(idx) => write!(f, "note[{idx}]")?,
            None => write!(f, "chart")?,
        }
        if let Some(ci) = self.conn_index {
            write!(f, ".connections[{ci}]")?;
        }
        if let Some(field) = self.field {
            write!(f, ".{field}")?;
        }
        write!(f, ": {}", self.message)
    }
}

impl std::error::Error for ValidationError {}

/// Parses and validates Bestdori chart JSON text.
///
/// Collects all structural and domain-boundary validation errors in a single pass.
pub fn parse_chart_json(json_text: &str) -> Result<ParsedChart, Vec<ValidationError>> {
    let value: Value = match serde_json::from_str(json_text) {
        Ok(v) => v,
        Err(err) => {
            return Err(vec![ValidationError {
                note_index: None,
                conn_index: None,
                field: None,
                kind: ValidationErrorKind::InvalidJson,
                message: format!("invalid JSON: {err}"),
            }]);
        }
    };
    parse_chart_value(&value)
}

/// Parses and validates an already-decoded [`serde_json::Value`] as a Bestdori chart array.
pub fn parse_chart_value(root: &Value) -> Result<ParsedChart, Vec<ValidationError>> {
    let Some(items) = root.as_array() else {
        return Err(vec![ValidationError {
            note_index: None,
            conn_index: None,
            field: None,
            kind: ValidationErrorKind::RootNotArray,
            message: "chart root must be a JSON array".to_string(),
        }]);
    };

    let mut errors = Vec::new();
    let mut notes = Vec::with_capacity(items.len());
    let mut has_bpm = false;
    // Tracks (note_index, beat, finite_bpm) for first/last effective BPM boundary checks (ADR-0010 §7).
    let mut first_bpm: Option<(usize, f64, Option<f64>)> = None;
    let mut last_bpm: Option<(usize, f64, Option<f64>)> = None;

    for (i, item) in items.iter().enumerate() {
        let Some(obj) = item.as_object() else {
            errors.push(ValidationError {
                note_index: Some(i),
                conn_index: None,
                field: None,
                kind: ValidationErrorKind::NoteNotObject,
                message: "chart element must be a JSON object".to_string(),
            });
            continue;
        };

        let Some(type_val) = obj.get("type") else {
            push_missing_type(&mut errors, i);
            continue;
        };

        let type_str = match type_val {
            Value::Null | Value::Bool(false) => {
                push_missing_type(&mut errors, i);
                continue;
            }
            Value::String(s) if s.is_empty() => {
                push_missing_type(&mut errors, i);
                continue;
            }
            Value::String(s) => s.as_str(),
            other => {
                let raw = other.to_string();
                errors.push(ValidationError {
                    note_index: Some(i),
                    conn_index: None,
                    field: Some("type"),
                    kind: ValidationErrorKind::UnknownType(raw.clone()),
                    message: format!("unknown note type `{raw}`"),
                });
                continue;
            }
        };

        match type_str {
            "BPM" => {
                has_bpm = true;
                let beat = read_finite_f64(obj.get("beat"));
                if beat.is_none() {
                    push_beat_error(&mut errors, i, None);
                }
                let bpm = read_finite_f64(obj.get("bpm"));
                if let Some(b) = beat {
                    // `<=` / `>=` picks the later entry on beat ties (stable-sort effective BPM semantics).
                    if first_bpm.is_none_or(|(_, fb, _)| b <= fb) {
                        first_bpm = Some((i, b, bpm));
                    }
                    if last_bpm.is_none_or(|(_, lb, _)| b >= lb) {
                        last_bpm = Some((i, b, bpm));
                    }
                }
                match bpm {
                    None => errors.push(ValidationError {
                        note_index: Some(i),
                        conn_index: None,
                        field: Some("bpm"),
                        kind: ValidationErrorKind::InvalidBpm,
                        message: "BPM `bpm` must be a finite number".to_string(),
                    }),
                    Some(0.0) => errors.push(ValidationError {
                        note_index: Some(i),
                        conn_index: None,
                        field: Some("bpm"),
                        kind: ValidationErrorKind::ZeroBpm,
                        message: "BPM `bpm` must not be 0".to_string(),
                    }),
                    Some(_) => {}
                }
                if let (Some(beat), Some(bpm)) = (beat, bpm.filter(|v| *v != 0.0)) {
                    notes.push(ParsedNote::Bpm(ParsedBpm {
                        beat,
                        bpm,
                        extra: extract_extra(obj, KNOWN_BPM_KEYS),
                    }));
                }
            }
            "Single" => {
                let beat = read_finite_f64(obj.get("beat"));
                if beat.is_none() {
                    push_beat_error(&mut errors, i, None);
                }
                let lane = read_finite_f64(obj.get("lane"));
                if lane.is_none() {
                    push_lane_error(&mut errors, i, None);
                }
                let has_conns = check_no_connections(obj, i, &mut errors);
                if !has_conns
                    && let (Some(beat), Some(lane)) = (beat, lane)
                {
                    notes.push(ParsedNote::Single(ParsedSingle {
                        beat,
                        lane,
                        flick: read_bool(obj.get("flick")),
                        skill: read_bool(obj.get("skill")),
                        charge: read_bool(obj.get("charge")),
                        extra: extract_extra(obj, KNOWN_SINGLE_KEYS),
                    }));
                }
            }
            "Directional" => {
                let beat = read_finite_f64(obj.get("beat"));
                if beat.is_none() {
                    push_beat_error(&mut errors, i, None);
                }
                let lane = read_finite_f64(obj.get("lane"));
                if lane.is_none() {
                    push_lane_error(&mut errors, i, None);
                }
                let raw_dir = obj.get("direction").and_then(Value::as_str);
                if raw_dir.is_none() {
                    errors.push(ValidationError {
                        note_index: Some(i),
                        conn_index: None,
                        field: Some("direction"),
                        kind: ValidationErrorKind::InvalidDirection,
                        message: "Directional `direction` must be a string".to_string(),
                    });
                }
                let width = read_finite_f64(obj.get("width"));
                if width.is_none() {
                    errors.push(ValidationError {
                        note_index: Some(i),
                        conn_index: None,
                        field: Some("width"),
                        kind: ValidationErrorKind::InvalidWidth,
                        message: "Directional `width` must be a finite number".to_string(),
                    });
                }
                let has_conns = check_no_connections(obj, i, &mut errors);
                if !has_conns
                    && let (Some(beat), Some(lane), Some(raw_dir), Some(width)) =
                        (beat, lane, raw_dir, width)
                {
                    let direction = if raw_dir == "Left" {
                        Direction::Left
                    } else {
                        Direction::Right
                    };
                    notes.push(ParsedNote::Directional(ParsedDirectional {
                        beat,
                        lane,
                        direction,
                        raw_direction: raw_dir.to_string(),
                        width,
                        flick: read_bool(obj.get("flick")),
                        skill: read_bool(obj.get("skill")),
                        charge: read_bool(obj.get("charge")),
                        extra: extract_extra(obj, KNOWN_DIRECTIONAL_KEYS),
                    }));
                }
            }
            "Slide" | "Long" => {
                let source_type = if type_str == "Long" {
                    SlideSourceType::Long
                } else {
                    SlideSourceType::Slide
                };
                let Some(conns_arr) = obj.get("connections").and_then(Value::as_array) else {
                    errors.push(ValidationError {
                        note_index: Some(i),
                        conn_index: None,
                        field: Some("connections"),
                        kind: ValidationErrorKind::InvalidConnections,
                        message: format!("{type_str} `connections` must be an array"),
                    });
                    continue;
                };
                let mut connections = Vec::with_capacity(conns_arr.len());
                let mut slide_ok = true;
                for (ci, conn_val) in conns_arr.iter().enumerate() {
                    let Some(conn_obj) = conn_val.as_object() else {
                        slide_ok = false;
                        errors.push(ValidationError {
                            note_index: Some(i),
                            conn_index: Some(ci),
                            field: None,
                            kind: ValidationErrorKind::ConnectionNotObject,
                            message: "slide connection must be a JSON object".to_string(),
                        });
                        continue;
                    };
                    let beat = read_finite_f64(conn_obj.get("beat"));
                    if beat.is_none() {
                        slide_ok = false;
                        push_beat_error(&mut errors, i, Some(ci));
                    }
                    let lane = read_finite_f64(conn_obj.get("lane"));
                    if lane.is_none() {
                        slide_ok = false;
                        push_lane_error(&mut errors, i, Some(ci));
                    }
                    if let (Some(beat), Some(lane)) = (beat, lane) {
                        connections.push(ParsedSlideConnection {
                            beat,
                            lane,
                            hidden: read_bool(conn_obj.get("hidden")),
                            flick: read_bool(conn_obj.get("flick")),
                            skill: read_bool(conn_obj.get("skill")),
                            charge: read_bool(conn_obj.get("charge")),
                            extra: extract_extra(conn_obj, KNOWN_CONN_KEYS),
                        });
                    }
                }
                if slide_ok {
                    notes.push(ParsedNote::Slide(ParsedSlide {
                        source_type,
                        connections,
                        extra: extract_extra(obj, KNOWN_SLIDE_KEYS),
                    }));
                }
            }
            "System" => {
                let mut beat = None;
                let mut ok = true;
                if let Some(beat_val) = obj.get("beat") {
                    match read_finite_f64(Some(beat_val)) {
                        Some(b) => beat = Some(b),
                        None => {
                            ok = false;
                            push_beat_error(&mut errors, i, None);
                        }
                    }
                }
                if ok {
                    let data = obj.get("data").and_then(Value::as_str).map(str::to_string);
                    notes.push(ParsedNote::System(ParsedSystem {
                        beat,
                        data,
                        extra: extract_extra(obj, KNOWN_SYSTEM_KEYS),
                    }));
                }
            }
            unknown => {
                errors.push(ValidationError {
                    note_index: Some(i),
                    conn_index: None,
                    field: Some("type"),
                    kind: ValidationErrorKind::UnknownType(unknown.to_string()),
                    message: format!("unknown note type `{unknown}`"),
                });
            }
        }
    }

    if !has_bpm {
        errors.push(ValidationError {
            note_index: None,
            conn_index: None,
            field: Some("bpm"),
            kind: ValidationErrorKind::MissingBpmEvent,
            message: "chart must contain at least one BPM event".to_string(),
        });
    } else {
        check_backflow_boundaries(first_bpm, last_bpm, &mut errors);
    }

    if errors.is_empty() {
        Ok(ParsedChart { notes })
    } else {
        Err(errors)
    }
}

fn read_finite_f64(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64).filter(|v| v.is_finite())
}

fn read_bool(value: Option<&Value>) -> bool {
    value.and_then(Value::as_bool).unwrap_or(false)
}

fn extract_extra(obj: &Map<String, Value>, known: &[&str]) -> ExtraFields {
    let mut extra = Map::new();
    for (k, v) in obj {
        if !known.contains(&k.as_str()) {
            extra.insert(k.clone(), v.clone());
        }
    }
    extra
}

fn push_missing_type(errors: &mut Vec<ValidationError>, note_index: usize) {
    errors.push(ValidationError {
        note_index: Some(note_index),
        conn_index: None,
        field: Some("type"),
        kind: ValidationErrorKind::MissingType,
        message: "missing required field `type`".to_string(),
    });
}

fn push_beat_error(errors: &mut Vec<ValidationError>, note_index: usize, conn_index: Option<usize>) {
    errors.push(ValidationError {
        note_index: Some(note_index),
        conn_index,
        field: Some("beat"),
        kind: ValidationErrorKind::InvalidBeat,
        message: "`beat` must be a finite number".to_string(),
    });
}

fn push_lane_error(errors: &mut Vec<ValidationError>, note_index: usize, conn_index: Option<usize>) {
    errors.push(ValidationError {
        note_index: Some(note_index),
        conn_index,
        field: Some("lane"),
        kind: ValidationErrorKind::InvalidLane,
        message: "`lane` must be a finite number".to_string(),
    });
}

fn check_no_connections(
    obj: &Map<String, Value>,
    note_index: usize,
    errors: &mut Vec<ValidationError>,
) -> bool {
    if obj.contains_key("connections") {
        errors.push(ValidationError {
            note_index: Some(note_index),
            conn_index: None,
            field: Some("connections"),
            kind: ValidationErrorKind::UnexpectedConnections,
            message: "non-slide note must not contain `connections`".to_string(),
        });
        true
    } else {
        false
    }
}

/// Checks whole-chart backflow BPM boundaries (ADR-0010 §7):
/// 1. First effective BPM (min finite beat, last in array order on tie) must not be `< 0`.
/// 2. Last effective BPM (max finite beat, last in array order on tie) must not be `< 0`.
///
/// If first == last, only emits `FirstBpmNegative`.
fn check_backflow_boundaries(
    first_bpm: Option<(usize, f64, Option<f64>)>,
    last_bpm: Option<(usize, f64, Option<f64>)>,
    errors: &mut Vec<ValidationError>,
) {
    let mut flagged_first = None;
    if let Some((first_idx, _, Some(bpm))) = first_bpm
        && bpm < 0.0
    {
        flagged_first = Some(first_idx);
        errors.push(ValidationError {
            note_index: Some(first_idx),
            conn_index: None,
            field: Some("bpm"),
            kind: ValidationErrorKind::FirstBpmNegative,
            message: "first effective BPM must be > 0".to_string(),
        });
    }

    if let Some((last_idx, _, Some(bpm))) = last_bpm
        && flagged_first != Some(last_idx)
        && bpm < 0.0
    {
        errors.push(ValidationError {
            note_index: Some(last_idx),
            conn_index: None,
            field: Some("bpm"),
            kind: ValidationErrorKind::LastBpmNegative,
            message: "last effective BPM must be > 0".to_string(),
        });
    }
}
