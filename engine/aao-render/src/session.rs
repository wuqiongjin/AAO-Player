//! Dedicated 120Hz gameplay loop thread, synchronous surface lifecycle handshake, and VSync wakeup.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use aao_audio::{ClockAnchor, KeySoundId, host_time_ns};
use aao_chart::{CompiledPlayChart, KeySoundSpec};
use aao_judge::{
    ActiveTouchTracker, JudgeAudioEvent, JudgeEngine, JudgeViewport, TouchConsumer, TouchEvent,
    TouchProducer, create_touch_channel,
};
use wgpu::{
    CurrentSurfaceTexture, Surface, SurfaceTargetUnsafe, SurfaceTexture, TextureFormat,
    TextureViewDescriptor,
};

use crate::assets::VisualPackBundle;
use crate::band::{BandBuilderScratch, BandVertex, build_slide_band_vertices, build_slide_band_vertices_filtered};
use crate::config::{RenderConfig, SafeInsetsPx};
use crate::geometry::{FieldMetrics, HudLayout, ScreenRect};
use crate::gpu::{GpuContext, global_gpu_lock};
use crate::scene::{FrameTelemetry, SceneFrame};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LifecycleEvent {
    Ready,
    Paused,
    Finished(String),
    Failed(String),
    Error(String),
    PauseRequested,
}

pub trait AudioSessionBridge: Send + Sync + 'static {
    fn clock_anchor(&self) -> ClockAnchor;
    fn trigger_key_sound(&self, spec: KeySoundSpec, gain: f32);
    fn trigger_key_sound_id(&self, id: KeySoundId, gain: f32);
    fn set_slide_hold_loop(&self, active: bool);
    fn pause(&self) {}
}

/// Tracks a pointer pressing the top-right HUD pause button (`hud_layout.pause_box`).
/// Triggers pause on `Up` inside the expanded comfort hitbox so multi-touch gameplay fingers
/// can stay held while another finger taps pause, and dragging off cancels accidental taps.
#[derive(Debug, Default, Clone, Copy)]
pub struct PauseButtonHitTracker {
    armed_pointer: Option<u32>,
}

impl PauseButtonHitTracker {
    pub const fn new() -> Self {
        Self { armed_pointer: None }
    }

    pub fn reset(&mut self) {
        self.armed_pointer = None;
    }

    #[inline]
    fn contains(pause_box: ScreenRect, x: f32, y: f32, pad_ratio: f32) -> bool {
        let pad = (pause_box.w.max(pause_box.h) * pad_ratio).max(12.0);
        x >= pause_box.x - pad
            && x <= pause_box.right() + pad
            && y >= pause_box.y - pad
            && y <= pause_box.bottom() + pad
    }

    /// Processes a batch of touch events, filtering out events owned by the armed pause pointer
    /// into `out_gameplay_events`. Returns `true` if a valid pause `Up` completed in this batch.
    pub fn filter_batch(
        &mut self,
        batch: &[TouchEvent],
        pause_box: ScreenRect,
        allow_trigger: bool,
        out_gameplay_events: &mut Vec<TouchEvent>,
    ) -> bool {
        out_gameplay_events.clear();
        if !allow_trigger {
            self.armed_pointer = None;
            out_gameplay_events.extend_from_slice(batch);
            return false;
        }
        let mut triggered = false;
        for &ev in batch {
            match ev.phase {
                aao_judge::TouchPhase::Down => {
                    if self.armed_pointer.is_none()
                        && Self::contains(pause_box, ev.x_px, ev.y_px, 0.25)
                    {
                        self.armed_pointer = Some(ev.pointer_id);
                        continue;
                    }
                    out_gameplay_events.push(ev);
                }
                aao_judge::TouchPhase::Move => {
                    if self.armed_pointer == Some(ev.pointer_id) {
                        if !Self::contains(pause_box, ev.x_px, ev.y_px, 0.50) {
                            self.armed_pointer = None;
                        }
                        continue;
                    }
                    out_gameplay_events.push(ev);
                }
                aao_judge::TouchPhase::Up => {
                    if self.armed_pointer == Some(ev.pointer_id) {
                        self.armed_pointer = None;
                        if Self::contains(pause_box, ev.x_px, ev.y_px, 0.50) {
                            triggered = true;
                        }
                        continue;
                    }
                    out_gameplay_events.push(ev);
                }
                aao_judge::TouchPhase::Cancel => {
                    if self.armed_pointer == Some(ev.pointer_id) {
                        self.armed_pointer = None;
                        continue;
                    }
                    out_gameplay_events.push(ev);
                }
            }
        }
        triggered
    }
}

pub struct SendSurfaceTarget(pub SurfaceTargetUnsafe);
unsafe impl Send for SendSurfaceTarget {}

enum SessionCommand {
    AttachSurface {
        target: SendSurfaceTarget,
        width: u32,
        height: u32,
        reply: SyncSender<Result<(), String>>,
    },
    ResizeSurface {
        width: u32,
        height: u32,
        reply: SyncSender<Result<(), String>>,
    },
    DetachSurface {
        reply: SyncSender<()>,
    },
    SetPacks {
        packs: Box<VisualPackBundle>,
        reply: SyncSender<()>,
    },
    SetChart {
        chart: Option<Arc<CompiledPlayChart>>,
        reply: SyncSender<()>,
    },
    SetConfig(RenderConfig),
    SetSafeInsets(SafeInsetsPx),
    Shutdown {
        reply: SyncSender<()>,
    },
}

pub struct VsyncSignal {
    pending: AtomicBool,
    lock: Mutex<()>,
    cvar: Condvar,
    origin: Instant,
    /// Timestamp of the previous `notify()` in nanoseconds since `origin`.
    last_notify_ns: AtomicU64,
    /// Measured gap between the last two `notify()` calls.
    interval_ns: AtomicU64,
}

impl VsyncSignal {
    fn new() -> Self {
        Self {
            pending: AtomicBool::new(false),
            lock: Mutex::new(()),
            cvar: Condvar::new(),
            origin: Instant::now(),
            last_notify_ns: AtomicU64::new(0),
            interval_ns: AtomicU64::new(0),
        }
    }

    #[inline]
    pub fn notify(&self) {
        let now_ns = self.origin.elapsed().as_nanos() as u64;
        let prev_ns = self.last_notify_ns.swap(now_ns, Ordering::Relaxed);
        if prev_ns > 0 && now_ns > prev_ns {
            self.interval_ns.store(now_ns - prev_ns, Ordering::Relaxed);
        }
        self.pending.store(true, Ordering::Release);
        let _guard = self.lock.lock();
        self.cvar.notify_one();
    }

    /// Real display-link period (8.3 ms at 120 Hz, 16.7 ms at 60 Hz), or `0.0` before the first tick.
    #[inline]
    pub fn display_link_ms(&self) -> f32 {
        self.interval_ns.load(Ordering::Relaxed) as f32 / 1_000_000.0
    }

    fn wait_timeout(&self, max_wait: Duration) {
        if self.pending.swap(false, Ordering::AcqRel) {
            return;
        }
        if let Ok(guard) = self.lock.lock()
            && !self.pending.swap(false, Ordering::AcqRel)
        {
            let _ = self.cvar.wait_timeout(guard, max_wait);
            self.pending.store(false, Ordering::Release);
        }
    }
}

pub struct SessionHotHandles {
    pub vsync: Arc<VsyncSignal>,
    pub touch_tx: TouchProducer,
}

pub struct RenderSession {
    cmd_tx: Sender<SessionCommand>,
    vsync: Arc<VsyncSignal>,
    thread: Option<JoinHandle<()>>,
}

impl RenderSession {
    pub fn start(
        audio: Arc<dyn AudioSessionBridge>,
        on_event: Arc<dyn Fn(LifecycleEvent) + Send + Sync + 'static>,
    ) -> Result<(Self, SessionHotHandles), String> {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let vsync = Arc::new(VsyncSignal::new());
        let vsync_bg = Arc::clone(&vsync);
        let (touch_tx, touch_rx) = create_touch_channel();

        let thread = thread::Builder::new()
            .name("aao-gameplay".into())
            .spawn(move || {
                gameplay_thread_main(cmd_rx, vsync_bg, touch_rx, audio, on_event);
            })
            .map_err(|e| format!("failed to spawn aao-gameplay thread: {e}"))?;

        let session = Self { cmd_tx, vsync: Arc::clone(&vsync), thread: Some(thread) };
        Ok((session, SessionHotHandles { vsync, touch_tx }))
    }

    #[inline]
    pub fn notify_vsync(&self) {
        self.vsync.notify();
    }

    /// # Safety
    /// Caller must call [`Self::detach_surface`] (or [`Self::shutdown`]) synchronously before the
    /// underlying native window/layer is destroyed by the OS.
    pub unsafe fn attach_surface(
        &self,
        target: SurfaceTargetUnsafe,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let (reply, rx) = mpsc::sync_channel(1);
        self.cmd_tx
            .send(SessionCommand::AttachSurface {
                target: SendSurfaceTarget(target),
                width: width.max(1),
                height: height.max(1),
                reply,
            })
            .map_err(|_| "gameplay thread stopped".to_string())?;
        self.vsync.notify();
        rx.recv().map_err(|_| "gameplay thread dropped attach reply".to_string())?
    }

    pub fn resize_surface(&self, width: u32, height: u32) -> Result<(), String> {
        let (reply, rx) = mpsc::sync_channel(1);
        self.cmd_tx
            .send(SessionCommand::ResizeSurface { width: width.max(1), height: height.max(1), reply })
            .map_err(|_| "gameplay thread stopped".to_string())?;
        self.vsync.notify();
        rx.recv().map_err(|_| "gameplay thread dropped resize reply".to_string())?
    }

    pub fn detach_surface(&self) {
        let (reply, rx) = mpsc::sync_channel(1);
        if self.cmd_tx.send(SessionCommand::DetachSurface { reply }).is_ok() {
            self.vsync.notify();
            let _ = rx.recv();
        }
    }

    pub fn set_packs(&self, packs: VisualPackBundle) {
        let (reply, rx) = mpsc::sync_channel(1);
        if self.cmd_tx.send(SessionCommand::SetPacks { packs: Box::new(packs), reply }).is_ok() {
            self.vsync.notify();
            let _ = rx.recv();
        }
    }

    pub fn set_chart(&self, chart: Option<Arc<CompiledPlayChart>>) {
        let (reply, rx) = mpsc::sync_channel(1);
        if self.cmd_tx.send(SessionCommand::SetChart { chart, reply }).is_ok() {
            self.vsync.notify();
            let _ = rx.recv();
        }
    }

    pub fn set_config(&self, config: RenderConfig) {
        let _ = self.cmd_tx.send(SessionCommand::SetConfig(config.sanitized()));
        self.vsync.notify();
    }

    pub fn set_safe_insets(&self, insets: SafeInsetsPx) {
        let _ = self.cmd_tx.send(SessionCommand::SetSafeInsets(insets.sanitized()));
        self.vsync.notify();
    }

    pub fn shutdown(&mut self) {
        let (reply, rx) = mpsc::sync_channel(1);
        if self.cmd_tx.send(SessionCommand::Shutdown { reply }).is_ok() {
            self.vsync.notify();
            let _ = rx.recv();
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for RenderSession {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct AttachedSurface {
    surface: Surface<'static>,
    format: TextureFormat,
    width: u32,
    height: u32,
}

fn present_surface_frame(
    ctx: &mut GpuContext,
    surf: &AttachedSurface,
    frame: SurfaceTexture,
    config: RenderConfig,
    band_verts: &[BandVertex],
    scene: &SceneFrame,
) {
    let view = frame.texture.create_view(&TextureViewDescriptor {
        format: Some(surf.format),
        ..Default::default()
    });
    ctx.render_to_view(&view, surf.width, surf.height, config, band_verts, scene);
    ctx.queue.present(frame);
}

fn gameplay_thread_main(
    cmd_rx: Receiver<SessionCommand>,
    vsync: Arc<VsyncSignal>,
    mut touch_rx: TouchConsumer,
    audio: Arc<dyn AudioSessionBridge>,
    on_event: Arc<dyn Fn(LifecycleEvent) + Send + Sync + 'static>,
) {
    let mut attached: Option<AttachedSurface> = None;
    let mut packs = VisualPackBundle::default();
    let mut packs_provided = false;
    let mut packs_dirty = false;
    let mut chart: Option<Arc<CompiledPlayChart>> = None;
    let mut config = RenderConfig::default();
    let mut safe_insets = SafeInsetsPx::default();

    let mut touch_batch: Vec<TouchEvent> = Vec::with_capacity(512);
    let mut gameplay_touch_batch: Vec<TouchEvent> = Vec::with_capacity(512);
    let mut pause_hit = PauseButtonHitTracker::new();
    let mut touches = ActiveTouchTracker::new();
    let mut judge = JudgeEngine::new(config.judge_config());
    let mut judge_audio_buf: Vec<JudgeAudioEvent> = Vec::with_capacity(64);
    let mut band_scratch = BandBuilderScratch::with_capacity();
    let mut band_verts: Vec<BandVertex> = Vec::with_capacity(4096);
    let mut scene = SceneFrame::new();

    let mut auto_ks_cursor = 0usize;
    let mut prev_now_sec = -1.0f64;
    let mut was_playing = false;
    let mut finished_emitted = false;
    let mut hold_loop_active = false;
    let mut fps_smoothed = 60.0f32;
    let mut acquire_ms = 0.0f32;
    let mut cpu_ms = 0.0f32;
    let mut wait_ms = 0.0f32;
    let mut dl_ms = 0.0f32;
    let mut last_frame_instant = Instant::now();

    loop {
        let frame_start = Instant::now();
        let mut frame_acquire_elapsed = Duration::ZERO;
        let mut should_exit = false;
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                SessionCommand::AttachSurface { target, width, height, reply } => {
                    attached = None;
                    let apply_packs = if packs_provided { Some(&packs) } else { None };
                    match attach_surface_on_singleton(target.0, width, height, apply_packs) {
                        Ok(s) => {
                            attached = Some(s);
                            if packs_provided {
                                packs_dirty = false;
                            }
                            on_event(LifecycleEvent::Ready);
                            let _ = reply.send(Ok(()));
                        }
                        Err(err) => {
                            on_event(LifecycleEvent::Error(err.clone()));
                            let _ = reply.send(Err(err));
                        }
                    }
                }
                SessionCommand::ResizeSurface { width, height, reply } => {
                    if let Some(ref mut surf) = attached
                        && let Ok(mut guard) = global_gpu_lock().lock()
                        && let Some(ctx) = guard.as_mut()
                    {
                        surf.width = width.max(1);
                        surf.height = height.max(1);
                        surf.format = ctx.configure_surface(&surf.surface, surf.width, surf.height);
                    }
                    let _ = reply.send(Ok(()));
                }
                SessionCommand::DetachSurface { reply } => {
                    attached = None;
                    pause_hit.reset();
                    touches.clear();
                    judge.on_pause();
                    if hold_loop_active {
                        audio.set_slide_hold_loop(false);
                        hold_loop_active = false;
                    }
                    let _ = reply.send(());
                }
                SessionCommand::SetPacks { packs: new_packs, reply } => {
                    packs = *new_packs;
                    packs_provided = true;
                    if let Ok(mut guard) = global_gpu_lock().lock()
                        && let Some(ctx) = guard.as_mut()
                    {
                        ctx.apply_visual_packs(&packs);
                        packs_dirty = false;
                    } else {
                        packs_dirty = true;
                    }
                    let _ = reply.send(());
                }
                SessionCommand::SetChart { chart: new_chart, reply } => {
                    chart = new_chart;
                    judge.load_chart(chart.clone());
                    auto_ks_cursor = 0;
                    prev_now_sec = -1.0;
                    finished_emitted = false;
                    if hold_loop_active {
                        audio.set_slide_hold_loop(false);
                        hold_loop_active = false;
                    }
                    let _ = reply.send(());
                }
                SessionCommand::SetConfig(new_cfg) => {
                    let was_auto = config.auto_play;
                    config = new_cfg.sanitized();
                    judge.set_config(config.judge_config());
                    if was_auto && !config.auto_play && prev_now_sec > config.start_seconds + 0.05 {
                        judge.reset_for_start(prev_now_sec);
                    }
                }
                SessionCommand::SetSafeInsets(new_insets) => safe_insets = new_insets,
                SessionCommand::Shutdown { reply } => {
                    attached = None;
                    chart = None;
                    judge.load_chart(None);
                    touches.clear();
                    if hold_loop_active {
                        audio.set_slide_hold_loop(false);
                        hold_loop_active = false;
                    }
                    let _ = reply.send(());
                    should_exit = true;
                    break;
                }
            }
        }
        if should_exit {
            break;
        }

        let (surf_w, surf_h) = attached.as_ref().map_or((1334, 750), |s| (s.width, s.height));
        let metrics = FieldMetrics::compute(surf_w, surf_h, config);
        let hud_layout = HudLayout::compute(&metrics, safe_insets);

        touch_rx.drain_into(&mut touch_batch);
        let pause_triggered = pause_hit.filter_batch(
            &touch_batch,
            hud_layout.pause_box,
            attached.is_some() && !finished_emitted,
            &mut gameplay_touch_batch,
        );
        if pause_triggered {
            audio.pause();
        }
        for ev in &gameplay_touch_batch {
            touches.apply(*ev);
        }

        let anchor = audio.clock_anchor();
        let now_sec = anchor.song_time_at_host_ns(host_time_ns()).max(0.0);
        if was_playing && !anchor.is_playing && !finished_emitted {
            judge.on_pause();
            on_event(LifecycleEvent::Paused);
        }
        was_playing = anchor.is_playing;
        if pause_triggered {
            on_event(LifecycleEvent::PauseRequested);
        }
        let judge_viewport = JudgeViewport {
            surface_w: metrics.surface_w,
            surface_h: metrics.surface_h,
            center_x: metrics.center_x,
            lane_width: metrics.lane_width,
            hud_bottom_y: hud_layout
                .score_box
                .bottom()
                .max(hud_layout.life_box.bottom())
                .max(hud_layout.pause_box.bottom()),
            mirror: metrics.mirror,
        };

        if let Some(ref c) = chart {
            let jumped_back = prev_now_sec >= 0.0 && now_sec < prev_now_sec - 0.02;
            let jumped_fwd = prev_now_sec >= 0.0 && now_sec - prev_now_sec > 0.35;
            if prev_now_sec < 0.0 || jumped_back || jumped_fwd {
                auto_ks_cursor = c.auto_key_sound_events.partition_point(|e| e.real_seconds <= now_sec);
                finished_emitted = false;
                if jumped_back {
                    judge.reset_for_start(config.start_seconds);
                } else if jumped_fwd {
                    let target = if now_sec > config.start_seconds + 0.05 {
                        now_sec
                    } else {
                        config.start_seconds
                    };
                    judge.reset_for_start(target);
                }
            }

            if config.auto_play {
                if config.auto_key_sounds && anchor.is_playing {
                    while auto_ks_cursor < c.auto_key_sound_events.len()
                        && c.auto_key_sound_events[auto_ks_cursor].real_seconds <= now_sec
                    {
                        let ev = c.auto_key_sound_events[auto_ks_cursor];
                        // `AudioMixer` is the single normalization point; pass unit gain so chords
                        // are not attenuated twice.
                        audio.trigger_key_sound(ev.spec, 1.0);
                        auto_ks_cursor += 1;
                    }
                }
                let any_hold = config.auto_key_sounds
                    && anchor.is_playing
                    && c.bands.iter().any(|b| now_sec >= b.t0.min(b.t1) && now_sec <= b.t0.max(b.t1));
                if any_hold != hold_loop_active {
                    audio.set_slide_hold_loop(any_hold);
                    hold_loop_active = any_hold;
                }
            } else {
                judge.step(&gameplay_touch_batch, anchor, now_sec, judge_viewport, &mut judge_audio_buf);
                if anchor.is_playing {
                    for ev in &judge_audio_buf {
                        audio.trigger_key_sound_id(ev.id, ev.gain);
                    }
                }
                let any_hold = anchor.is_playing && judge.snapshot().any_hold_active;
                if any_hold != hold_loop_active {
                    audio.set_slide_hold_loop(any_hold);
                    hold_loop_active = any_hold;
                }
            }

            if !finished_emitted && c.end_seconds > 0.0 && now_sec >= c.end_seconds + 1.2 {
                finished_emitted = true;
                let detail = if config.auto_play {
                    String::new()
                } else {
                    serde_json::to_string(&judge.session_result()).unwrap_or_default()
                };
                on_event(LifecycleEvent::Finished(detail));
            }
        }
        prev_now_sec = now_sec;

        if let Some(ref mut surf) = attached {
            let now_inst = Instant::now();
            let dt = (now_inst - last_frame_instant).as_secs_f32().clamp(0.001, 0.25);
            last_frame_instant = now_inst;
            fps_smoothed = fps_smoothed * 0.90 + (1.0 / dt) * 0.10;

            if let Some(ref c) = chart {
                let now_v = c.time_scale_timeline.visual_distance_at(now_sec);
                if config.auto_play {
                    build_slide_band_vertices(c, &metrics, config, now_sec, now_v, &mut band_scratch, &mut band_verts);
                } else {
                    build_slide_band_vertices_filtered(
                        c,
                        &metrics,
                        config,
                        now_sec,
                        now_v,
                        Some(judge.finished_slides()),
                        Some(judge.slide_clip_times()),
                        Some(judge.hidden_bands()),
                        &mut band_scratch,
                        &mut band_verts,
                    );
                }
            } else {
                band_verts.clear();
            }

            if let Ok(mut guard) = global_gpu_lock().lock()
                && let Some(ctx) = guard.as_mut()
            {
                if packs_dirty && packs_provided {
                    ctx.apply_visual_packs(&packs);
                    packs_dirty = false;
                }
                scene.build_with_judge(
                    chart.as_deref(),
                    &packs,
                    &ctx.tex_dims,
                    &metrics,
                    config,
                    safe_insets,
                    &touches,
                    FrameTelemetry {
                        fps: fps_smoothed,
                        now_sec,
                        is_playing: anchor.is_playing,
                        display_link_ms: dl_ms,
                        acquire_ms,
                        cpu_ms,
                        wait_ms,
                    },
                    if config.auto_play { None } else { Some(&judge) },
                );

                let acq_start = Instant::now();
                let current_tex = surf.surface.get_current_texture();
                frame_acquire_elapsed = acq_start.elapsed();
                match current_tex {
                    CurrentSurfaceTexture::Success(frame) => {
                        if frame.texture.width() == surf.width && frame.texture.height() == surf.height {
                            present_surface_frame(ctx, surf, frame, config, &band_verts, &scene);
                        } else {
                            drop(frame);
                            surf.format = ctx.configure_surface(&surf.surface, surf.width, surf.height);
                        }
                    }
                    CurrentSurfaceTexture::Suboptimal(frame) => {
                        if frame.texture.width() == surf.width && frame.texture.height() == surf.height {
                            present_surface_frame(ctx, surf, frame, config, &band_verts, &scene);
                        } else {
                            drop(frame);
                        }
                        surf.format = ctx.configure_surface(&surf.surface, surf.width, surf.height);
                    }
                    CurrentSurfaceTexture::Lost | CurrentSurfaceTexture::Outdated => {
                        surf.format = ctx.configure_surface(&surf.surface, surf.width, surf.height);
                    }
                    CurrentSurfaceTexture::Timeout
                    | CurrentSurfaceTexture::Occluded
                    | CurrentSurfaceTexture::Validation => {}
                }
            }
        }

        let wait_start = Instant::now();
        vsync.wait_timeout(if attached.is_some() { Duration::from_millis(16) } else { Duration::from_millis(32) });
        // Split each iteration into swapchain acquire, CPU build+submit, and vsync wait so the HUD
        // separates drawable-pool stalls (`ACQ`) from CPU/GPU submission (`CPU`) and display cadence (`DL`).
        let total_work = wait_start.saturating_duration_since(frame_start);
        let cpu_elapsed = total_work.saturating_sub(frame_acquire_elapsed);
        acquire_ms = acquire_ms * 0.9 + frame_acquire_elapsed.as_secs_f32() * 100.0;
        cpu_ms = cpu_ms * 0.9 + cpu_elapsed.as_secs_f32() * 100.0;
        wait_ms = wait_ms * 0.9 + wait_start.elapsed().as_secs_f32() * 100.0;
        let measured_dl = vsync.display_link_ms();
        if measured_dl > 0.0 {
            dl_ms = if dl_ms > 0.0 { dl_ms * 0.9 + measured_dl * 0.1 } else { measured_dl };
        }
    }
}

fn attach_surface_on_singleton(
    target: SurfaceTargetUnsafe,
    width: u32,
    height: u32,
    packs: Option<&VisualPackBundle>,
) -> Result<AttachedSurface, String> {
    let mut guard = global_gpu_lock()
        .lock()
        .map_err(|_| "global GPU mutex poisoned".to_string())?;

    if let Some(ctx) = guard.as_mut() {
        let surface = unsafe { ctx.create_surface(target)? };
        let format = ctx.configure_surface(&surface, width, height);
        if let Some(p) = packs {
            ctx.apply_visual_packs(p);
        }
        return Ok(AttachedSurface { surface, format, width, height });
    }

    let instance = wgpu::Instance::default();
    let surface = unsafe { instance.create_surface_unsafe(target) }
        .map_err(|e| format!("failed to create initial wgpu surface: {e}"))?;
    let mut ctx = GpuContext::new_with_instance(instance, Some(&surface))?;
    let format = ctx.configure_surface(&surface, width, height);
    if let Some(p) = packs {
        ctx.apply_visual_packs(p);
    }
    *guard = Some(ctx);
    Ok(AttachedSurface { surface, format, width, height })
}


#[cfg(test)]
mod tests {
    use super::*;
    use aao_judge::TouchPhase;

    fn ev(pid: u32, phase: TouchPhase, x: f32, y: f32) -> TouchEvent {
        TouchEvent {
            pointer_id: pid,
            phase,
            x_px: x,
            y_px: y,
            host_time_ns: 0,
            is_historical: false,
        }
    }

    #[test]
    fn pause_hitbox_triggers_on_up_while_another_finger_holds_track() {
        let mut tracker = PauseButtonHitTracker::new();
        let pause_box = ScreenRect::new(1200.0, 20.0, 78.0, 78.0);
        let mut out = Vec::new();

        // Finger 1 holds track; Finger 2 presses pause_box -> filtered out, not triggered yet.
        let triggered = tracker.filter_batch(
            &[
                ev(1, TouchPhase::Down, 400.0, 600.0),
                ev(2, TouchPhase::Down, 1239.0, 59.0),
            ],
            pause_box,
            true,
            &mut out,
        );
        assert!(!triggered);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].pointer_id, 1);

        // Finger 2 lifts inside pause_box while Finger 1 stays held -> triggers pause!
        let triggered = tracker.filter_batch(
            &[
                ev(1, TouchPhase::Move, 405.0, 600.0),
                ev(2, TouchPhase::Up, 1245.0, 62.0),
            ],
            pause_box,
            true,
            &mut out,
        );
        assert!(triggered);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].pointer_id, 1);
    }

    #[test]
    fn pause_hitbox_drag_out_cancels_pause() {
        let mut tracker = PauseButtonHitTracker::new();
        let pause_box = ScreenRect::new(1200.0, 20.0, 78.0, 78.0);
        let mut out = Vec::new();

        assert!(!tracker.filter_batch(&[ev(3, TouchPhase::Down, 1239.0, 59.0)], pause_box, true, &mut out));
        assert!(out.is_empty());
        // Drag far away from pause_box -> disarms.
        assert!(!tracker.filter_batch(&[ev(3, TouchPhase::Move, 900.0, 300.0)], pause_box, true, &mut out));
        assert!(!tracker.filter_batch(&[ev(3, TouchPhase::Up, 1239.0, 59.0)], pause_box, true, &mut out));
    }

    #[test]
    fn pause_hitbox_disabled_passes_through_without_triggering() {
        let mut tracker = PauseButtonHitTracker::new();
        let pause_box = ScreenRect::new(1200.0, 20.0, 78.0, 78.0);
        let mut out = Vec::new();

        assert!(!tracker.filter_batch(
            &[ev(4, TouchPhase::Down, 1239.0, 59.0), ev(4, TouchPhase::Up, 1239.0, 59.0)],
            pause_box,
            false,
            &mut out,
        ));
        assert_eq!(out.len(), 2);
    }
}
