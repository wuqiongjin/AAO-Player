use aao_chart::{
    Direction, ParsedNote, SlideSourceType, ValidationErrorKind, parse_chart_json,
};

#[test]
fn parses_all_six_whitelisted_types_and_preserves_loose_fields() {
    let json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 180, "customBpmTag": "intro" },
        { "type": "System", "beat": 0, "data": "bgm001.wav", "extra": 42 },
        { "type": "System", "data": "cmd_fever_ready.wav" },
        { "type": "Single", "beat": 1.5, "lane": -2.5, "flick": true, "skill": false, "charge": true, "xMeta": "keep" },
        { "type": "Directional", "beat": 2, "lane": 7.25, "direction": "Left", "width": 2, "charge": true },
        { "type": "Directional", "beat": 3, "lane": 3, "direction": "Other", "width": 4.25, "customDir": 9 },
        {
            "type": "Slide",
            "customSlide": true,
            "connections": [
                { "beat": 4, "lane": 0, "skill": true },
                { "beat": 4.5, "lane": 8.5, "hidden": true, "charge": true, "curve": "ease" },
                { "beat": 5, "lane": 6, "flick": true }
            ]
        },
        {
            "type": "Long",
            "connections": [
                { "beat": 6, "lane": 2 },
                { "beat": 7, "lane": 2 }
            ]
        }
    ]"#;

    let chart = parse_chart_json(json).expect("valid chart should parse");
    assert_eq!(chart.notes.len(), 8);

    match &chart.notes[0] {
        ParsedNote::Bpm(b) => {
            assert_eq!(b.beat, 0.0);
            assert_eq!(b.bpm, 180.0);
            assert_eq!(b.extra.get("customBpmTag").and_then(|v| v.as_str()), Some("intro"));
        }
        other => panic!("expected Bpm, got {other:?}"),
    }

    match &chart.notes[1] {
        ParsedNote::System(s) => {
            assert_eq!(s.beat, Some(0.0));
            assert_eq!(s.data.as_deref(), Some("bgm001.wav"));
            assert_eq!(s.extra.get("extra").and_then(|v| v.as_i64()), Some(42));
        }
        other => panic!("expected System, got {other:?}"),
    }

    match &chart.notes[2] {
        ParsedNote::System(s) => {
            assert_eq!(s.beat, None);
            assert_eq!(s.data.as_deref(), Some("cmd_fever_ready.wav"));
        }
        other => panic!("expected System, got {other:?}"),
    }

    match &chart.notes[3] {
        ParsedNote::Single(s) => {
            assert_eq!(s.beat, 1.5);
            assert_eq!(s.lane, -2.5);
            assert!(s.flick);
            assert!(!s.skill);
            assert!(s.charge);
            assert_eq!(s.extra.get("xMeta").and_then(|v| v.as_str()), Some("keep"));
        }
        other => panic!("expected Single, got {other:?}"),
    }

    match &chart.notes[4] {
        ParsedNote::Directional(d) => {
            assert_eq!(d.beat, 2.0);
            assert_eq!(d.lane, 7.25);
            assert_eq!(d.direction, Direction::Left);
            assert_eq!(d.raw_direction, "Left");
            assert_eq!(d.width, 2.0);
            assert!(d.charge);
        }
        other => panic!("expected Directional, got {other:?}"),
    }

    match &chart.notes[5] {
        ParsedNote::Directional(d) => {
            // Non-"Left"/"Right" falls back semantically to Right while preserving raw_direction.
            assert_eq!(d.direction, Direction::Right);
            assert_eq!(d.raw_direction, "Other");
            assert_eq!(d.width, 4.25);
            assert_eq!(d.extra.get("customDir").and_then(|v| v.as_i64()), Some(9));
        }
        other => panic!("expected Directional, got {other:?}"),
    }

    match &chart.notes[6] {
        ParsedNote::Slide(s) => {
            assert_eq!(s.source_type, SlideSourceType::Slide);
            assert_eq!(s.extra.get("customSlide").and_then(|v| v.as_bool()), Some(true));
            assert_eq!(s.connections.len(), 3);
            assert!(s.connections[0].skill);
            assert!(s.connections[1].hidden);
            assert!(s.connections[1].charge);
            assert_eq!(s.connections[1].lane, 8.5);
            assert_eq!(s.connections[1].extra.get("curve").and_then(|v| v.as_str()), Some("ease"));
            assert!(s.connections[2].flick);
        }
        other => panic!("expected Slide, got {other:?}"),
    }

    match &chart.notes[7] {
        ParsedNote::Slide(s) => {
            assert_eq!(s.source_type, SlideSourceType::Long);
            assert_eq!(s.connections.len(), 2);
        }
        other => panic!("expected Long slide, got {other:?}"),
    }
}

#[test]
fn rejects_invalid_json_and_non_array_root() {
    let err = parse_chart_json("{not json").unwrap_err();
    assert_eq!(err.len(), 1);
    assert_eq!(err[0].note_index, None);
    assert_eq!(err[0].kind, ValidationErrorKind::InvalidJson);

    let err = parse_chart_json(r#"{"type":"BPM","beat":0,"bpm":120}"#).unwrap_err();
    assert_eq!(err.len(), 1);
    assert_eq!(err[0].note_index, None);
    assert_eq!(err[0].kind, ValidationErrorKind::RootNotArray);
}

#[test]
fn collects_all_structural_and_domain_errors_with_locations_in_one_pass() {
    let json = r#"[
        42,
        { "beat": 0, "lane": 1 },
        { "type": "UnknownKind", "beat": 1 },
        { "type": "BPM", "beat": 0, "bpm": 0 },
        { "type": "BPM", "beat": 1, "bpm": -0.0 },
        { "type": "BPM", "beat": "bad", "bpm": "bad" },
        { "type": "Single", "connections": [] },
        { "type": "Directional", "beat": 2, "lane": 1, "connections": [] },
        { "type": "Slide", "connections": "not-array" },
        { "type": "Long", "connections": [null, { "beat": "x" }] },
        { "type": "System", "beat": null }
    ]"#;

    let errors = parse_chart_json(json).unwrap_err();

    let has = |note_index: Option<usize>,
               conn_index: Option<usize>,
               field: Option<&str>,
               kind: ValidationErrorKind| {
        errors.iter().any(|e| {
            e.note_index == note_index
                && e.conn_index == conn_index
                && e.field == field
                && e.kind == kind
        })
    };

    assert!(has(Some(0), None, None, ValidationErrorKind::NoteNotObject));
    assert!(has(Some(1), None, Some("type"), ValidationErrorKind::MissingType));
    assert!(has(
        Some(2),
        None,
        Some("type"),
        ValidationErrorKind::UnknownType("UnknownKind".to_string())
    ));
    assert!(has(Some(3), None, Some("bpm"), ValidationErrorKind::ZeroBpm));
    assert!(has(Some(4), None, Some("bpm"), ValidationErrorKind::ZeroBpm));
    assert!(has(Some(5), None, Some("beat"), ValidationErrorKind::InvalidBeat));
    assert!(has(Some(5), None, Some("bpm"), ValidationErrorKind::InvalidBpm));
    assert!(has(Some(6), None, Some("beat"), ValidationErrorKind::InvalidBeat));
    assert!(has(Some(6), None, Some("lane"), ValidationErrorKind::InvalidLane));
    assert!(has(
        Some(6),
        None,
        Some("connections"),
        ValidationErrorKind::UnexpectedConnections
    ));
    assert!(has(
        Some(7),
        None,
        Some("direction"),
        ValidationErrorKind::InvalidDirection
    ));
    assert!(has(Some(7), None, Some("width"), ValidationErrorKind::InvalidWidth));
    assert!(has(
        Some(7),
        None,
        Some("connections"),
        ValidationErrorKind::UnexpectedConnections
    ));
    assert!(has(
        Some(8),
        None,
        Some("connections"),
        ValidationErrorKind::InvalidConnections
    ));
    assert!(has(
        Some(9),
        Some(0),
        None,
        ValidationErrorKind::ConnectionNotObject
    ));
    assert!(has(Some(9), Some(1), Some("beat"), ValidationErrorKind::InvalidBeat));
    assert!(has(Some(9), Some(1), Some("lane"), ValidationErrorKind::InvalidLane));
    assert!(has(Some(10), None, Some("beat"), ValidationErrorKind::InvalidBeat));
}

#[test]
fn rejects_missing_bpm_event() {
    let err_empty = parse_chart_json("[]").unwrap_err();
    assert_eq!(err_empty.len(), 1);
    assert_eq!(err_empty[0].note_index, None);
    assert_eq!(err_empty[0].kind, ValidationErrorKind::MissingBpmEvent);

    let err_no_bpm = parse_chart_json(r#"[{"type":"Single","beat":0,"lane":3}]"#).unwrap_err();
    assert_eq!(err_no_bpm.len(), 1);
    assert_eq!(err_no_bpm[0].kind, ValidationErrorKind::MissingBpmEvent);
}

#[test]
fn enforces_first_and_last_effective_bpm_positive_while_allowing_middle_backflow() {
    // Valid middle backflow (ADR-0010 Appendix B)
    let valid_backflow = r#"[
        { "type": "BPM", "beat": 0, "bpm": 120 },
        { "type": "BPM", "beat": 5, "bpm": -120 },
        { "type": "BPM", "beat": 6.5, "bpm": 120 }
    ]"#;
    assert!(parse_chart_json(valid_backflow).is_ok());

    // Same-beat tie: later positive BPM overrides earlier negative BPM at both ends
    let overridden = r#"[
        { "type": "BPM", "beat": 0, "bpm": -120 },
        { "type": "BPM", "beat": 0, "bpm": 120 }
    ]"#;
    assert!(parse_chart_json(overridden).is_ok());

    // Single negative BPM -> only FirstBpmNegative (no duplicate LastBpmNegative)
    let single_neg = r#"[{ "type": "BPM", "beat": 0, "bpm": -120 }]"#;
    let errs = parse_chart_json(single_neg).unwrap_err();
    assert_eq!(errs.len(), 1);
    assert_eq!(errs[0].note_index, Some(0));
    assert_eq!(errs[0].field, Some("bpm"));
    assert_eq!(errs[0].kind, ValidationErrorKind::FirstBpmNegative);

    // Both first and last effective BPM negative -> both reported with exact indices
    let both_neg = r#"[
        { "type": "BPM", "beat": 10, "bpm": -150 },
        { "type": "BPM", "beat": 2, "bpm": 120 },
        { "type": "BPM", "beat": 2, "bpm": -100 },
        { "type": "BPM", "beat": 5, "bpm": 140 }
    ]"#;
    let errs = parse_chart_json(both_neg).unwrap_err();
    assert_eq!(errs.len(), 2);
    assert_eq!(errs[0].note_index, Some(2));
    assert_eq!(errs[0].kind, ValidationErrorKind::FirstBpmNegative);
    assert_eq!(errs[1].note_index, Some(0));
    assert_eq!(errs[1].kind, ValidationErrorKind::LastBpmNegative);
}

#[test]
fn accepts_degenerate_slides_and_non_zero_first_bpm_origin() {
    let json = r#"[
        { "type": "BPM", "beat": -4, "bpm": 120 },
        { "type": "Slide", "connections": [] },
        { "type": "Long", "connections": [{ "beat": 1, "lane": 3 }] },
        { "type": "Slide", "connections": [
            { "beat": 2, "lane": 1, "hidden": true },
            { "beat": 3, "lane": 2 },
            { "beat": 4, "lane": 3, "hidden": true }
        ]}
    ]"#;
    let parsed = parse_chart_json(json).expect("degenerate slides should pass parser gate");
    assert_eq!(parsed.notes.len(), 4);
}

#[test]
fn parses_high_precision_floats_bit_exact_with_js_json_parse() {
    // Locks `serde_json` `float_roundtrip` feature so fractional beats/BPMs match JS `JSON.parse` bit-for-bit.
    let json = r#"[
        { "type": "BPM", "beat": 0, "bpm": 225 },
        { "type": "Single", "beat": 124.53333333333333, "lane": 3 }
    ]"#;
    let parsed = parse_chart_json(json).unwrap();
    match &parsed.notes[1] {
        ParsedNote::Single(s) => assert_eq!(s.beat.to_bits(), 124.53333333333333_f64.to_bits()),
        other => panic!("expected Single, got {other:?}"),
    }
}
