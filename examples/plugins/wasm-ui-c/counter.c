#include "hexu_plugin_wasm.h"

static uint8_t input[HEXU_MESSAGE_BYTES];
static char output[512];
static uint32_t count;
static uint32_t used;

uint8_t *hexu_input_v1(void) {
    return input;
}

static void append(const char *text) {
    while (*text) {
        if (used == sizeof output) __builtin_trap();
        output[used++] = *text++;
    }
}

static void number(uint32_t n) {
    char digits[11] = {0};
    unsigned i = 10;
    do {
        digits[--i] = (char)('0' + n % 10);
        n /= 10;
    } while (n);
    append(digits + i);
}

// Match the preview's compact press event exactly, including its generation.
static int pressed(uint32_t length) {
    used = 0;
    append("{\"event\":{\"kind\":\"press\",\"id\":\"increment\",\"gen\":");
    number(count);
    append("}}");
    if (length != used) return 0;
    for (uint32_t i = 0; i < used; i++) {
        if (input[i] != (uint8_t)output[i]) return 0;
    }
    return 1;
}

uint64_t hexu_eval_v1(uint32_t length) {
    if (length > HEXU_MESSAGE_BYTES) return 0;
    if (length > 2 && pressed(length) && count < UINT32_MAX) count++;
    used = 0;
    append("{\"gen\":");
    number(count);
    append(",\"screens\":[{\"id\":\"counter\",\"title\":\"Counter\","
           "\"tree\":{\"kind\":\"vstack\",\"children\":[{\"kind\":\"text\",\"text\":\"Count: ");
    number(count);
    append("\"},{\"kind\":\"button\",\"actionId\":\"increment\",\"label\":\"Add one\",\"disabled\":");
    append(count == UINT32_MAX ? "true" : "false");
    append("}]}}]}");
    return hexu_reply(output, used);
}
