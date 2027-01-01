#ifndef HEXU_SERVER_WASM_H
#define HEXU_SERVER_WASM_H

#include <stdint.h>

/* Core wasm32 v1. All strings are UTF-8 byte spans without a terminator.
 * The guest owns both buffers. The host writes at most HEXU_MESSAGE bytes
 * between calls and consumes the response before the next evaluation. */
#define HEXU_MESSAGE 16384u
#define HEXU_EXPORT(name) __attribute__((export_name(#name)))
#define HEXU_IMPORT(name) __attribute__((import_module("env"), import_name(#name)))

HEXU_EXPORT(hexu_input_v1) uint8_t *hexu_input_v1(void);
HEXU_EXPORT(hexu_eval_v1) uint64_t hexu_eval_v1(uint32_t len);
/* Optional. Omit the definition to skip shutdown notification. */
HEXU_EXPORT(hexu_server_shutdown) void hexu_server_shutdown(void);

static inline uint64_t hexu_response(const void *data, uint32_t len) {
    return ((uint64_t)(uintptr_t)data << 32) | len;
}

/* Only referenced imports are linked. Levels 0..3 mean debug, info, warn, error. */
HEXU_IMPORT(hexu_host_log) void hexu_host_log(int32_t level, const void *text, uint32_t len);
HEXU_IMPORT(hexu_host_now_ms) uint64_t hexu_host_now_ms(void);
/* Keys are scoped to the installation. Get returns bytes copied, -1 if missing
 * or -2 if capacity is too small. Set returns zero and commits on success. */
HEXU_IMPORT(hexu_host_kv_get) int32_t hexu_host_kv_get(
    const void *key, uint32_t len, void *out, uint32_t cap);
HEXU_IMPORT(hexu_host_kv_set) int32_t hexu_host_kv_set(
    const void *key, uint32_t len, const void *value, uint32_t size);

#endif
