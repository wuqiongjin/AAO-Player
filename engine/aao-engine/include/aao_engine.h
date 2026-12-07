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

/**
 * Loads one real key-sound sample from a local filesystem path (never Base64).
 * `path == NULL` or `""` clears the slot so future triggers stay silent.
 * Returns 0 on success, -1 on decode failure, -2 for an invalid slot id.
 */
int32_t aao_audio_load_key_sound(uint8_t id, const char *path);

/** Loads the optional slide-hold loop sample; NULL / "" keeps the channel silent. */
int32_t aao_audio_load_slide_hold_loop(const char *path);

/**
 * Loads a real BGM file from a local filesystem path and returns its duration in seconds,
 * or a negative value on failure. Never pass audio bytes through the JS bridge.
 */
double aao_audio_load_bgm(const char *path);

int32_t aao_audio_play(void);
int32_t aao_audio_pause(void);
/**
 * Seeks the audio clock/BGM. `bgm_gate_sec > 0` keeps BGM silent until that song time
 * (practice-mode leading silence); pass `0` for an immediate seek.
 */
int32_t aao_audio_seek(double song_time_sec, double bgm_gate_sec);
int32_t aao_audio_set_rate(double rate);
int32_t aao_audio_set_bgm_volume(float volume);
int32_t aao_audio_set_se_volume(float volume);
int32_t aao_audio_unload_bgm(void);

/**
 * Returns a heap-allocated NUL-terminated UTF-8 JSON snapshot of the audio engine
 * status and ClockAnchor. Callers MUST free the returned pointer with `aao_string_free`.
 */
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

#ifdef __cplusplus
}
#endif

#endif /* AAO_ENGINE_H */
