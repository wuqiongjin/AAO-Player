use jni::JNIEnv;
use jni::objects::{JClass, JString};
use jni::sys::{JNI_FALSE, jboolean, jdouble, jfloat, jint, jstring};
use std::ffi::CString;

use crate::audio_ffi;

fn jstring_to_cstring(env: &mut JNIEnv<'_>, value: &JString<'_>) -> Option<CString> {
    let text: String = env.get_string(value).ok()?.into();
    CString::new(text).ok()
}

/// JNI binding for `com.aao.player.engine.AaoEngineNative.nativeGetVersion()`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeGetVersion<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jstring {
    match env.new_string(crate::engine_version()) {
        Ok(output) => output.into_raw(),
        Err(_) => core::ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeAudioStart<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jint {
    audio_ffi::aao_audio_start()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeAudioStop<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jint {
    audio_ffi::aao_audio_stop()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeAudioTriggerKeySound<
    'local,
>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    id: jint,
    gain: jfloat,
) -> jint {
    let Ok(slot) = u8::try_from(id) else {
        return -1;
    };
    audio_ffi::aao_audio_trigger_key_sound(slot, gain)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeAudioSetSlideHoldLoop<
    'local,
>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    active: jboolean,
) -> jint {
    audio_ffi::aao_audio_set_slide_hold_loop(active != JNI_FALSE)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeAudioSetMetronome<
    'local,
>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    enabled: jboolean,
    bpm: jdouble,
    beats_per_bar: jint,
) -> jint {
    let beats = beats_per_bar.clamp(1, 16) as u8;
    audio_ffi::aao_audio_set_metronome(enabled != JNI_FALSE, bpm, beats)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeAudioSetKeySoundEnabled<
    'local,
>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    enabled: jboolean,
) -> jint {
    audio_ffi::aao_audio_set_key_sound_enabled(enabled != JNI_FALSE)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeAudioSetUserOffsetMs<
    'local,
>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    offset_ms: jdouble,
) -> jint {
    audio_ffi::aao_audio_set_user_offset_ms(offset_ms)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeAudioLoadKeySound<
    'local,
>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    id: jint,
    path: JString<'local>,
) -> jint {
    let Ok(slot) = u8::try_from(id) else {
        return -2;
    };
    let Some(path) = jstring_to_cstring(&mut env, &path) else {
        return -3;
    };
    unsafe { audio_ffi::aao_audio_load_key_sound(slot, path.as_ptr()) }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeAudioLoadSlideHoldLoop<
    'local,
>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    path: JString<'local>,
) -> jint {
    let Some(path) = jstring_to_cstring(&mut env, &path) else {
        return -1;
    };
    unsafe { audio_ffi::aao_audio_load_slide_hold_loop(path.as_ptr()) }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeAudioLoadBgm<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    path: JString<'local>,
) -> jdouble {
    let Some(path) = jstring_to_cstring(&mut env, &path) else {
        return -1.0;
    };
    unsafe { audio_ffi::aao_audio_load_bgm(path.as_ptr()) }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeAudioPlay<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jint {
    audio_ffi::aao_audio_play()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeAudioPause<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jint {
    audio_ffi::aao_audio_pause()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeAudioSeek<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    song_time_sec: jdouble,
    bgm_gate_sec: jdouble,
) -> jint {
    audio_ffi::aao_audio_seek(song_time_sec, bgm_gate_sec)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeAudioSetRate<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    rate: jdouble,
) -> jint {
    audio_ffi::aao_audio_set_rate(rate)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeAudioSetBgmVolume<
    'local,
>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    volume: jfloat,
) -> jint {
    audio_ffi::aao_audio_set_bgm_volume(volume)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeAudioSetSeVolume<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    volume: jfloat,
) -> jint {
    audio_ffi::aao_audio_set_se_volume(volume)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeAudioUnloadBgm<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jint {
    audio_ffi::aao_audio_unload_bgm()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeAudioGetStatusJson<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jstring {
    let json = audio_ffi::audio_status_json();
    match env.new_string(json) {
        Ok(output) => output.into_raw(),
        Err(_) => core::ptr::null_mut(),
    }
}

/* ---- Ticket 04: Render session, SurfaceView ANativeWindow, VSync & Multi-touch JNI ---- */

#[link(name = "android")]
unsafe extern "C" {
    fn ANativeWindow_fromSurface(
        env: *mut core::ffi::c_void,
        surface: jni::sys::jobject,
    ) -> *mut core::ffi::c_void;
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeRenderSessionStart<
    'local,
>(
    env: JNIEnv<'local>,
    class: JClass<'local>,
) -> jint {
    let jvm = env.get_java_vm().ok();
    let class_ref = env.new_global_ref(class).ok();
    let listener = std::sync::Arc::new(move |ev: aao_render::LifecycleEvent| {
        let (Some(vm), Some(cls_global)) = (jvm.as_ref(), class_ref.as_ref()) else {
            return;
        };
        let Ok(mut env) = vm.attach_current_thread() else {
            return;
        };
        let (code, detail) = crate::render_ffi::lifecycle_code_and_detail(&ev);
        let Ok(jdetail) = env.new_string(detail) else {
            return;
        };
        let cls = <&JClass<'_>>::from(cls_global.as_obj());
        if env
            .call_static_method(
                cls,
                "onNativeLifecycleEvent",
                "(ILjava/lang/String;)V",
                &[
                    jni::objects::JValue::Int(i32::from(code)),
                    jni::objects::JValue::Object(&jdetail),
                ],
            )
            .is_err()
        {
            let _ = env.exception_clear();
        }
    });
    if crate::render_ffi::start_session_with_listener(listener).is_ok() {
        0
    } else {
        -1
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeRenderSessionStop<
    'local,
>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jint {
    crate::render_ffi::aao_render_session_stop()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeRenderAttachSurface<
    'local,
>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    surface: jni::objects::JObject<'local>,
    width: jint,
    height: jint,
) -> jint {
    if surface.is_null() {
        return -1;
    }
    let window_ptr = unsafe {
        ANativeWindow_fromSurface(env.get_raw().cast::<core::ffi::c_void>(), surface.as_raw())
    };
    if window_ptr.is_null() {
        return -2;
    }
    let w = width.max(1) as u32;
    let h = height.max(1) as u32;
    if unsafe { crate::render_ffi::attach_android_window(window_ptr, w, h) }.is_ok() {
        0
    } else {
        -3
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeRenderResizeSurface<
    'local,
>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    width: jint,
    height: jint,
) -> jint {
    crate::render_ffi::aao_render_resize_surface(width.max(1) as u32, height.max(1) as u32)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeRenderDetachSurface<
    'local,
>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jint {
    crate::render_ffi::aao_render_detach_surface()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeRenderLoadPacksJson<
    'local,
>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    packs_json: JString<'local>,
) -> jint {
    let Some(cstr) = jstring_to_cstring(&mut env, &packs_json) else {
        return -2;
    };
    unsafe { crate::render_ffi::aao_render_load_packs_json(cstr.as_ptr()) }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeRenderLoadChartFile<
    'local,
>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    chart_path: JString<'local>,
    rule_profile: jint,
) -> jint {
    let Some(cstr) = jstring_to_cstring(&mut env, &chart_path) else {
        return -2;
    };
    unsafe {
        crate::render_ffi::aao_render_load_chart_file(cstr.as_ptr(), rule_profile.clamp(0, 1) as u8)
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeRenderClearChart<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) -> jint {
    crate::render_ffi::aao_render_clear_chart()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeRenderUpdateConfigJson<
    'local,
>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    config_json: JString<'local>,
) -> jint {
    let Some(cstr) = jstring_to_cstring(&mut env, &config_json) else {
        return -2;
    };
    unsafe { crate::render_ffi::aao_render_update_config_json(cstr.as_ptr()) }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeRenderSetSafeInsets<
    'local,
>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    left: jfloat,
    top: jfloat,
    right: jfloat,
    bottom: jfloat,
) -> jint {
    crate::render_ffi::aao_render_set_safe_insets(left, top, right, bottom)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeRenderNotifyVsync<
    'local,
>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
) {
    crate::render_ffi::aao_render_notify_vsync();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aao_player_engine_AaoEngineNative_nativeRenderPushTouch<'local>(
    _env: JNIEnv<'local>,
    _class: JClass<'local>,
    pointer_id: jint,
    phase: jint,
    x_px: jfloat,
    y_px: jfloat,
    host_time_ns: jni::sys::jlong,
    is_historical: jboolean,
) -> jboolean {
    let ok = crate::render_ffi::aao_render_push_touch(
        pointer_id.max(0) as u32,
        phase.clamp(0, 3) as u8,
        x_px,
        y_px,
        host_time_ns.max(0) as u64,
        is_historical != JNI_FALSE,
    );
    if ok { jni::sys::JNI_TRUE } else { JNI_FALSE }
}
