#include "bc_internal.h"
#include <winsock2.h>
#include <ws2tcpip.h>
#include <stdlib.h>

static SRWLOCK g_tt_lock = SRWLOCK_INIT;
static volatile LONG g_tt_state = 0;
static volatile LONG g_tt_cancel = 0;
static HANDLE g_tt_thread = NULL;
static HANDLE g_tt_proc = NULL;
static wchar_t g_tt_profile[512] = {0};
static char g_tt_cookies[16384] = {0};
static char g_tt_err[256] = {0};

static bool find_edge_exe(wchar_t *out, size_t cap) {
    const wchar_t *candidates[] = {
        L"C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe",
        L"C:\\Program Files\\Microsoft\\Edge\\Application\\msedge.exe",
    };
    for (int i = 0; i < 2; i++) {
        DWORD attr = GetFileAttributesW(candidates[i]);
        if (attr != INVALID_FILE_ATTRIBUTES && !(attr & FILE_ATTRIBUTE_DIRECTORY)) {
            wcsncpy_s(out, cap, candidates[i], _TRUNCATE);
            return true;
        }
    }
    DWORD n = SearchPathW(NULL, L"msedge.exe", NULL, (DWORD)cap, out, NULL);
    return n > 0 && n < cap;
}

static bool tcp_connect_local(uint16_t port, SOCKET *out_sock) {
    WSADATA wsa;
    WSAStartup(MAKEWORD(2, 2), &wsa);
    SOCKET s = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    if (s == INVALID_SOCKET) return false;
    DWORD tv = 2000;
    setsockopt(s, SOL_SOCKET, SO_RCVTIMEO, (const char *)&tv, sizeof(tv));
    setsockopt(s, SOL_SOCKET, SO_SNDTIMEO, (const char *)&tv, sizeof(tv));
    struct sockaddr_in addr;
    memset(&addr, 0, sizeof(addr));
    addr.sin_family = AF_INET;
    addr.sin_port = htons(port);
    addr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    if (connect(s, (struct sockaddr *)&addr, sizeof(addr)) != 0) {
        closesocket(s);
        return false;
    }
    *out_sock = s;
    return true;
}

static int http_get_local(uint16_t port, const char *path, char *buf, size_t cap) {
    SOCKET s = INVALID_SOCKET;
    if (!tcp_connect_local(port, &s)) return -1;
    char req[512];
    int req_len = snprintf(req, sizeof(req),
        "GET %s HTTP/1.1\r\nHost: 127.0.0.1:%u\r\nConnection: close\r\n\r\n",
        path, (unsigned)port);
    if (req_len <= 0 || send(s, req, req_len, 0) != req_len) {
        closesocket(s);
        return -1;
    }
    size_t total = 0;
    while (total + 1 < cap) {
        int r = recv(s, buf + total, (int)(cap - 1 - total), 0);
        if (r <= 0) break;
        total += (size_t)r;
    }
    buf[total] = '\0';
    closesocket(s);
    return (int)total;
}

static bool extract_json_string(const char *src, const char *key, char *out, size_t cap) {
    const char *p = strstr(src, key);
    if (!p) return false;
    p += strlen(key);
    while (*p == ' ' || *p == '\t' || *p == ':') p++;
    if (*p != '"') return false;
    p++;
    size_t i = 0;
    while (*p && *p != '"' && i + 1 < cap) {
        if (*p == '\\' && *(p + 1)) {
            p++;
        }
        out[i++] = *p++;
    }
    out[i] = '\0';
    return i > 0;
}

static bool ws_send_text(SOCKET s, const char *msg) {
    size_t len = strlen(msg);
    if (len > 125) return false;
    uint8_t frame[256];
    uint8_t mask[4] = { 0x37, 0xFA, 0x21, 0x3D };
    frame[0] = 0x81;
    frame[1] = (uint8_t)(0x80 | len);
    memcpy(frame + 2, mask, 4);
    for (size_t i = 0; i < len; i++) {
        frame[6 + i] = (uint8_t)msg[i] ^ mask[i & 3];
    }
    int total = (int)(6 + len);
    return send(s, (const char *)frame, total, 0) == total;
}

static bool recv_exact(SOCKET s, uint8_t *dst, size_t len) {
    size_t got = 0;
    while (got < len) {
        int r = recv(s, (char *)(dst + got), (int)(len - got), 0);
        if (r <= 0) return false;
        got += (size_t)r;
    }
    return true;
}

static int ws_recv_text(SOCKET s, char *out, size_t cap) {
    uint8_t hdr[2];
    if (!recv_exact(s, hdr, 2)) return -1;
    uint64_t plen = (uint64_t)(hdr[1] & 0x7F);
    bool masked = (hdr[1] & 0x80) != 0;
    if (plen == 126) {
        uint8_t ext[2];
        if (!recv_exact(s, ext, 2)) return -1;
        plen = ((uint64_t)ext[0] << 8) | ext[1];
    } else if (plen == 127) {
        uint8_t ext[8];
        if (!recv_exact(s, ext, 8)) return -1;
        plen = 0;
        for (int i = 0; i < 8; i++) plen = (plen << 8) | ext[i];
    }
    uint8_t mask[4] = {0};
    if (masked && !recv_exact(s, mask, 4)) return -1;
    size_t to_read = plen < cap - 1 ? (size_t)plen : cap - 1;
    size_t left = (size_t)plen;
    if (to_read > 0 && !recv_exact(s, (uint8_t *)out, to_read)) return -1;
    left -= to_read;
    if (masked) {
        for (size_t i = 0; i < to_read; i++) out[i] = (char)((uint8_t)out[i] ^ mask[i & 3]);
    }
    uint8_t sink[256];
    while (left > 0) {
        size_t chunk = left < sizeof(sink) ? left : sizeof(sink);
        if (!recv_exact(s, sink, chunk)) return -1;
        left -= chunk;
    }
    out[to_read] = '\0';
    return (int)to_read;
}

static bool extract_tiktok_session_cookies(const char *json, char *out, size_t cap) {
    bool has_session = false;
    size_t out_len = 0;
    out[0] = '\0';
    const char *p = json;
    while ((p = strstr(p, "\"name\"")) != NULL) {
        const char *obj_end = strchr(p, '}');
        if (!obj_end) break;
        size_t obj_len = (size_t)(obj_end - p);
        if (obj_len > 2048) {
            p = obj_end + 1;
            continue;
        }
        char obj[2050];
        memcpy(obj, p, obj_len);
        obj[obj_len] = '\0';
        char name[128] = {0}, val[1024] = {0}, dom[128] = {0};
        if (extract_json_string(obj, "\"name\"", name, sizeof(name)) &&
            extract_json_string(obj, "\"value\"", val, sizeof(val)) &&
            extract_json_string(obj, "\"domain\"", dom, sizeof(dom))) {
            if (strstr(dom, "tiktok.com") && name[0] && val[0]) {
                if (strcmp(name, "sessionid") == 0 || strcmp(name, "sessionid_ss") == 0) {
                    has_session = true;
                }
                int added = snprintf(out + out_len, cap - out_len, "%s%s=%s",
                    out_len > 0 ? "; " : "", name, val);
                if (added > 0 && out_len + (size_t)added < cap) {
                    out_len += (size_t)added;
                }
            }
        }
        p = obj_end + 1;
    }
    return has_session;
}

static DWORD WINAPI tiktok_login_worker(LPVOID unused) {
    (void)unused;
    wchar_t port_path[600];
    _snwprintf_s(port_path, 600, _TRUNCATE, L"%s\\DevToolsActivePort", g_tt_profile);

    uint16_t port = 0;
    for (int tries = 0; tries < 120 && !InterlockedCompareExchange(&g_tt_cancel, 0, 0); tries++) {
        HANDLE hf = CreateFileW(port_path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, NULL);
        if (hf != INVALID_HANDLE_VALUE) {
            char pbuf[128] = {0};
            DWORD rd = 0;
            ReadFile(hf, pbuf, sizeof(pbuf) - 1, &rd, NULL);
            CloseHandle(hf);
            int pv = atoi(pbuf);
            if (pv > 0 && pv < 65536) {
                char probe[1024];
                if (http_get_local((uint16_t)pv, "/json/version", probe, sizeof(probe)) > 0) {
                    port = (uint16_t)pv;
                    break;
                }
            }
        }
        Sleep(200);
    }

    if (port == 0 || InterlockedCompareExchange(&g_tt_cancel, 0, 0)) {
        if (!InterlockedCompareExchange(&g_tt_cancel, 0, 0)) {
            AcquireSRWLockExclusive(&g_tt_lock);
            snprintf(g_tt_err, sizeof(g_tt_err), "Edge debug port timed out");
            ReleaseSRWLockExclusive(&g_tt_lock);
            InterlockedExchange(&g_tt_state, 3);
        }
        return 0;
    }

    char list_buf[16384];
    char ws_url[512] = {0};
    for (int tries = 0; tries < 20 && !InterlockedCompareExchange(&g_tt_cancel, 0, 0); tries++) {
        if (http_get_local(port, "/json/list", list_buf, sizeof(list_buf)) > 0) {
            if (extract_json_string(list_buf, "\"webSocketDebuggerUrl\"", ws_url, sizeof(ws_url))) {
                break;
            }
        }
        Sleep(250);
    }

    const char *ws_path = strstr(ws_url, "/devtools/");
    if (!ws_path || InterlockedCompareExchange(&g_tt_cancel, 0, 0)) {
        AcquireSRWLockExclusive(&g_tt_lock);
        snprintf(g_tt_err, sizeof(g_tt_err), "Edge WebSocket target missing");
        ReleaseSRWLockExclusive(&g_tt_lock);
        InterlockedExchange(&g_tt_state, 3);
        return 0;
    }

    SOCKET ws = INVALID_SOCKET;
    if (!tcp_connect_local(port, &ws)) {
        AcquireSRWLockExclusive(&g_tt_lock);
        snprintf(g_tt_err, sizeof(g_tt_err), "Failed to connect to Edge CDP");
        ReleaseSRWLockExclusive(&g_tt_lock);
        InterlockedExchange(&g_tt_state, 3);
        return 0;
    }

    char hs[1024];
    int hs_len = snprintf(hs, sizeof(hs),
        "GET %s HTTP/1.1\r\n"
        "Host: 127.0.0.1:%u\r\n"
        "Upgrade: websocket\r\n"
        "Connection: Upgrade\r\n"
        "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n"
        "Sec-WebSocket-Version: 13\r\n\r\n",
        ws_path, (unsigned)port);
    send(ws, hs, hs_len, 0);

    char hs_resp[1024] = {0};
    int hr = recv(ws, hs_resp, sizeof(hs_resp) - 1, 0);
    if (hr <= 0 || !strstr(hs_resp, "101")) {
        closesocket(ws);
        AcquireSRWLockExclusive(&g_tt_lock);
        snprintf(g_tt_err, sizeof(g_tt_err), "CDP WebSocket upgrade failed");
        ReleaseSRWLockExclusive(&g_tt_lock);
        InterlockedExchange(&g_tt_state, 3);
        return 0;
    }

    static char msg_buf[131072];
    static char ck_buf[16384];
    uint32_t req_id = 1;
    while (!InterlockedCompareExchange(&g_tt_cancel, 0, 0)) {
        char cmd[96];
        snprintf(cmd, sizeof(cmd), "{\"id\":%u,\"method\":\"Network.getAllCookies\"}", req_id++);
        if (!ws_send_text(ws, cmd)) break;
        int n = ws_recv_text(ws, msg_buf, sizeof(msg_buf));
        if (n <= 0) break;
        if (extract_tiktok_session_cookies(msg_buf, ck_buf, sizeof(ck_buf))) {
            AcquireSRWLockExclusive(&g_tt_lock);
            snprintf(g_tt_cookies, sizeof(g_tt_cookies), "%s", ck_buf);
            g_tt_err[0] = '\0';
            ReleaseSRWLockExclusive(&g_tt_lock);
            InterlockedExchange(&g_tt_state, 2);
            closesocket(ws);
            return 0;
        }
        Sleep(1200);
    }

    closesocket(ws);
    if (!InterlockedCompareExchange(&g_tt_cancel, 0, 0)) {
        InterlockedExchange(&g_tt_state, 0);
    }
    return 0;
}

bool bc_tiktok_login_start(const uint8_t *profile_ptr, size_t profile_len) {
    bc_tiktok_login_cancel();
    if (!profile_ptr || profile_len == 0) return false;
    char p_utf8[512] = {0};
    size_t cpy = profile_len < sizeof(p_utf8) - 1 ? profile_len : sizeof(p_utf8) - 1;
    memcpy(p_utf8, profile_ptr, cpy);
    MultiByteToWideChar(CP_UTF8, 0, p_utf8, -1, g_tt_profile, 512);
    CreateDirectoryW(g_tt_profile, NULL);

    wchar_t old_port[600];
    _snwprintf_s(old_port, 600, _TRUNCATE, L"%s\\DevToolsActivePort", g_tt_profile);
    DeleteFileW(old_port);

    wchar_t edge[512] = {0};
    if (!find_edge_exe(edge, 512)) {
        AcquireSRWLockExclusive(&g_tt_lock);
        snprintf(g_tt_err, sizeof(g_tt_err), "Microsoft Edge not found");
        ReleaseSRWLockExclusive(&g_tt_lock);
        InterlockedExchange(&g_tt_state, 3);
        return false;
    }

    SetEnvironmentVariableW(L"__COMPAT_LAYER", NULL);
    wchar_t cmd[1536];
    _snwprintf_s(cmd, 1536, _TRUNCATE,
        L"\"%s\" --user-data-dir=\"%s\" --remote-debugging-port=0 --no-first-run --no-default-browser-check --disable-extensions --disable-background-mode --disable-sync --window-size=620,860 --app=https://www.tiktok.com/login",
        edge, g_tt_profile);

    STARTUPINFOW si = {0};
    PROCESS_INFORMATION pi = {0};
    si.cb = sizeof(si);
    if (!CreateProcessW(edge, cmd, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) {
        AcquireSRWLockExclusive(&g_tt_lock);
        snprintf(g_tt_err, sizeof(g_tt_err), "Failed to launch Microsoft Edge");
        ReleaseSRWLockExclusive(&g_tt_lock);
        InterlockedExchange(&g_tt_state, 3);
        return false;
    }
    CloseHandle(pi.hThread);
    g_tt_proc = pi.hProcess;
    InterlockedExchange(&g_tt_cancel, 0);
    InterlockedExchange(&g_tt_state, 1);
    g_tt_thread = CreateThread(NULL, 0, tiktok_login_worker, NULL, 0, NULL);
    return g_tt_thread != NULL;
}

uint32_t bc_tiktok_login_poll(uint32_t *out_state, uint8_t *out_buf, size_t out_cap) {
    uint32_t st = (uint32_t)InterlockedCompareExchange(&g_tt_state, 0, 0);
    if (out_state) *out_state = st;
    if (!out_buf || out_cap == 0) return 0;
    uint32_t n = 0;
    AcquireSRWLockShared(&g_tt_lock);
    const char *src = st == 2 ? g_tt_cookies : (st == 3 ? g_tt_err : "");
    size_t len = strlen(src);
    if (len >= out_cap) len = out_cap - 1;
    if (len > 0) memcpy(out_buf, src, len);
    out_buf[len] = '\0';
    n = (uint32_t)len;
    ReleaseSRWLockShared(&g_tt_lock);
    return n;
}

void bc_tiktok_login_cancel(void) {
    InterlockedExchange(&g_tt_cancel, 1);
    if (g_tt_thread) {
        WaitForSingleObject(g_tt_thread, 3000);
        CloseHandle(g_tt_thread);
        g_tt_thread = NULL;
    }
    if (g_tt_proc) {
        TerminateProcess(g_tt_proc, 0);
        CloseHandle(g_tt_proc);
        g_tt_proc = NULL;
    }
    AcquireSRWLockExclusive(&g_tt_lock);
    g_tt_cookies[0] = '\0';
    g_tt_err[0] = '\0';
    ReleaseSRWLockExclusive(&g_tt_lock);
    InterlockedExchange(&g_tt_state, 0);
}
