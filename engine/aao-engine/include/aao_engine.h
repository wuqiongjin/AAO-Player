#ifndef AAO_ENGINE_H
#define AAO_ENGINE_H

#ifdef __cplusplus
extern "C" {
#endif

/**
 * Returns a static NUL-terminated UTF-8 string identifying the Rust engine version
 * (e.g. "aao-engine 0.1.0"). Callers must NOT free the returned pointer.
 */
const char *aao_engine_version(void);

#ifdef __cplusplus
}
#endif

#endif /* AAO_ENGINE_H */
