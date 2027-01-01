#ifndef HEXU_PLUGIN_WASM_H
#define HEXU_PLUGIN_WASM_H

#include <stdint.h>

#define HEXU_MESSAGE_BYTES 16384u

// Core wasm32, no imports. Export memory and these two functions.
// The host writes UTF-8 JSON between calls, without a trailing NUL.
__attribute__((export_name("hexu_input_v1")))
uint8_t *hexu_input_v1(void);

// The returned bytes remain valid until the next evaluation.
__attribute__((export_name("hexu_eval_v1")))
uint64_t hexu_eval_v1(uint32_t length);

static inline uint64_t hexu_reply(const void *bytes, uint32_t length) {
    return ((uint64_t)(uintptr_t)bytes << 32) | length;
}

#endif
