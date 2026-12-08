use std::path::PathBuf;

use aao_render::assets::{
    BAND_CROSS_LUT_SIZE, BAND_LUT_ROWS, BandLutTextureData, JudgeKind, JudgeRegionsDesc, PackRect,
};
use aao_render::shaders::{BAND_WGSL, SPRITE_WGSL};

fn validate_wgsl_shader(name: &str, src: &str) {
    let module = naga::front::wgsl::parse_str(src)
        .unwrap_or_else(|e| panic!("{name}: WGSL parse failed: {}", e.emit_to_string(src)));
    let mut validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    );
    let info = validator
        .validate(&module)
        .unwrap_or_else(|e| panic!("{name}: naga validation failed: {e:?}"));

    let spv_opts = naga::back::spv::Options::default();
    let spv = naga::back::spv::write_vec(&module, &info, &spv_opts, None)
        .unwrap_or_else(|e| panic!("{name}: SPIR-V codegen failed: {e:?}"));
    assert!(!spv.is_empty(), "{name}: empty SPIR-V output");

    let msl_opts = naga::back::msl::Options::default();
    let msl_pipe = naga::back::msl::PipelineOptions::default();
    let (msl, _) = naga::back::msl::write_string(&module, &info, &msl_opts, &msl_pipe)
        .unwrap_or_else(|e| panic!("{name}: MSL codegen failed: {e:?}"));
    assert!(!msl.is_empty(), "{name}: empty MSL output");
}

#[test]
fn wgsl_band_and_sprite_shaders_pass_naga_spv_and_msl_validation() {
    validate_wgsl_shader("BAND_WGSL", BAND_WGSL);
    validate_wgsl_shader("SPRITE_WGSL", SPRITE_WGSL);
}

#[test]
fn real_materialized_packs_pass_atlas_bounds_directional_ink_and_eight_judge_regions() {
    let packs_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../.local-assets/packs/bundled/aao-packs");
    if !packs_root.exists() {
        if std::env::var("AAO_REQUIRE_REAL_MEDIA").as_deref() == Ok("1") {
            panic!("Missing real packs at {}", packs_root.display());
        }
        return;
    }

    let note_pack_dir = packs_root.join("note-skin/skin00");
    let note_manifest: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(note_pack_dir.join("pack.json")).expect("read note-skin pack.json"),
    )
    .expect("parse note-skin pack.json");
    let atlas_w = note_manifest["atlas"]["width"].as_u64().unwrap() as u32;
    let atlas_h = note_manifest["atlas"]["height"].as_u64().unwrap() as u32;
    for group in ["tap", "tapVirtual", "flick", "skill", "long"] {
        let arr = note_manifest["sprites"][group].as_array().unwrap();
        assert_eq!(arr.len(), 7, "note-skin {group} should have 7 lanes");
        for (lane, item) in arr.iter().enumerate() {
            let rect: PackRect = serde_json::from_value(item.clone()).unwrap();
            assert!(
                rect.is_within(atlas_w, atlas_h),
                "note-skin {group}[{lane}] out of bounds: {rect:?} vs {atlas_w}x{atlas_h}"
            );
        }
    }
    for single in ["flickTop", "slideAmong"] {
        let rect: PackRect =
            serde_json::from_value(note_manifest["sprites"][single].clone()).unwrap();
        assert!(rect.is_within(atlas_w, atlas_h));
    }

    let band_path = note_pack_dir.join(note_manifest["band"]["file"].as_str().unwrap());
    let band_sp_path = note_pack_dir.join(note_manifest["bandSp"]["file"].as_str().unwrap());
    let lut = BandLutTextureData::load_from_paths(band_path.to_str(), band_sp_path.to_str());
    assert_eq!(lut.texels.len(), BAND_CROSS_LUT_SIZE * BAND_LUT_ROWS);
    assert!(lut.texels[BAND_CROSS_LUT_SIZE * 4 + 1024] > 0.1);
    assert!(lut.texels[BAND_CROSS_LUT_SIZE * 5 + 1024] > 0.1);

    let dir_pack_dir = packs_root.join("directional-flick/directionalflickskin00");
    let dir_manifest: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(dir_pack_dir.join("pack.json"))
            .expect("read directional-flick pack.json"),
    )
    .expect("parse directional-flick pack.json");
    let dw = dir_manifest["atlas"]["width"].as_u64().unwrap() as u32;
    let dh = dir_manifest["atlas"]["height"].as_u64().unwrap() as u32;
    for group in ["dirL", "dirR"] {
        let arr = dir_manifest["sprites"][group].as_array().unwrap();
        assert_eq!(arr.len(), 7);
        for item in arr {
            let rect: PackRect = serde_json::from_value(item.clone()).unwrap();
            assert!(rect.is_within(dw, dh));
        }
    }
    let dir_l_arr = dir_manifest["sprites"]["dirL"].as_array().unwrap();
    let dir_r_arr = dir_manifest["sprites"]["dirR"].as_array().unwrap();
    for lane in 0..7usize {
        for (prefix, arr) in [("note_flick_l_", dir_l_arr), ("note_flick_r_", dir_r_arr)] {
            let key = format!("{prefix}{lane}");
            let ink_box = &dir_manifest["ink"][&key];
            let left = ink_box["left"].as_f64().unwrap_or_else(|| panic!("missing ink {key}.left"));
            let right = ink_box["right"].as_f64().unwrap_or_else(|| panic!("missing ink {key}.right"));
            let w = arr[lane]["w"].as_f64().unwrap();
            assert!(left > 0.0 && right > 0.0 && (left + right) / w < 0.6, "invalid ink {key}: {left}+{right} vs {w}");
        }
    }

    let ui_pack_dir = packs_root.join("game-ui/default");
    let ui_manifest: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(ui_pack_dir.join("pack.json")).expect("read game-ui pack.json"),
    )
    .expect("parse game-ui pack.json");
    let jw = ui_manifest["judge"]["width"].as_u64().unwrap() as u32;
    let jh = ui_manifest["judge"]["height"].as_u64().unwrap() as u32;
    let regions: JudgeRegionsDesc =
        serde_json::from_value(ui_manifest["judge"]["regions"].clone()).unwrap();
    assert!(regions.all_eight_present_and_within(jw, jh));
    let slow = regions.get(JudgeKind::Slow).unwrap();
    let fast = regions.get(JudgeKind::Fast).unwrap();
    assert!(slow.y < fast.y);
}
