//! Android low-latency audio output backend backed by Google Oboe
//! (AAudio `LowLatency` + `Exclusive` preferred, graceful fallback to `Shared` / `OpenSLES`,
//! with automatic disconnect/reconnect handling for wired/Bluetooth route changes).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use oboe::{
    AudioApi, AudioOutputCallback, AudioOutputStreamSafe, AudioStream, AudioStreamAsync,
    AudioStreamBase, AudioStreamBuilder, AudioStreamSafe, ContentType, DataCallbackResult, Error,
    Output, PerformanceMode, SharingMode, Stereo, Usage,
};

use crate::backend::{AudioStreamInfo, PlatformBackend};
use crate::clock::{host_time_ns, warm_host_clock};
use crate::decode::AudioError;
use crate::mixer::AudioMixer;

struct SharedState {
    /// Holds the `AudioMixer` ONLY while no audio callback is running (closed / reconnecting).
    /// `on_audio_ready` NEVER locks this mutex.
    parked_mixer: Mutex<Option<AudioMixer>>,
    /// Control signal for the background reconnect supervisor thread.
    supervisor_signal: Mutex<SupervisorSignal>,
    supervisor_cv: Condvar,

    // Lock-free diagnostic & fallback latency metrics.
    sample_rate: AtomicU32,
    frames_per_burst: AtomicU32,
    fallback_latency_sec_bits: AtomicU64,
    estimated_latency_ms_bits: AtomicU64,
    reconnect_count: AtomicU32,
    running: AtomicBool,
    meta: Mutex<StreamMeta>,
}

#[derive(Default)]
struct SupervisorSignal {
    reconnect_requested: bool,
    shutdown: bool,
}

#[derive(Clone)]
struct StreamMeta {
    backend_name: String,
    sharing_mode: String,
    performance_mode: String,
}

impl Default for StreamMeta {
    fn default() -> Self {
        Self {
            backend_name: "oboe".to_string(),
            sharing_mode: "unknown".to_string(),
            performance_mode: "unknown".to_string(),
        }
    }
}

struct OboeCallback {
    mixer: Option<AudioMixer>,
    shared: Arc<SharedState>,
}

impl AudioOutputCallback for OboeCallback {
    type FrameType = (f32, Stereo);

    fn on_audio_ready(
        &mut self,
        audio_stream: &mut dyn AudioOutputStreamSafe,
        audio_data: &mut [(f32, f32)],
    ) -> DataCallbackResult {
        let host_ns = host_time_ns();
        let latency_sec = match audio_stream.calculate_latency_millis() {
            Ok(ms) if ms.is_finite() && (0.0..=2_000.0).contains(&ms) => {
                self.shared
                    .estimated_latency_ms_bits
                    .store(ms.to_bits(), Ordering::Relaxed);
                ms * 1e-3
            }
            _ => f64::from_bits(
                self.shared
                    .fallback_latency_sec_bits
                    .load(Ordering::Relaxed),
            ),
        };

        if let Some(mixer) = self.mixer.as_mut() {
            let hw_sr = audio_stream.get_sample_rate();
            if hw_sr >= 8_000 && mixer.output_sample_rate() != hw_sr as u32 {
                mixer.set_output_sample_rate(hw_sr as u32);
            }
            mixer.render_stereo_pairs(audio_data, host_ns, latency_sec);
        } else {
            audio_data.fill((0.0, 0.0));
        }

        DataCallbackResult::Continue
    }

    fn on_error_after_close(
        &mut self,
        _audio_stream: &mut dyn AudioOutputStreamSafe,
        _error: Error,
    ) {
        self.shared.running.store(false, Ordering::Release);
        if let Some(mixer) = self.mixer.take()
            && let Ok(mut guard) = self.shared.parked_mixer.lock()
        {
            *guard = Some(mixer);
        }
        if let Ok(mut sig) = self.shared.supervisor_signal.lock() {
            sig.reconnect_requested = true;
            self.shared.supervisor_cv.notify_one();
        }
    }
}

impl Drop for OboeCallback {
    fn drop(&mut self) {
        if let Some(mixer) = self.mixer.take()
            && let Ok(mut guard) = self.shared.parked_mixer.lock()
            && guard.is_none()
        {
            *guard = Some(mixer);
        }
    }
}

fn open_oboe_stream(
    mixer: AudioMixer,
    shared: &Arc<SharedState>,
) -> Result<AudioStreamAsync<Output, OboeCallback>, (AudioError, Box<AudioMixer>)> {
    let attempts = [
        (
            AudioApi::Unspecified,
            PerformanceMode::LowLatency,
            SharingMode::Exclusive,
        ),
        (
            AudioApi::Unspecified,
            PerformanceMode::LowLatency,
            SharingMode::Shared,
        ),
        (
            AudioApi::OpenSLES,
            PerformanceMode::LowLatency,
            SharingMode::Shared,
        ),
    ];

    let mut last_err = String::from("failed to open Oboe stream");
    let mut current_mixer = Some(mixer);

    for (api, perf, sharing) in attempts {
        let Some(m) = current_mixer.take() else {
            break;
        };
        let callback = OboeCallback {
            mixer: Some(m),
            shared: Arc::clone(shared),
        };

        let mut builder = AudioStreamBuilder::default()
            .set_direction::<Output>()
            .set_channel_count::<Stereo>()
            .set_format::<f32>()
            .set_performance_mode(perf)
            .set_sharing_mode(sharing)
            .set_usage(Usage::Game)
            .set_content_type(ContentType::Music);
        if api != AudioApi::Unspecified {
            builder = builder.set_audio_api(api);
        }

        match builder.set_callback(callback).open_stream() {
            Ok(mut stream) => {
                let sr = stream.get_sample_rate().max(8_000) as u32;
                let burst = stream.get_frames_per_burst().max(0) as u32;
                let configured_frames = if burst > 0 {
                    stream
                        .set_buffer_size_in_frames((burst * 2) as i32)
                        .ok()
                        .filter(|&f| f > 0)
                        .unwrap_or((burst * 2) as i32) as u32
                } else {
                    0
                };

                let burst_fallback_sec = if configured_frames > 0 {
                    f64::from(configured_frames) / f64::from(sr)
                } else {
                    0.015
                };
                let est_ms = stream
                    .calculate_latency_millis()
                    .ok()
                    .filter(|ms| ms.is_finite() && *ms > 0.0)
                    .unwrap_or(burst_fallback_sec * 1_000.0);

                let api_name = match stream.get_audio_api() {
                    AudioApi::AAudio => "oboe-aaudio",
                    AudioApi::OpenSLES => "oboe-opensles",
                    _ => "oboe",
                };
                let sharing_name = match stream.get_sharing_mode() {
                    SharingMode::Exclusive => "exclusive",
                    SharingMode::Shared => "shared",
                };
                let perf_name = match stream.get_performance_mode() {
                    PerformanceMode::LowLatency => "low_latency",
                    PerformanceMode::PowerSaving => "power_saving",
                    PerformanceMode::None => "none",
                };

                shared.sample_rate.store(sr, Ordering::Relaxed);
                shared.frames_per_burst.store(burst, Ordering::Relaxed);
                shared
                    .fallback_latency_sec_bits
                    .store(burst_fallback_sec.to_bits(), Ordering::Relaxed);
                shared
                    .estimated_latency_ms_bits
                    .store(est_ms.to_bits(), Ordering::Relaxed);
                if let Ok(mut meta) = shared.meta.lock() {
                    *meta = StreamMeta {
                        backend_name: api_name.to_string(),
                        sharing_mode: sharing_name.to_string(),
                        performance_mode: perf_name.to_string(),
                    };
                }

                shared.running.store(true, Ordering::Release);
                if let Err(err) = stream.start() {
                    shared.running.store(false, Ordering::Release);
                    last_err = format!("Oboe start failed: {err:?}");
                    let _ = stream.close();
                    drop(stream);
                    current_mixer = shared.parked_mixer.lock().ok().and_then(|mut g| g.take());
                    continue;
                }

                return Ok(stream);
            }
            Err(err) => {
                last_err = format!("Oboe open ({api:?}/{sharing:?}) failed: {err:?}");
                current_mixer = shared.parked_mixer.lock().ok().and_then(|mut g| g.take());
            }
        }
    }

    let recovered =
        current_mixer.or_else(|| shared.parked_mixer.lock().ok().and_then(|mut g| g.take()));
    match recovered {
        Some(m) => Err((AudioError::Backend(last_err), Box::new(m))),
        None => unreachable!("OboeCallback dropped without returning AudioMixer"),
    }
}

/// Active Android Oboe output backend with automatic route-change reconnection.
pub struct OboeBackend {
    shared: Arc<SharedState>,
    supervisor: Option<JoinHandle<()>>,
}

impl OboeBackend {
    pub fn open(mixer: AudioMixer) -> Result<Self, (AudioError, Box<AudioMixer>)> {
        warm_host_clock();
        let initial_sr = mixer.output_sample_rate();
        let shared = Arc::new(SharedState {
            parked_mixer: Mutex::new(None),
            supervisor_signal: Mutex::new(SupervisorSignal::default()),
            supervisor_cv: Condvar::new(),
            sample_rate: AtomicU32::new(initial_sr),
            frames_per_burst: AtomicU32::new(0),
            fallback_latency_sec_bits: AtomicU64::new(0.015f64.to_bits()),
            estimated_latency_ms_bits: AtomicU64::new(15.0f64.to_bits()),
            reconnect_count: AtomicU32::new(0),
            running: AtomicBool::new(false),
            meta: Mutex::new(StreamMeta::default()),
        });

        let stream = open_oboe_stream(mixer, &shared)?;
        let shared_thread = Arc::clone(&shared);

        let supervisor = thread::Builder::new()
            .name("aao-oboe-supervisor".into())
            .spawn(move || {
                let mut active_stream: Option<AudioStreamAsync<Output, OboeCallback>> =
                    Some(stream);
                loop {
                    let should_reconnect = {
                        let Ok(mut sig) = shared_thread.supervisor_signal.lock() else {
                            break;
                        };
                        while !sig.shutdown && !sig.reconnect_requested {
                            sig = match shared_thread.supervisor_cv.wait(sig) {
                                Ok(g) => g,
                                Err(_) => return,
                            };
                        }
                        if sig.shutdown {
                            break;
                        }
                        sig.reconnect_requested = false;
                        true
                    };

                    if should_reconnect {
                        if let Some(mut old) = active_stream.take() {
                            let _ = old.close();
                            drop(old);
                        }
                        thread::sleep(Duration::from_millis(80));

                        for attempt in 0..8u32 {
                            let shutdown = shared_thread
                                .supervisor_signal
                                .lock()
                                .map(|s| s.shutdown)
                                .unwrap_or(true);
                            if shutdown {
                                break;
                            }

                            let maybe_mixer = shared_thread
                                .parked_mixer
                                .lock()
                                .ok()
                                .and_then(|mut g| g.take());
                            let Some(m) = maybe_mixer else {
                                break;
                            };

                            match open_oboe_stream(m, &shared_thread) {
                                Ok(new_stream) => {
                                    shared_thread
                                        .reconnect_count
                                        .fetch_add(1, Ordering::Relaxed);
                                    active_stream = Some(new_stream);
                                    break;
                                }
                                Err((_err, returned_mixer)) => {
                                    if let Ok(mut g) = shared_thread.parked_mixer.lock() {
                                        *g = Some(*returned_mixer);
                                    }
                                    let backoff_ms = (120 * u64::from(attempt + 1)).min(1_000);
                                    thread::sleep(Duration::from_millis(backoff_ms));
                                }
                            }
                        }
                    }
                }

                if let Some(mut s) = active_stream.take() {
                    let _ = s.stop();
                    let _ = s.close();
                    drop(s);
                }
                shared_thread.running.store(false, Ordering::Release);
            })
            .expect("failed to spawn aao-oboe-supervisor thread");

        Ok(Self {
            shared,
            supervisor: Some(supervisor),
        })
    }

    fn shutdown_supervisor(&mut self) {
        if let Ok(mut sig) = self.shared.supervisor_signal.lock() {
            sig.shutdown = true;
            self.shared.supervisor_cv.notify_one();
        }
        if let Some(handle) = self.supervisor.take() {
            let _ = handle.join();
        }
    }
}

impl PlatformBackend for OboeBackend {
    fn info(&self) -> AudioStreamInfo {
        let meta = self
            .shared
            .meta
            .lock()
            .map(|m| m.clone())
            .unwrap_or_default();
        AudioStreamInfo {
            backend_name: meta.backend_name,
            sharing_mode: meta.sharing_mode,
            performance_mode: meta.performance_mode,
            sample_rate: self.shared.sample_rate.load(Ordering::Relaxed),
            frames_per_burst: self.shared.frames_per_burst.load(Ordering::Relaxed),
            estimated_latency_ms: f64::from_bits(
                self.shared
                    .estimated_latency_ms_bits
                    .load(Ordering::Relaxed),
            ),
            running: self.shared.running.load(Ordering::Acquire),
            hardware_backed: true,
            reconnect_count: self.shared.reconnect_count.load(Ordering::Relaxed),
        }
    }

    fn stop_and_take_mixer(mut self: Box<Self>) -> Option<AudioMixer> {
        self.shutdown_supervisor();
        self.shared
            .parked_mixer
            .lock()
            .ok()
            .and_then(|mut g| g.take())
    }
}

impl Drop for OboeBackend {
    fn drop(&mut self) {
        self.shutdown_supervisor();
    }
}
