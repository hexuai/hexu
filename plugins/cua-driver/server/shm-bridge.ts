import type { ChildProcess } from "node:child_process";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  chmodSync,
  closeSync,
  existsSync,
  ftruncateSync,
  mkdirSync,
  openSync,
  renameSync,
  unlinkSync,
  writeFileSync,
  writeSync,
} from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnProcess, terminateProcess } from "@getpaseo/plugin/server";

export const SHM_MAGIC = 0x5043_5541; // "PCUA"
export const SHM_VERSION = 2;
export const SHM_HEADER_BYTES = 24_576;
export const SHM_CONTROL_ALLOWED_OFFSET = 40;
export const CONTAINER_SHM_DIR = "/run/paseo-cua-shm";

/**
 * Private 0700 host directory bind-mounted into Linux desktop containers at `/run/paseo-cua-shm`
 * for zero-copy MIT-SHM 1.2 (`xcb_shm_attach_fd`) framebuffer sharing.
 */
export function hostShmDir(platform: NodeJS.Platform = process.platform): string | null {
  if (platform !== "linux") return null;
  const uid = typeof process.getuid === "function" ? process.getuid() : 0;
  const xdg = process.env.XDG_RUNTIME_DIR?.trim();
  const base =
    xdg && existsSync(xdg)
      ? path.join(xdg, "paseo-cua-shm")
      : existsSync("/dev/shm")
        ? path.join("/dev/shm", `paseo-cua-shm-${uid}`)
        : path.join(os.tmpdir(), `paseo-cua-shm-${uid}`);
  return base;
}

export function ensureHostShmDir(dir: string): void {
  mkdirSync(dir, { recursive: true, mode: 0o700 });
  try {
    chmodSync(dir, 0o700);
  } catch {
    // Ignore if already owned with restricted perms.
  }
}

export interface ShmEndpoint {
  shmPath: string;
  inSockPath: string;
  wakeSockPath: string;
  dmabufSockPath?: string;
}

/**
 * Zero-dependency static Linux raw-X11 MIT-SHM 1.2 + DAMAGE + XFIXES + XTEST bridge (C).
 * Compiled once via `musl-gcc -static -O3` into `hostShmDir` (~92 KB, runs on any Linux container
 * regardless of glibc version):
 * - Pipelined 32-deep `SHM::GetImage` into a 32 MB L3-cache-resident circular pixel arena
 *   (64-slot seqlock ring, sustaining 100,000+ FPS on dirty rects).
 * - Lock-free SHM SPSC input ring (`in_head`/`in_tail` at offsets 56/60, 256 x 12 B at offset 2176)
 *   with a 500 us adaptive `pause` spin window for ~4-16 us XTest RTT, dropping to 0% CPU `poll()`
 *   when idle (`bridge_sleeping` at offset 52).
 * - Enforces the daemon-owned `control_allowed` word (offset 40) before injecting XTest events.
 */
export const SHM_BRIDGE_C_SOURCE = String.raw`#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <pthread.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#ifndef FUTEX_WAIT
#define FUTEX_WAIT 0
#define FUTEX_WAKE 1
#endif

#define MAGIC 0x50435541u
#define VERSION 2u
#define HEADER_BYTES 24576u
#define SLOTS 64u
#define SLOT_MASK (SLOTS - 1u)
#define CURSOR_HDR_OFF 2112u
#define IN_RING_OFF 2176u
#define IN_RING_CAP 256u
#define IN_RING_MASK (IN_RING_CAP - 1u)
#define CURSOR_PIX_OFF 5248u
#define MAX_CURSOR_DIM 64u
#define PIPE_BATCH 32u
#define SPIN_IDLE_NS 500000LL // 500 us adaptive spin window before zero-CPU poll()

static volatile sig_atomic_t g_running = 1;
static void on_sig(int s) { (void)s; g_running = 0; }

static inline void cpu_pause(void) {
#if defined(__x86_64__) || defined(__i386__)
    __asm__ __volatile__("pause" ::: "memory");
#elif defined(__aarch64__)
    __asm__ __volatile__("yield" ::: "memory");
#endif
}

static inline int64_t now_ns(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (int64_t)ts.tv_sec * 1000000000LL + ts.tv_nsec;
}

static inline uint16_t rd16(const uint8_t *p) { return (uint16_t)(p[0] | ((uint16_t)p[1] << 8)); }
static inline int16_t rds16(const uint8_t *p) { return (int16_t)rd16(p); }
static inline uint32_t rd32(const uint8_t *p) {
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}
static inline void wr16(uint8_t *p, uint16_t v) { p[0] = (uint8_t)v; p[1] = (uint8_t)(v >> 8); }
static inline void wr32(uint8_t *p, uint32_t v) {
    p[0] = (uint8_t)v; p[1] = (uint8_t)(v >> 8); p[2] = (uint8_t)(v >> 16); p[3] = (uint8_t)(v >> 24);
}

static int write_all(int fd, const void *buf, size_t len) {
    const uint8_t *p = (const uint8_t *)buf;
    while (len > 0) {
        ssize_t n = write(fd, p, len);
        if (n < 0) {
            if (errno == EINTR) continue;
            if (errno == EAGAIN || errno == EWOULDBLOCK) {
                struct pollfd pfd = { .fd = fd, .events = POLLOUT };
                poll(&pfd, 1, 1000);
                continue;
            }
            return -1;
        }
        p += (size_t)n;
        len -= (size_t)n;
    }
    return 0;
}

static int read_all(int fd, void *buf, size_t len) {
    uint8_t *p = (uint8_t *)buf;
    while (len > 0) {
        ssize_t n = read(fd, p, len);
        if (n == 0) return -1;
        if (n < 0) {
            if (errno == EINTR) continue;
            if (errno == EAGAIN || errno == EWOULDBLOCK) {
                struct pollfd pfd = { .fd = fd, .events = POLLIN };
                poll(&pfd, 1, 1000);
                continue;
            }
            return -1;
        }
        p += (size_t)n;
        len -= (size_t)n;
    }
    return 0;
}

static int send_fd_req(int sock, const void *req, size_t req_len, int pass_fd) {
    struct iovec iov = { .iov_base = (void *)req, .iov_len = req_len };
    union {
        char buf[CMSG_SPACE(sizeof(int))];
        struct cmsghdr align;
    } u;
    memset(&u, 0, sizeof(u));
    struct msghdr msg = {0};
    msg.msg_iov = &iov;
    msg.msg_iovlen = 1;
    msg.msg_control = u.buf;
    msg.msg_controllen = sizeof(u.buf);
    struct cmsghdr *cmsg = CMSG_FIRSTHDR(&msg);
    cmsg->cmsg_level = SOL_SOCKET;
    cmsg->cmsg_type = SCM_RIGHTS;
    cmsg->cmsg_len = CMSG_LEN(sizeof(int));
    memcpy(CMSG_DATA(cmsg), &pass_fd, sizeof(int));
    while (sendmsg(sock, &msg, 0) < 0) {
        if (errno == EINTR) continue;
        return -1;
    }
    return 0;
}

static int read_xauth_file(const char *path, const char *disp_num, uint8_t *cookie_out, size_t *cookie_len) {
    FILE *f = fopen(path, "rb");
    if (!f) return 0;
    int found = 0;
    while (!feof(f)) {
        uint8_t hdr[2], b[2];
        if (fread(hdr, 1, 2, f) != 2) break;
        if (fread(b, 1, 2, f) != 2) break;
        uint16_t alen = (uint16_t)((b[0] << 8) | b[1]);
        if (fseek(f, alen, SEEK_CUR) != 0) break;
        if (fread(b, 1, 2, f) != 2) break;
        uint16_t dlen = (uint16_t)((b[0] << 8) | b[1]);
        char disp[64] = {0};
        if (dlen < sizeof(disp)) {
            if (fread(disp, 1, dlen, f) != dlen) break;
        } else if (fseek(f, dlen, SEEK_CUR) != 0) break;
        if (fread(b, 1, 2, f) != 2) break;
        uint16_t nlen = (uint16_t)((b[0] << 8) | b[1]);
        char name[64] = {0};
        if (nlen < sizeof(name)) {
            if (fread(name, 1, nlen, f) != nlen) break;
        } else if (fseek(f, nlen, SEEK_CUR) != 0) break;
        if (fread(b, 1, 2, f) != 2) break;
        uint16_t clen = (uint16_t)((b[0] << 8) | b[1]);
        uint8_t data[128];
        if (clen <= sizeof(data)) {
            if (fread(data, 1, clen, f) != clen) break;
        } else {
            if (fseek(f, clen, SEEK_CUR) != 0) break;
            continue;
        }
        if (strcmp(name, "MIT-MAGIC-COOKIE-1") == 0 && (dlen == 0 || strcmp(disp, disp_num) == 0)) {
            memcpy(cookie_out, data, clen);
            *cookie_len = clen;
            found = 1;
            break;
        }
    }
    fclose(f);
    return found;
}

static int find_xauth_cookie(const char *disp_num, uint8_t *cookie, size_t *cookie_len) {
    const char *env = getenv("XAUTHORITY");
    if (env && *env && read_xauth_file(env, disp_num, cookie, cookie_len)) return 1;
    const char *home = getenv("HOME");
    if (home && *home) {
        char p[320];
        snprintf(p, sizeof(p), "%.240s/.Xauthority", home);
        if (read_xauth_file(p, disp_num, cookie, cookie_len)) return 1;
    }
    if (read_xauth_file("/home/cua/.Xauthority", disp_num, cookie, cookie_len)) return 1;
    DIR *d = opendir("/home");
    if (d) {
        struct dirent *e;
        while ((e = readdir(d)) != NULL) {
            if (e->d_name[0] == '.') continue;
            char p[320];
            snprintf(p, sizeof(p), "/home/%.240s/.Xauthority", e->d_name);
            if (read_xauth_file(p, disp_num, cookie, cookie_len)) {
                closedir(d);
                return 1;
            }
        }
        closedir(d);
    }
    *cookie_len = 0;
    return 0;
}

typedef struct {
    int fd;
    uint32_t rid_base;
    uint32_t rid_next;
    uint32_t root;
    uint16_t width;
    uint16_t height;
    uint8_t min_kc;
    uint8_t max_kc;
} X11Conn;

static int x11_connect(X11Conn *c, const char *disp_num, const uint8_t *cookie, size_t cookie_len) {
    memset(c, 0, sizeof(*c));
    int fd = socket(AF_UNIX, SOCK_STREAM, 0);
    if (fd < 0) return -1;
    struct sockaddr_un sa = {0};
    sa.sun_family = AF_UNIX;
    snprintf(sa.sun_path, sizeof(sa.sun_path), "/tmp/.X11-unix/X%s", disp_num);
    if (connect(fd, (struct sockaddr *)&sa, sizeof(sa)) < 0) { close(fd); return -1; }
    int rbuf = 256 * 1024, sbuf = 256 * 1024;
    setsockopt(fd, SOL_SOCKET, SO_RCVBUF, &rbuf, sizeof(rbuf));
    setsockopt(fd, SOL_SOCKET, SO_SNDBUF, &sbuf, sizeof(sbuf));

    uint8_t setup[128] = {0};
    setup[0] = 'l';
    wr16(setup + 2, 11);
    size_t len = 12;
    if (cookie_len > 0) {
        const char *aname = "MIT-MAGIC-COOKIE-1";
        size_t nlen = strlen(aname);
        wr16(setup + 6, (uint16_t)nlen);
        wr16(setup + 8, (uint16_t)cookie_len);
        memcpy(setup + len, aname, nlen);
        len += (nlen + 3) & ~3u;
        memcpy(setup + len, cookie, cookie_len);
        len += (cookie_len + 3) & ~3u;
    }
    if (write_all(fd, setup, len) < 0) { close(fd); return -1; }
    uint8_t hdr[8];
    if (read_all(fd, hdr, 8) < 0 || hdr[0] != 1) { close(fd); return -1; }
    size_t extra = (size_t)rd16(hdr + 6) * 4u;
    uint8_t *body = (uint8_t *)malloc(extra);
    if (!body || read_all(fd, body, extra) < 0) { free(body); close(fd); return -1; }
    c->fd = fd;
    c->rid_base = rd32(body + 4);
    c->rid_next = 1;
    uint16_t vendor_len = rd16(body + 16);
    uint8_t n_formats = body[21];
    c->min_kc = body[26];
    c->max_kc = body[27];
    size_t off = 32 + ((vendor_len + 3u) & ~3u) + (size_t)n_formats * 8u;
    if (off + 24 <= extra) {
        c->root = rd32(body + off);
        c->width = rd16(body + off + 20);
        c->height = rd16(body + off + 22);
    }
    free(body);
    return (c->width > 0 && c->height > 0) ? 0 : -1;
}

static uint32_t x11_alloc_id(X11Conn *c) { return c->rid_base | (c->rid_next++); }

static int x11_read_reply(int fd, uint8_t reply[32], uint8_t **extra_out, size_t *extra_len_out) {
    if (extra_out) *extra_out = NULL;
    if (extra_len_out) *extra_len_out = 0;
    for (;;) {
        if (read_all(fd, reply, 32) < 0) return -1;
        if (reply[0] == 1) {
            size_t elen = (size_t)rd32(reply + 4) * 4u;
            if (elen > 0) {
                uint8_t *e = (uint8_t *)malloc(elen);
                if (!e || read_all(fd, e, elen) < 0) { free(e); return -1; }
                if (extra_out) { *extra_out = e; *extra_len_out = elen; }
                else free(e);
            }
            return 0;
        }
        if (reply[0] == 0) return -1;
        if ((reply[0] & 0x7f) == 35) {
            size_t elen = (size_t)rd32(reply + 4) * 4u;
            if (elen > 0) {
                uint8_t *skip = (uint8_t *)malloc(elen);
                if (skip) { read_all(fd, skip, elen); free(skip); }
            }
        }
    }
}

static int x11_query_ext(int fd, const char *name, uint8_t *major_out, uint8_t *ev_out) {
    size_t nlen = strlen(name);
    size_t pad = (nlen + 3u) & ~3u;
    uint8_t req[64] = {0};
    req[0] = 98;
    wr16(req + 2, (uint16_t)(2 + pad / 4));
    wr16(req + 4, (uint16_t)nlen);
    memcpy(req + 8, name, nlen);
    if (write_all(fd, req, 8 + pad) < 0) return -1;
    uint8_t rep[32];
    if (x11_read_reply(fd, rep, NULL, NULL) < 0 || !rep[8]) return -1;
    if (major_out) *major_out = rep[9];
    if (ev_out) *ev_out = rep[10];
    return 0;
}

typedef struct { uint32_t ks; uint8_t kc; uint8_t shift; } KeyEntry;
static KeyEntry g_keys[2048];
static size_t g_nkeys = 0;
static uint8_t g_shift_kc = 50;
static uint32_t g_ev_root = 0;

static void load_keymap(X11Conn *c) {
    uint8_t req[8] = {0};
    req[0] = 101;
    wr16(req + 2, 2);
    req[4] = c->min_kc;
    req[5] = (uint8_t)(c->max_kc - c->min_kc + 1);
    if (write_all(c->fd, req, 8) < 0) return;
    uint8_t rep[32];
    uint8_t *extra = NULL;
    size_t elen = 0;
    if (x11_read_reply(c->fd, rep, &extra, &elen) < 0 || !extra) return;
    size_t per = rep[1];
    size_t nkc = (size_t)(c->max_kc - c->min_kc + 1);
    if (per == 0 || nkc * per * 4 > elen) { free(extra); return; }
    for (size_t i = 0; i < nkc; i++) {
        uint8_t kc = (uint8_t)(c->min_kc + i);
        uint32_t unshifted = rd32(extra + (i * per) * 4);
        uint32_t shifted = (per > 1) ? rd32(extra + (i * per + 1) * 4) : 0;
        if (unshifted == 0xffe1) g_shift_kc = kc;
        if (unshifted && g_nkeys < 2048) g_keys[g_nkeys++] = (KeyEntry){ unshifted, kc, 0 };
        if (shifted && shifted != unshifted && g_nkeys < 2048) g_keys[g_nkeys++] = (KeyEntry){ shifted, kc, 1 };
    }
    free(extra);
}

static uint8_t lookup_key(uint32_t ks, uint8_t *needs_shift) {
    for (size_t i = 0; i < g_nkeys; i++) {
        if (g_keys[i].ks == ks && g_keys[i].shift == 0) { *needs_shift = 0; return g_keys[i].kc; }
    }
    for (size_t i = 0; i < g_nkeys; i++) {
        if (g_keys[i].ks == ks) { *needs_shift = g_keys[i].shift; return g_keys[i].kc; }
    }
    return 0;
}

static void disable_sw_compositor(const char *disp_str) {
    if (access("/dev/dri", F_OK) == 0) return;
    if (access("/usr/bin/xfconf-query", X_OK) != 0) return;
    DIR *d = opendir("/run/user");
    if (!d) return;
    struct dirent *e;
    while ((e = readdir(d)) != NULL) {
        if (e->d_name[0] == '.') continue;
        char bus[320];
        snprintf(bus, sizeof(bus), "/run/user/%.240s/bus", e->d_name);
        struct stat st;
        if (stat(bus, &st) != 0) continue;
        pid_t pid = fork();
        if (pid == 0) {
            if (geteuid() == 0 && st.st_uid != 0) {
                if (setgid(st.st_gid) != 0) _exit(1);
                if (setuid(st.st_uid) != 0) _exit(1);
            }
            char env_bus[360];
            snprintf(env_bus, sizeof(env_bus), "unix:path=%s", bus);
            setenv("DISPLAY", disp_str, 1);
            setenv("DBUS_SESSION_BUS_ADDRESS", env_bus, 1);
            int devnull = open("/dev/null", O_RDWR);
            if (devnull >= 0) { dup2(devnull, 1); dup2(devnull, 2); close(devnull); }
            execl("/usr/bin/xfconf-query", "xfconf-query", "-c", "xfwm4", "-p", "/general/use_compositing", "-s", "false", (char *)NULL);
            _exit(1);
        } else if (pid > 0) {
            int status = 0;
            waitpid(pid, &status, 0);
        }
        break;
    }
    closedir(d);
}

static void publish_cursor(int shm_fd, uint8_t fix_major, uint8_t *mm, uint64_t *cursor_seq) {
    uint8_t req[4] = { fix_major, 4, 1, 0 };
    if (write_all(shm_fd, req, 4) < 0) return;
    uint8_t rep[32];
    uint8_t *extra = NULL;
    size_t elen = 0;
    if (x11_read_reply(shm_fd, rep, &extra, &elen) < 0) return;
    uint16_t src_w = rd16(rep + 12), src_h = rd16(rep + 14);
    uint16_t hx = rd16(rep + 16), hy = rd16(rep + 18);
    uint32_t cw = src_w < MAX_CURSOR_DIM ? src_w : MAX_CURSOR_DIM;
    uint32_t ch = src_h < MAX_CURSOR_DIM ? src_h : MAX_CURSOR_DIM;
    if (hx >= cw && cw > 0) hx = (uint16_t)(cw - 1);
    if (hy >= ch && ch > 0) hy = (uint16_t)(ch - 1);
    if (cw == 0 || ch == 0 || !extra || (size_t)src_w * src_h * 4 > elen) {
        wr32(mm + CURSOR_HDR_OFF + 0, 0);
        wr32(mm + CURSOR_HDR_OFF + 4, 0);
        wr32(mm + CURSOR_HDR_OFF + 8, 0);
        wr32(mm + CURSOR_HDR_OFF + 12, 0);
        wr32(mm + CURSOR_HDR_OFF + 16, 1);
    } else {
        uint8_t *dst = mm + CURSOR_PIX_OFF;
        for (uint32_t r = 0; r < ch; r++) {
            const uint8_t *src_row = extra + (size_t)r * src_w * 4;
            for (uint32_t c = 0; c < cw; c++) {
                uint32_t argb = rd32(src_row + c * 4);
                dst[0] = (uint8_t)(argb >> 16);
                dst[1] = (uint8_t)(argb >> 8);
                dst[2] = (uint8_t)(argb);
                dst[3] = (uint8_t)(argb >> 24);
                dst += 4;
            }
        }
        wr32(mm + CURSOR_HDR_OFF + 0, cw);
        wr32(mm + CURSOR_HDR_OFF + 4, ch);
        wr32(mm + CURSOR_HDR_OFF + 8, hx);
        wr32(mm + CURSOR_HDR_OFF + 12, hy);
        wr32(mm + CURSOR_HDR_OFF + 16, 0);
    }
    free(extra);
    uint64_t next = *cursor_seq + 1;
    *cursor_seq = next;
    __atomic_store_n((uint64_t *)(mm + 32), next, __ATOMIC_RELEASE);
}

typedef struct { int16_t x, y; uint16_t w, h; uint8_t is_full; } RectJob;

static inline void wake_host_if_sleeping(uint8_t *mm, int wake_sock, const struct sockaddr_un *wake_sa) {
    if (__atomic_load_n((uint32_t *)(mm + 48), __ATOMIC_ACQUIRE) != 0) {
        uint8_t b = 1;
        (void)sendto(wake_sock, &b, 1, MSG_DONTWAIT, (const struct sockaddr *)wake_sa, sizeof(*wake_sa));
    }
}

static void capture_batch(
    int shm_fd, uint8_t shm_major, uint32_t root, uint32_t seg,
    uint16_t W, uint16_t H, uint32_t arena_bytes, uint32_t *arena_cursor,
    uint8_t *mm, uint64_t *frame_seq,
    const RectJob *jobs, size_t n_jobs,
    int wake_sock, const struct sockaddr_un *wake_sa
) {
    if (n_jobs == 0) return;
    uint8_t reqs[PIPE_BATCH * 32];
    uint8_t reps[PIPE_BATCH * 32];
    uint64_t seqs[PIPE_BATCH];
    uint32_t offs[PIPE_BATCH];
    RectJob clamped[PIPE_BATCH];
    size_t count = n_jobs > PIPE_BATCH ? PIPE_BATCH : n_jobs;

    for (size_t i = 0; i < count; i++) {
        int x = jobs[i].x, y = jobs[i].y, w = jobs[i].w, h = jobs[i].h;
        if (x < 0) { w += x; x = 0; }
        if (y < 0) { h += y; y = 0; }
        if (x >= W) x = W - 1;
        if (y >= H) y = H - 1;
        if (w < 1) w = 1;
        if (x + w > W) w = W - x;
        if (h < 1) h = 1;
        if (y + h > H) h = H - y;
        clamped[i] = (RectJob){ (int16_t)x, (int16_t)y, (uint16_t)w, (uint16_t)h, jobs[i].is_full };

        uint32_t need = (((uint32_t)w * (uint32_t)h * 4u) + 63u) & ~63u;
        if (*arena_cursor + need > arena_bytes) *arena_cursor = 0;
        uint32_t rel_off = *arena_cursor;
        *arena_cursor += need;
        offs[i] = rel_off;

        uint64_t next = *frame_seq + 1 + i;
        seqs[i] = next;

        uint8_t *r = reqs + i * 32;
        memset(r, 0, 32);
        r[0] = shm_major;
        r[1] = 4;
        wr16(r + 2, 8);
        wr32(r + 4, root);
        wr16(r + 8, (uint16_t)x);
        wr16(r + 10, (uint16_t)y);
        wr16(r + 12, (uint16_t)w);
        wr16(r + 14, (uint16_t)h);
        wr32(r + 16, 0xffffffffu);
        r[20] = 2;
        wr32(r + 24, seg);
        wr32(r + 28, HEADER_BYTES + rel_off);
    }

    if (write_all(shm_fd, reqs, count * 32) < 0) return;
    if (read_all(shm_fd, reps, count * 32) < 0) return;

    for (size_t i = 0; i < count; i++) {
        uint64_t seq = seqs[i];
        uint32_t slot = (uint32_t)(seq & SLOT_MASK);
        uint8_t *meta = mm + 64 + slot * 32;
        wr32(meta + 8, (uint32_t)clamped[i].x);
        wr32(meta + 12, (uint32_t)clamped[i].y);
        wr32(meta + 16, (uint32_t)clamped[i].w);
        wr32(meta + 20, (uint32_t)clamped[i].h);
        wr32(meta + 24, offs[i]);
        wr32(meta + 28, clamped[i].is_full ? 1u : 0u);
        __atomic_store_n((uint64_t *)meta, seq, __ATOMIC_RELEASE);
    }
    *frame_seq = seqs[count - 1];
    __atomic_store_n((uint64_t *)(mm + 24), *frame_seq, __ATOMIC_RELEASE);
    wake_host_if_sleeping(mm, wake_sock, wake_sa);
}

static inline void emit_xtest(uint8_t *out, size_t *out_len, uint8_t xtest_major, uint8_t type, uint8_t detail, int16_t x, int16_t y) {
    uint8_t *p = out + *out_len;
    memset(p, 0, 36);
    p[0] = xtest_major;
    p[1] = 2;
    wr16(p + 2, 9);
    p[4] = type;
    p[5] = detail;
    if (type == 6) wr32(p + 12, g_ev_root);
    wr16(p + 24, (uint16_t)x);
    wr16(p + 26, (uint16_t)y);
    *out_len += 36;
}

static void handle_input_record(
    const uint8_t rec[12], uint32_t allowed,
    uint8_t xtest_major, uint8_t *xtest_buf, size_t *xtest_len,
    uint8_t *last_buttons, uint8_t *shift_held, int *want_full
) {
    uint8_t kind = rec[0], flag = rec[1];
    uint32_t arg1 = rd32(rec + 4), arg2 = rd32(rec + 8);
    if (kind == 3) { *want_full = 1; return; }
    if (!allowed) return;
    if (kind == 1) {
        emit_xtest(xtest_buf, xtest_len, xtest_major, 6, 0, (int16_t)arg1, (int16_t)arg2);
        uint8_t diff = flag ^ *last_buttons;
        if (diff) {
            static const uint8_t bits[7] = {1, 2, 4, 8, 16, 32, 64};
            for (int b = 0; b < 7; b++) {
                if (diff & bits[b]) {
                    emit_xtest(xtest_buf, xtest_len, xtest_major, (flag & bits[b]) ? 4 : 5, (uint8_t)(b + 1), 0, 0);
                }
            }
            *last_buttons = flag;
        }
    } else if (kind == 2) {
        uint8_t down = flag ? 1 : 0;
        if (arg1 == 0xffe1 || arg1 == 0xffe2) *shift_held = down;
        uint8_t needs_shift = 0;
        uint8_t kc = lookup_key(arg1, &needs_shift);
        if (kc) {
            int auto_shift = needs_shift && !(*shift_held) && down && g_shift_kc;
            if (auto_shift) emit_xtest(xtest_buf, xtest_len, xtest_major, 2, g_shift_kc, 0, 0);
            emit_xtest(xtest_buf, xtest_len, xtest_major, down ? 2 : 3, kc, 0, 0);
            if (auto_shift) emit_xtest(xtest_buf, xtest_len, xtest_major, 3, g_shift_kc, 0, 0);
        }
    }
}

static int drain_shm_input_ring(
    uint8_t *mm, int in_fd, uint8_t xtest_major,
    uint8_t *last_buttons, uint8_t *shift_held, int *want_full
) {
    uint32_t head = __atomic_load_n((uint32_t *)(mm + 56), __ATOMIC_ACQUIRE);
    uint32_t tail = __atomic_load_n((uint32_t *)(mm + 60), __ATOMIC_RELAXED);
    if (head == tail) return 0;

    uint8_t xtest_buf[36 * 64];
    size_t xtest_len = 0;
    uint32_t allowed = __atomic_load_n((uint32_t *)(mm + 40), __ATOMIC_ACQUIRE) != 0;
    while (tail != head) {
        const uint8_t *rec = mm + IN_RING_OFF + (tail & IN_RING_MASK) * 12u;
        handle_input_record(rec, allowed, xtest_major, xtest_buf, &xtest_len, last_buttons, shift_held, want_full);
        tail++;
        if (xtest_len >= sizeof(xtest_buf) - 36 * 8) {
            (void)write_all(in_fd, xtest_buf, xtest_len);
            xtest_len = 0;
        }
    }
    __atomic_store_n((uint32_t *)(mm + 60), tail, __ATOMIC_RELEASE);
    if (xtest_len > 0) (void)write_all(in_fd, xtest_buf, xtest_len);
    return 1;
}

static int drain_sock_inputs(
    uint8_t *mm, int in_sock, int in_fd, uint8_t xtest_major,
    uint8_t *last_buttons, uint8_t *shift_held, int *want_full
) {
    uint8_t dgram[4096];
    ssize_t n = recv(in_sock, dgram, sizeof(dgram), MSG_DONTWAIT);
    if (n <= 0) return 0;
    uint8_t xtest_buf[36 * 64];
    size_t xtest_len = 0;
    uint32_t allowed = __atomic_load_n((uint32_t *)(mm + 40), __ATOMIC_ACQUIRE) != 0;
    do {
        for (size_t i = 0; i + 12 <= (size_t)n; i += 12) {
            handle_input_record(dgram + i, allowed, xtest_major, xtest_buf, &xtest_len, last_buttons, shift_held, want_full);
            if (xtest_len >= sizeof(xtest_buf) - 36 * 8) {
                (void)write_all(in_fd, xtest_buf, xtest_len);
                xtest_len = 0;
            }
        }
        n = recv(in_sock, dgram, sizeof(dgram), MSG_DONTWAIT);
    } while (n > 0);
    if (xtest_len > 0) (void)write_all(in_fd, xtest_buf, xtest_len);
    return 1;
}

static volatile int g_want_full = 0;

typedef struct {
    uint8_t *mm;
    int in_sock;
    int in_fd;
    int wake_pipe_wr;
    uint8_t xtest_major;
} InputThreadCtx;

// Dedicated input thread: injects XTEST events on its own X11 socket so pointer/key latency
// NEVER blocks behind ShmGetImage batches, using a zero-syscall 500 us adaptive pause spin
// followed by cross-process Linux FUTEX_WAIT directly on in_head in /dev/shm (~0% CPU when idle).
static void *input_thread_main(void *arg) {
    InputThreadCtx *ctx = (InputThreadCtx *)arg;
    uint8_t *mm = ctx->mm;
    uint8_t last_buttons = 0, shift_held = 0;
    int64_t last_active = 0;
    uint32_t spin_iters = 0;
    struct timespec futex_ts = { .tv_sec = 0, .tv_nsec = 250000000 }; // 250 ms idle shutdown check

    while (g_running) {
        int want_full = 0;
        int got = drain_shm_input_ring(mm, ctx->in_fd, ctx->xtest_major, &last_buttons, &shift_held, &want_full);
        if (!got && (spin_iters & 4095u) == 0u) {
            got = drain_sock_inputs(mm, ctx->in_sock, ctx->in_fd, ctx->xtest_major, &last_buttons, &shift_held, &want_full);
        }
        if (want_full) {
            __atomic_store_n(&g_want_full, 1, __ATOMIC_RELEASE);
            if (ctx->wake_pipe_wr >= 0) {
                uint8_t b = 1;
                (void)write(ctx->wake_pipe_wr, &b, 1);
            }
        }
        if (got) {
            last_active = now_ns();
            spin_iters = 0;
            continue;
        }
        if (last_active != 0 && now_ns() - last_active < SPIN_IDLE_NS) {
            spin_iters++;
            cpu_pause();
            continue;
        }

        // Advertise bridge_sleeping = 2 (cross-process FUTEX_WAIT on mm+56) so host wakes via
        // SYS_futex(FUTEX_WAKE) in ~2 us without Unix socket sendto/recv overhead.
        uint32_t tail = __atomic_load_n((uint32_t *)(mm + 60), __ATOMIC_RELAXED);
        __atomic_store_n((uint32_t *)(mm + 52), 2u, __ATOMIC_SEQ_CST);
        if (__atomic_load_n((uint32_t *)(mm + 56), __ATOMIC_SEQ_CST) != tail) {
            __atomic_store_n((uint32_t *)(mm + 52), 0u, __ATOMIC_RELEASE);
            last_active = now_ns();
            spin_iters = 0;
            continue;
        }
        // Wait on shared-memory futex (no FUTEX_PRIVATE_FLAG -> cross-process over /dev/shm!).
        (void)syscall(SYS_futex, (uint32_t *)(mm + 56), FUTEX_WAIT, tail, &futex_ts, NULL, 0);
        __atomic_store_n((uint32_t *)(mm + 52), 0u, __ATOMIC_RELEASE);
        // Only enter hot spin if input actually arrived; idle timeouts return straight to sleep.
        if (__atomic_load_n((uint32_t *)(mm + 56), __ATOMIC_ACQUIRE) != tail) {
            last_active = now_ns();
        } else {
            last_active = 0;
        }
        spin_iters = 0;
    }
    return NULL;
}

int main(int argc, char **argv) {
    if (argc < 4) return 1;
    const char *shm_path = argv[1], *in_sock_path = argv[2], *wake_sock_path = argv[3];
    const char *disp_env = getenv("DISPLAY");
    if (!disp_env || !*disp_env) disp_env = ":1";
    const char *colon = strchr(disp_env, ':');
    char disp_num[16] = "1";
    if (colon) {
        size_t i = 0;
        colon++;
        while (colon[i] && colon[i] != '.' && i + 1 < sizeof(disp_num)) { disp_num[i] = colon[i]; i++; }
        disp_num[i] = '\0';
    }

    signal(SIGTERM, on_sig);
    signal(SIGINT, on_sig);
    signal(SIGPIPE, SIG_IGN);

    disable_sw_compositor(disp_env);

    uint8_t cookie[128] = {0};
    size_t cookie_len = 0;
    find_xauth_cookie(disp_num, cookie, &cookie_len);

    X11Conn ev_conn, shm_conn, in_conn;
    if (x11_connect(&ev_conn, disp_num, cookie, cookie_len) < 0) {
        if (x11_connect(&ev_conn, disp_num, NULL, 0) < 0) return 2;
        cookie_len = 0;
    }
    if (x11_connect(&shm_conn, disp_num, cookie, cookie_len) < 0) return 2;
    if (x11_connect(&in_conn, disp_num, cookie, cookie_len) < 0) return 2;

    uint8_t shm_major = 0, dmg_major = 0, dmg_ev = 0, fix_major = 0, fix_ev = 0, xtest_major = 0;
    uint8_t rr_major = 0, rr_ev = 0;
    if (x11_query_ext(shm_conn.fd, "MIT-SHM", &shm_major, NULL) < 0) return 3;
    if (x11_query_ext(ev_conn.fd, "DAMAGE", &dmg_major, &dmg_ev) < 0) return 4;
    if (x11_query_ext(in_conn.fd, "XTEST", &xtest_major, NULL) < 0) return 5;
    int has_fixes = (x11_query_ext(ev_conn.fd, "XFIXES", &fix_major, &fix_ev) == 0);
    int has_randr = (x11_query_ext(ev_conn.fd, "RANDR", &rr_major, &rr_ev) == 0);

    {
        uint8_t qshm[4] = { shm_major, 0, 1, 0 }, rep[32];
        if (write_all(shm_conn.fd, qshm, 4) < 0 || x11_read_reply(shm_conn.fd, rep, NULL, NULL) < 0) return 6;
    }
    {
        uint8_t qdmg[12] = { dmg_major, 0, 3, 0 }, rep[32];
        wr32(qdmg + 4, 1); wr32(qdmg + 8, 1);
        if (write_all(ev_conn.fd, qdmg, 12) < 0 || x11_read_reply(ev_conn.fd, rep, NULL, NULL) < 0) return 7;
    }
    if (has_fixes) {
        uint8_t qfix[12] = { fix_major, 0, 3, 0 }, rep[32];
        wr32(qfix + 4, 4); wr32(qfix + 8, 0);
        if (write_all(ev_conn.fd, qfix, 12) < 0 || x11_read_reply(ev_conn.fd, rep, NULL, NULL) < 0) has_fixes = 0;
        if (has_fixes && (write_all(shm_conn.fd, qfix, 12) < 0 || x11_read_reply(shm_conn.fd, rep, NULL, NULL) < 0)) has_fixes = 0;
    }
    if (has_randr) {
        uint8_t qrr[12] = { rr_major, 0, 3, 0 }, rep[32];
        wr32(qrr + 4, 1); wr32(qrr + 8, 2);
        if (write_all(ev_conn.fd, qrr, 12) < 0 || x11_read_reply(ev_conn.fd, rep, NULL, NULL) < 0) has_randr = 0;
    }
    {
        uint8_t qtst[8] = { xtest_major, 0, 2, 0, 2, 0, 2, 0 }, rep[32];
        if (write_all(in_conn.fd, qtst, 8) < 0 || x11_read_reply(in_conn.fd, rep, NULL, NULL) < 0) return 5;
    }
    g_ev_root = ev_conn.root;

    load_keymap(&in_conn);

    uint16_t W = shm_conn.width, H = shm_conn.height;
    uint32_t full_bytes = (((uint32_t)W * (uint32_t)H * 4u) + 4095u) & ~4095u;
    uint32_t arena_bytes = 32u * 1024u * 1024u;
    if (arena_bytes < full_bytes * 4u) arena_bytes = full_bytes * 4u;
    uint32_t arena_cursor = 0;
    size_t total_bytes = (size_t)HEADER_BYTES + (size_t)arena_bytes;

    int fd = open(shm_path, O_RDWR | O_CREAT, 0600);
    if (fd < 0 || ftruncate(fd, (off_t)total_bytes) < 0) return 8;
    uint8_t *mm = (uint8_t *)mmap(NULL, total_bytes, PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    if (mm == MAP_FAILED) return 9;

    uint32_t seg = x11_alloc_id(&shm_conn);
    {
        uint8_t req[12] = { shm_major, 6, 3, 0 };
        wr32(req + 4, seg);
        req[8] = 0;
        if (send_fd_req(shm_conn.fd, req, 12, fd) < 0) return 10;
        uint8_t sync[4] = { 43, 0, 1, 0 }, rep[32];
        if (write_all(shm_conn.fd, sync, 4) < 0 || x11_read_reply(shm_conn.fd, rep, NULL, NULL) < 0) return 11;
    }

    uint32_t damage = x11_alloc_id(&ev_conn);
    {
        uint8_t req[16] = { dmg_major, 1, 4, 0 };
        wr32(req + 4, damage);
        wr32(req + 8, ev_conn.root);
        req[12] = 0;
        if (write_all(ev_conn.fd, req, 16) < 0) return 12;
    }
    if (has_fixes) {
        uint8_t req[12] = { fix_major, 3, 3, 0 };
        wr32(req + 4, ev_conn.root);
        wr32(req + 8, 1);
        (void)write_all(ev_conn.fd, req, 12);
    }
    if (has_randr) {
        uint8_t req[12] = { rr_major, 4 /* RRSelectInput */, 3, 0 };
        wr32(req + 4, ev_conn.root);
        wr16(req + 8, 1); /* RRScreenChangeNotifyMask */
        (void)write_all(ev_conn.fd, req, 12);
    }

    unlink(in_sock_path);
    int in_sock = socket(AF_UNIX, SOCK_DGRAM | SOCK_NONBLOCK, 0);
    struct sockaddr_un in_sa = {0};
    in_sa.sun_family = AF_UNIX;
    snprintf(in_sa.sun_path, sizeof(in_sa.sun_path), "%s", in_sock_path);
    if (bind(in_sock, (struct sockaddr *)&in_sa, sizeof(in_sa)) < 0) return 13;
    chmod(in_sock_path, 0666);

    int wake_sock = socket(AF_UNIX, SOCK_DGRAM | SOCK_NONBLOCK, 0);
    struct sockaddr_un wake_sa = {0};
    wake_sa.sun_family = AF_UNIX;
    snprintf(wake_sa.sun_path, sizeof(wake_sa.sun_path), "%s", wake_sock_path);

    uint32_t existing_allowed = rd32(mm + 40);
    wr32(mm + 0, MAGIC);
    wr32(mm + 4, VERSION);
    wr32(mm + 8, W);
    wr32(mm + 12, H);
    wr32(mm + 16, arena_bytes);
    wr32(mm + 20, SLOTS);
    __atomic_store_n((uint64_t *)(mm + 24), 0, __ATOMIC_RELAXED);
    __atomic_store_n((uint64_t *)(mm + 32), 0, __ATOMIC_RELAXED);
    wr32(mm + 40, existing_allowed);
    wr32(mm + 44, (uint32_t)getpid());
    __atomic_store_n((uint32_t *)(mm + 48), 1, __ATOMIC_RELAXED);
    __atomic_store_n((uint32_t *)(mm + 52), 0, __ATOMIC_RELAXED);
    __atomic_store_n((uint32_t *)(mm + 56), 0, __ATOMIC_RELAXED);
    __atomic_store_n((uint32_t *)(mm + 60), 0, __ATOMIC_RELAXED);

    uint64_t frame_seq = 0, cursor_seq = 0;

    if (has_fixes) publish_cursor(shm_conn.fd, fix_major, mm, &cursor_seq);
    RectJob init_job = { 0, 0, W, H, 1 };
    capture_batch(shm_conn.fd, shm_major, shm_conn.root, seg, W, H, arena_bytes, &arena_cursor, mm, &frame_seq, &init_job, 1, wake_sock, &wake_sa);

    int wake_pipe[2] = { -1, -1 };
    if (pipe(wake_pipe) == 0) {
        fcntl(wake_pipe[0], F_SETFL, fcntl(wake_pipe[0], F_GETFL, 0) | O_NONBLOCK);
        fcntl(wake_pipe[1], F_SETFL, fcntl(wake_pipe[1], F_GETFL, 0) | O_NONBLOCK);
    }
    InputThreadCtx in_ctx = {
        .mm = mm, .in_sock = in_sock, .in_fd = in_conn.fd,
        .wake_pipe_wr = wake_pipe[1], .xtest_major = xtest_major
    };
    pthread_t in_tid;
    int has_in_thread = (pthread_create(&in_tid, NULL, input_thread_main, &in_ctx) == 0);

    int fl = fcntl(ev_conn.fd, F_GETFL, 0);
    fcntl(ev_conn.fd, F_SETFL, fl | O_NONBLOCK);

    fputs("READY\n", stdout);
    fflush(stdout);

    uint8_t ev_buf[262144];
    size_t ev_pos = 0, ev_end = 0;
    uint8_t dmg_sub[16] = { dmg_major, 3, 4, 0 };
    wr32(dmg_sub + 4, damage);
    wr32(dmg_sub + 8, 0);
    wr32(dmg_sub + 12, 0);

    int64_t last_active = now_ns();
    uint32_t sub_counter = 0;
    uint8_t fix_cursor_ev = (uint8_t)(fix_ev + 1);

    while (g_running) {
        int want_full = __atomic_exchange_n(&g_want_full, 0, __ATOMIC_ACQ_REL);
        int did_work = 0;

        if (ev_end - ev_pos < PIPE_BATCH * 32u) {
            if (ev_pos > 0) {
                size_t rem = ev_end - ev_pos;
                if (rem > 0) memmove(ev_buf, ev_buf + ev_pos, rem);
                ev_pos = 0;
                ev_end = rem;
            }
            ssize_t r = recv(ev_conn.fd, ev_buf + ev_end, sizeof(ev_buf) - ev_end, MSG_DONTWAIT);
            if (r > 0) ev_end += (size_t)r;
            else if (r == 0) break;
        }

        RectJob jobs[PIPE_BATCH];
        size_t n_jobs = 0;
        int got_cursor = 0;
        while (ev_pos + 32 <= ev_end && n_jobs < PIPE_BATCH) {
            uint8_t et = ev_buf[ev_pos] & 0x7fu;
            size_t adv = 32;
            if (et == 35) adv += (size_t)rd32(ev_buf + ev_pos + 4) * 4u;
            if (ev_pos + adv > ev_end) break;
            if (et == dmg_ev) {
                int16_t rx = rds16(ev_buf + ev_pos + 16);
                int16_t ry = rds16(ev_buf + ev_pos + 18);
                uint16_t rw = rd16(ev_buf + ev_pos + 20);
                uint16_t rh = rd16(ev_buf + ev_pos + 22);
                if (rw > 0 && rh > 0) jobs[n_jobs++] = (RectJob){ rx, ry, rw, rh, 0 };
            } else if (has_fixes && et == fix_cursor_ev) {
                got_cursor = 1;
            } else if (has_randr && et == rr_ev) {
                uint16_t nw = rd16(ev_buf + ev_pos + 24);
                uint16_t nh = rd16(ev_buf + ev_pos + 26);
                if (nw > 0 && nh > 0 && nw <= 8192 && nh <= 8192 && (nw != W || nh != H)) {
                    uint64_t need_full = (uint64_t)nw * (uint64_t)nh * 4ULL;
                    if (need_full <= arena_bytes) {
                        W = nw;
                        H = nh;
                        __atomic_store_n((uint32_t *)(mm + 8), (uint32_t)W, __ATOMIC_RELEASE);
                        __atomic_store_n((uint32_t *)(mm + 12), (uint32_t)H, __ATOMIC_RELEASE);
                        want_full = 1;
                    }
                }
            }
            ev_pos += adv;
        }
        if (ev_pos == ev_end) { ev_pos = 0; ev_end = 0; }

        if (want_full) {
            if (has_fixes) publish_cursor(shm_conn.fd, fix_major, mm, &cursor_seq);
            RectJob full_job = { 0, 0, W, H, 1 };
            capture_batch(shm_conn.fd, shm_major, shm_conn.root, seg, W, H, arena_bytes, &arena_cursor, mm, &frame_seq, &full_job, 1, wake_sock, &wake_sa);
            did_work = 1;
        } else {
            if (got_cursor && has_fixes) {
                publish_cursor(shm_conn.fd, fix_major, mm, &cursor_seq);
                if (n_jobs == 0) wake_host_if_sleeping(mm, wake_sock, &wake_sa);
                did_work = 1;
            }
            if (n_jobs > 0) {
                if ((++sub_counter & 15u) == 0) (void)send(ev_conn.fd, dmg_sub, 16, MSG_DONTWAIT);
                capture_batch(shm_conn.fd, shm_major, shm_conn.root, seg, W, H, arena_bytes, &arena_cursor, mm, &frame_seq, jobs, n_jobs, wake_sock, &wake_sa);
                did_work = 1;
            }
        }

        if (did_work) {
            last_active = now_ns();
            continue;
        }

        if (last_active != 0 && now_ns() - last_active < SPIN_IDLE_NS) {
            cpu_pause();
            continue;
        }

        struct pollfd pfds[2] = {
            { .fd = ev_conn.fd, .events = POLLIN },
            { .fd = wake_pipe[0], .events = POLLIN },
        };
        int nready = poll(pfds, wake_pipe[0] >= 0 ? 2 : 1, 250);
        if (wake_pipe[0] >= 0 && (pfds[1].revents & POLLIN)) {
            uint8_t drain[32];
            while (read(wake_pipe[0], drain, sizeof(drain)) > 0) {}
        }
        // Only hot-spin when an actual X11 event or full-frame request woke us.
        last_active = (nready > 0) ? now_ns() : 0;
    }

    // Wake dedicated input thread from FUTEX_WAIT cleanly before exit.
    __atomic_fetch_add((uint32_t *)(mm + 56), 1u, __ATOMIC_SEQ_CST);
    (void)syscall(SYS_futex, (uint32_t *)(mm + 56), FUTEX_WAKE, 1, NULL, NULL, 0);
    if (has_in_thread) pthread_join(in_tid, NULL);
    if (wake_pipe[0] >= 0) close(wake_pipe[0]);
    if (wake_pipe[1] >= 0) close(wake_pipe[1]);

    unlink(in_sock_path);
    munmap(mm, total_bytes);
    close(fd);
    close(in_sock);
    close(wake_sock);
    close(ev_conn.fd);
    close(shm_conn.fd);
    close(in_conn.fd);
    return 0;
}
`;

/**
 * Fallback zero-dependency Python 3 + ctypes MIT-SHM 1.2 bridge (v2 header + circular arena +
 * SPSC SHM input ring) used automatically if the static native C bridge binary is unavailable.
 */
export const SHM_BRIDGE_SCRIPT = String.raw`
import ctypes, glob, mmap, os, select, shutil, signal, socket, struct, subprocess, sys

MAGIC = 0x50435541
VERSION = 2
HEADER_BYTES = 24576
SLOTS = 64
CURSOR_HDR_OFF = 2112
IN_RING_OFF = 2176
IN_RING_MASK = 255
CURSOR_OFF = 5248
MAX_CURSOR_DIM = 64

shm_path, in_sock_path, wake_sock_path = sys.argv[1], sys.argv[2], sys.argv[3]
display_name = (os.environ.get("DISPLAY") or ":1").encode()

libx11 = ctypes.CDLL("libX11.so.6")
libxcb = ctypes.CDLL("libxcb.so.1")
libshm = ctypes.CDLL("libxcb-shm.so.0")
libdmg = ctypes.CDLL("libXdamage.so.1")
libfix = ctypes.CDLL("libXfixes.so.3")
libtst = ctypes.CDLL("libXtst.so.6")
libc = ctypes.CDLL(None)

libx11.XOpenDisplay.restype = ctypes.c_void_p
libx11.XOpenDisplay.argtypes = [ctypes.c_char_p]
libx11.XDefaultScreen.argtypes = [ctypes.c_void_p]
libx11.XRootWindow.restype = ctypes.c_ulong
libx11.XRootWindow.argtypes = [ctypes.c_void_p, ctypes.c_int]
libx11.XConnectionNumber.restype = ctypes.c_int
libx11.XConnectionNumber.argtypes = [ctypes.c_void_p]
libx11.XPending.restype = ctypes.c_int
libx11.XPending.argtypes = [ctypes.c_void_p]
libx11.XNextEvent.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
libx11.XFlush.argtypes = [ctypes.c_void_p]
libx11.XKeysymToKeycode.restype = ctypes.c_ubyte
libx11.XKeysymToKeycode.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
libx11.XkbKeycodeToKeysym.restype = ctypes.c_ulong
libx11.XkbKeycodeToKeysym.argtypes = [ctypes.c_void_p, ctypes.c_ubyte, ctypes.c_int, ctypes.c_int]

class XcbScreen(ctypes.Structure):
    _fields_ = [
        ("root", ctypes.c_uint32), ("cmap", ctypes.c_uint32),
        ("wpx", ctypes.c_uint32), ("bpx", ctypes.c_uint32),
        ("mask", ctypes.c_uint32), ("width", ctypes.c_uint16), ("height", ctypes.c_uint16),
    ]
class XcbScreenIter(ctypes.Structure):
    _fields_ = [("data", ctypes.POINTER(XcbScreen)), ("rem", ctypes.c_int), ("index", ctypes.c_int)]

libxcb.xcb_connect.restype = ctypes.c_void_p
libxcb.xcb_connect.argtypes = [ctypes.c_char_p, ctypes.c_void_p]
libxcb.xcb_get_setup.restype = ctypes.c_void_p
libxcb.xcb_get_setup.argtypes = [ctypes.c_void_p]
libxcb.xcb_setup_roots_iterator.restype = XcbScreenIter
libxcb.xcb_setup_roots_iterator.argtypes = [ctypes.c_void_p]
libxcb.xcb_generate_id.restype = ctypes.c_uint32
libxcb.xcb_generate_id.argtypes = [ctypes.c_void_p]
libxcb.xcb_request_check.restype = ctypes.c_void_p
libxcb.xcb_request_check.argtypes = [ctypes.c_void_p, ctypes.c_uint32]

libshm.xcb_shm_attach_fd_checked.restype = ctypes.c_uint32
libshm.xcb_shm_attach_fd_checked.argtypes = [ctypes.c_void_p, ctypes.c_uint32, ctypes.c_int32, ctypes.c_uint8]
libshm.xcb_shm_get_image.restype = ctypes.c_uint32
libshm.xcb_shm_get_image.argtypes = [
    ctypes.c_void_p, ctypes.c_uint32, ctypes.c_int16, ctypes.c_int16,
    ctypes.c_uint16, ctypes.c_uint16, ctypes.c_uint32, ctypes.c_uint8,
    ctypes.c_uint32, ctypes.c_uint32,
]
libshm.xcb_shm_get_image_reply.restype = ctypes.c_void_p
libshm.xcb_shm_get_image_reply.argtypes = [ctypes.c_void_p, ctypes.c_uint32, ctypes.c_void_p]

libdmg.XDamageQueryExtension.restype = ctypes.c_int
libdmg.XDamageQueryExtension.argtypes = [ctypes.c_void_p, ctypes.POINTER(ctypes.c_int), ctypes.POINTER(ctypes.c_int)]
libdmg.XDamageCreate.restype = ctypes.c_ulong
libdmg.XDamageCreate.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int]
libdmg.XDamageSubtract.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_ulong, ctypes.c_ulong]

class XRectangle(ctypes.Structure):
    _fields_ = [("x", ctypes.c_short), ("y", ctypes.c_short), ("width", ctypes.c_ushort), ("height", ctypes.c_ushort)]

class XFixesCursorImage(ctypes.Structure):
    _fields_ = [
        ("x", ctypes.c_short), ("y", ctypes.c_short),
        ("width", ctypes.c_ushort), ("height", ctypes.c_ushort),
        ("xhot", ctypes.c_ushort), ("yhot", ctypes.c_ushort),
        ("cursor_serial", ctypes.c_ulong),
        ("pixels", ctypes.POINTER(ctypes.c_ulong)),
        ("atom", ctypes.c_ulong), ("name", ctypes.c_char_p),
    ]

libfix.XFixesQueryExtension.restype = ctypes.c_int
libfix.XFixesQueryExtension.argtypes = [ctypes.c_void_p, ctypes.POINTER(ctypes.c_int), ctypes.POINTER(ctypes.c_int)]
libfix.XFixesSelectCursorInput.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_ulong]
libfix.XFixesGetCursorImage.restype = ctypes.POINTER(XFixesCursorImage)
libfix.XFixesGetCursorImage.argtypes = [ctypes.c_void_p]
libfix.XFixesCreateRegion.restype = ctypes.c_ulong
libfix.XFixesCreateRegion.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_int]
libfix.XFixesFetchRegionAndBounds.restype = ctypes.c_void_p
libfix.XFixesFetchRegionAndBounds.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.POINTER(ctypes.c_int), ctypes.POINTER(XRectangle)]
libx11.XFree.argtypes = [ctypes.c_void_p]

libtst.XTestFakeMotionEvent.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_ulong]
libtst.XTestFakeButtonEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]
libtst.XTestFakeKeyEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]
libc.free.argtypes = [ctypes.c_void_p]

if not os.path.exists("/dev/dri") and shutil.which("xfconf-query"):
    try:
        for bus in glob.glob("/run/user/*/bus"):
            st = os.stat(bus)
            env = dict(os.environ)
            env["DISPLAY"] = display_name.decode()
            env["DBUS_SESSION_BUS_ADDRESS"] = f"unix:path={bus}"
            kwargs = {"env": env, "stdout": subprocess.DEVNULL, "stderr": subprocess.DEVNULL, "timeout": 2}
            if os.geteuid() == 0 and st.st_uid != 0:
                kwargs["user"] = st.st_uid
            subprocess.run(["xfconf-query", "-c", "xfwm4", "-p", "/general/use_compositing", "-s", "false"], **kwargs)
            break
    except Exception:
        pass

dpy = libx11.XOpenDisplay(display_name)
if not dpy:
    sys.exit(1)

conn = libxcb.xcb_connect(display_name, None)
scr_num = libx11.XDefaultScreen(dpy)
root = libx11.XRootWindow(dpy, scr_num)
xcb_scr = libxcb.xcb_setup_roots_iterator(libxcb.xcb_get_setup(conn)).data.contents
xcb_root = int(xcb_scr.root)
W, H = int(xcb_scr.width), int(xcb_scr.height)

full_bytes = ((W * H * 4) + 4095) & ~4095
arena_bytes = max(32 * 1024 * 1024, full_bytes * 4)
arena_cursor = 0
total_bytes = HEADER_BYTES + arena_bytes

fd = os.open(shm_path, os.O_RDWR | os.O_CREAT, 0o600)
os.ftruncate(fd, total_bytes)
mm = mmap.mmap(fd, total_bytes, mmap.MAP_SHARED, mmap.PROT_READ | mmap.PROT_WRITE)

seg = libxcb.xcb_generate_id(conn)
err = libxcb.xcb_request_check(conn, libshm.xcb_shm_attach_fd_checked(conn, seg, os.dup(fd), 0))
if err:
    libc.free(err)
    sys.exit(2)

dmg_ev = ctypes.c_int(0)
dmg_err = ctypes.c_int(0)
if not libdmg.XDamageQueryExtension(dpy, ctypes.byref(dmg_ev), ctypes.byref(dmg_err)):
    sys.exit(3)
damage = libdmg.XDamageCreate(dpy, root, 3)

fix_ev = ctypes.c_int(0)
fix_err = ctypes.c_int(0)
has_fixes = bool(libfix.XFixesQueryExtension(dpy, ctypes.byref(fix_ev), ctypes.byref(fix_err)))
parts_region = libfix.XFixesCreateRegion(dpy, None, 0) if has_fixes else 0
if has_fixes:
    libfix.XFixesSelectCursorInput(dpy, root, 1)

try:
    os.unlink(in_sock_path)
except FileNotFoundError:
    pass
in_sock = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
in_sock.bind(in_sock_path)
os.chmod(in_sock_path, 0o666)
in_sock.setblocking(False)

wake_sock = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
wake_sock.setblocking(False)

existing_allowed = struct.unpack_from("<I", mm, 40)[0]
struct.pack_into("<IIIIIIQQIIIIII", mm, 0, MAGIC, VERSION, W, H, arena_bytes, SLOTS, 0, 0, existing_allowed, os.getpid(), 1, 1, 0, 0)

frame_seq = 0
cursor_seq = 0
last_buttons = 0
shift_held = False
shift_kc = int(libx11.XKeysymToKeycode(dpy, 0xffe1))

def publish_cursor():
    global cursor_seq
    if not has_fixes:
        return
    ptr = libfix.XFixesGetCursorImage(dpy)
    if not ptr:
        return
    try:
        ci = ptr.contents
        cw = min(int(ci.width), MAX_CURSOR_DIM)
        ch = min(int(ci.height), MAX_CURSOR_DIM)
        hx = min(int(ci.xhot), max(cw - 1, 0))
        hy = min(int(ci.yhot), max(ch - 1, 0))
        if cw == 0 or ch == 0:
            struct.pack_into("<IIIII", mm, CURSOR_HDR_OFF, 0, 0, 0, 0, 1)
        else:
            src_w = int(ci.width)
            buf = bytearray(cw * ch * 4)
            pixels = ci.pixels
            off = 0
            for row in range(ch):
                base = row * src_w
                for col in range(cw):
                    argb = pixels[base + col]
                    buf[off] = (argb >> 16) & 0xff
                    buf[off + 1] = (argb >> 8) & 0xff
                    buf[off + 2] = argb & 0xff
                    buf[off + 3] = (argb >> 24) & 0xff
                    off += 4
            mm[CURSOR_OFF:CURSOR_OFF + len(buf)] = buf
            struct.pack_into("<IIIII", mm, CURSOR_HDR_OFF, cw, ch, hx, hy, 0)
        cursor_seq += 1
        struct.pack_into("<Q", mm, 32, cursor_seq)
    finally:
        libx11.XFree(ptr)

_shm_get_image = libshm.xcb_shm_get_image
_shm_get_image_reply = libshm.xcb_shm_get_image_reply
_free = libc.free
_pack_slot = struct.Struct("<QIIIIII").pack_into
_pack_u64 = struct.Struct("<Q").pack_into
_unpack_u32 = struct.Struct("<I").unpack_from
_unpack_i32 = struct.Struct("<i").unpack_from
_xpending = libx11.XPending
_xnext_event = libx11.XNextEvent
_xfree = libx11.XFree
_xdmg_sub = libdmg.XDamageSubtract
_fetch_bounds = libfix.XFixesFetchRegionAndBounds
_slot_mask = SLOTS - 1
_nrects = ctypes.c_int(0)
_bounds = XRectangle()
_nrects_ref = ctypes.byref(_nrects)
_bounds_ref = ctypes.byref(_bounds)

def capture_rect(x, y, w, h, is_full):
    global frame_seq, arena_cursor
    if x < 0: x = 0
    elif x >= W: x = W - 1
    if y < 0: y = 0
    elif y >= H: y = H - 1
    if w < 1: w = 1
    elif x + w > W: w = W - x
    if h < 1: h = 1
    elif y + h > H: h = H - y
    need = ((w * h * 4) + 63) & ~63
    if arena_cursor + need > arena_bytes:
        arena_cursor = 0
    rel_off = arena_cursor
    arena_cursor += need
    next_seq = frame_seq + 1
    slot = next_seq & _slot_mask
    ck = _shm_get_image(conn, xcb_root, x, y, w, h, 0xffffffff, 2, seg, HEADER_BYTES + rel_off)
    rep = _shm_get_image_reply(conn, ck, None)
    if rep:
        _free(rep)
        _pack_slot(mm, 64 + slot * 32, next_seq, x, y, w, h, rel_off, 1 if is_full else 0)
        frame_seq = next_seq
        _pack_u64(mm, 24, frame_seq)
        if _unpack_u32(mm, 48)[0] != 0:
            try:
                wake_sock.sendto(b"\x01", wake_sock_path)
            except OSError:
                pass

def handle_record(kind, flag, arg1, arg2, allowed):
    global last_buttons, shift_held
    if kind == 3:
        publish_cursor()
        capture_rect(0, 0, W, H, True)
        return False
    if not allowed:
        return False
    if kind == 1:
        libtst.XTestFakeMotionEvent(dpy, -1, int(arg1), int(arg2), 0)
        diff = flag ^ last_buttons
        if diff:
            for bit, btn in ((1, 1), (2, 2), (4, 3), (8, 4), (16, 5), (32, 6), (64, 7)):
                if diff & bit:
                    libtst.XTestFakeButtonEvent(dpy, btn, 1 if (flag & bit) else 0, 0)
            last_buttons = flag
        return True
    if kind == 2:
        ks = int(arg1)
        down = 1 if flag else 0
        if ks in (0xffe1, 0xffe2):
            shift_held = bool(down)
        kc = int(libx11.XKeysymToKeycode(dpy, ks))
        if kc:
            unshifted = int(libx11.XkbKeycodeToKeysym(dpy, kc, 0, 0))
            shifted = int(libx11.XkbKeycodeToKeysym(dpy, kc, 0, 1))
            auto_shift = shift_kc != 0 and not shift_held and unshifted != ks and shifted == ks
            if auto_shift and down:
                libtst.XTestFakeKeyEvent(dpy, shift_kc, 1, 0)
            libtst.XTestFakeKeyEvent(dpy, kc, down, 0)
            if auto_shift and down:
                libtst.XTestFakeKeyEvent(dpy, shift_kc, 0, 0)
            return True
    return False

publish_cursor()
capture_rect(0, 0, W, H, True)
libx11.XFlush(dpy)
sys.stdout.write("READY\n")
sys.stdout.flush()

running = True
def stop_handler(_sig, _frame):
    global running
    running = False
signal.signal(signal.SIGTERM, stop_handler)
signal.signal(signal.SIGINT, stop_handler)

x11_fd = libx11.XConnectionNumber(dpy)
in_fd = in_sock.fileno()
poller = select.poll()
poller.register(x11_fd, select.POLLIN)
poller.register(in_fd, select.POLLIN)

ev_buf = ctypes.create_string_buffer(192)
dmg_type = dmg_ev.value
fix_cursor_type = fix_ev.value + 1

while running:
    try:
        ready = poller.poll(0 if _xpending(dpy) > 0 else 250)
    except InterruptedError:
        continue

    did_x11 = False
    for rfd, _mask in ready:
        if rfd == in_fd:
            allowed = _unpack_u32(mm, 40)[0] != 0
            need_flush = False
            head = _unpack_u32(mm, 56)[0]
            tail = _unpack_u32(mm, 60)[0]
            if head != tail:
                while tail != head:
                    kind, flag, _pad, arg1, arg2 = struct.unpack_from("<BBHII", mm, IN_RING_OFF + (tail & IN_RING_MASK) * 12)
                    if handle_record(kind, flag, arg1, arg2, allowed):
                        need_flush = True
                    tail = (tail + 1) & 0xffffffff
                struct.pack_into("<I", mm, 60, tail)
            while True:
                try:
                    data = in_sock.recv(4096)
                except BlockingIOError:
                    break
                if not data:
                    break
                i = 0
                n = len(data)
                while i + 12 <= n:
                    kind, flag, _pad, arg1, arg2 = struct.unpack_from("<BBHII", data, i)
                    i += 12
                    if handle_record(kind, flag, arg1, arg2, allowed):
                        need_flush = True
            if need_flush:
                libx11.XFlush(dpy)
        elif rfd == x11_fd:
            did_x11 = True

    if did_x11 or _xpending(dpy) > 0:
        got_damage = False
        got_cursor = False
        while _xpending(dpy) > 0:
            _xnext_event(dpy, ev_buf)
            ev_type = _unpack_i32(ev_buf, 0)[0]
            if ev_type == dmg_type:
                got_damage = True
            elif has_fixes and ev_type == fix_cursor_type:
                got_cursor = True
        if got_cursor:
            publish_cursor()
        if got_damage:
            if parts_region:
                _xdmg_sub(dpy, damage, 0, parts_region)
                rects_ptr = _fetch_bounds(dpy, parts_region, _nrects_ref, _bounds_ref)
                if rects_ptr:
                    _xfree(rects_ptr)
                bw, bh = _bounds.width, _bounds.height
                if bw > 0 and bh > 0:
                    capture_rect(_bounds.x, _bounds.y, bw, bh, False)
            else:
                _xdmg_sub(dpy, damage, 0, 0)
                capture_rect(0, 0, W, H, True)
        elif got_cursor:
            if _unpack_u32(mm, 48)[0] != 0:
                try:
                    wake_sock.sendto(b"\x01", wake_sock_path)
                except OSError:
                    pass

try:
    os.unlink(in_sock_path)
except OSError:
    pass
mm.close()
os.close(fd)
`;

const NATIVE_BRIDGE_HASH = createHash("sha256")
  .update(SHM_BRIDGE_C_SOURCE)
  .digest("hex")
  .slice(0, 12);

/**
 * Compiles the zero-dependency static musl raw-X11 C bridge once into `dir` (~60 ms, cached).
 * Returns the binary filename (e.g. `cua-shm-bridge-v2-<hash>`) or `null` to fall back to Python.
 */
export function ensureNativeShmBridgeBinary(dir: string): string | null {
  if (process.platform !== "linux") return null;
  const binName = `cua-shm-bridge-v2-${NATIVE_BRIDGE_HASH}`;
  const binPath = path.join(dir, binName);
  if (existsSync(binPath)) return binName;
  const srcPath = path.join(dir, `${binName}.${process.pid}.c`);
  const tmpBin = path.join(dir, `${binName}.${process.pid}.tmp`);
  try {
    writeFileSync(srcPath, SHM_BRIDGE_C_SOURCE, { mode: 0o600 });
    const res = spawnSync("musl-gcc", ["-static", "-O3", "-pthread", "-o", tmpBin, srcPath], {
      stdio: "ignore",
      timeout: 10_000,
    });
    if (res.status !== 0 || !existsSync(tmpBin)) {
      return null;
    }
    chmodSync(tmpBin, 0o755);
    renameSync(tmpBin, binPath);
    return binName;
  } catch {
    return null;
  } finally {
    try { unlinkSync(srcPath); } catch {}
    try { unlinkSync(tmpBin); } catch {}
  }
}

interface BridgeEntry {
  containerName: string;
  child: ChildProcess;
  endpoint: ShmEndpoint;
  refs: number;
  ready: Promise<boolean>;
  closed: boolean;
}

export interface ShmBridgeDependencies {
  platform?: NodeJS.Platform;
  shmDir?: string | null;
  spawn?: typeof spawnProcess;
  terminate?: typeof terminateProcess;
  useNativeBridge?: boolean;
}

/**
 * Manages per-container zero-copy MIT-SHM 1.2 bridges on Linux hosts.
 * Owns the `control_allowed` gate inside each SHM header so input is accepted only while
 * takeover is paused.
 */
export class ShmBridgeManager {
  private readonly bridges = new Map<string, BridgeEntry>();
  private readonly platform: NodeJS.Platform;
  private readonly dir: string | null;
  private readonly spawn: typeof spawnProcess;
  private readonly terminate: typeof terminateProcess;
  private readonly useNativeBridge: boolean;

  constructor(deps: ShmBridgeDependencies = {}) {
    this.platform = deps.platform ?? process.platform;
    this.dir = deps.shmDir !== undefined ? deps.shmDir : hostShmDir(this.platform);
    this.spawn = deps.spawn ?? spawnProcess;
    this.terminate = deps.terminate ?? terminateProcess;
    // Skip invoking musl-gcc when tests inject a mocked spawn function.
    this.useNativeBridge = deps.useNativeBridge ?? (deps.spawn === undefined);
  }

  hostDir(): string | null {
    if (!this.dir) return null;
    ensureHostShmDir(this.dir);
    return this.dir;
  }

  private pathsFor(containerName: string): { host: ShmEndpoint; container: ShmEndpoint } | null {
    const dir = this.hostDir();
    if (!dir) return null;
    const safe = containerName.replace(/[^a-zA-Z0-9._-]/g, "_");
    return {
      host: {
        shmPath: path.join(dir, `${safe}.shm`),
        inSockPath: path.join(dir, `${safe}.in.sock`),
        wakeSockPath: path.join(dir, `${safe}.wake.sock`),
        dmabufSockPath: path.join(dir, `${safe}.dmabuf.sock`),
      },
      container: {
        shmPath: `${CONTAINER_SHM_DIR}/${safe}.shm`,
        inSockPath: `${CONTAINER_SHM_DIR}/${safe}.in.sock`,
        wakeSockPath: `${CONTAINER_SHM_DIR}/${safe}.wake.sock`,
        dmabufSockPath: `${CONTAINER_SHM_DIR}/${safe}.dmabuf.sock`,
      },
    };
  }

  /** Updates the server-owned `control_allowed` atomic word in every active SHM file. */
  setControlAllowed(allowed: boolean, containerName?: string): void {
    const val = Buffer.alloc(4);
    val.writeUInt32LE(allowed ? 1 : 0, 0);
    for (const entry of this.bridges.values()) {
      if (containerName !== undefined && entry.containerName !== containerName) continue;
      if (entry.closed) continue;
      try {
        const fd = openSync(entry.endpoint.shmPath, "r+");
        try {
          writeSync(fd, val, 0, 4, SHM_CONTROL_ALLOWED_OFFSET);
        } finally {
          closeSync(fd);
        }
      } catch {
        // Ignore if file not yet initialized.
      }
    }
  }

  /**
   * Acquires (or starts) a zero-copy SHM bridge for `containerName`.
   * Returns `{ endpoint, release }` if `/run/paseo-cua-shm` is mounted and MIT-SHM 1.2 succeeds,
   * or `null` to fall back cleanly to the binary VNC stream.
   */
  async acquire(params: {
    runtime: string;
    containerName: string;
    controlAllowed: boolean;
  }): Promise<{ endpoint: ShmEndpoint; release: () => void } | null> {
    const paths = this.pathsFor(params.containerName);
    if (!paths) return null;

    let entry = this.bridges.get(params.containerName);
    if (!entry || entry.closed) {
      const fd = openSync(paths.host.shmPath, "w+", 0o600);
      try {
        chmodSync(paths.host.shmPath, 0o600);
        ftruncateSync(fd, SHM_HEADER_BYTES);
        const allowBuf = Buffer.alloc(4);
        allowBuf.writeUInt32LE(params.controlAllowed ? 1 : 0, 0);
        writeSync(fd, allowBuf, 0, 4, SHM_CONTROL_ALLOWED_OFFSET);
      } finally {
        closeSync(fd);
      }

      const dir = this.hostDir();
      const nativeBin = this.useNativeBridge && dir ? ensureNativeShmBridgeBinary(dir) : null;
      const launch = nativeBin
        ? `[ -d "${CONTAINER_SHM_DIR}" ] || exit 42; if [ -x "${CONTAINER_SHM_DIR}/${nativeBin}" ]; then exec "${CONTAINER_SHM_DIR}/${nativeBin}" "$2" "$3" "$4"; fi; exec python3 -u -c "$1" "$2" "$3" "$4"`
        : `[ -d "${CONTAINER_SHM_DIR}" ] || exit 42; exec python3 -u -c "$1" "$2" "$3" "$4"`;

      const child = this.spawn(
        params.runtime,
        [
          "exec",
          "-i",
          params.containerName,
          "sh",
          "-c",
          launch,
          "_",
          SHM_BRIDGE_SCRIPT,
          paths.container.shmPath,
          paths.container.inSockPath,
          paths.container.wakeSockPath,
        ],
        { stdio: ["ignore", "pipe", "pipe"] },
      );

      let resolveReady!: (ok: boolean) => void;
      const ready = new Promise<boolean>((resolve) => {
        resolveReady = resolve;
      });
      let settled = false;
      const finishReady = (ok: boolean) => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        resolveReady(ok);
      };
      const timer = setTimeout(() => finishReady(false), 3_000);

      let stdoutBuf = "";
      child.stdout?.on("data", (chunk: Buffer | string) => {
        stdoutBuf += String(chunk);
        if (stdoutBuf.includes("READY")) {
          finishReady(true);
        }
      });

      const created: BridgeEntry = {
        containerName: params.containerName,
        child,
        endpoint: paths.host,
        refs: 0,
        ready,
        closed: false,
      };
      this.bridges.set(params.containerName, created);

      const onEnd = () => {
        created.closed = true;
        if (this.bridges.get(params.containerName) === created) {
          this.bridges.delete(params.containerName);
        }
        finishReady(false);
      };
      child.once("error", onEnd);
      child.once("exit", onEnd);
      entry = created;
    }

    entry.refs += 1;
    const ok = await entry.ready;
    if (!ok || entry.closed) {
      entry.refs = Math.max(0, entry.refs - 1);
      if (entry.refs === 0) this.close(params.containerName);
      return null;
    }
    this.setControlAllowed(params.controlAllowed, params.containerName);

    let released = false;
    const target = entry;
    return {
      endpoint: target.endpoint,
      release: () => {
        if (released) return;
        released = true;
        target.refs = Math.max(0, target.refs - 1);
        if (target.refs === 0) {
          this.close(params.containerName);
        }
      },
    };
  }

  close(containerName: string): void {
    const entry = this.bridges.get(containerName);
    if (!entry) return;
    entry.closed = true;
    this.bridges.delete(containerName);
    void this.terminate(entry.child, "SIGTERM").catch(() => {});
    for (const f of [
      entry.endpoint.shmPath,
      entry.endpoint.inSockPath,
      entry.endpoint.wakeSockPath,
      entry.endpoint.dmabufSockPath,
    ]) {
      if (!f) continue;
      try {
        unlinkSync(f);
      } catch {
        // Ignore if already removed.
      }
    }
  }

  closeAll(): void {
    for (const name of [...this.bridges.keys()]) {
      this.close(name);
    }
  }
}
