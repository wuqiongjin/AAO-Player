use aao_judge::{
    ActiveTouchTracker, TOUCH_QUEUE_CAPACITY, TouchEvent, TouchPhase, create_touch_channel,
};

#[test]
fn spsc_touch_queue_handles_high_rate_ten_finger_burst_without_drop() {
    let (mut tx, mut rx) = create_touch_channel();
    const { assert!(TOUCH_QUEUE_CAPACITY >= 1024); }

    // Simulate 10 simultaneous fingers generating 100 events each (1000 samples) in one burst.
    for step in 0..100u64 {
        for finger in 0..10u32 {
            let phase = if step == 0 {
                TouchPhase::Down
            } else {
                TouchPhase::Move
            };
            let ok = tx.push(TouchEvent {
                pointer_id: finger,
                phase,
                x_px: 100.0 + (finger as f32) * 180.0,
                y_px: 900.0,
                host_time_ns: 1_000_000 + step * 4_166_666,
                is_historical: step > 0 && step % 2 == 1,
            });
            assert!(ok, "queue dropped event at step={step} finger={finger}");
        }
    }

    let mut batch = Vec::with_capacity(1024);
    let drained = rx.drain_into(&mut batch);
    assert_eq!(drained, 1000);

    let mut tracker = ActiveTouchTracker::new();
    for ev in &batch {
        tracker.apply(*ev);
    }
    assert_eq!(tracker.active_count(), 10);
    assert_eq!(tracker.peak_simultaneous(), 10);
    assert_eq!(tracker.total_events(), 1000);
    assert_eq!(tracker.historical_events(), 500);

    for finger in 0..10u32 {
        tracker.apply(TouchEvent {
            pointer_id: finger,
            phase: TouchPhase::Up,
            x_px: 0.0,
            y_px: 0.0,
            host_time_ns: 9_999_999,
            is_historical: false,
        });
    }
    assert_eq!(tracker.active_count(), 0);
}
