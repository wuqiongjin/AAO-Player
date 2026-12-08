//! Multi-touch event types, fixed-capacity lock-free SPSC ring buffer, and active pointer tracker.
//!
//! Coordinates are strictly in native view physical pixels (`surface_w x surface_h`), preserving raw
//! `(pointer_id, phase, x_px, y_px, host_time_ns)` so ticket 05 (`aao-judge`) consumes the exact
//! same stream without re-plumbing platform bridges.

use rtrb::{Consumer, Producer, RingBuffer};

/// Fixed SPSC queue capacity (>= 1024-2048 slots to absorb 6-10 finger 240Hz historical bursts).
pub const TOUCH_QUEUE_CAPACITY: usize = 2048;

/// Maximum simultaneous fingers tracked inline without heap allocation.
pub const MAX_ACTIVE_TOUCHES: usize = 32;

/// Native multi-touch phase (FFI-stable `u8` representation).
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TouchPhase {
    Down = 0,
    Move = 1,
    Up = 2,
    Cancel = 3,
}

impl TouchPhase {
    #[inline]
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Down),
            1 => Some(Self::Move),
            2 => Some(Self::Up),
            3 => Some(Self::Cancel),
            _ => None,
        }
    }
}

/// Raw multi-touch sample in view physical pixels with monotonic host timestamp.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TouchEvent {
    pub pointer_id: u32,
    pub phase: TouchPhase,
    pub x_px: f32,
    pub y_px: f32,
    /// Monotonic host clock nanoseconds (`CLOCK_MONOTONIC` on Android, `mach_absolute_time` on iOS).
    pub host_time_ns: u64,
    /// True when produced from Android `MotionEvent` historical points or iOS coalesced touches.
    pub is_historical: bool,
}

/// UI-thread producer end of the lock-free touch ring buffer.
pub struct TouchProducer {
    tx: Producer<TouchEvent>,
}

impl TouchProducer {
    /// Enqueues one touch event without blocking or allocating. Returns `false` if full.
    #[inline]
    pub fn push(&mut self, event: TouchEvent) -> bool {
        self.tx.push(event).is_ok()
    }

    #[inline]
    pub fn slots_available(&self) -> usize {
        self.tx.slots()
    }
}

/// 120Hz gameplay-thread consumer end of the lock-free touch ring buffer.
pub struct TouchConsumer {
    rx: Consumer<TouchEvent>,
}

impl TouchConsumer {
    /// Drains all currently queued touch events into `out` (reusing its allocation).
    pub fn drain_into(&mut self, out: &mut Vec<TouchEvent>) -> usize {
        out.clear();
        let mut count = 0usize;
        while let Ok(ev) = self.rx.pop() {
            out.push(ev);
            count += 1;
        }
        count
    }
}

/// Creates a lock-free SPSC touch channel with [`TOUCH_QUEUE_CAPACITY`] slots.
pub fn create_touch_channel() -> (TouchProducer, TouchConsumer) {
    let (tx, rx) = RingBuffer::new(TOUCH_QUEUE_CAPACITY);
    (TouchProducer { tx }, TouchConsumer { rx })
}

/// One currently pressed finger tracked by [`ActiveTouchTracker`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActiveTouch {
    pub pointer_id: u32,
    pub x_px: f32,
    pub y_px: f32,
    pub last_host_time_ns: u64,
}

/// Fixed-size inline active touch table (zero heap allocation on the 120Hz hot path).
#[derive(Debug, Clone)]
pub struct ActiveTouchTracker {
    slots: [Option<ActiveTouch>; MAX_ACTIVE_TOUCHES],
    active_count: usize,
    total_events: u64,
    historical_events: u64,
    peak_simultaneous: usize,
}

impl Default for ActiveTouchTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl ActiveTouchTracker {
    pub const fn new() -> Self {
        Self {
            slots: [None; MAX_ACTIVE_TOUCHES],
            active_count: 0,
            total_events: 0,
            historical_events: 0,
            peak_simultaneous: 0,
        }
    }

    /// Clears all active pointers (e.g., when surface detaches or app goes to background).
    pub fn clear(&mut self) {
        self.slots = [None; MAX_ACTIVE_TOUCHES];
        self.active_count = 0;
    }

    /// Applies one raw touch event to the active table.
    pub fn apply(&mut self, event: TouchEvent) {
        self.total_events = self.total_events.saturating_add(1);
        if event.is_historical {
            self.historical_events = self.historical_events.saturating_add(1);
        }

        match event.phase {
            TouchPhase::Down | TouchPhase::Move => {
                if let Some(existing) = self
                    .slots
                    .iter_mut()
                    .find_map(|s| s.as_mut().filter(|t| t.pointer_id == event.pointer_id))
                {
                    existing.x_px = event.x_px;
                    existing.y_px = event.y_px;
                    existing.last_host_time_ns = event.host_time_ns;
                } else if let Some(empty) = self.slots.iter_mut().find(|s| s.is_none()) {
                    *empty = Some(ActiveTouch {
                        pointer_id: event.pointer_id,
                        x_px: event.x_px,
                        y_px: event.y_px,
                        last_host_time_ns: event.host_time_ns,
                    });
                    self.active_count += 1;
                    if self.active_count > self.peak_simultaneous {
                        self.peak_simultaneous = self.active_count;
                    }
                }
            }
            TouchPhase::Up | TouchPhase::Cancel => {
                for slot in &mut self.slots {
                    if let Some(t) = slot
                        && t.pointer_id == event.pointer_id
                    {
                        *slot = None;
                        self.active_count = self.active_count.saturating_sub(1);
                        break;
                    }
                }
            }
        }
    }

    #[inline]
    pub fn active_count(&self) -> usize {
        self.active_count
    }

    #[inline]
    pub fn total_events(&self) -> u64 {
        self.total_events
    }

    #[inline]
    pub fn historical_events(&self) -> u64 {
        self.historical_events
    }

    #[inline]
    pub fn peak_simultaneous(&self) -> usize {
        self.peak_simultaneous
    }

    pub fn active_touches(&self) -> impl Iterator<Item = ActiveTouch> + '_ {
        self.slots.iter().filter_map(|s| *s)
    }
}
