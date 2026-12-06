//! Local CLI helper for cross-repo numerical regression against AAO Editor's TS
//! `BpmTimeline` / `AudioTiming`.
//!
//! Reads a JSON payload from stdin:
//! `{ "chart": [...], "probeBeats": [0, 1, ...], "probeSeconds": [0, 1, ...] }`
//! or a raw Bestdori chart JSON array `[...]`, and prints compiled timing & key-sound
//! JSON to stdout.

use std::io::{self, Read};

use aao_chart::{CompileOptions, KeySoundKind, compile_chart, parse_chart_value};
use serde_json::{Value, json};

fn kind_str(kind: KeySoundKind) -> &'static str {
    match kind {
        KeySoundKind::Tap => "tap",
        KeySoundKind::Flick => "flick",
        KeySoundKind::Skill => "skill",
        KeySoundKind::Slide => "slide",
        KeySoundKind::Directional => "directional",
    }
}

fn main() {
    let mut input = String::new();
    io::stdin()
        .read_to_string(&mut input)
        .expect("failed to read stdin");

    let root: Value = serde_json::from_str(&input).expect("invalid JSON input");
    let (chart_val, probe_beats, probe_seconds) = if root.is_array() {
        (&root, Vec::new(), Vec::new())
    } else {
        let chart = root.get("chart").expect("missing `chart` array");
        let beats: Vec<f64> = root
            .get("probeBeats")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_f64).collect())
            .unwrap_or_default();
        let secs: Vec<f64> = root
            .get("probeSeconds")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_f64).collect())
            .unwrap_or_default();
        (chart, beats, secs)
    };

    let parsed = match parse_chart_value(chart_val) {
        Ok(p) => p,
        Err(errs) => {
            eprintln!("validation failed ({} errors):", errs.len());
            for e in errs {
                eprintln!("  {e}");
            }
            std::process::exit(2);
        }
    };

    let compiled = compile_chart(&parsed, CompileOptions::default());

    let beat_results: Vec<Value> = probe_beats
        .into_iter()
        .map(|b| {
            json!({
                "beat": b,
                "seconds": compiled.bpm_timeline.beat_to_seconds(b),
            })
        })
        .collect();

    let sec_results: Vec<Value> = probe_seconds
        .into_iter()
        .map(|s| {
            let sols: Vec<Value> = compiled
                .bpm_timeline
                .seconds_to_beat_solutions(s)
                .into_iter()
                .map(|sol| json!({ "beat": sol.beat, "segmentIndex": sol.segment_index }))
                .collect();
            let max_sol = compiled.bpm_timeline.max_beat_solution(s);
            json!({
                "seconds": s,
                "solutions": sols,
                "maxBeat": max_sol.beat,
            })
        })
        .collect();

    let key_events: Vec<Value> = compiled
        .auto_key_sound_events
        .iter()
        .map(|e| {
            let mut obj = json!({
                "time": e.real_seconds,
                "kind": kind_str(e.spec.kind),
                "gain": e.gain,
            });
            if e.spec.kind == KeySoundKind::Directional {
                obj["tier"] = json!(e.spec.tier);
            }
            obj
        })
        .collect();

    let out = json!({
        "originBeat": compiled.bpm_timeline.origin_beat(),
        "playableNoteCount": compiled.playable_note_count,
        "preOriginSkippedCount": compiled.pre_origin_skipped_count,
        "endSeconds": compiled.end_seconds,
        "beatResults": beat_results,
        "secResults": sec_results,
        "keyEvents": key_events,
    });

    println!("{out}");
}
