//! Judgement state machine, lane-zone occupancy slides, and multi-touch input processing.
//!
//! Ticket 04 defines the shared physical-pixel [`TouchEvent`] and lock-free SPSC queue;
//! full judgement state machine implementation is tracked by ticket 05.

pub mod touch;

pub use touch::{
    ActiveTouch, ActiveTouchTracker, MAX_ACTIVE_TOUCHES, TOUCH_QUEUE_CAPACITY, TouchConsumer,
    TouchEvent, TouchPhase, TouchProducer, create_touch_channel,
};

pub const CRATE_NAME: &str = "aao-judge";
