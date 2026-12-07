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
