//! Control-plane and hot-path C ABI exports for `aao-render` (consumed by iOS Swift and Android JNI).

use core::ffi::{c_char, c_void};
use std::ffi::{CStr, CString};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use aao_audio::{ClockAnchor, ClockAnchorSlot, KeySoundId};
use aao_chart::{CompileOptions, KeySoundSpec, RuleProfile, compile_chart, parse_chart_json};
use aao_judge::{TouchEvent, TouchPhase, TouchProducer};
use aao_render::{
    AudioSessionBridge, LifecycleEvent, RenderConfig, RenderSession, SafeInsetsPx,
    VisualPackBundle, VsyncSignal,
};
#[cfg(any(target_os = "android", target_os = "ios", target_os = "macos"))]
use wgpu::SurfaceTargetUnsafe;

use crate::audio_ffi;

pub type AaoLifecycleCallback = Option<unsafe extern "C" fn(u8, *const c_char, *mut c_void)>;

struct SendUserData(*mut c_void);
unsafe impl Send for SendUserData {}
unsafe impl Sync for SendUserData {}

struct GlobalAudioBridge {
    anchor_slot: Arc<ClockAnchorSlot>,
}

impl GlobalAudioBridge {
    fn new() -> Self {
        Self { anchor_slot: audio_ffi::audio_clock_anchor_slot() }
    }
}

impl AudioSessionBridge for GlobalAudioBridge {
    fn clock_anchor(&self) -> ClockAnchor {
        let hw = self.anchor_slot.read();
        if hw.hardware_backed {
            hw
        } else {
            audio_ffi::audio_clock_snapshot()
        }
    }

    fn trigger_key_sound(&self, spec: KeySoundSpec, gain: f32) {
        audio_ffi::audio_trigger_key_sound_spec(spec, gain);
    }

    fn trigger_key_sound_id(&self, id: KeySoundId, gain: f32) {
        audio_ffi::audio_trigger_key_sound_id(id, gain);
    }

    fn set_slide_hold_loop(&self, active: bool) {
        audio_ffi::audio_set_slide_hold_loop_active(active);
    }

    fn pause(&self) {
        let _ = audio_ffi::aao_audio_pause();
    }
}

struct SessionSlot {
    session: Option<RenderSession>,
    pending_safe_insets: SafeInsetsPx,
    #[cfg(target_os = "android")]
    native_window: *mut c_void,
}

unsafe impl Send for SessionSlot {}

#[allow(clippy::derivable_impls)]
impl Default for SessionSlot {
    fn default() -> Self {
        Self {
            session: None,
            pending_safe_insets: SafeInsetsPx::default(),
            #[cfg(target_os = "android")]
            native_window: core::ptr::null_mut(),
        }
    }
}

static RENDER_SESSION: OnceLock<Mutex<SessionSlot>> = OnceLock::new();
static HOT_TOUCH_TX: OnceLock<Mutex<Option<TouchProducer>>> = OnceLock::new();
static HOT_VSYNC: OnceLock<Mutex<Option<Arc<VsyncSignal>>>> = OnceLock::new();

fn session_mutex() -> &'static Mutex<SessionSlot> {
    RENDER_SESSION.get_or_init(|| Mutex::new(SessionSlot::default()))
}

fn hot_touch_mutex() -> &'static Mutex<Option<TouchProducer>> {
    HOT_TOUCH_TX.get_or_init(|| Mutex::new(None))
}

fn hot_vsync_mutex() -> &'static Mutex<Option<Arc<VsyncSignal>>> {
    HOT_VSYNC.get_or_init(|| Mutex::new(None))
}

#[cfg(target_os = "android")]
#[link(name = "android")]
unsafe extern "C" {
    fn ANativeWindow_release(window: *mut c_void);
}

#[cfg(target_os = "android")]
fn release_android_window(slot: &mut SessionSlot) {
    if !slot.native_window.is_null() {
        let ptr = slot.native_window;
        slot.native_window = core::ptr::null_mut();
        unsafe { ANativeWindow_release(ptr) };
    }
}

pub fn lifecycle_code_and_detail(ev: &LifecycleEvent) -> (u8, &str) {
    match ev {
        LifecycleEvent::Ready => (0, ""),
        LifecycleEvent::Paused => (1, ""),
        LifecycleEvent::Finished(detail) => (2, detail.as_str()),
        LifecycleEvent::Failed(msg) => (3, msg.as_str()),
        LifecycleEvent::Error(msg) => (4, msg.as_str()),
        LifecycleEvent::PauseRequested => (5, ""),
    }
}

pub fn start_session_with_listener(
    on_event: Arc<dyn Fn(LifecycleEvent) + Send + Sync + 'static>,
) -> Result<(), String> {
    let mut guard = session_mutex()
        .lock()
        .map_err(|_| "render session mutex poisoned".to_string())?;
    if let Ok(mut tx) = hot_touch_mutex().lock() {
        *tx = None;
    }
    if let Ok(mut vs) = hot_vsync_mutex().lock() {
        *vs = None;
    }
    if let Some(mut old) = guard.session.take() {
        old.shutdown();
    }
    #[cfg(target_os = "android")]
    release_android_window(&mut guard);

    let (session, hot) = RenderSession::start(Arc::new(GlobalAudioBridge::new()), on_event)?;
    session.set_safe_insets(guard.pending_safe_insets);
    if let Ok(mut tx) = hot_touch_mutex().lock() {
        *tx = Some(hot.touch_tx);
    }
    if let Ok(mut vs) = hot_vsync_mutex().lock() {
        *vs = Some(hot.vsync);
    }
    guard.session = Some(session);
    Ok(())
}

pub fn stop_session() {
    if let Ok(mut tx) = hot_touch_mutex().lock() {
        *tx = None;
    }
    if let Ok(mut vs) = hot_vsync_mutex().lock() {
        *vs = None;
    }
    if let Ok(mut guard) = session_mutex().lock() {
        if let Some(mut session) = guard.session.take() {
            session.shutdown();
        }
        #[cfg(target_os = "android")]
        release_android_window(&mut guard);
    }
    audio_ffi::aao_audio_unload_bgm();
}

#[cfg(target_os = "android")]
pub unsafe fn attach_android_window(
    window_ptr: *mut c_void,
    width: u32,
    height: u32,
) -> Result<(), String> {
    let non_null = core::ptr::NonNull::new(window_ptr)
        .ok_or_else(|| "null ANativeWindow pointer".to_string())?;
    let target = SurfaceTargetUnsafe::RawHandle {
        raw_display_handle: Some(raw_window_handle::AndroidDisplayHandle::new().into()),
        raw_window_handle: raw_window_handle::AndroidNdkWindowHandle::new(non_null).into(),
    };
    let mut guard = session_mutex()
        .lock()
        .map_err(|_| "render session mutex poisoned".to_string())?;
    if let Some(ref session) = guard.session {
        session.detach_surface();
    }
    release_android_window(&mut guard);

    let Some(ref session) = guard.session else {
        unsafe { ANativeWindow_release(window_ptr) };
        return Err("render session not started".to_string());
    };
    match unsafe { session.attach_surface(target, width, height) } {
        Ok(()) => {
            guard.native_window = window_ptr;
            Ok(())
        }
        Err(err) => {
            unsafe { ANativeWindow_release(window_ptr) };
            Err(err)
        }
    }
}

pub fn load_packs_json_str(json: &str) -> Result<(), String> {
    let packs: VisualPackBundle =
        serde_json::from_str(json).map_err(|e| format!("invalid packs json: {e}"))?;
    let guard = session_mutex()
        .lock()
        .map_err(|_| "render session mutex poisoned".to_string())?;
    if let Some(ref session) = guard.session {
        session.set_packs(packs);
        Ok(())
    } else {
        Err("render session not started".to_string())
    }
}

pub fn load_chart_file_path(path: &str, rule_profile: u8) -> Result<(), String> {
    let raw = std::fs::read_to_string(Path::new(path))
        .map_err(|e| format!("failed to read chart {path}: {e}"))?;
    let parsed = parse_chart_json(&raw).map_err(|e| format!("failed to parse chart: {e:?}"))?;
    let opts = CompileOptions {
        rule_profile: if rule_profile == 1 {
            RuleProfile::BestdoriStandard
        } else {
            RuleProfile::Aao
        },
        ..CompileOptions::default()
    };
    let compiled = Arc::new(compile_chart(&parsed, opts));

    let guard = session_mutex()
        .lock()
        .map_err(|_| "render session mutex poisoned".to_string())?;
    if let Some(ref session) = guard.session {
        session.set_chart(Some(compiled));
        Ok(())
    } else {
        Err("render session not started".to_string())
    }
}

pub fn update_config_json_str(json: &str) -> Result<(), String> {
    let cfg: RenderConfig =
        serde_json::from_str(json).map_err(|e| format!("invalid config json: {e}"))?;
    let guard = session_mutex()
        .lock()
        .map_err(|_| "render session mutex poisoned".to_string())?;
    if let Some(ref session) = guard.session {
        session.set_config(cfg);
        Ok(())
    } else {
        Err("render session not started".to_string())
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn aao_render_session_start(
    callback: AaoLifecycleCallback,
    user_data: *mut c_void,
) -> i32 {
    let ud = SendUserData(user_data);
    let listener: Arc<dyn Fn(LifecycleEvent) + Send + Sync> = Arc::new(move |ev| {
        let ud_ref = &ud;
        if let Some(cb) = callback {
            let (code, detail) = lifecycle_code_and_detail(&ev);
            if let Ok(cstr) = CString::new(detail) {
                unsafe { cb(code, cstr.as_ptr(), ud_ref.0) };
            }
        }
    });
    if start_session_with_listener(listener).is_ok() { 0 } else { -1 }
}

#[unsafe(no_mangle)]
pub extern "C" fn aao_render_session_stop() -> i32 {
    stop_session();
    0
}

/// # Safety
/// `packs_json` must be a valid NUL-terminated UTF-8 C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn aao_render_load_packs_json(packs_json: *const c_char) -> i32 {
    if packs_json.is_null() {
        return -1;
    }
    let Ok(text) = (unsafe { CStr::from_ptr(packs_json) }).to_str() else {
        return -2;
    };
    if load_packs_json_str(text).is_ok() { 0 } else { -1 }
}

/// # Safety
/// `chart_path` must be a valid NUL-terminated UTF-8 C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn aao_render_load_chart_file(
    chart_path: *const c_char,
    rule_profile: u8,
) -> i32 {
    if chart_path.is_null() {
        return -1;
    }
    let Ok(text) = (unsafe { CStr::from_ptr(chart_path) }).to_str() else {
        return -2;
    };
    if load_chart_file_path(text, rule_profile).is_ok() { 0 } else { -1 }
}

#[unsafe(no_mangle)]
pub extern "C" fn aao_render_clear_chart() -> i32 {
    if let Ok(guard) = session_mutex().lock()
        && let Some(ref session) = guard.session
    {
        session.set_chart(None);
        return 0;
    }
    -1
}

/// # Safety
/// `config_json` must be a valid NUL-terminated UTF-8 C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn aao_render_update_config_json(config_json: *const c_char) -> i32 {
    if config_json.is_null() {
        return -1;
    }
    let Ok(text) = (unsafe { CStr::from_ptr(config_json) }).to_str() else {
        return -2;
    };
    if update_config_json_str(text).is_ok() { 0 } else { -1 }
}

#[unsafe(no_mangle)]
pub extern "C" fn aao_render_set_safe_insets(left: f32, top: f32, right: f32, bottom: f32) -> i32 {
    let insets = SafeInsetsPx { left, top, right, bottom }.sanitized();
    if let Ok(mut guard) = session_mutex().lock() {
        guard.pending_safe_insets = insets;
        if let Some(ref session) = guard.session {
            session.set_safe_insets(insets);
        }
        return 0;
    }
    -1
}

#[unsafe(no_mangle)]
pub extern "C" fn aao_render_notify_vsync() {
    if let Ok(guard) = hot_vsync_mutex().try_lock()
        && let Some(ref vsync) = *guard
    {
        vsync.notify();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn aao_render_push_touch(
    pointer_id: u32,
    phase: u8,
    x_px: f32,
    y_px: f32,
    host_time_ns: u64,
    is_historical: bool,
) -> bool {
    let Some(phase) = TouchPhase::from_u8(phase) else {
        return false;
    };
    if let Ok(mut guard) = hot_touch_mutex().lock()
        && let Some(ref mut tx) = *guard
    {
        return tx.push(TouchEvent {
            pointer_id,
            phase,
            x_px,
            y_px,
            host_time_ns,
            is_historical,
        });
    }
    false
}

/// # Safety
/// `ca_metal_layer` must be a valid `CAMetalLayer*` that remains alive until `aao_render_detach_surface` returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn aao_render_attach_metal_layer(
    ca_metal_layer: *mut c_void,
    width: u32,
    height: u32,
) -> i32 {
    #[cfg(any(target_os = "ios", target_os = "macos"))]
    {
        if ca_metal_layer.is_null() {
            return -1;
        }
        let target = SurfaceTargetUnsafe::CoreAnimationLayer(ca_metal_layer);
        if let Ok(guard) = session_mutex().lock()
            && let Some(ref session) = guard.session
        {
            return if unsafe { session.attach_surface(target, width, height) }.is_ok() { 0 } else { -1 };
        }
        -1
    }
    #[cfg(not(any(target_os = "ios", target_os = "macos")))]
    {
        let _ = (ca_metal_layer, width, height);
        -1
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn aao_render_resize_surface(width: u32, height: u32) -> i32 {
    if let Ok(guard) = session_mutex().lock()
        && let Some(ref session) = guard.session
    {
        return if session.resize_surface(width, height).is_ok() { 0 } else { -1 };
    }
    -1
}

#[allow(unused_mut)]
#[unsafe(no_mangle)]
pub extern "C" fn aao_render_detach_surface() -> i32 {
    if let Ok(mut guard) = session_mutex().lock() {
        if let Some(ref session) = guard.session {
            session.detach_surface();
        }
        #[cfg(target_os = "android")]
        release_android_window(&mut guard);
        return 0;
    }
    -1
}
