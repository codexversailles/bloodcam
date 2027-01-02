#include "bc_internal.h"

#define RTMP_CHUNK_OUT 4096u
#define RTMP_MAX_QUEUE 2048u
#define BC_MAX_RTMP 8

typedef struct RtmpUrl {
    bool is_tls;
    char host[256];
    uint16_t port;
    char app[128];
    char key[256];
    char tc_url[512];
} RtmpUrl;

static bool parse_url(const char *url, const char *key_override, RtmpUrl *out) {
    memset(out, 0, sizeof(*out));
    while (*url == ' ' || *url == '\t') url++;
    const char *rest = NULL;
    if (strncmp(url, "rtmps://", 8) == 0) {
        out->is_tls = true;
        rest = url + 8;
    } else if (strncmp(url, "rtmp://", 7) == 0) {
        out->is_tls = false;
        rest = url + 7;
    } else {
        return false;
    }

    const char *slash = strchr(rest, '/');
    size_t hp_len = slash ? (size_t)(slash - rest) : strlen(rest);
    if (hp_len == 0 || hp_len >= sizeof(out->host)) return false;

    char hp[256];
    memcpy(hp, rest, hp_len);
    hp[hp_len] = '\0';

    char *colon = strrchr(hp, ':');
    out->port = out->is_tls ? 443 : 1935;
    if (colon) {
        *colon = '\0';
        int p = atoi(colon + 1);
        if (p <= 0 || p > 65535 || hp[0] == '\0') return false;
        out->port = (uint16_t)p;
    }
    snprintf(out->host, sizeof(out->host), "%s", hp);

    snprintf(out->app, sizeof(out->app), "live");
    if (key_override && key_override[0] != '\0') {
        snprintf(out->key, sizeof(out->key), "%s", key_override);
    }
    if (slash && slash[1] != '\0') {
        const char *p = slash + 1;
        size_t plen = strlen(p);
        while (plen > 0 && p[plen - 1] == '/') plen--;
        if (plen > 0) {
            const char *s2 = (const char *)memchr(p, '/', plen);
            if (s2) {
                size_t al = (size_t)(s2 - p);
                if (al >= sizeof(out->app)) al = sizeof(out->app) - 1;
                memcpy(out->app, p, al);
                out->app[al] = '\0';
                if (out->key[0] == '\0') {
                    size_t kl = plen - (size_t)((s2 + 1) - p);
                    if (kl >= sizeof(out->key)) kl = sizeof(out->key) - 1;
                    memcpy(out->key, s2 + 1, kl);
                    out->key[kl] = '\0';
                }
            } else {
                size_t al = plen < sizeof(out->app) - 1 ? plen : sizeof(out->app) - 1;
                memcpy(out->app, p, al);
                out->app[al] = '\0';
            }
        }
    }
    uint16_t def_port = out->is_tls ? 443 : 1935;
    if (out->port == def_port) {
        snprintf(out->tc_url, sizeof(out->tc_url), "%s://%s/%s", out->is_tls ? "rtmps" : "rtmp", out->host, out->app);
    } else {
        snprintf(out->tc_url, sizeof(out->tc_url), "%s://%s:%u/%s", out->is_tls ? "rtmps" : "rtmp", out->host, (unsigned)out->port, out->app);
    }
    return out->key[0] != '\0';
}

typedef struct ByteBuf {
    uint8_t *data;
    size_t len;
    size_t cap;
} ByteBuf;

static void bb_reserve(ByteBuf *b, size_t extra) {
    if (b->len + extra <= b->cap) return;
    size_t nc = b->cap ? b->cap * 2 : 512;
    while (nc < b->len + extra) nc *= 2;
    uint8_t *nd = (uint8_t *)realloc(b->data, nc);
    if (!nd) return;
    b->data = nd;
    b->cap = nc;
}

static void bb_u8(ByteBuf *b, uint8_t v) { bb_reserve(b, 1); b->data[b->len++] = v; }
static void bb_u16be(ByteBuf *b, uint16_t v) { bb_u8(b, (uint8_t)(v >> 8)); bb_u8(b, (uint8_t)v); }
static void bb_u24be(ByteBuf *b, uint32_t v) { bb_u8(b, (uint8_t)(v >> 16)); bb_u8(b, (uint8_t)(v >> 8)); bb_u8(b, (uint8_t)v); }
static void bb_u32be(ByteBuf *b, uint32_t v) { bb_u8(b, (uint8_t)(v >> 24)); bb_u8(b, (uint8_t)(v >> 16)); bb_u8(b, (uint8_t)(v >> 8)); bb_u8(b, (uint8_t)v); }
static void bb_u32le(ByteBuf *b, uint32_t v) { bb_u8(b, (uint8_t)v); bb_u8(b, (uint8_t)(v >> 8)); bb_u8(b, (uint8_t)(v >> 16)); bb_u8(b, (uint8_t)(v >> 24)); }
static void bb_bytes(ByteBuf *b, const uint8_t *p, size_t n) { bb_reserve(b, n); memcpy(b->data + b->len, p, n); b->len += n; }

static void amf_str(ByteBuf *b, const char *s) {
    size_t n = strlen(s);
    bb_u8(b, 0x02);
    bb_u16be(b, (uint16_t)n);
    bb_bytes(b, (const uint8_t *)s, n);
}

static void amf_num(ByteBuf *b, double v) {
    uint64_t u = 0;
    memcpy(&u, &v, 8);
    bb_u8(b, 0x00);
    for (int i = 7; i >= 0; i--) bb_u8(b, (uint8_t)((u >> (i * 8)) & 0xFF));
}

static void amf_bool(ByteBuf *b, bool v) { bb_u8(b, 0x01); bb_u8(b, v ? 1 : 0); }
static void amf_null(ByteBuf *b) { bb_u8(b, 0x05); }
static void amf_prop_k(ByteBuf *b, const char *k) { size_t n = strlen(k); bb_u16be(b, (uint16_t)n); bb_bytes(b, (const uint8_t *)k, n); }
static void amf_prop_str(ByteBuf *b, const char *k, const char *v) { amf_prop_k(b, k); amf_str(b, v); }
static void amf_prop_num(ByteBuf *b, const char *k, double v) { amf_prop_k(b, k); amf_num(b, v); }
static void amf_prop_bool(ByteBuf *b, const char *k, bool v) { amf_prop_k(b, k); amf_bool(b, v); }
static void amf_obj_end(ByteBuf *b) { uint8_t e[3] = { 0, 0, 9 }; bb_bytes(b, e, 3); }

static void build_chunked(ByteBuf *out, uint8_t csid, uint32_t ts, uint8_t mtype, uint32_t sid, const uint8_t *payload, size_t plen, size_t csize) {
    out->len = 0;
    bool ext = ts >= 0xFFFFFFu;
    uint32_t ts_hdr = ext ? 0xFFFFFFu : ts;
    bb_u8(out, csid & 0x3Fu);
    bb_u24be(out, ts_hdr);
    bb_u24be(out, (uint32_t)plen);
    bb_u8(out, mtype);
    bb_u32le(out, sid);
    if (ext) bb_u32be(out, ts);
    size_t off = 0;
    while (off < plen) {
        if (off > 0) {
            bb_u8(out, (uint8_t)(0xC0u | (csid & 0x3Fu)));
            if (ext) bb_u32be(out, ts);
        }
        size_t take = (plen - off) < csize ? (plen - off) : csize;
        bb_bytes(out, payload + off, take);
        off += take;
    }
}

typedef struct RtmpTransport {
    bool is_tls;
    SOCKET sock;
    uint64_t tls_h;
} RtmpTransport;

static bool tr_connect(RtmpTransport *t, const RtmpUrl *ep) {
    memset(t, 0, sizeof(*t));
    t->is_tls = ep->is_tls;
    t->sock = INVALID_SOCKET;
    if (ep->is_tls) {
        return bc_tls_connect_raw(ep->host, ep->port, &t->tls_h) == 0;
    }
    WSADATA wsa;
    (void)WSAStartup(MAKEWORD(2, 2), &wsa);
    char pstr[16];
    snprintf(pstr, sizeof(pstr), "%u", (unsigned)ep->port);
    struct addrinfo hints = {0};
    hints.ai_family = AF_UNSPEC;
    hints.ai_socktype = SOCK_STREAM;
    hints.ai_protocol = IPPROTO_TCP;
    struct addrinfo *res = NULL;
    if (getaddrinfo(ep->host, pstr, &hints, &res) != 0 || !res) {
        bc_set_last_error("RTMP DNS lookup failed");
        return false;
    }
    for (struct addrinfo *ai = res; ai; ai = ai->ai_next) {
        SOCKET s = socket(ai->ai_family, ai->ai_socktype, ai->ai_protocol);
        if (s == INVALID_SOCKET) continue;
        DWORD tv = 10000;
        setsockopt(s, SOL_SOCKET, SO_RCVTIMEO, (const char *)&tv, sizeof(tv));
        setsockopt(s, SOL_SOCKET, SO_SNDTIMEO, (const char *)&tv, sizeof(tv));
        BOOL nd = TRUE;
        setsockopt(s, IPPROTO_TCP, TCP_NODELAY, (const char *)&nd, sizeof(nd));
        int sndbuf = 524288;
        setsockopt(s, SOL_SOCKET, SO_SNDBUF, (const char *)&sndbuf, sizeof(sndbuf));
        int rcvbuf = 65536;
        setsockopt(s, SOL_SOCKET, SO_RCVBUF, (const char *)&rcvbuf, sizeof(rcvbuf));
        if (connect(s, ai->ai_addr, (int)ai->ai_addrlen) == 0) {
            t->sock = s;
            break;
        }
        closesocket(s);
    }
    freeaddrinfo(res);
    if (t->sock == INVALID_SOCKET) {
        bc_set_last_error("RTMP TCP connect failed");
        return false;
    }
    return true;
}

static bool tr_write_all(RtmpTransport *t, const uint8_t *buf, size_t len) {
    if (t->is_tls) return bc_tls_write_all(t->tls_h, buf, len) == 0;
    size_t off = 0;
    while (off < len) {
        int n = send(t->sock, (const char *)(buf + off), (int)(len - off), 0);
        if (n <= 0) { bc_set_last_error("RTMP write failed"); return false; }
        off += (size_t)n;
    }
    return true;
}

static bool tr_read_exact(RtmpTransport *t, uint8_t *buf, size_t len) {
    if (t->is_tls) return bc_tls_read_exact(t->tls_h, buf, len) == 0;
    size_t off = 0;
    while (off < len) {
        int n = recv(t->sock, (char *)(buf + off), (int)(len - off), 0);
        if (n <= 0) { bc_set_last_error("RTMP read failed"); return false; }
        off += (size_t)n;
    }
    return true;
}

static void tr_try_drain(RtmpTransport *t) {
    if (t->is_tls) {
        bc_tls_try_drain(t->tls_h);
    } else if (t->sock != INVALID_SOCKET) {
        DWORD tv = 150;
        setsockopt(t->sock, SOL_SOCKET, SO_RCVTIMEO, (const char *)&tv, sizeof(tv));
        char tmp[1024];
        (void)recv(t->sock, tmp, sizeof(tmp), 0);
    }
}

static void tr_poll_drain(RtmpTransport *t) {
    if (t->is_tls) {
        bc_tls_poll_drain(t->tls_h);
    } else if (t->sock != INVALID_SOCKET) {
        fd_set rfds;
        FD_ZERO(&rfds);
        FD_SET(t->sock, &rfds);
        struct timeval tv = { 0, 0 };
        if (select(0, &rfds, NULL, NULL, &tv) > 0) {
            char tmp[2048];
            (void)recv(t->sock, tmp, sizeof(tmp), 0);
        }
    }
}

static void tr_close(RtmpTransport *t) {
    if (t->is_tls && t->tls_h != 0) {
        bc_tls_close(t->tls_h);
        t->tls_h = 0;
    } else if (t->sock != INVALID_SOCKET && t->sock != 0) {
        closesocket(t->sock);
        t->sock = INVALID_SOCKET;
    }
}

typedef struct RtmpOutPkt {
    uint32_t track_id;
    uint32_t dts_ms;
    uint64_t enqueue_ms;
    bool keyframe;
    uint8_t *data;
    size_t len;
} RtmpOutPkt;

typedef struct RtmpPub {
    bool in_use;
    uint64_t id;
    volatile LONG stop;
    volatile LONG state;
    volatile LONG kbps;
    volatile LONGLONG dropped;
    volatile LONGLONG bytes_sent;
    RtmpUrl ep;
    uint32_t codec;
    uint32_t width;
    uint32_t height;
    uint32_t fps;
    uint32_t bitrate_kbps;
    volatile LONG delay_ms;
    SRWLOCK lock;
    CONDITION_VARIABLE cv;
    bool need_keyframe;
    uint8_t vcfg[256];
    size_t vcfg_len;
    RtmpOutPkt queue[RTMP_MAX_QUEUE];
    size_t q_head;
    size_t q_count;
    HANDLE thread;
} RtmpPub;

static SRWLOCK g_rtmp_lock = SRWLOCK_INIT;
static RtmpPub *g_rtmp_slots[BC_MAX_RTMP] = {0};
static uint64_t g_next_rtmp_id = 1;

static bool do_rtmp_handshake(RtmpTransport *tr, const RtmpPub *p) {
    uint8_t c0c1[1537] = {0};
    c0c1[0] = 3;
    uint64_t rng = 0x517CC1B727220A95ULL;
    for (size_t i = 9; i < 1537; i++) {
        rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17;
        c0c1[i] = (uint8_t)(rng & 0xFF);
    }
    if (!tr_write_all(tr, c0c1, sizeof(c0c1))) return false;
    uint8_t s0s1s2[1 + 1536 + 1536];
    if (!tr_read_exact(tr, s0s1s2, sizeof(s0s1s2))) return false;
    if (s0s1s2[0] != 3) { bc_set_last_error("RTMP version mismatch"); return false; }
    if (!tr_write_all(tr, s0s1s2 + 1, 1536)) return false;

    ByteBuf cmd = {0};
    ByteBuf wire = {0};
    bool ok = true;

    bb_u32be(&cmd, RTMP_CHUNK_OUT);
    build_chunked(&wire, 2, 0, 1, 0, cmd.data, cmd.len, 128);
    ok = tr_write_all(tr, wire.data, wire.len);

    if (ok) {
        cmd.len = 0;
        amf_str(&cmd, "connect");
        amf_num(&cmd, 1.0);
        bb_u8(&cmd, 0x03);
        amf_prop_str(&cmd, "app", p->ep.app);
        amf_prop_str(&cmd, "type", "nonprivate");
        amf_prop_str(&cmd, "flashVer", "FMLE/3.0 (compatible; vein/0.1)");
        amf_prop_str(&cmd, "tcUrl", p->ep.tc_url);
        amf_prop_bool(&cmd, "fpad", false);
        amf_prop_num(&cmd, "audioCodecs", 1024.0);
        amf_prop_num(&cmd, "videoCodecs", 128.0);
        amf_obj_end(&cmd);
        build_chunked(&wire, 3, 0, 20, 0, cmd.data, cmd.len, RTMP_CHUNK_OUT);
        ok = tr_write_all(tr, wire.data, wire.len);
    }
    if (ok) {
        cmd.len = 0;
        amf_str(&cmd, "releaseStream"); amf_num(&cmd, 2.0); amf_null(&cmd); amf_str(&cmd, p->ep.key);
        build_chunked(&wire, 3, 0, 20, 0, cmd.data, cmd.len, RTMP_CHUNK_OUT);
        ok = tr_write_all(tr, wire.data, wire.len);
    }
    if (ok) {
        cmd.len = 0;
        amf_str(&cmd, "FCPublish"); amf_num(&cmd, 3.0); amf_null(&cmd); amf_str(&cmd, p->ep.key);
        build_chunked(&wire, 3, 0, 20, 0, cmd.data, cmd.len, RTMP_CHUNK_OUT);
        ok = tr_write_all(tr, wire.data, wire.len);
    }
    if (ok) {
        cmd.len = 0;
        amf_str(&cmd, "createStream"); amf_num(&cmd, 4.0); amf_null(&cmd);
        build_chunked(&wire, 3, 0, 20, 0, cmd.data, cmd.len, RTMP_CHUNK_OUT);
        ok = tr_write_all(tr, wire.data, wire.len);
    }
    if (ok) {
        tr_try_drain(tr);
        cmd.len = 0;
        amf_str(&cmd, "publish"); amf_num(&cmd, 5.0); amf_null(&cmd); amf_str(&cmd, p->ep.key); amf_str(&cmd, "live");
        build_chunked(&wire, 3, 0, 20, 1, cmd.data, cmd.len, RTMP_CHUNK_OUT);
        ok = tr_write_all(tr, wire.data, wire.len);
    }
    if (ok) {
        cmd.len = 0;
        amf_str(&cmd, "@setDataFrame");
        amf_str(&cmd, "onMetaData");
        bb_u8(&cmd, 0x08);
        bb_u32be(&cmd, 7);
        amf_prop_num(&cmd, "width", (double)p->width);
        amf_prop_num(&cmd, "height", (double)p->height);
        amf_prop_num(&cmd, "framerate", (double)p->fps);
        amf_prop_num(&cmd, "videodatarate", (double)p->bitrate_kbps);
        amf_prop_num(&cmd, "audiodatarate", 192.0);
        amf_prop_num(&cmd, "audiosamplerate", 48000.0);
        amf_prop_bool(&cmd, "stereo", true);
        amf_obj_end(&cmd);
        build_chunked(&wire, 4, 0, 18, 1, cmd.data, cmd.len, RTMP_CHUNK_OUT);
        ok = tr_write_all(tr, wire.data, wire.len);
    }
    free(cmd.data);
    free(wire.data);
    return ok;
}

static DWORD WINAPI rtmp_worker(LPVOID param) {
    RtmpPub *p = (RtmpPub *)param;
    (void)SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL);
    RtmpTransport tr = {0};
    if (!tr_connect(&tr, &p->ep) || !do_rtmp_handshake(&tr, p)) {
        tr_close(&tr);
        InterlockedExchange(&p->state, 3);
        return 0;
    }
    ByteBuf flv = {0};
    ByteBuf wire = {0};
    bool sent_v_seq = false;
    bool sent_a_seq = false;
    bool sent_first_key = false;
    bool has_base_ts = false;
    bool promoted_live = false;
    DWORD live_verify_t0 = 0;
    uint32_t base_ts = 0;
    uint32_t poll_ctr = 0;
    DWORD win_t0 = GetTickCount();
    uint64_t win_bytes = 0;

    while (!InterlockedCompareExchange(&p->stop, 0, 0)) {
        if ((++poll_ctr & 15u) == 0u) {
            tr_poll_drain(&tr);
        }
        if (!sent_v_seq) {
            uint8_t vc[256];
            size_t vcl = 0;
            AcquireSRWLockShared(&p->lock);
            vcl = p->vcfg_len;
            if (vcl > 0) memcpy(vc, p->vcfg, vcl);
            ReleaseSRWLockShared(&p->lock);
            if (vcl > 0) {
                flv.len = 0;
                if (p->codec == 1) { bb_u8(&flv, 0x90); bb_bytes(&flv, (const uint8_t *)"hvc1", 4); }
                else if (p->codec == 2) { bb_u8(&flv, 0x90); bb_bytes(&flv, (const uint8_t *)"av01", 4); }
                else { uint8_t h[5] = { 0x17, 0, 0, 0, 0 }; bb_bytes(&flv, h, 5); }
                bb_bytes(&flv, vc, vcl);
                build_chunked(&wire, 6, 0, 9, 1, flv.data, flv.len, RTMP_CHUNK_OUT);
                if (!tr_write_all(&tr, wire.data, wire.len)) { InterlockedExchange(&p->state, 3); break; }
                sent_v_seq = true;
            }
        }
        if (!sent_a_seq) {
            uint8_t aseq[4] = { 0xAF, 0x00, 0x11, 0x90 };
            build_chunked(&wire, 4, 0, 8, 1, aseq, 4, RTMP_CHUNK_OUT);
            if (!tr_write_all(&tr, wire.data, wire.len)) { InterlockedExchange(&p->state, 3); break; }
            sent_a_seq = true;
        }

        RtmpOutPkt pkt = {0};
        bool has_pkt = false;
        AcquireSRWLockExclusive(&p->lock);
        if (p->q_count == 0 && !InterlockedCompareExchange(&p->stop, 0, 0)) {
            SleepConditionVariableSRW(&p->cv, &p->lock, 15, 0);
        }
        if (p->q_count > 0) {
            uint32_t dms = (uint32_t)InterlockedCompareExchange(&p->delay_ms, 0, 0);
            uint64_t now_ms = GetTickCount64();
            if (dms > 0 && now_ms < p->queue[p->q_head].enqueue_ms + (uint64_t)dms) {
                SleepConditionVariableSRW(&p->cv, &p->lock, 15, 0);
                ReleaseSRWLockExclusive(&p->lock);
                continue;
            }
            pkt = p->queue[p->q_head];
            p->queue[p->q_head].data = NULL;
            p->q_head = (p->q_head + 1) % RTMP_MAX_QUEUE;
            p->q_count--;
            has_pkt = true;
            if (p->need_keyframe) {
                sent_first_key = false;
                p->need_keyframe = false;
            }
        }
        ReleaseSRWLockExclusive(&p->lock);

        if (!has_pkt) {
            continue;
        }

        bool ok = true;
        bool wrote = false;
        if (pkt.track_id == 1) {
            if (sent_v_seq) {
                if (!sent_first_key) {
                    if (!pkt.keyframe) {
                        free(pkt.data);
                        continue;
                    }
                    sent_first_key = true;
                }
                if (!has_base_ts) {
                    base_ts = pkt.dts_ms;
                    has_base_ts = true;
                }
                uint32_t ts = pkt.dts_ms >= base_ts ? (pkt.dts_ms - base_ts) : 0u;
                flv.len = 0;
                if (p->codec == 1) {
                    bb_u8(&flv, (uint8_t)(0x80u | ((pkt.keyframe ? 1u : 2u) << 4) | 0x01u));
                    bb_bytes(&flv, (const uint8_t *)"hvc1", 4);
                    bb_u24be(&flv, 0);
                } else if (p->codec == 2) {
                    bb_u8(&flv, (uint8_t)(0x80u | ((pkt.keyframe ? 1u : 2u) << 4) | 0x03u));
                    bb_bytes(&flv, (const uint8_t *)"av01", 4);
                } else {
                    bb_u8(&flv, pkt.keyframe ? 0x17 : 0x27);
                    bb_u8(&flv, 0x01);
                    bb_u24be(&flv, 0);
                }
                bb_bytes(&flv, pkt.data, pkt.len);
                build_chunked(&wire, 6, ts, 9, 1, flv.data, flv.len, RTMP_CHUNK_OUT);
                ok = tr_write_all(&tr, wire.data, wire.len);
                wrote = true;
            }
        } else if (sent_first_key) {
            if (!has_base_ts) {
                base_ts = pkt.dts_ms;
                has_base_ts = true;
            }
            uint32_t ts = pkt.dts_ms >= base_ts ? (pkt.dts_ms - base_ts) : 0u;
            flv.len = 0;
            bb_u8(&flv, 0xAF);
            bb_u8(&flv, 0x01);
            bb_bytes(&flv, pkt.data, pkt.len);
            build_chunked(&wire, 4, ts, 8, 1, flv.data, flv.len, RTMP_CHUNK_OUT);
            ok = tr_write_all(&tr, wire.data, wire.len);
            wrote = true;
        }
        free(pkt.data);
        if (!ok) {
            InterlockedExchange(&p->state, 3);
            break;
        }
        if (wrote) {
            InterlockedAdd64(&p->bytes_sent, (LONGLONG)wire.len);
            win_bytes += wire.len;
            if (!promoted_live && sent_v_seq && sent_a_seq && sent_first_key) {
                if (live_verify_t0 == 0) {
                    live_verify_t0 = GetTickCount();
                } else if ((GetTickCount() - live_verify_t0) >= 1500u) {
                    promoted_live = true;
                    InterlockedExchange(&p->state, 2);
                }
            }
        }
        DWORD dt = GetTickCount() - win_t0;
        if (dt >= 1000) {
            LONG kbps = (LONG)((win_bytes * 8ULL) / (uint64_t)dt);
            InterlockedExchange(&p->kbps, kbps);
            win_bytes = 0;
            win_t0 = GetTickCount();
        }
    }

    free(flv.data);
    free(wire.data);
    tr_close(&tr);
    return 0;
}

static RtmpPub *find_rtmp_locked(uint64_t handle) {
    for (int i = 0; i < BC_MAX_RTMP; i++) {
        if (g_rtmp_slots[i] && g_rtmp_slots[i]->id == handle) return g_rtmp_slots[i];
    }
    return NULL;
}

int32_t bc_rtmp_start(
    const uint8_t *url_ptr, size_t url_len,
    const uint8_t *key_ptr, size_t key_len,
    uint32_t codec, uint32_t width, uint32_t height, uint32_t fps, uint32_t bitrate_kbps,
    uint64_t *out_handle
) {
    if (!url_ptr || !out_handle || url_len == 0 || url_len >= 511) return BC_ERR_NULL;
    char url[512];
    memcpy(url, url_ptr, url_len);
    url[url_len] = '\0';
    char key[256] = {0};
    if (key_ptr && key_len > 0) {
        size_t kl = key_len < 255 ? key_len : 255;
        memcpy(key, key_ptr, kl);
        key[kl] = '\0';
    }
    RtmpPub *p = (RtmpPub *)calloc(1, sizeof(RtmpPub));
    if (!p) return BC_ERR_FAILED;
    if (!parse_url(url, key, &p->ep)) {
        free(p);
        bc_set_last_error("Invalid RTMP URL or empty stream key");
        return BC_ERR_FAILED;
    }
    p->codec = codec;
    p->width = width;
    p->height = height;
    p->fps = fps;
    p->bitrate_kbps = bitrate_kbps;
    p->state = 1;
    InitializeSRWLock(&p->lock);
    InitializeConditionVariable(&p->cv);

    AcquireSRWLockExclusive(&g_rtmp_lock);
    int slot = -1;
    for (int i = 0; i < BC_MAX_RTMP; i++) {
        if (!g_rtmp_slots[i]) { slot = i; break; }
    }
    if (slot < 0) {
        ReleaseSRWLockExclusive(&g_rtmp_lock);
        free(p);
        return BC_ERR_FAILED;
    }
    p->id = g_next_rtmp_id++;
    g_rtmp_slots[slot] = p;
    ReleaseSRWLockExclusive(&g_rtmp_lock);

    p->thread = CreateThread(NULL, 0, rtmp_worker, p, 0, NULL);
    *out_handle = p->id;
    return 0;
}

int32_t bc_rtmp_set_video_config(uint64_t handle, const uint8_t *ptr, size_t len) {
    if (!ptr || len == 0 || len > 256) return BC_ERR_NULL;
    AcquireSRWLockShared(&g_rtmp_lock);
    RtmpPub *p = find_rtmp_locked(handle);
    if (!p) { ReleaseSRWLockShared(&g_rtmp_lock); return BC_ERR_BAD_HANDLE; }
    AcquireSRWLockExclusive(&p->lock);
    memcpy(p->vcfg, ptr, len);
    p->vcfg_len = len;
    ReleaseSRWLockExclusive(&p->lock);
    ReleaseSRWLockShared(&g_rtmp_lock);
    return 0;
}

int32_t bc_rtmp_set_delay(uint64_t handle, uint32_t delay_secs) {
    if (delay_secs > 60) delay_secs = 60;
    AcquireSRWLockShared(&g_rtmp_lock);
    RtmpPub *p = find_rtmp_locked(handle);
    if (!p) { ReleaseSRWLockShared(&g_rtmp_lock); return BC_ERR_BAD_HANDLE; }
    InterlockedExchange(&p->delay_ms, (LONG)(delay_secs * 1000u));
    ReleaseSRWLockShared(&g_rtmp_lock);
    return 0;
}

int32_t bc_rtmp_push_packet(uint64_t handle, uint32_t track_id, uint32_t dts_ms, bool keyframe, const uint8_t *ptr, size_t len) {
    if (!ptr || len == 0) return BC_ERR_NULL;
    AcquireSRWLockShared(&g_rtmp_lock);
    RtmpPub *p = find_rtmp_locked(handle);
    if (!p) { ReleaseSRWLockShared(&g_rtmp_lock); return BC_ERR_BAD_HANDLE; }
    AcquireSRWLockExclusive(&p->lock);
    if (p->q_count >= RTMP_MAX_QUEUE) {
        if (track_id == 1 && !keyframe) {
            p->need_keyframe = true;
            InterlockedIncrement64(&p->dropped);
            ReleaseSRWLockExclusive(&p->lock);
            ReleaseSRWLockShared(&g_rtmp_lock);
            return 0;
        }
        if (p->queue[p->q_head].track_id == 1) p->need_keyframe = true;
        free(p->queue[p->q_head].data);
        p->queue[p->q_head].data = NULL;
        p->q_head = (p->q_head + 1) % RTMP_MAX_QUEUE;
        p->q_count--;
        InterlockedIncrement64(&p->dropped);
    }
    uint8_t *cp = (uint8_t *)malloc(len);
    if (cp) {
        memcpy(cp, ptr, len);
        size_t idx = (p->q_head + p->q_count) % RTMP_MAX_QUEUE;
        p->queue[idx].track_id = track_id;
        p->queue[idx].dts_ms = dts_ms;
        p->queue[idx].enqueue_ms = GetTickCount64();
        p->queue[idx].keyframe = keyframe;
        p->queue[idx].data = cp;
        p->queue[idx].len = len;
        p->q_count++;
        WakeConditionVariable(&p->cv);
    }
    ReleaseSRWLockExclusive(&p->lock);
    ReleaseSRWLockShared(&g_rtmp_lock);
    return 0;
}

int32_t bc_rtmp_status(uint64_t handle, BcRtmpStatus *out) {
    if (!out) return BC_ERR_NULL;
    AcquireSRWLockShared(&g_rtmp_lock);
    RtmpPub *p = find_rtmp_locked(handle);
    if (!p) { ReleaseSRWLockShared(&g_rtmp_lock); return BC_ERR_BAD_HANDLE; }
    out->state = (uint32_t)InterlockedCompareExchange(&p->state, 0, 0);
    out->kbps = (uint32_t)InterlockedCompareExchange(&p->kbps, 0, 0);
    out->dropped_frames = (uint64_t)InterlockedCompareExchange64(&p->dropped, 0, 0);
    out->bytes_sent = (uint64_t)InterlockedCompareExchange64(&p->bytes_sent, 0, 0);
    ReleaseSRWLockShared(&g_rtmp_lock);
    return 0;
}

int32_t bc_rtmp_stop(uint64_t handle) {
    AcquireSRWLockExclusive(&g_rtmp_lock);
    RtmpPub *p = NULL;
    for (int i = 0; i < BC_MAX_RTMP; i++) {
        if (g_rtmp_slots[i] && g_rtmp_slots[i]->id == handle) {
            p = g_rtmp_slots[i];
            g_rtmp_slots[i] = NULL;
            break;
        }
    }
    ReleaseSRWLockExclusive(&g_rtmp_lock);
    if (!p) return BC_ERR_BAD_HANDLE;
    InterlockedExchange(&p->stop, 1);
    WakeAllConditionVariable(&p->cv);
    if (p->thread) {
        WaitForSingleObject(p->thread, 4000);
        CloseHandle(p->thread);
    }
    for (size_t i = 0; i < p->q_count; i++) {
        size_t idx = (p->q_head + i) % RTMP_MAX_QUEUE;
        free(p->queue[idx].data);
    }
    free(p);
    return 0;
}
