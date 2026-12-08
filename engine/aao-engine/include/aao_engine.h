#ifndef AAO_ENGINE_H
#define AAO_ENGINE_H

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/**
 * Returns a static NUL-terminated UTF-8 string identifying the Rust engine version
 * (e.g. "aao-engine 0.1.0"). Callers must NOT free the returned pointer.
 */
const char *aao_engine_version(void);

int32_t aao_audio_start(void);
int32_t aao_audio_stop(void);
int32_t aao_audio_trigger_key_sound(uint8_t id, float gain);
int32_t aao_audio_set_slide_hold_loop(bool active);
int32_t aao_audio_set_metronome(bool enabled, double bpm, uint8_t beats_per_bar);
int32_t aao_audio_set_key_sound_enabled(bool enabled);
int32_t aao_audio_set_user_offset_ms(double offset_ms);

int32_t aao_audio_load_key_sound(uint8_t id, const char *path);
int32_t aao_audio_load_slide_hold_loop(const char *path);
double aao_audio_load_bgm(const char *path);

int32_t aao_audio_play(void);
int32_t aao_audio_pause(void);
int32_t aao_audio_seek(double song_time_sec, double bgm_gate_sec);
int32_t aao_audio_set_rate(double rate);
int32_t aao_audio_set_bgm_volume(float volume);
int32_t aao_audio_set_se_volume(float volume);
int32_t aao_audio_unload_bgm(void);

char *aao_audio_status_json(void);
void aao_string_free(char *ptr);

void aao_audio_ios_session_updated(
    uint32_t sample_rate,
    double io_buffer_sec,
    double output_latency_sec
);
void aao_audio_ios_interruption(bool began, bool should_resume);
void aao_audio_ios_route_change(
    uint32_t sample_rate,
    double io_buffer_sec,
    double output_latency_sec
);

/* ---- Ticket 04: 120Hz wgpu gameplay renderer & multi-touch FFI ---- */

/**
 * Discrete lifecycle event callback fired from the gameplay thread (never per-frame).
 * event_code: 0 = Ready, 1 = Paused, 2 = Finished, 3 = Failed, 4 = Error.
 */
typedef void (*AaoLifecycleCallback)(
    uint8_t event_code,
    const char *detail_utf8,
    void *user_data
);

int32_t aao_render_session_start(AaoLifecycleCallback callback, void *user_data);
int32_t aao_render_session_stop(void);
int32_t aao_render_load_packs_json(const char *packs_json);
int32_t aao_render_load_chart_file(const char *chart_path, uint8_t rule_profile);
int32_t aao_render_clear_chart(void);
int32_t aao_render_update_config_json(const char *config_json);
int32_t aao_render_set_safe_insets(float left, float top, float right, float bottom);

/** Lightweight VSync signaler called by CADisplayLink / Choreographer (never renders on UI thread). */
void aao_render_notify_vsync(void);

/** Non-blocking physical-pixel touch push into the fixed-capacity SPSC ring buffer. */
bool aao_render_push_touch(
    uint32_t pointer_id,
    uint8_t phase,
    float x_px,
    float y_px,
    uint64_t host_time_ns,
    bool is_historical
);

/** Synchronous surface attach/resize/detach handshakes (iOS CAMetalLayer). */
int32_t aao_render_attach_metal_layer(void *ca_metal_layer, uint32_t width, uint32_t height);
int32_t aao_render_resize_surface(uint32_t width, uint32_t height);
int32_t aao_render_detach_surface(void);

#ifdef __cplusplus
}
#endif

#endif /* AAO_ENGINE_H */
