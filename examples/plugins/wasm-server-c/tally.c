#include "hexu_server_wasm.h"

#define SPAN(literal) (literal), (sizeof(literal) - 1u)
#define REPLY(literal) hexu_response(SPAN(literal))

static uint8_t input[HEXU_MESSAGE];
static uint8_t output[96];
static const char manifest[] =
    "{\"output\":{\"methods\":[\"tally.add\",\"tally.read\"],\"tools\":["
    "{\"name\":\"c_tally_add\",\"method\":\"tally.add\",\"description\":\"Increase the tally.\","
    "\"inputSchema\":{\"type\":\"object\",\"properties\":{\"by\":{\"type\":\"integer\","
    "\"minimum\":1,\"maximum\":1000000}},\"required\":[\"by\"],\"additionalProperties\":false}},"
    "{\"name\":\"c_tally_read\",\"method\":\"tally.read\",\"description\":\"Read the tally.\","
    "\"inputSchema\":{\"type\":\"object\",\"properties\":{},\"additionalProperties\":false}}]}}";

uint8_t *hexu_input_v1(void) { return input; }

static int matches(uint32_t len, const char *text, uint32_t size) {
    if (len != size) return 0;
    for (uint32_t i = 0; i < size; ++i)
        if (input[i] != (uint8_t)text[i]) return 0;
    return 1;
}

static int parse(const uint8_t *s, uint32_t len, uint32_t *out) {
    if (!len || (len > 1 && s[0] == '0')) return 0;
    uint32_t n = 0;
    for (uint32_t i = 0; i < len; ++i) {
        uint32_t digit = s[i] - '0';
        if (digit > 9 || n > (UINT32_MAX - digit) / 10) return 0;
        n = n * 10 + digit;
    }
    *out = n;
    return 1;
}

/* Two decimal integers take at most 40 bytes plus the fixed envelope. */
static uint32_t digits(uint8_t *dest, uint64_t n) {
    uint8_t reversed[20];
    uint32_t len = 0;
    do {
        reversed[len++] = '0' + n % 10;
        n /= 10;
    } while (n);
    for (uint32_t i = 0; i < len; ++i) dest[i] = reversed[len - i - 1];
    return len;
}

static uint32_t append(uint32_t pos, const char *text, uint32_t len) {
    for (uint32_t i = 0; i < len; ++i) output[pos++] = text[i];
    return pos;
}

uint64_t hexu_eval_v1(uint32_t len) {
    if (len > HEXU_MESSAGE) return REPLY("{\"error\":\"Request too large\"}");
    if (matches(len, SPAN("{\"method\":\"hexu.manifest\"}"))) return REPLY(manifest);

    /* v1 writes compact JSON in method/input order. Only add takes a field. */
    uint32_t by = 0;
    if (!matches(len, SPAN("{\"method\":\"tally.read\",\"input\":{}}"))) {
        static const char prefix[] = "{\"method\":\"tally.add\",\"input\":{\"by\":";
        const uint32_t start = sizeof(prefix) - 1;
        if (len <= start + 2 || !matches(start, SPAN(prefix)) ||
            input[len - 2] != '}' || input[len - 1] != '}' ||
            !parse(input + start, len - start - 2, &by) || !by || by > 1000000)
            return REPLY("{\"error\":\"Invalid tally request\"}");
    }

    uint8_t saved[10];
    uint32_t count = 0;
    int32_t size = hexu_host_kv_get(SPAN("tally"), saved, sizeof(saved));
    if ((size != -1 && (size < 1 || size > 10 || !parse(saved, size, &count))) ||
        count > UINT32_MAX - by)
        return REPLY("{\"error\":\"Invalid or overflowing tally\"}");

    uint32_t pos = append(0, SPAN("{\"output\":{\"count\":"));
    uint32_t written = digits(output + pos, (uint64_t)count + by);
    if (by) {
        if (hexu_host_kv_set(SPAN("tally"), output + pos, written) != 0)
            return REPLY("{\"error\":\"Cannot save tally\"}");
        hexu_host_log(1, SPAN("Tally updated"));
    }
    pos = append(pos + written, SPAN(",\"nowMs\":"));
    pos += digits(output + pos, hexu_host_now_ms());
    return hexu_response(output, append(pos, SPAN("}}")));
}

void hexu_server_shutdown(void) { hexu_host_log(1, SPAN("Tally stopped")); }
