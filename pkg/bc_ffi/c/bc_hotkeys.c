#include "bc_internal.h"

#define BC_HK_MSG_REG (WM_APP + 10)
#define BC_HK_MSG_UNREG_ALL (WM_APP + 11)
#define BC_HK_MSG_QUIT (WM_APP + 12)
#define BC_HK_MAX_IDS 64
#define BC_HK_QUEUE_CAP 64

static SRWLOCK g_hk_lock = SRWLOCK_INIT;
static HANDLE g_hk_thread = NULL;
static DWORD g_hk_tid = 0;
static HWND g_hk_hwnd = NULL;
static HANDLE g_hk_ready = NULL;
static uint32_t g_hk_queue[BC_HK_QUEUE_CAP];
static uint32_t g_hk_q_head = 0;
static uint32_t g_hk_q_tail = 0;
static uint32_t g_hk_ids[BC_HK_MAX_IDS];
static uint32_t g_hk_id_count = 0;

static bool g_cap_prev_down = false;

static void hk_push_event(uint32_t id) {
    AcquireSRWLockExclusive(&g_hk_lock);
    uint32_t next = (g_hk_q_tail + 1) % BC_HK_QUEUE_CAP;
    if (next != g_hk_q_head) {
        g_hk_queue[g_hk_q_tail] = id;
        g_hk_q_tail = next;
    }
    ReleaseSRWLockExclusive(&g_hk_lock);
}

static LRESULT CALLBACK hk_wnd_proc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    (void)lp;
    if (msg == WM_HOTKEY) {
        hk_push_event((uint32_t)wp);
        return 0;
    }
    if (msg == BC_HK_MSG_REG) {
        uint32_t id = (uint32_t)(wp & 0xFFFFu);
        uint32_t mods = (uint32_t)((wp >> 16) & 0xFFFFu);
        uint32_t vk = (uint32_t)lp;
        UnregisterHotKey(hwnd, (int)id);
        if (vk != 0) {
            UINT win_mods = MOD_NOREPEAT;
            if (mods & 1u) win_mods |= MOD_ALT;
            if (mods & 2u) win_mods |= MOD_CONTROL;
            if (mods & 4u) win_mods |= MOD_SHIFT;
            if (mods & 8u) win_mods |= MOD_WIN;
            if (RegisterHotKey(hwnd, (int)id, win_mods, vk)) {
                bool found = false;
                for (uint32_t i = 0; i < g_hk_id_count; i++) {
                    if (g_hk_ids[i] == id) {
                        found = true;
                        break;
                    }
                }
                if (!found && g_hk_id_count < BC_HK_MAX_IDS) {
                    g_hk_ids[g_hk_id_count++] = id;
                }
            }
        }
        return 0;
    }
    if (msg == BC_HK_MSG_UNREG_ALL) {
        for (uint32_t i = 0; i < g_hk_id_count; i++) {
            UnregisterHotKey(hwnd, (int)g_hk_ids[i]);
        }
        g_hk_id_count = 0;
        return 0;
    }
    if (msg == BC_HK_MSG_QUIT) {
        for (uint32_t i = 0; i < g_hk_id_count; i++) {
            UnregisterHotKey(hwnd, (int)g_hk_ids[i]);
        }
        g_hk_id_count = 0;
        PostQuitMessage(0);
        return 0;
    }
    return DefWindowProcW(hwnd, msg, wp, lp);
}

static DWORD WINAPI hk_thread_main(LPVOID param) {
    (void)param;
    WNDCLASSEXW wc = {0};
    wc.cbSize = sizeof(wc);
    wc.lpfnWndProc = hk_wnd_proc;
    wc.hInstance = GetModuleHandleW(NULL);
    wc.lpszClassName = L"VeinHotkeyMsgWnd";
    RegisterClassExW(&wc);
    HWND hwnd = CreateWindowExW(0, wc.lpszClassName, L"", 0, 0, 0, 0, 0, HWND_MESSAGE, NULL, wc.hInstance, NULL);
    g_hk_hwnd = hwnd;
    if (g_hk_ready) SetEvent(g_hk_ready);
    if (!hwnd) return 0;
    MSG msg;
    while (GetMessageW(&msg, NULL, 0, 0) > 0) {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    DestroyWindow(hwnd);
    g_hk_hwnd = NULL;
    return 0;
}

static bool hk_ensure_thread(void) {
    AcquireSRWLockExclusive(&g_hk_lock);
    if (g_hk_thread && g_hk_hwnd) {
        ReleaseSRWLockExclusive(&g_hk_lock);
        return true;
    }
    if (!g_hk_ready) g_hk_ready = CreateEventW(NULL, TRUE, FALSE, NULL);
    ResetEvent(g_hk_ready);
    g_hk_thread = CreateThread(NULL, 0, hk_thread_main, NULL, 0, &g_hk_tid);
    HANDLE ev = g_hk_ready;
    ReleaseSRWLockExclusive(&g_hk_lock);
    if (!g_hk_thread) return false;
    WaitForSingleObject(ev, 2000);
    return g_hk_hwnd != NULL;
}

bool bc_hotkeys_register(uint32_t id, uint32_t vk, uint32_t mods) {
    if (id == 0 || id > 65535u) return false;
    if (!hk_ensure_thread()) return false;
    WPARAM wp = (WPARAM)((id & 0xFFFFu) | ((mods & 0xFFFFu) << 16));
    return PostMessageW(g_hk_hwnd, BC_HK_MSG_REG, wp, (LPARAM)vk) != FALSE;
}

void bc_hotkeys_unregister_all(void) {
    if (g_hk_hwnd) {
        PostMessageW(g_hk_hwnd, BC_HK_MSG_UNREG_ALL, 0, 0);
    }
}

uint32_t bc_hotkeys_poll(void) {
    AcquireSRWLockExclusive(&g_hk_lock);
    uint32_t out = 0;
    if (g_hk_q_head != g_hk_q_tail) {
        out = g_hk_queue[g_hk_q_head];
        g_hk_q_head = (g_hk_q_head + 1) % BC_HK_QUEUE_CAP;
    }
    ReleaseSRWLockExclusive(&g_hk_lock);
    return out;
}

void bc_hotkeys_shutdown(void) {
    HANDLE th = NULL;
    AcquireSRWLockExclusive(&g_hk_lock);
    if (g_hk_hwnd) {
        PostMessageW(g_hk_hwnd, BC_HK_MSG_QUIT, 0, 0);
    }
    th = g_hk_thread;
    g_hk_thread = NULL;
    g_hk_q_head = 0;
    g_hk_q_tail = 0;
    ReleaseSRWLockExclusive(&g_hk_lock);
    if (th) {
        WaitForSingleObject(th, 1500);
        CloseHandle(th);
    }
}

bool bc_hotkeys_key_down(uint32_t vk) {
    if (vk == 0) return false;
    return (GetAsyncKeyState((int)vk) & 0x8000) != 0;
}

static bool is_mod_vk(uint32_t vk) {
    return vk == VK_SHIFT || vk == VK_CONTROL || vk == VK_MENU
        || vk == VK_LSHIFT || vk == VK_RSHIFT
        || vk == VK_LCONTROL || vk == VK_RCONTROL
        || vk == VK_LMENU || vk == VK_RMENU
        || vk == VK_LWIN || vk == VK_RWIN;
}

bool bc_hotkeys_capture_poll(uint32_t *out_vk, uint32_t *out_mods) {
    if (!out_vk || !out_mods) return false;
    uint32_t found = 0;
    for (uint32_t vk = 0x08; vk <= 0xDE; vk++) {
        if (is_mod_vk(vk)) continue;
        if (vk == VK_LBUTTON || vk == VK_RBUTTON || vk == VK_MBUTTON) continue;
        if ((GetAsyncKeyState((int)vk) & 0x8000) != 0) {
            found = vk;
            break;
        }
    }
    if (found == 0) {
        g_cap_prev_down = false;
        return false;
    }
    if (g_cap_prev_down) return false;
    g_cap_prev_down = true;
    uint32_t mods = 0;
    if ((GetAsyncKeyState(VK_MENU) & 0x8000) != 0) mods |= 1u;
    if ((GetAsyncKeyState(VK_CONTROL) & 0x8000) != 0) mods |= 2u;
    if ((GetAsyncKeyState(VK_SHIFT) & 0x8000) != 0) mods |= 4u;
    if (((GetAsyncKeyState(VK_LWIN) & 0x8000) != 0) || ((GetAsyncKeyState(VK_RWIN) & 0x8000) != 0)) mods |= 8u;
    *out_vk = found;
    *out_mods = mods;
    return true;
}
