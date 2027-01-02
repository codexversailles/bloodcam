#include "bc_internal.h"
#include <winsock2.h>
#include <ws2tcpip.h>
#include <wincrypt.h>
#include <wincodec.h>
#include <stdlib.h>

static SRWLOCK g_br_lock = SRWLOCK_INIT;
static volatile LONG g_br_cancel = 0;
static HANDLE g_br_thread = NULL;
static HANDLE g_br_job = NULL;
static HANDLE g_br_proc = NULL;
static char g_br_url[512] = {0};
static uint32_t g_br_req_w = 1280;
static uint32_t g_br_req_h = 720;
static uint8_t *g_br_bgra = NULL;
static size_t g_br_bgra_cap = 0;
static uint32_t g_br_w = 0;
static uint32_t g_br_h = 0;

static bool br_find_browser(wchar_t *out, size_t cap) {
    const wchar_t *candidates[] = {
        L"C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe",
        L"C:\\Program Files\\Microsoft\\Edge\\Application\\msedge.exe",
        L"C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe",
        L"C:\\Program Files (x86)\\Google\\Chrome\\Application\\chrome.exe",
    };
    for (int i = 0; i < 4; i++) {
        DWORD attr = GetFileAttributesW(candidates[i]);
        if (attr != INVALID_FILE_ATTRIBUTES && !(attr & FILE_ATTRIBUTE_DIRECTORY)) {
            wcsncpy_s(out, cap, candidates[i], _TRUNCATE);
            return true;
        }
    }
    DWORD n = SearchPathW(NULL, L"msedge.exe", NULL, (DWORD)cap, out, NULL);
    if (n > 0 && n < cap) return true;
    n = SearchPathW(NULL, L"chrome.exe", NULL, (DWORD)cap, out, NULL);
    return n > 0 && n < cap;
}

static bool br_tcp_local(uint16_t port, SOCKET *out_sock) {
    WSADATA wsa;
    WSAStartup(MAKEWORD(2, 2), &wsa);
    SOCKET s = socket(AF_INET, SOCK_STREAM, IPPROTO_TCP);
    if (s == INVALID_SOCKET) return false;
    DWORD tv = 3000;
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

static int br_http_get(uint16_t port, const char *path, char *buf, size_t cap) {
    SOCKET s = INVALID_SOCKET;
    if (!br_tcp_local(port, &s)) return -1;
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

static bool br_json_str(const char *src, const char *key, char *out, size_t cap) {
    const char *p = strstr(src, key);
    if (!p) return false;
    p += strlen(key);
    while (*p == ' ' || *p == '\t' || *p == ':') p++;
    if (*p != '"') return false;
    p++;
    size_t i = 0;
    while (*p && *p != '"' && i + 1 < cap) {
        if (*p == '\\' && *(p + 1)) p++;
        out[i++] = *p++;
    }
    out[i] = '\0';
    return i > 0;
}

static bool br_json_u32(const char *src, const char *key, uint32_t *out) {
    const char *p = strstr(src, key);
    if (!p) return false;
    p += strlen(key);
    while (*p == ' ' || *p == '\t' || *p == ':') p++;
    if (*p < '0' || *p > '9') return false;
    *out = (uint32_t)strtoul(p, NULL, 10);
    return true;
}

static bool br_ws_send(SOCKET s, const char *msg) {
    size_t len = strlen(msg);
    if (len > 65535) return false;
    uint8_t hdr[10];
    size_t hlen = 0;
    uint8_t mask[4] = { 0x5A, 0xA5, 0x3C, 0xC3 };
    hdr[0] = 0x81;
    if (len <= 125) {
        hdr[1] = (uint8_t)(0x80 | len);
        hlen = 2;
    } else {
        hdr[1] = 0x80 | 126;
        hdr[2] = (uint8_t)((len >> 8) & 0xFF);
        hdr[3] = (uint8_t)(len & 0xFF);
        hlen = 4;
    }
    memcpy(hdr + hlen, mask, 4);
    hlen += 4;
    uint8_t *frame = (uint8_t *)malloc(hlen + len);
    if (!frame) return false;
    memcpy(frame, hdr, hlen);
    for (size_t i = 0; i < len; i++) frame[hlen + i] = (uint8_t)msg[i] ^ mask[i & 3];
    int total = (int)(hlen + len);
    bool ok = send(s, (const char *)frame, total, 0) == total;
    free(frame);
    return ok;
}

static bool br_recv_exact(SOCKET s, uint8_t *dst, size_t len) {
    size_t got = 0;
    while (got < len) {
        int r = recv(s, (char *)(dst + got), (int)(len - got), 0);
        if (r <= 0) return false;
        got += (size_t)r;
    }
    return true;
}

static int br_ws_recv(SOCKET s, char *out, size_t cap) {
    uint8_t hdr[2];
    if (!br_recv_exact(s, hdr, 2)) return -1;
    uint64_t plen = (uint64_t)(hdr[1] & 0x7F);
    bool masked = (hdr[1] & 0x80) != 0;
    if (plen == 126) {
        uint8_t ext[2];
        if (!br_recv_exact(s, ext, 2)) return -1;
        plen = ((uint64_t)ext[0] << 8) | ext[1];
    } else if (plen == 127) {
        uint8_t ext[8];
        if (!br_recv_exact(s, ext, 8)) return -1;
        plen = 0;
        for (int i = 0; i < 8; i++) plen = (plen << 8) | ext[i];
    }
    uint8_t mask[4] = {0};
    if (masked && !br_recv_exact(s, mask, 4)) return -1;
    size_t to_read = plen < cap - 1 ? (size_t)plen : cap - 1;
    size_t left = (size_t)plen;
    size_t got = 0;
    while (got < to_read) {
        int r = recv(s, out + got, (int)(to_read - got), 0);
        if (r <= 0) return -1;
        got += (size_t)r;
        left -= (size_t)r;
    }
    if (masked) {
        for (size_t i = 0; i < got; i++) out[i] ^= mask[i & 3];
    }
    uint8_t dump[2048];
    while (left > 0) {
        size_t chunk = left < sizeof(dump) ? left : sizeof(dump);
        int r = recv(s, (char *)dump, (int)chunk, 0);
        if (r <= 0) break;
        left -= (size_t)r;
    }
    out[got] = '\0';
    return (int)got;
}

static bool br_decode_png_to_bgra(const uint8_t *png, size_t png_len) {
    IWICImagingFactory *fac = NULL;
    if (FAILED(CoCreateInstance(&CLSID_WICImagingFactory, NULL, CLSCTX_INPROC_SERVER, &IID_IWICImagingFactory, (void **)&fac))) {
        return false;
    }
    IWICStream *stream = NULL;
    IWICBitmapDecoder *dec = NULL;
    IWICBitmapFrameDecode *frame = NULL;
    IWICFormatConverter *conv = NULL;
    bool ok = false;
    if (SUCCEEDED(IWICImagingFactory_CreateStream(fac, &stream)) &&
        SUCCEEDED(IWICStream_InitializeFromMemory(stream, (WICInProcPointer)png, (DWORD)png_len)) &&
        SUCCEEDED(IWICImagingFactory_CreateDecoderFromStream(fac, (IStream *)stream, NULL, WICDecodeMetadataCacheOnLoad, &dec)) &&
        SUCCEEDED(IWICBitmapDecoder_GetFrame(dec, 0, &frame)) &&
        SUCCEEDED(IWICImagingFactory_CreateFormatConverter(fac, &conv)) &&
        SUCCEEDED(IWICFormatConverter_Initialize(conv, (IWICBitmapSource *)frame, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, NULL, 0.0, WICBitmapPaletteTypeCustom))) {
        UINT w = 0, h = 0;
        if (SUCCEEDED(IWICFormatConverter_GetSize(conv, &w, &h)) && w >= 2 && h >= 2 && w <= 3840 && h <= 2160) {
            size_t need = (size_t)w * (size_t)h * 4;
            AcquireSRWLockExclusive(&g_br_lock);
            if (need > g_br_bgra_cap) {
                uint8_t *nb = (uint8_t *)realloc(g_br_bgra, need);
                if (nb) {
                    g_br_bgra = nb;
                    g_br_bgra_cap = need;
                }
            }
            if (g_br_bgra && need <= g_br_bgra_cap) {
                if (SUCCEEDED(IWICFormatConverter_CopyPixels(conv, NULL, w * 4, (UINT)need, g_br_bgra))) {
                    g_br_w = w;
                    g_br_h = h;
                    ok = true;
                }
            }
            ReleaseSRWLockExclusive(&g_br_lock);
        }
    }
    if (conv) IWICFormatConverter_Release(conv);
    if (frame) IWICBitmapFrameDecode_Release(frame);
    if (dec) IWICBitmapDecoder_Release(dec);
    if (stream) IWICStream_Release(stream);
    if (fac) IWICImagingFactory_Release(fac);
    return ok;
}

static DWORD WINAPI browser_worker(LPVOID param) {
    (void)param;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    wchar_t prof[512] = {0};
    wchar_t appdata[400] = {0};
    DWORD an = GetEnvironmentVariableW(L"APPDATA", appdata, 400);
    if (an > 0 && an < 400) {
        _snwprintf_s(prof, 512, _TRUNCATE, L"%s\\vein\\browser-overlay", appdata);
    } else {
        _snwprintf_s(prof, 512, _TRUNCATE, L".\\browser-overlay");
    }
    CreateDirectoryW(prof, NULL);
    wchar_t port_file[600];
    _snwprintf_s(port_file, 600, _TRUNCATE, L"%s\\DevToolsActivePort", prof);
    DeleteFileW(port_file);

    uint16_t port = 0;
    for (int tries = 0; tries < 50 && !InterlockedCompareExchange(&g_br_cancel, 0, 0); tries++) {
        HANDLE hf = CreateFileW(port_file, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, NULL);
        if (hf != INVALID_HANDLE_VALUE) {
            char pbuf[64] = {0};
            DWORD got = 0;
            ReadFile(hf, pbuf, sizeof(pbuf) - 1, &got, NULL);
            CloseHandle(hf);
            int p = atoi(pbuf);
            if (p > 0 && p < 65536) { port = (uint16_t)p; break; }
        }
        Sleep(200);
    }
    if (port == 0 || InterlockedCompareExchange(&g_br_cancel, 0, 0)) {
        CoUninitialize();
        return 0;
    }

    char list_buf[16384];
    char ws_url[512] = {0};
    for (int tries = 0; tries < 25 && !InterlockedCompareExchange(&g_br_cancel, 0, 0); tries++) {
        if (br_http_get(port, "/json/list", list_buf, sizeof(list_buf)) > 0) {
            if (br_json_str(list_buf, "\"webSocketDebuggerUrl\"", ws_url, sizeof(ws_url))) break;
        }
        Sleep(200);
    }
    const char *ws_path = strstr(ws_url, "/devtools/");
    if (!ws_path || InterlockedCompareExchange(&g_br_cancel, 0, 0)) {
        CoUninitialize();
        return 0;
    }
    SOCKET ws = INVALID_SOCKET;
    if (!br_tcp_local(port, &ws)) {
        CoUninitialize();
        return 0;
    }
    char hs[1024];
    int hs_len = snprintf(hs, sizeof(hs),
        "GET %s HTTP/1.1\r\nHost: 127.0.0.1:%u\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
        "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n",
        ws_path, (unsigned)port);
    send(ws, hs, hs_len, 0);
    char hs_resp[1024] = {0};
    int hr = recv(ws, hs_resp, sizeof(hs_resp) - 1, 0);
    if (hr <= 0 || !strstr(hs_resp, "101")) {
        closesocket(ws);
        CoUninitialize();
        return 0;
    }

    char url[512] = {0};
    uint32_t rw = 1280, rh = 720;
    AcquireSRWLockShared(&g_br_lock);
    snprintf(url, sizeof(url), "%s", g_br_url);
    rw = g_br_req_w;
    rh = g_br_req_h;
    ReleaseSRWLockShared(&g_br_lock);

    char cmd[1024];
    br_ws_send(ws, "{\"id\":1,\"method\":\"Page.enable\"}");
    snprintf(cmd, sizeof(cmd), "{\"id\":2,\"method\":\"Emulation.setDeviceMetricsOverride\",\"params\":{\"width\":%u,\"height\":%u,\"deviceScaleFactor\":1,\"mobile\":false}}", rw, rh);
    br_ws_send(ws, cmd);
    br_ws_send(ws, "{\"id\":3,\"method\":\"Emulation.setDefaultBackgroundColorOverride\",\"params\":{\"color\":{\"r\":0,\"g\":0,\"b\":0,\"a\":0}}}");
    snprintf(cmd, sizeof(cmd), "{\"id\":4,\"method\":\"Page.navigate\",\"params\":{\"url\":\"%s\"}}", url[0] ? url : "about:blank");
    br_ws_send(ws, cmd);
    snprintf(cmd, sizeof(cmd), "{\"id\":5,\"method\":\"Page.startScreencast\",\"params\":{\"format\":\"png\",\"maxWidth\":%u,\"maxHeight\":%u,\"everyNthFrame\":1}}", rw, rh);
    br_ws_send(ws, cmd);

    static char msg_buf[4 * 1024 * 1024];
    static char b64_buf[3 * 1024 * 1024];
    static uint8_t png_buf[2 * 1024 * 1024];
    uint32_t ack_id = 100;

    while (!InterlockedCompareExchange(&g_br_cancel, 0, 0)) {
        int n = br_ws_recv(ws, msg_buf, sizeof(msg_buf));
        if (n <= 0) break;
        if (strstr(msg_buf, "\"Page.screencastFrame\"")) {
            uint32_t sid = 0;
            br_json_u32(msg_buf, "\"sessionId\"", &sid);
            if (br_json_str(msg_buf, "\"data\"", b64_buf, sizeof(b64_buf))) {
                DWORD png_len = (DWORD)sizeof(png_buf);
                if (CryptStringToBinaryA(b64_buf, (DWORD)strlen(b64_buf), CRYPT_STRING_BASE64, png_buf, &png_len, NULL, NULL)) {
                    br_decode_png_to_bgra(png_buf, (size_t)png_len);
                }
            }
            if (sid > 0) {
                snprintf(cmd, sizeof(cmd), "{\"id\":%u,\"method\":\"Page.screencastFrameAck\",\"params\":{\"sessionId\":%u}}", ack_id++, sid);
                br_ws_send(ws, cmd);
            }
        }
    }
    closesocket(ws);
    CoUninitialize();
    return 0;
}

void bc_browser_stop(void) {
    InterlockedExchange(&g_br_cancel, 1);
    if (g_br_thread) {
        WaitForSingleObject(g_br_thread, 2500);
        CloseHandle(g_br_thread);
        g_br_thread = NULL;
    }
    if (g_br_job) {
        TerminateJobObject(g_br_job, 0);
        CloseHandle(g_br_job);
        g_br_job = NULL;
    }
    if (g_br_proc) {
        CloseHandle(g_br_proc);
        g_br_proc = NULL;
    }
    AcquireSRWLockExclusive(&g_br_lock);
    g_br_w = 0;
    g_br_h = 0;
    ReleaseSRWLockExclusive(&g_br_lock);
}

bool bc_browser_set_target(const uint8_t *url_ptr, size_t url_len, uint32_t width, uint32_t height) {
    if (!url_ptr || url_len == 0) return false;
    char new_url[512] = {0};
    size_t cpy = url_len < sizeof(new_url) - 1 ? url_len : sizeof(new_url) - 1;
    memcpy(new_url, url_ptr, cpy);
    if (width < 64) width = 64;
    if (width > 1920) width = 1920;
    if (height < 64) height = 64;
    if (height > 1080) height = 1080;

    AcquireSRWLockShared(&g_br_lock);
    bool same = strcmp(g_br_url, new_url) == 0 && g_br_req_w == width && g_br_req_h == height && g_br_proc != NULL;
    ReleaseSRWLockShared(&g_br_lock);
    if (same) return true;

    bc_browser_stop();
    AcquireSRWLockExclusive(&g_br_lock);
    snprintf(g_br_url, sizeof(g_br_url), "%s", new_url);
    g_br_req_w = width;
    g_br_req_h = height;
    ReleaseSRWLockExclusive(&g_br_lock);

    wchar_t exe[512] = {0};
    if (!br_find_browser(exe, 512)) return false;
    wchar_t appdata[400] = {0};
    wchar_t prof[512] = {0};
    DWORD an = GetEnvironmentVariableW(L"APPDATA", appdata, 400);
    if (an > 0 && an < 400) _snwprintf_s(prof, 512, _TRUNCATE, L"%s\\vein\\browser-overlay", appdata);
    else _snwprintf_s(prof, 512, _TRUNCATE, L".\\browser-overlay");
    CreateDirectoryW(prof, NULL);

    HANDLE job = CreateJobObjectW(NULL, NULL);
    if (job) {
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION info = {0};
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(job, JobObjectExtendedLimitInformation, &info, sizeof(info));
    }

    SetEnvironmentVariableW(L"__COMPAT_LAYER", NULL);
    wchar_t cmd[1536];
    _snwprintf_s(cmd, 1536, _TRUNCATE,
        L"\"%s\" --headless=new --remote-debugging-port=0 --user-data-dir=\"%s\" "
        L"--disable-extensions --no-first-run --no-default-browser-check --disable-sync "
        L"--disable-background-networking --disable-background-timer-throttling "
        L"--disable-renderer-backgrounding --disable-backgrounding-occluded-windows "
        L"--hide-scrollbars --autoplay-policy=no-user-gesture-required --mute-audio "
        L"--window-size=%u,%u about:blank",
        exe, prof, (unsigned)width, (unsigned)height);

    STARTUPINFOW si = {0};
    PROCESS_INFORMATION pi = {0};
    si.cb = sizeof(si);
    if (!CreateProcessW(exe, cmd, NULL, NULL, FALSE, CREATE_SUSPENDED | CREATE_NO_WINDOW, NULL, NULL, &si, &pi)) {
        if (job) CloseHandle(job);
        return false;
    }
    if (job) AssignProcessToJobObject(job, pi.hProcess);
    ResumeThread(pi.hThread);
    CloseHandle(pi.hThread);
    g_br_job = job;
    g_br_proc = pi.hProcess;
    InterlockedExchange(&g_br_cancel, 0);
    g_br_thread = CreateThread(NULL, 0, browser_worker, NULL, 0, NULL);
    return g_br_thread != NULL;
}

bool bc_browser_copy_bgra(uint8_t **out_buf, size_t *out_cap, uint32_t *out_w, uint32_t *out_h) {
    bool ok = false;
    AcquireSRWLockShared(&g_br_lock);
    if (g_br_bgra && g_br_w >= 2 && g_br_h >= 2) {
        size_t need = (size_t)g_br_w * (size_t)g_br_h * 4;
        if (need > *out_cap) {
            uint8_t *nb = (uint8_t *)realloc(*out_buf, need);
            if (nb) { *out_buf = nb; *out_cap = need; }
        }
        if (*out_buf && need <= *out_cap) {
            memcpy(*out_buf, g_br_bgra, need);
            *out_w = g_br_w;
            *out_h = g_br_h;
            ok = true;
        }
    }
    ReleaseSRWLockShared(&g_br_lock);
    return ok;
}
