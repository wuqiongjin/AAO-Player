//! Monotonic host clock, lock-free `ClockAnchor` seqlock, and synthetic fallback clock.

use std::hint;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering, fence};

const FLAG_PLAYING: u8 = 1 << 0;
const FLAG_HARDWARE_BACKED: u8 = 1 << 1;

/// Returns the current monotonic host timestamp in nanoseconds.
///
/// - Android / Linux: `CLOCK_MONOTONIC` (matches Android `MotionEvent` / `AInputEvent` timebase).
/// - iOS / macOS: `mach_absolute_time` converted via `mach_timebase_info` (matches `UITouch` and
///   CoreAudio `AudioTimeStamp.mHostTime`).
/// - Other platforms: monotonic process `Instant` epoch fallback.
#[inline]
pub fn host_time_ns() -> u64 {
    #[cfg(any(target_os = "android", target_os = "linux"))]
    {
        let mut ts = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: `ts` is a valid writable `libc::timespec` pointer.
        let rc = unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
        if rc == 0 && ts.tv_sec >= 0 && ts.tv_nsec >= 0 {
            return (ts.tv_sec as u64)
                .saturating_mul(1_000_000_000)
                .saturating_add(ts.tv_nsec as u64);
        }
        0
    }

    #[cfg(any(target_os = "ios", target_os = "macos"))]
    {
        mach_ticks_to_ns(mach_absolute_time_raw())
    }

    #[cfg(not(any(
        target_os = "android",
        target_os = "linux",
        target_os = "ios",
        target_os = "macos"
    )))]
    {
        use std::sync::OnceLock;
        use std::time::Instant;
        static EPOCH: OnceLock<Instant> = OnceLock::new();
        let start = EPOCH.get_or_init(Instant::now);
        start.elapsed().as_nanos().min(u64::MAX as u128) as u64
    }
}

#[cfg(any(target_os = "ios", target_os = "macos"))]
#[repr(C)]
struct MachTimebaseInfo {
    numer: u32,
    denom: u32,
}

#[cfg(any(target_os = "ios", target_os = "macos"))]
unsafe extern "C" {
    fn mach_absolute_time() -> u64;
    fn mach_timebase_info(info: *mut MachTimebaseInfo) -> i32;
}

#[cfg(any(target_os = "ios", target_os = "macos"))]
#[inline]
fn mach_absolute_time_raw() -> u64 {
    // SAFETY: `mach_absolute_time` has no preconditions and is thread-safe.
    unsafe { mach_absolute_time() }
}

/// Converts raw Apple `mach_absolute_time` ticks (including CoreAudio `AudioTimeStamp.mHostTime`)
/// into nanoseconds in the unified monotonic host timebase.
///
/// Call [`warm_host_clock`] once before starting the CoreAudio RT callback so the timebase
/// ratio is initialized off the real-time thread.
#[cfg(any(target_os = "ios", target_os = "macos"))]
#[inline]
pub fn mach_ticks_to_ns(ticks: u64) -> u64 {
    use std::sync::OnceLock;
    static TIMEBASE: OnceLock<(u64, u64)> = OnceLock::new();
    let &(numer, denom) = TIMEBASE.get_or_init(|| {
        let mut info = MachTimebaseInfo { numer: 1, denom: 1 };
        // SAFETY: `info` is a valid writable `MachTimebaseInfo`.
        let rc = unsafe { mach_timebase_info(&mut info) };
        if rc == 0 && info.denom != 0 {
            (u64::from(info.numer), u64::from(info.denom))
        } else {
            (1, 1)
        }
    });
    if numer == denom {
        ticks
    } else {
        ((u128::from(ticks) * u128::from(numer)) / u128::from(denom)).min(u64::MAX as u128) as u64
    }
}

/// Pre-warms any one-time host clock state (e.g. Apple `mach_timebase_info`) off the RT thread.
#[inline]
pub fn warm_host_clock() {
    let _ = host_time_ns();
}

/// Dual-clock-domain anchor published atomically by the audio callback (or synthetic clock).
///
/// Offset sign convention (aligned with mobile rhythm-game compensation):
/// - Positive `user_offset_sec` (`+ms`) compensates for extra unmeasured output delay (e.g. Bluetooth):
///   `song_time_sec = raw_audio_time_sec - user_offset_sec`.
/// - `raw_audio_time_sec` already accounts for estimated hardware output latency (`output_latency_sec`)
///   so calibration (ticket 06) can measure residual offset cleanly.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClockAnchor {
    pub host_time_ns: u64,
    pub song_time_sec: f64,
    pub raw_audio_time_sec: f64,
    pub playback_rate: f64,
    pub output_latency_sec: f64,
    pub user_offset_sec: f64,
    pub is_playing: bool,
    pub hardware_backed: bool,
}

impl ClockAnchor {
    #[inline]
    pub fn new(
        host_time_ns: u64,
        raw_audio_time_sec: f64,
        playback_rate: f64,
        output_latency_sec: f64,
        user_offset_sec: f64,
        is_playing: bool,
        hardware_backed: bool,
    ) -> Self {
        Self {
            host_time_ns,
            song_time_sec: raw_audio_time_sec - user_offset_sec,
            raw_audio_time_sec,
            playback_rate,
            output_latency_sec,
            user_offset_sec,
            is_playing,
            hardware_backed,
        }
    }

    #[inline]
    fn project_from(&self, base_sec: f64, query_host_ns: u64) -> f64 {
        if !self.is_playing {
            return base_sec;
        }
        let delta_ns = i128::from(query_host_ns) - i128::from(self.host_time_ns);
        let delta_sec = (delta_ns as f64) * 1e-9;
        base_sec + delta_sec * self.playback_rate
    }

    /// Projects `song_time_sec` to an arbitrary monotonic host timestamp `query_host_ns`
    /// (supporting both past touch timestamps and future render-frame targets).
    #[inline]
    pub fn song_time_at_host_ns(&self, query_host_ns: u64) -> f64 {
        self.project_from(self.song_time_sec, query_host_ns)
    }

    /// Projects `raw_audio_time_sec` (excluding `user_offset_sec`) to `query_host_ns`.
    #[inline]
    pub fn raw_audio_time_at_host_ns(&self, query_host_ns: u64) -> f64 {
        self.project_from(self.raw_audio_time_sec, query_host_ns)
    }
}

impl Default for ClockAnchor {
    fn default() -> Self {
        Self::new(0, 0.0, 1.0, 0.0, 0.0, false, false)
    }
}

/// Lock-free single-writer / multi-reader seqlock slot for publishing [`ClockAnchor`].
///
/// Uses atomic payload fields inside an even/odd sequence counter so concurrent readers
/// never observe torn snapshots and the real-time writer performs zero allocations or locks.
pub struct ClockAnchorSlot {
    seq: AtomicU64,
    host_time_ns: AtomicU64,
    raw_audio_time_bits: AtomicU64,
    playback_rate_bits: AtomicU64,
    output_latency_bits: AtomicU64,
    user_offset_bits: AtomicU64,
    flags: AtomicU8,
    /// Control-side lock-free pause freeze state, strictly disjoint from the RT audio
    /// seqlock payload so `publish()` preserves its single-writer invariant.
    pause_frozen: AtomicBool,
    frozen_raw_time_bits: AtomicU64,
    frozen_host_ns: AtomicU64,
    min_valid_seq: AtomicU64,
}

impl ClockAnchorSlot {
    pub const fn new() -> Self {
        Self {
            seq: AtomicU64::new(0),
            host_time_ns: AtomicU64::new(0),
            raw_audio_time_bits: AtomicU64::new(0.0f64.to_bits()),
            playback_rate_bits: AtomicU64::new(1.0f64.to_bits()),
            output_latency_bits: AtomicU64::new(0.0f64.to_bits()),
            user_offset_bits: AtomicU64::new(0.0f64.to_bits()),
            flags: AtomicU8::new(0),
            pause_frozen: AtomicBool::new(false),
            frozen_raw_time_bits: AtomicU64::new(0.0f64.to_bits()),
            frozen_host_ns: AtomicU64::new(0),
            min_valid_seq: AtomicU64::new(0),
        }
    }

    /// Publishes a new anchor.
    ///
    /// **Single-writer invariant**: only one writer (the active RT audio callback) may call
    /// `publish` at any point in time.
    #[inline]
    pub fn publish(&self, anchor: ClockAnchor) {
        let s = self.seq.load(Ordering::Relaxed);
        self.seq.store(s.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);

        self.host_time_ns
            .store(anchor.host_time_ns, Ordering::Relaxed);
        self.raw_audio_time_bits
            .store(anchor.raw_audio_time_sec.to_bits(), Ordering::Relaxed);
        self.playback_rate_bits
            .store(anchor.playback_rate.to_bits(), Ordering::Relaxed);
        self.output_latency_bits
            .store(anchor.output_latency_sec.to_bits(), Ordering::Relaxed);
        self.user_offset_bits
            .store(anchor.user_offset_sec.to_bits(), Ordering::Relaxed);
        let mut flags = 0u8;
        if anchor.is_playing {
            flags |= FLAG_PLAYING;
        }
        if anchor.hardware_backed {
            flags |= FLAG_HARDWARE_BACKED;
        }
        self.flags.store(flags, Ordering::Relaxed);

        self.seq.store(s.wrapping_add(2), Ordering::Release);
    }

    #[inline]
    fn read_seqlock(&self) -> (u64, ClockAnchor) {
        loop {
            let s1 = self.seq.load(Ordering::Acquire);
            if (s1 & 1) != 0 {
                hint::spin_loop();
                continue;
            }

            let host_time_ns = self.host_time_ns.load(Ordering::Relaxed);
            let raw_audio_time_sec =
                f64::from_bits(self.raw_audio_time_bits.load(Ordering::Relaxed));
            let playback_rate = f64::from_bits(self.playback_rate_bits.load(Ordering::Relaxed));
            let output_latency_sec =
                f64::from_bits(self.output_latency_bits.load(Ordering::Relaxed));
            let user_offset_sec = f64::from_bits(self.user_offset_bits.load(Ordering::Relaxed));
            let flags = self.flags.load(Ordering::Relaxed);

            fence(Ordering::Acquire);
            let s2 = self.seq.load(Ordering::Relaxed);
            if s1 == s2 {
                return (
                    s1,
                    ClockAnchor::new(
                        host_time_ns,
                        raw_audio_time_sec,
                        playback_rate,
                        output_latency_sec,
                        user_offset_sec,
                        (flags & FLAG_PLAYING) != 0,
                        (flags & FLAG_HARDWARE_BACKED) != 0,
                    ),
                );
            }
            hint::spin_loop();
        }
    }

    /// Immediately freezes the observed clock at `now_ns` without waiting for the RT audio
    /// callback to drain `AudioCommand::Pause` (guards OS suspend / backgrounding).
    /// Idempotent when already frozen.
    pub fn freeze_paused(&self, now_ns: u64) {
        if self.pause_frozen.load(Ordering::Acquire) {
            return;
        }
        let current = self.read();
        let frozen_raw = if current.is_playing && current.host_time_ns > 0 {
            current.raw_audio_time_at_host_ns(now_ns)
        } else {
            current.raw_audio_time_sec
        };
        let safe_raw = if frozen_raw.is_finite() { frozen_raw } else { 0.0 };
        self.frozen_raw_time_bits
            .store(safe_raw.to_bits(), Ordering::Relaxed);
        self.frozen_host_ns.store(now_ns, Ordering::Relaxed);
        self.pause_frozen.store(true, Ordering::Release);
    }

    /// Freezes the observed clock at an explicit raw song time (e.g. `unload_bgm`).
    pub fn freeze_paused_at(&self, raw_song_time_sec: f64, now_ns: u64) {
        let safe_raw = if raw_song_time_sec.is_finite() {
            raw_song_time_sec
        } else {
            0.0
        };
        self.frozen_raw_time_bits
            .store(safe_raw.to_bits(), Ordering::Relaxed);
        self.frozen_host_ns.store(now_ns, Ordering::Relaxed);
        self.pause_frozen.store(true, Ordering::Release);
    }

    /// Updates the frozen raw song time when seeking while paused.
    pub fn update_frozen_seek(&self, raw_song_time_sec: f64, now_ns: u64) {
        if !raw_song_time_sec.is_finite() || !self.pause_frozen.load(Ordering::Acquire) {
            return;
        }
        self.frozen_raw_time_bits
            .store(raw_song_time_sec.to_bits(), Ordering::Relaxed);
        self.frozen_host_ns.store(now_ns, Ordering::Relaxed);
    }

    /// Releases the pause freeze for `AudioCommand::Play`, latching `min_valid_seq` so readers
    /// keep observing the frozen position until the RT audio callback publishes a fresh anchor
    /// (preventing stale pre-suspend `is_playing = true` anchors from extrapolating forward).
    pub fn unfreeze_for_play(&self) {
        if !self.pause_frozen.load(Ordering::Acquire) {
            return;
        }
        let s = self.seq.load(Ordering::Acquire);
        let even_s = (s.saturating_add(1)) & !1;
        self.min_valid_seq
            .store(even_s.saturating_add(2), Ordering::Release);
        self.pause_frozen.store(false, Ordering::Release);
    }

    /// Reads a consistent [`ClockAnchor`] snapshot without blocking.
    #[inline]
    pub fn read(&self) -> ClockAnchor {
        let (seq, hw) = self.read_seqlock();
        let frozen = self.pause_frozen.load(Ordering::Acquire);
        let min_seq = self.min_valid_seq.load(Ordering::Acquire);
        if frozen || seq < min_seq {
            let raw = f64::from_bits(self.frozen_raw_time_bits.load(Ordering::Relaxed));
            let host = self.frozen_host_ns.load(Ordering::Relaxed);
            return ClockAnchor::new(
                host,
                raw,
                hw.playback_rate,
                hw.output_latency_sec,
                hw.user_offset_sec,
                false,
                hw.hardware_backed,
            );
        }
        hw
    }
}

impl Default for ClockAnchorSlot {
    fn default() -> Self {
        Self::new()
    }
}

/// Monotonic synthetic master clock fallback used when no hardware audio stream is active.
#[derive(Debug, Clone)]
pub struct SyntheticClock {
    anchor_host_ns: u64,
    anchor_raw_sec: f64,
    playback_rate: f64,
    user_offset_sec: f64,
    is_playing: bool,
}

impl SyntheticClock {
    pub fn new() -> Self {
        Self {
            anchor_host_ns: 0,
            anchor_raw_sec: 0.0,
            playback_rate: 1.0,
            user_offset_sec: 0.0,
            is_playing: false,
        }
    }

    #[inline]
    fn raw_at(&self, now_ns: u64) -> f64 {
        if !self.is_playing {
            return self.anchor_raw_sec;
        }
        let delta_ns = i128::from(now_ns) - i128::from(self.anchor_host_ns);
        self.anchor_raw_sec + (delta_ns as f64) * 1e-9 * self.playback_rate
    }

    pub fn play(&mut self, now_ns: u64) {
        if !self.is_playing {
            self.anchor_host_ns = now_ns;
            self.is_playing = true;
        }
    }

    pub fn pause(&mut self, now_ns: u64) {
        if self.is_playing {
            self.anchor_raw_sec = self.raw_at(now_ns);
            self.anchor_host_ns = now_ns;
            self.is_playing = false;
        }
    }

    pub fn seek(&mut self, raw_song_time_sec: f64, now_ns: u64) {
        self.anchor_raw_sec = raw_song_time_sec;
        self.anchor_host_ns = now_ns;
    }

    pub fn set_rate(&mut self, rate: f64, now_ns: u64) {
        let clamped = if rate.is_finite() {
            rate.clamp(0.25, 4.0)
        } else {
            1.0
        };
        if self.is_playing {
            self.anchor_raw_sec = self.raw_at(now_ns);
            self.anchor_host_ns = now_ns;
        }
        self.playback_rate = clamped;
    }

    pub fn set_user_offset_sec(&mut self, offset_sec: f64) {
        if offset_sec.is_finite() {
            self.user_offset_sec = offset_sec;
        }
    }

    pub fn snapshot_at(&self, now_ns: u64) -> ClockAnchor {
        ClockAnchor::new(
            now_ns,
            self.raw_at(now_ns),
            self.playback_rate,
            0.0,
            self.user_offset_sec,
            self.is_playing,
            false,
        )
    }
}

impl Default for SyntheticClock {
    fn default() -> Self {
        Self::new()
    }
}
