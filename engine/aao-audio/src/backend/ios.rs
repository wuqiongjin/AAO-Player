//! iOS low-latency audio output backend backed by CoreAudio `AudioUnit` (`RemoteIO`).

use core::cell::UnsafeCell;
use core::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use crate::backend::{AudioStreamInfo, IosSessionMetrics, PlatformAudioEvent, PlatformBackend};
use crate::clock::{host_time_ns, mach_ticks_to_ns, warm_host_clock};
use crate::decode::AudioError;
use crate::mixer::AudioMixer;

type OSStatus = i32;
type AudioComponent = *mut c_void;
type AudioComponentInstance = *mut c_void;
type AudioUnit = AudioComponentInstance;
type AudioUnitPropertyID = u32;
type AudioUnitScope = u32;
type AudioUnitElement = u32;
type AudioUnitRenderActionFlags = u32;

const K_AUDIO_UNIT_TYPE_OUTPUT: u32 = u32::from_be_bytes(*b"auou");
const K_AUDIO_UNIT_SUBTYPE_REMOTE_IO: u32 = u32::from_be_bytes(*b"rioc");
const K_AUDIO_UNIT_MANUFACTURER_APPLE: u32 = u32::from_be_bytes(*b"appl");

const K_AUDIO_FORMAT_LINEAR_PCM: u32 = u32::from_be_bytes(*b"lpcm");
const K_AUDIO_FORMAT_FLAG_IS_FLOAT: u32 = 1 << 0;
const K_AUDIO_FORMAT_FLAG_IS_PACKED: u32 = 1 << 3;

const K_AUDIO_UNIT_SCOPE_GLOBAL: AudioUnitScope = 0;
const K_AUDIO_UNIT_SCOPE_INPUT: AudioUnitScope = 1;
const K_AUDIO_UNIT_SCOPE_OUTPUT: AudioUnitScope = 2;

const K_AUDIO_UNIT_PROPERTY_STREAM_FORMAT: AudioUnitPropertyID = 8;
const K_AUDIO_UNIT_PROPERTY_LATENCY: AudioUnitPropertyID = 12;
const K_AUDIO_UNIT_PROPERTY_SET_RENDER_CALLBACK: AudioUnitPropertyID = 23;

const K_AUDIO_TIMESTAMP_HOST_TIME_VALID: u32 = 1 << 1;

#[repr(C)]
#[derive(Clone, Copy)]
struct AudioComponentDescription {
    component_type: u32,
    component_sub_type: u32,
    component_manufacturer: u32,
    component_flags: u32,
    component_flags_mask: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct AudioStreamBasicDescription {
    m_sample_rate: f64,
    m_format_id: u32,
    m_format_flags: u32,
    m_bytes_per_packet: u32,
    m_frames_per_packet: u32,
    m_bytes_per_frame: u32,
    m_channels_per_frame: u32,
    m_bits_per_channel: u32,
    m_reserved: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SmpteTime {
    m_subframes: i16,
    m_subframe_divisor: i16,
    m_counter: u32,
    m_type: u32,
    m_flags: u32,
    m_hours: i16,
    m_minutes: i16,
    m_seconds: i16,
    m_frames: i16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct AudioTimeStamp {
    m_sample_rate_time: f64,
    m_host_time: u64,
    m_rate_scalar: f64,
    m_word_clock_time: u64,
    m_smpte_time: SmpteTime,
    m_flags: u32,
    m_reserved: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AudioBufferC {
    m_number_channels: u32,
    m_data_byte_size: u32,
    m_data: *mut c_void,
}

#[repr(C)]
struct AudioBufferList {
    m_number_buffers: u32,
    m_buffers: [AudioBufferC; 1],
}

type AURenderCallback = unsafe extern "C" fn(
    in_ref_con: *mut c_void,
    io_action_flags: *mut AudioUnitRenderActionFlags,
    in_time_stamp: *const AudioTimeStamp,
    in_bus_number: u32,
    in_number_frames: u32,
    io_data: *mut AudioBufferList,
) -> OSStatus;

#[repr(C)]
struct AURenderCallbackStruct {
    input_proc: Option<AURenderCallback>,
    input_proc_ref_con: *mut c_void,
}

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AudioComponentFindNext(
        in_component: AudioComponent,
        in_desc: *const AudioComponentDescription,
    ) -> AudioComponent;
    fn AudioComponentInstanceNew(
        in_component: AudioComponent,
        out_instance: *mut AudioComponentInstance,
    ) -> OSStatus;
    fn AudioComponentInstanceDispose(in_instance: AudioComponentInstance) -> OSStatus;
    fn AudioUnitSetProperty(
        in_unit: AudioUnit,
        in_id: AudioUnitPropertyID,
        in_scope: AudioUnitScope,
        in_element: AudioUnitElement,
        in_data: *const c_void,
        in_data_size: u32,
    ) -> OSStatus;
    fn AudioUnitGetProperty(
        in_unit: AudioUnit,
        in_id: AudioUnitPropertyID,
        in_scope: AudioUnitScope,
        in_element: AudioUnitElement,
        out_data: *mut c_void,
        io_data_size: *mut u32,
    ) -> OSStatus;
    fn AudioUnitInitialize(in_unit: AudioUnit) -> OSStatus;
    fn AudioUnitUninitialize(in_unit: AudioUnit) -> OSStatus;
    fn AudioOutputUnitStart(ci: AudioUnit) -> OSStatus;
    fn AudioOutputUnitStop(ci: AudioUnit) -> OSStatus;
}

struct IosRenderContext {
    mixer: UnsafeCell<AudioMixer>,
    sample_rate: AtomicU32,
    frames_per_burst: AtomicU32,
    downstream_latency_sec_bits: AtomicU64,
    diagnostic_latency_sec_bits: AtomicU64,
}

unsafe extern "C" fn ios_render_callback(
    in_ref_con: *mut c_void,
    _io_action_flags: *mut AudioUnitRenderActionFlags,
    in_time_stamp: *const AudioTimeStamp,
    _in_bus_number: u32,
    in_number_frames: u32,
    io_data: *mut AudioBufferList,
) -> OSStatus {
    if in_ref_con.is_null() || io_data.is_null() || in_number_frames == 0 {
        return 0;
    }

    // SAFETY: Shared `&IosRenderContext` only (no aliasing `&mut`); `mixer` is inside
    // `UnsafeCell` and exclusively accessed on CoreAudio's single serialized RT thread.
    let ctx = unsafe { &*(in_ref_con as *const IosRenderContext) };
    let buf_list = unsafe { &mut *io_data };
    if buf_list.m_number_buffers == 0 {
        return 0;
    }

    let first = &mut buf_list.m_buffers[0];
    if first.m_data.is_null() {
        return 0;
    }

    let mixer = unsafe { &mut *ctx.mixer.get() };

    let expected_sr = ctx.sample_rate.load(Ordering::Relaxed);
    if expected_sr >= 8_000 && mixer.output_sample_rate() != expected_sr {
        mixer.set_output_sample_rate(expected_sr);
    }
    ctx.frames_per_burst
        .store(in_number_frames, Ordering::Relaxed);

    let (host_ns, latency_sec) = if !in_time_stamp.is_null() {
        let ts = unsafe { &*in_time_stamp };
        if (ts.m_flags & K_AUDIO_TIMESTAMP_HOST_TIME_VALID) != 0 && ts.m_host_time != 0 {
            let downstream =
                f64::from_bits(ctx.downstream_latency_sec_bits.load(Ordering::Relaxed));
            (mach_ticks_to_ns(ts.m_host_time), downstream)
        } else {
            let total = f64::from_bits(ctx.diagnostic_latency_sec_bits.load(Ordering::Relaxed));
            (host_time_ns(), total)
        }
    } else {
        let total = f64::from_bits(ctx.diagnostic_latency_sec_bits.load(Ordering::Relaxed));
        (host_time_ns(), total)
    };

    let total_floats = (first.m_data_byte_size as usize) / core::mem::size_of::<f32>();
    let target_floats = ((in_number_frames as usize) * 2).min(total_floats);
    let slice = unsafe { core::slice::from_raw_parts_mut(first.m_data as *mut f32, target_floats) };
    mixer.render(slice, host_ns, latency_sec);
    0
}

fn stereo_f32_asbd(sample_rate: f64) -> AudioStreamBasicDescription {
    AudioStreamBasicDescription {
        m_sample_rate: sample_rate,
        m_format_id: K_AUDIO_FORMAT_LINEAR_PCM,
        m_format_flags: K_AUDIO_FORMAT_FLAG_IS_FLOAT | K_AUDIO_FORMAT_FLAG_IS_PACKED,
        m_bytes_per_packet: 8,
        m_frames_per_packet: 1,
        m_bytes_per_frame: 8,
        m_channels_per_frame: 2,
        m_bits_per_channel: 32,
        m_reserved: 0,
    }
}

pub struct CoreAudioBackend {
    unit: AudioUnit,
    ctx_ptr: *mut IosRenderContext,
    configured_unit_sr: u32,
    running: AtomicBool,
    reconnect_count: AtomicU32,
}

unsafe impl Send for CoreAudioBackend {}

impl CoreAudioBackend {
    pub fn open(mut mixer: AudioMixer) -> Result<Self, (AudioError, Box<AudioMixer>)> {
        warm_host_clock();

        let desc = AudioComponentDescription {
            component_type: K_AUDIO_UNIT_TYPE_OUTPUT,
            component_sub_type: K_AUDIO_UNIT_SUBTYPE_REMOTE_IO,
            component_manufacturer: K_AUDIO_UNIT_MANUFACTURER_APPLE,
            component_flags: 0,
            component_flags_mask: 0,
        };

        let component = unsafe { AudioComponentFindNext(core::ptr::null_mut(), &desc) };
        if component.is_null() {
            return Err((
                AudioError::Backend("RemoteIO AudioComponent not found".into()),
                Box::new(mixer),
            ));
        }

        let mut unit: AudioUnit = core::ptr::null_mut();
        let status = unsafe { AudioComponentInstanceNew(component, &mut unit) };
        if status != 0 || unit.is_null() {
            return Err((
                AudioError::Backend(format!("AudioComponentInstanceNew failed: {status}")),
                Box::new(mixer),
            ));
        }

        let mut hw_asbd = AudioStreamBasicDescription::default();
        let mut asbd_size = core::mem::size_of::<AudioStreamBasicDescription>() as u32;
        let query_rc = unsafe {
            AudioUnitGetProperty(
                unit,
                K_AUDIO_UNIT_PROPERTY_STREAM_FORMAT,
                K_AUDIO_UNIT_SCOPE_OUTPUT,
                0,
                (&mut hw_asbd as *mut AudioStreamBasicDescription).cast(),
                &mut asbd_size,
            )
        };
        let hw_sr = if query_rc == 0
            && hw_asbd.m_sample_rate.is_finite()
            && hw_asbd.m_sample_rate >= 8_000.0
        {
            hw_asbd.m_sample_rate.round() as u32
        } else {
            mixer.output_sample_rate()
        };
        mixer.set_output_sample_rate(hw_sr);

        let mut unit_latency_sec = 0.008f64;
        let mut lat_size = core::mem::size_of::<f64>() as u32;
        let lat_rc = unsafe {
            AudioUnitGetProperty(
                unit,
                K_AUDIO_UNIT_PROPERTY_LATENCY,
                K_AUDIO_UNIT_SCOPE_GLOBAL,
                0,
                (&mut unit_latency_sec as *mut f64).cast(),
                &mut lat_size,
            )
        };
        if lat_rc != 0 || !unit_latency_sec.is_finite() || unit_latency_sec <= 0.0 {
            unit_latency_sec = 0.008;
        }

        let ctx_ptr = Box::into_raw(Box::new(IosRenderContext {
            mixer: UnsafeCell::new(mixer),
            sample_rate: AtomicU32::new(hw_sr),
            frames_per_burst: AtomicU32::new(256),
            downstream_latency_sec_bits: AtomicU64::new(unit_latency_sec.to_bits()),
            diagnostic_latency_sec_bits: AtomicU64::new((unit_latency_sec + 0.005).to_bits()),
        }));

        let mut backend = Self {
            unit,
            ctx_ptr,
            configured_unit_sr: hw_sr,
            running: AtomicBool::new(false),
            reconnect_count: AtomicU32::new(0),
        };

        if let Err(err) = backend.configure_and_start(hw_sr) {
            let recovered = backend
                .teardown()
                .expect("CoreAudioBackend teardown must recover AudioMixer");
            return Err((err, Box::new(recovered)));
        }

        Ok(backend)
    }

    fn configure_and_start(&mut self, sample_rate: u32) -> Result<(), AudioError> {
        let client_asbd = stereo_f32_asbd(f64::from(sample_rate));
        let fmt_rc = unsafe {
            AudioUnitSetProperty(
                self.unit,
                K_AUDIO_UNIT_PROPERTY_STREAM_FORMAT,
                K_AUDIO_UNIT_SCOPE_INPUT,
                0,
                (&client_asbd as *const AudioStreamBasicDescription).cast(),
                core::mem::size_of::<AudioStreamBasicDescription>() as u32,
            )
        };
        if fmt_rc != 0 {
            return Err(AudioError::Backend(format!(
                "AudioUnitSetProperty(StreamFormat) failed: {fmt_rc}"
            )));
        }

        let cb = AURenderCallbackStruct {
            input_proc: Some(ios_render_callback),
            input_proc_ref_con: self.ctx_ptr.cast(),
        };
        let cb_rc = unsafe {
            AudioUnitSetProperty(
                self.unit,
                K_AUDIO_UNIT_PROPERTY_SET_RENDER_CALLBACK,
                K_AUDIO_UNIT_SCOPE_INPUT,
                0,
                (&cb as *const AURenderCallbackStruct).cast(),
                core::mem::size_of::<AURenderCallbackStruct>() as u32,
            )
        };
        if cb_rc != 0 {
            return Err(AudioError::Backend(format!(
                "AudioUnitSetProperty(RenderCallback) failed: {cb_rc}"
            )));
        }

        let init_rc = unsafe { AudioUnitInitialize(self.unit) };
        if init_rc != 0 {
            return Err(AudioError::Backend(format!(
                "AudioUnitInitialize failed: {init_rc}"
            )));
        }

        self.configured_unit_sr = sample_rate;
        self.running.store(true, Ordering::Release);
        let start_rc = unsafe { AudioOutputUnitStart(self.unit) };
        if start_rc != 0 {
            self.running.store(false, Ordering::Release);
            unsafe { AudioUnitUninitialize(self.unit) };
            return Err(AudioError::Backend(format!(
                "AudioOutputUnitStart failed: {start_rc}"
            )));
        }
        Ok(())
    }

    fn apply_metrics(&self, metrics: IosSessionMetrics) {
        if self.ctx_ptr.is_null() {
            return;
        }
        let ctx = unsafe { &*self.ctx_ptr };
        if metrics.sample_rate >= 8_000 {
            ctx.sample_rate
                .store(metrics.sample_rate, Ordering::Relaxed);
        }
        let io_buf = if metrics.io_buffer_sec.is_finite() && metrics.io_buffer_sec >= 0.0 {
            metrics.io_buffer_sec
        } else {
            0.0
        };
        let out_lat = if metrics.output_latency_sec.is_finite() && metrics.output_latency_sec >= 0.0
        {
            metrics.output_latency_sec
        } else {
            0.0
        };
        if out_lat > 0.0 {
            ctx.downstream_latency_sec_bits
                .store(out_lat.to_bits(), Ordering::Relaxed);
        }
        let total = io_buf + out_lat;
        if total > 0.0 {
            ctx.diagnostic_latency_sec_bits
                .store(total.to_bits(), Ordering::Relaxed);
        }
    }

    fn restart_with_metrics(&mut self, metrics: IosSessionMetrics, increment_reconnect: bool) {
        if self.unit.is_null() {
            return;
        }
        self.apply_metrics(metrics);
        let target_sr = if metrics.sample_rate >= 8_000 {
            metrics.sample_rate
        } else {
            self.configured_unit_sr
        };

        unsafe {
            AudioOutputUnitStop(self.unit);
            AudioUnitUninitialize(self.unit);
        }
        self.running.store(false, Ordering::Release);

        if self.configure_and_start(target_sr).is_ok() && increment_reconnect {
            self.reconnect_count.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn teardown(&mut self) -> Option<AudioMixer> {
        if !self.unit.is_null() {
            unsafe {
                AudioOutputUnitStop(self.unit);
                AudioUnitUninitialize(self.unit);
                AudioComponentInstanceDispose(self.unit);
            }
            self.unit = core::ptr::null_mut();
        }
        self.running.store(false, Ordering::Release);
        if !self.ctx_ptr.is_null() {
            let boxed = unsafe { Box::from_raw(self.ctx_ptr) };
            self.ctx_ptr = core::ptr::null_mut();
            Some(boxed.mixer.into_inner())
        } else {
            None
        }
    }
}

impl PlatformBackend for CoreAudioBackend {
    fn info(&self) -> AudioStreamInfo {
        let (sr, burst, lat_ms) = if !self.ctx_ptr.is_null() {
            let ctx = unsafe { &*self.ctx_ptr };
            let sr = ctx.sample_rate.load(Ordering::Relaxed);
            let burst = ctx.frames_per_burst.load(Ordering::Relaxed);
            let lat_sec = f64::from_bits(ctx.diagnostic_latency_sec_bits.load(Ordering::Relaxed));
            (sr, burst, lat_sec * 1_000.0)
        } else {
            (48_000, 0, 0.0)
        };
        AudioStreamInfo {
            backend_name: "coreaudio-remoteio".to_string(),
            sharing_mode: "shared".to_string(),
            performance_mode: "low_latency".to_string(),
            sample_rate: sr,
            frames_per_burst: burst,
            estimated_latency_ms: lat_ms,
            running: self.running.load(Ordering::Acquire),
            hardware_backed: true,
            reconnect_count: self.reconnect_count.load(Ordering::Relaxed),
        }
    }

    fn stop_and_take_mixer(mut self: Box<Self>) -> Option<AudioMixer> {
        self.teardown()
    }

    fn handle_event(&mut self, event: PlatformAudioEvent) {
        match event {
            PlatformAudioEvent::IosSessionUpdated(metrics) => {
                if metrics.sample_rate >= 8_000 && metrics.sample_rate != self.configured_unit_sr {
                    self.restart_with_metrics(metrics, false);
                } else {
                    self.apply_metrics(metrics);
                }
            }
            PlatformAudioEvent::IosInterruption {
                began,
                should_resume,
            } => {
                if self.unit.is_null() {
                    return;
                }
                if began {
                    unsafe {
                        AudioOutputUnitStop(self.unit);
                    }
                    self.running.store(false, Ordering::Release);
                } else if should_resume {
                    self.running.store(true, Ordering::Release);
                    let rc = unsafe { AudioOutputUnitStart(self.unit) };
                    if rc != 0 {
                        self.running.store(false, Ordering::Release);
                    }
                }
            }
            PlatformAudioEvent::IosRouteChanged(metrics) => {
                self.restart_with_metrics(metrics, true);
            }
        }
    }
}

impl Drop for CoreAudioBackend {
    fn drop(&mut self) {
        let _ = self.teardown();
    }
}
