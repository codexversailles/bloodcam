#include "bc_internal.h"
#include <initguid.h>
#include <mmdeviceapi.h>
#include <audioclient.h>
#include <audioclientactivationparams.h>
#include <functiondiscoverykeys_devpkey.h>
#include <mmreg.h>
#include <ksmedia.h>

static const GUID BC_CLSID_MMDeviceEnumerator = {0xBCDE0395, 0xE52F, 0x467C, {0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E}};
static const GUID BC_IID_IMMDeviceEnumerator = {0xA95664D2, 0x9614, 0x4F35, {0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6}};
static const GUID BC_IID_IAudioClient = {0x1CB9AD4C, 0xDBFA, 0x4C32, {0xB1, 0x78, 0xC2, 0xF5, 0x68, 0xA7, 0x03, 0xB2}};
static const GUID BC_IID_IAudioRenderClient = {0xF294ACFC, 0x3146, 0x4483, {0xA7, 0xBF, 0xAD, 0xDC, 0xA7, 0xC2, 0x60, 0xE2}};
static const GUID BC_IID_IAudioCaptureClient = {0xC8ADBD64, 0xE71E, 0x48A0, {0xA4, 0xDE, 0x18, 0x5C, 0x39, 0x5C, 0xD3, 0x17}};
static const GUID BC_IID_IActivateAudioInterfaceCompletionHandler = {0x41D949AB, 0x9862, 0x444A, {0x80, 0xF6, 0xC2, 0x61, 0x33, 0x4D, 0xA5, 0xEB}};
static const GUID BC_KSDATAFORMAT_SUBTYPE_IEEE_FLOAT = {0x00000003, 0x0000, 0x0010, {0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71}};

#define BC_SR 48000u
#define BC_CH 2u
#define BC_BLOCK_FRAMES 480u
#define BC_BLOCK_SAMPLES (BC_BLOCK_FRAMES * BC_CH)
#define BC_CAP_RING_SAMPLES (BC_BLOCK_SAMPLES * 24u)
#define BC_OUT_RING_SAMPLES (BC_SR * BC_CH * 2u)

typedef struct FloatRing {
    SRWLOCK lock;
    float *data;
    size_t cap;
    size_t head;
    size_t count;
} FloatRing;

static void ring_init(FloatRing *r, size_t cap) {
    InitializeSRWLock(&r->lock);
    r->data = (float *)calloc(cap, sizeof(float));
    r->cap = cap;
    r->head = 0;
    r->count = 0;
}

static void ring_free(FloatRing *r) {
    free(r->data);
    r->data = NULL;
    r->cap = 0;
    r->head = 0;
    r->count = 0;
}

static void ring_push(FloatRing *r, const float *src, size_t n) {
    if (!r->data || n == 0) return;
    AcquireSRWLockExclusive(&r->lock);
    if (n >= r->cap) {
        src += (n - r->cap);
        n = r->cap;
        r->head = 0;
        r->count = 0;
    }
    if (r->count + n > r->cap) {
        size_t drop = (r->count + n - r->cap);
        drop &= ~1ULL;
        if (drop > r->count) drop = r->count;
        r->head = (r->head + drop) % r->cap;
        r->count -= drop;
    }
    size_t tail = (r->head + r->count) % r->cap;
    size_t first = r->cap - tail;
    if (first > n) first = n;
    memcpy(r->data + tail, src, first * sizeof(float));
    if (n > first) {
        memcpy(r->data, src + first, (n - first) * sizeof(float));
    }
    r->count += n;
    ReleaseSRWLockExclusive(&r->lock);
}

static size_t ring_count(FloatRing *r) {
    AcquireSRWLockShared(&r->lock);
    size_t c = r->count;
    ReleaseSRWLockShared(&r->lock);
    return c;
}

static bool ring_pop_if_ready(FloatRing *r, float *dst, size_t n) {
    AcquireSRWLockExclusive(&r->lock);
    if (r->count < n) {
        ReleaseSRWLockExclusive(&r->lock);
        memset(dst, 0, n * sizeof(float));
        return false;
    }
    size_t first = r->cap - r->head;
    if (first > n) first = n;
    memcpy(dst, r->data + r->head, first * sizeof(float));
    if (n > first) {
        memcpy(dst + first, r->data, (n - first) * sizeof(float));
    }
    r->head = (r->head + n) % r->cap;
    r->count -= n;
    ReleaseSRWLockExclusive(&r->lock);
    return true;
}

static void ring_pop(FloatRing *r, float *dst, size_t n) {
    AcquireSRWLockExclusive(&r->lock);
    size_t avail = r->count < n ? r->count : n;
    if (avail > 0) {
        size_t first = r->cap - r->head;
        if (first > avail) first = avail;
        memcpy(dst, r->data + r->head, first * sizeof(float));
        if (avail > first) {
            memcpy(dst + first, r->data, (avail - first) * sizeof(float));
        }
        r->head = (r->head + avail) % r->cap;
        r->count -= avail;
    }
    if (avail < n) {
        memset(dst + avail, 0, (n - avail) * sizeof(float));
    }
    ReleaseSRWLockExclusive(&r->lock);
}

static float db_to_gain(float db) {
    if (db <= -96.0f) return 0.0f;
    return powf(10.0f, db / 20.0f);
}

static float gain_to_db(float g) {
    if (g <= 1e-5f) return -100.0f;
    return 20.0f * log10f(g);
}

typedef struct DspState {
    bool gate_open;
    float gate_gain;
    float comp_env;
    float hp_prev_x_l;
    float hp_prev_y_l;
    float hp_prev_x_r;
    float hp_prev_y_r;
    float noise_floor;
    float ns_gain;
} DspState;

typedef struct ChanMeter {
    float peak_l_db;
    float peak_r_db;
    float rms_l_db;
    float rms_r_db;
    float comp_gr_db;
    bool gate_open;
} ChanMeter;

static ChanMeter dsp_process(DspState *st, const BcAudioChannelConfig *cfg, float *stereo, size_t frames) {
    ChanMeter out = { -100.0f, -100.0f, -100.0f, -100.0f, 0.0f, false };
    if (cfg->muted) {
        memset(stereo, 0, frames * 2 * sizeof(float));
        return out;
    }
    float user_gain = db_to_gain(cfg->gain_db);
    float makeup = cfg->comp_enabled ? db_to_gain(cfg->comp_makeup_db) : 1.0f;
    float ratio = cfg->comp_ratio > 1.0f ? cfg->comp_ratio : 1.0f;
    float comp_slope = ratio > 1.0f ? (1.0f - 1.0f / ratio) : 0.0f;
    float gate_open_lin = cfg->gate_enabled ? db_to_gain(cfg->gate_open_db) : 0.0f;
    float gate_close_lin = cfg->gate_enabled ? db_to_gain(cfg->gate_close_db) : 0.0f;
    float comp_thresh_lin = cfg->comp_enabled ? db_to_gain(cfg->comp_threshold_db) : 2.0f;
    float peak_l = 0.0f, peak_r = 0.0f;
    float sum_l = 0.0f, sum_r = 0.0f;
    float max_gr = 0.0f;

    for (size_t i = 0; i < frames; i++) {
        float l = stereo[i * 2];
        float r = stereo[i * 2 + 1];

        if (cfg->rnnoise) {
            float yl = 0.9895f * (st->hp_prev_y_l + l - st->hp_prev_x_l);
            float yr = 0.9895f * (st->hp_prev_y_r + r - st->hp_prev_x_r);
            st->hp_prev_x_l = l; st->hp_prev_y_l = yl;
            st->hp_prev_x_r = r; st->hp_prev_y_r = yr;
            l = yl; r = yr;
            float mag = fabsf(l) > fabsf(r) ? fabsf(l) : fabsf(r);
            if (mag < st->noise_floor) {
                st->noise_floor = st->noise_floor * 0.997f + mag * 0.003f;
            } else {
                st->noise_floor = st->noise_floor * 0.99992f + mag * 0.00008f;
            }
            float nf = st->noise_floor < 0.0003f ? 0.0003f : (st->noise_floor > 0.015f ? 0.015f : st->noise_floor);
            float snr = mag / nf;
            float tgt = snr > 2.6f ? 1.0f : (snr < 1.15f ? 0.25f : 0.25f + (snr - 1.15f) * (0.75f / 1.45f));
            float coeff = tgt > st->ns_gain ? 0.08f : 0.004f;
            st->ns_gain += (tgt - st->ns_gain) * coeff;
            l *= st->ns_gain;
            r *= st->ns_gain;
        }

        float lvl = (cfg->gate_enabled || cfg->comp_enabled) ? (fabsf(l) > fabsf(r) ? fabsf(l) : fabsf(r)) : 0.0f;

        if (cfg->gate_enabled) {
            if (st->gate_open) {
                if (lvl < gate_close_lin) st->gate_open = false;
            } else if (lvl >= gate_open_lin) {
                st->gate_open = true;
            }
            float tgt = st->gate_open ? 1.0f : 0.0f;
            st->gate_gain += (tgt - st->gate_gain) * 0.02f;
            l *= st->gate_gain;
            r *= st->gate_gain;
        }

        if (cfg->comp_enabled) {
            st->comp_env = st->comp_env * 0.995f + lvl * 0.005f;
            if (st->comp_env > comp_thresh_lin && comp_slope > 0.0f) {
                float over = gain_to_db(st->comp_env) - cfg->comp_threshold_db;
                float gr = over * comp_slope;
                if (gr > max_gr) max_gr = gr;
                float g = db_to_gain(-gr) * makeup;
                l *= g; r *= g;
            } else {
                l *= makeup; r *= makeup;
            }
        }

        l *= user_gain;
        r *= user_gain;
        if (l > 1.0f) l = 1.0f; else if (l < -1.0f) l = -1.0f;
        if (r > 1.0f) r = 1.0f; else if (r < -1.0f) r = -1.0f;
        stereo[i * 2] = l;
        stereo[i * 2 + 1] = r;

        if (fabsf(l) > peak_l) peak_l = fabsf(l);
        if (fabsf(r) > peak_r) peak_r = fabsf(r);
        sum_l += l * l;
        sum_r += r * r;
    }

    float n = (float)(frames > 0 ? frames : 1);
    out.peak_l_db = gain_to_db(peak_l);
    out.peak_r_db = gain_to_db(peak_r);
    out.rms_l_db = gain_to_db(sqrtf(sum_l / n));
    out.rms_r_db = gain_to_db(sqrtf(sum_r / n));
    out.comp_gr_db = max_gr;
    out.gate_open = st->gate_open;
    return out;
}

static void fill_waveformat_f32(WAVEFORMATEXTENSIBLE *wf) {
    memset(wf, 0, sizeof(*wf));
    wf->Format.wFormatTag = WAVE_FORMAT_EXTENSIBLE;
    wf->Format.nChannels = BC_CH;
    wf->Format.nSamplesPerSec = BC_SR;
    wf->Format.wBitsPerSample = 32;
    wf->Format.nBlockAlign = (WORD)(BC_CH * 4);
    wf->Format.nAvgBytesPerSec = BC_SR * BC_CH * 4;
    wf->Format.cbSize = sizeof(WAVEFORMATEXTENSIBLE) - sizeof(WAVEFORMATEX);
    wf->Samples.wValidBitsPerSample = 32;
    wf->dwChannelMask = SPEAKER_FRONT_LEFT | SPEAKER_FRONT_RIGHT;
    wf->SubFormat = BC_KSDATAFORMAT_SUBTYPE_IEEE_FLOAT;
}

typedef struct ProcLoopbackHandler {
    IActivateAudioInterfaceCompletionHandlerVtbl *lpVtbl;
    LONG refs;
    HANDLE done_ev;
    HRESULT hr;
    IAudioClient *client;
} ProcLoopbackHandler;

static HRESULT STDMETHODCALLTYPE plh_qi(IActivateAudioInterfaceCompletionHandler *This, REFIID riid, void **ppv) {
    if (IsEqualIID(riid, &IID_IUnknown) || IsEqualIID(riid, &BC_IID_IActivateAudioInterfaceCompletionHandler) || IsEqualIID(riid, &IID_IAgileObject)) {
        *ppv = This;
        InterlockedIncrement(&((ProcLoopbackHandler *)This)->refs);
        return S_OK;
    }
    *ppv = NULL;
    return E_NOINTERFACE;
}

static ULONG STDMETHODCALLTYPE plh_addref(IActivateAudioInterfaceCompletionHandler *This) {
    return (ULONG)InterlockedIncrement(&((ProcLoopbackHandler *)This)->refs);
}

static ULONG STDMETHODCALLTYPE plh_release(IActivateAudioInterfaceCompletionHandler *This) {
    ProcLoopbackHandler *h = (ProcLoopbackHandler *)This;
    LONG r = InterlockedDecrement(&h->refs);
    if (r == 0) {
        if (h->client) IAudioClient_Release(h->client);
        if (h->done_ev) CloseHandle(h->done_ev);
        free(h);
    }
    return (ULONG)r;
}

static HRESULT STDMETHODCALLTYPE plh_done(IActivateAudioInterfaceCompletionHandler *This, IActivateAudioInterfaceAsyncOperation *op) {
    ProcLoopbackHandler *h = (ProcLoopbackHandler *)This;
    HRESULT act_hr = E_FAIL;
    IUnknown *unk = NULL;
    if (SUCCEEDED(IActivateAudioInterfaceAsyncOperation_GetActivateResult(op, &act_hr, &unk)) && SUCCEEDED(act_hr) && unk) {
        h->hr = IUnknown_QueryInterface(unk, &BC_IID_IAudioClient, (void **)&h->client);
        IUnknown_Release(unk);
    } else {
        h->hr = act_hr;
    }
    SetEvent(h->done_ev);
    return S_OK;
}

static IActivateAudioInterfaceCompletionHandlerVtbl g_plh_vtbl = {
    plh_qi, plh_addref, plh_release, plh_done
};

static IAudioClient *open_process_loopback_client(uint32_t pid, bool include_tree) {
    AUDIOCLIENT_ACTIVATION_PARAMS ap = {0};
    ap.ActivationType = AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK;
    ap.ProcessLoopbackParams.TargetProcessId = pid;
    ap.ProcessLoopbackParams.ProcessLoopbackMode = include_tree
        ? PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE
        : PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE;

    PROPVARIANT pv = {0};
    pv.vt = VT_BLOB;
    pv.blob.cbSize = sizeof(ap);
    pv.blob.pBlobData = (BYTE *)&ap;

    ProcLoopbackHandler *h = (ProcLoopbackHandler *)calloc(1, sizeof(ProcLoopbackHandler));
    if (!h) return NULL;
    h->lpVtbl = &g_plh_vtbl;
    h->refs = 1;
    h->done_ev = CreateEventW(NULL, FALSE, FALSE, NULL);
    h->hr = E_FAIL;

    IActivateAudioInterfaceAsyncOperation *op = NULL;
    HRESULT hr = ActivateAudioInterfaceAsync(
        VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
        &BC_IID_IAudioClient,
        &pv,
        (IActivateAudioInterfaceCompletionHandler *)h,
        &op
    );
    IAudioClient *out = NULL;
    if (SUCCEEDED(hr) && op) {
        if (WaitForSingleObject(h->done_ev, 2000) == WAIT_OBJECT_0 && SUCCEEDED(h->hr) && h->client) {
            out = h->client;
            IAudioClient_AddRef(out);
        }
        IActivateAudioInterfaceAsyncOperation_Release(op);
    }
    plh_release((IActivateAudioInterfaceCompletionHandler *)h);
    return out;
}

bool bc_audio_probe_wasapi(void) {
    HRESULT hr = CoInitializeEx(NULL, COINIT_MULTITHREADED);
    bool uninit = SUCCEEDED(hr);
    IMMDeviceEnumerator *en = NULL;
    IMMDevice *dev = NULL;
    bool ok = false;
    if (SUCCEEDED(CoCreateInstance(&BC_CLSID_MMDeviceEnumerator, NULL, CLSCTX_ALL, &BC_IID_IMMDeviceEnumerator, (void **)&en)) && en) {
        if (SUCCEEDED(IMMDeviceEnumerator_GetDefaultAudioEndpoint(en, eRender, eConsole, &dev)) && dev) {
            ok = true;
            IMMDevice_Release(dev);
        }
        IMMDeviceEnumerator_Release(en);
    }
    if (uninit) CoUninitialize();
    return ok;
}

uint32_t bc_audio_device_count(bool capture) {
    HRESULT hr = CoInitializeEx(NULL, COINIT_MULTITHREADED);
    bool uninit = SUCCEEDED(hr);
    IMMDeviceEnumerator *en = NULL;
    IMMDeviceCollection *col = NULL;
    UINT count = 0;
    if (SUCCEEDED(CoCreateInstance(&BC_CLSID_MMDeviceEnumerator, NULL, CLSCTX_ALL, &BC_IID_IMMDeviceEnumerator, (void **)&en)) && en) {
        if (SUCCEEDED(IMMDeviceEnumerator_EnumAudioEndpoints(en, capture ? eCapture : eRender, DEVICE_STATE_ACTIVE, &col)) && col) {
            IMMDeviceCollection_GetCount(col, &count);
            IMMDeviceCollection_Release(col);
        }
        IMMDeviceEnumerator_Release(en);
    }
    if (uninit) CoUninitialize();
    return (uint32_t)count;
}

uint32_t bc_audio_device_name(bool capture, uint32_t index, uint8_t *out_ptr, size_t out_cap) {
    if (!out_ptr || out_cap == 0) return 0;
    HRESULT hr = CoInitializeEx(NULL, COINIT_MULTITHREADED);
    bool uninit = SUCCEEDED(hr);
    IMMDeviceEnumerator *en = NULL;
    IMMDevice *dev = NULL;
    uint32_t written = 0;
    if (SUCCEEDED(CoCreateInstance(&BC_CLSID_MMDeviceEnumerator, NULL, CLSCTX_ALL, &BC_IID_IMMDeviceEnumerator, (void **)&en)) && en) {
        if (index == 0) {
            (void)IMMDeviceEnumerator_GetDefaultAudioEndpoint(en, capture ? eCapture : eRender, eConsole, &dev);
        } else {
            IMMDeviceCollection *col = NULL;
            if (SUCCEEDED(IMMDeviceEnumerator_EnumAudioEndpoints(en, capture ? eCapture : eRender, DEVICE_STATE_ACTIVE, &col)) && col) {
                (void)IMMDeviceCollection_Item(col, index, &dev);
                IMMDeviceCollection_Release(col);
            }
        }
        if (dev) {
            IPropertyStore *ps = NULL;
            if (SUCCEEDED(IMMDevice_OpenPropertyStore(dev, STGM_READ, &ps)) && ps) {
                PROPVARIANT pv;
                PropVariantInit(&pv);
                if (SUCCEEDED(IPropertyStore_GetValue(ps, &PKEY_Device_FriendlyName, &pv)) && pv.vt == VT_LPWSTR && pv.pwszVal) {
                    int n = WideCharToMultiByte(CP_UTF8, 0, pv.pwszVal, -1, (char *)out_ptr, (int)out_cap, NULL, NULL);
                    if (n > 1) written = (uint32_t)(n - 1);
                }
                PropVariantClear(&pv);
                IPropertyStore_Release(ps);
            }
            IMMDevice_Release(dev);
        }
        IMMDeviceEnumerator_Release(en);
    }
    if (uninit) CoUninitialize();
    return written;
}

struct BcAudioEngine {
    volatile LONG stop;
    bool record_enabled;
    volatile LONG active_tracks;
    SRWLOCK cfg_lock;
    BcAudioChannelConfig sys_cfg;
    BcAudioChannelConfig mic_cfg;
    SRWLOCK meter_lock;
    BcAudioMeters meters;
    FloatRing sys_ring;
    FloatRing mic_ring;
    FloatRing mon_ring;
    FloatRing mix_out;
    FloatRing sys_out;
    FloatRing mic_out;
    FloatRing mix2_out;
    HANDLE threads[4];
};

static void default_chan_cfg(BcAudioChannelConfig *c) {
    memset(c, 0, sizeof(*c));
    c->gate_open_db = -36.0f;
    c->gate_close_db = -42.0f;
    c->comp_threshold_db = -18.0f;
    c->comp_ratio = 4.0f;
    c->include_process_tree = true;
}

static void sleep_cancel(volatile LONG *stop, DWORD total_ms) {
    DWORD waited = 0;
    while (waited < total_ms && !InterlockedCompareExchange(stop, 0, 0)) {
        DWORD step = (total_ms - waited) < 50 ? (total_ms - waited) : 50;
        Sleep(step);
        waited += step;
    }
}

static void run_wasapi_capture(BcAudioEngine *eng, bool is_sys, uint32_t pid, bool include_tree, FloatRing *ring) {
    IMMDeviceEnumerator *en = NULL;
    IMMDevice *dev = NULL;
    IAudioClient *client = NULL;
    IAudioCaptureClient *cap = NULL;
    HANDLE ev = NULL;
    WAVEFORMATEXTENSIBLE wf;
    fill_waveformat_f32(&wf);

    DWORD flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
    if (is_sys && pid > 0) {
        client = open_process_loopback_client(pid, include_tree);
        if (!client) return;
        flags |= AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK;
        ev = CreateEventW(NULL, FALSE, FALSE, NULL);
    } else {
        if (FAILED(CoCreateInstance(&BC_CLSID_MMDeviceEnumerator, NULL, CLSCTX_ALL, &BC_IID_IMMDeviceEnumerator, (void **)&en)) || !en) {
            return;
        }
        if (FAILED(IMMDeviceEnumerator_GetDefaultAudioEndpoint(en, is_sys ? eRender : eCapture, eConsole, &dev)) || !dev) {
            goto cleanup;
        }
        if (FAILED(IMMDevice_Activate(dev, &BC_IID_IAudioClient, CLSCTX_ALL, NULL, (void **)&client)) || !client) {
            goto cleanup;
        }
        if (is_sys) {
            flags |= AUDCLNT_STREAMFLAGS_LOOPBACK;
        }
    }

    REFERENCE_TIME dur = (ev != NULL && is_sys) ? 0 : 1000000;
    if (FAILED(IAudioClient_Initialize(client, AUDCLNT_SHAREMODE_SHARED, flags, dur, 0, &wf.Format, NULL))) {
        if (!is_sys && ev) {
            CloseHandle(ev);
            ev = NULL;
            flags &= ~AUDCLNT_STREAMFLAGS_EVENTCALLBACK;
            if (FAILED(IAudioClient_Initialize(client, AUDCLNT_SHAREMODE_SHARED, flags, 1000000, 0, &wf.Format, NULL))) {
                goto cleanup;
            }
        } else {
            goto cleanup;
        }
    }
    if (ev) {
        if (FAILED(IAudioClient_SetEventHandle(client, ev))) goto cleanup;
    }
    if (FAILED(IAudioClient_GetService(client, &BC_IID_IAudioCaptureClient, (void **)&cap)) || !cap) {
        goto cleanup;
    }
    if (FAILED(IAudioClient_Start(client))) goto cleanup;

    HANDLE poll_timer = NULL;
    if (!ev) {
        poll_timer = CreateWaitableTimerExW(NULL, NULL, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS);
        if (!poll_timer) poll_timer = CreateWaitableTimerW(NULL, FALSE, NULL);
    }

    float zeros[BC_BLOCK_SAMPLES] = {0};
    while (!InterlockedCompareExchange(&eng->stop, 0, 0)) {
        if (is_sys) {
            AcquireSRWLockShared(&eng->cfg_lock);
            uint32_t cur_pid = eng->sys_cfg.process_pid;
            bool cur_inc = eng->sys_cfg.include_process_tree;
            ReleaseSRWLockShared(&eng->cfg_lock);
            if (cur_pid != pid || (pid > 0 && cur_inc != include_tree)) break;
        }

        UINT32 pkt_frames = 0;
        while (SUCCEEDED(IAudioCaptureClient_GetNextPacketSize(cap, &pkt_frames)) && pkt_frames > 0) {
            BYTE *data = NULL;
            UINT32 num_frames = 0;
            DWORD fl = 0;
            if (FAILED(IAudioCaptureClient_GetBuffer(cap, &data, &num_frames, &fl, NULL, NULL))) break;
            if (num_frames > 0) {
                if (fl & AUDCLNT_BUFFERFLAGS_SILENT) {
                    size_t rem = (size_t)num_frames * BC_CH;
                    while (rem > 0) {
                        size_t chunk = rem < BC_BLOCK_SAMPLES ? rem : BC_BLOCK_SAMPLES;
                        ring_push(ring, zeros, chunk);
                        rem -= chunk;
                    }
                } else {
                    ring_push(ring, (const float *)data, (size_t)num_frames * BC_CH);
                }
            }
            IAudioCaptureClient_ReleaseBuffer(cap, num_frames);
        }

        if (ev) {
            WaitForSingleObject(ev, 20);
        } else if (poll_timer) {
            LARGE_INTEGER due;
            due.QuadPart = is_sys ? -100000LL : -50000LL;
            if (SetWaitableTimer(poll_timer, &due, 0, NULL, NULL, FALSE)) {
                WaitForSingleObject(poll_timer, 25);
            }
        } else {
            Sleep(is_sys ? 10 : 5);
        }
    }
    if (poll_timer) CloseHandle(poll_timer);
    IAudioClient_Stop(client);

cleanup:
    if (cap) IAudioCaptureClient_Release(cap);
    if (ev) CloseHandle(ev);
    if (client) IAudioClient_Release(client);
    if (dev) IMMDevice_Release(dev);
    if (en) IMMDeviceEnumerator_Release(en);
}

static DWORD WINAPI sys_cap_thread(LPVOID param) {
    BcAudioEngine *eng = (BcAudioEngine *)param;
    (void)SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    (void)CoInitializeEx(NULL, COINIT_MULTITHREADED);
    while (!InterlockedCompareExchange(&eng->stop, 0, 0)) {
        AcquireSRWLockShared(&eng->cfg_lock);
        uint32_t pid = eng->sys_cfg.process_pid;
        bool inc = eng->sys_cfg.include_process_tree;
        ReleaseSRWLockShared(&eng->cfg_lock);
        run_wasapi_capture(eng, true, pid, inc, &eng->sys_ring);
        sleep_cancel(&eng->stop, 300);
    }
    CoUninitialize();
    return 0;
}

static DWORD WINAPI mic_cap_thread(LPVOID param) {
    BcAudioEngine *eng = (BcAudioEngine *)param;
    (void)SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    (void)CoInitializeEx(NULL, COINIT_MULTITHREADED);
    while (!InterlockedCompareExchange(&eng->stop, 0, 0)) {
        run_wasapi_capture(eng, false, 0, true, &eng->mic_ring);
        sleep_cancel(&eng->stop, 500);
    }
    CoUninitialize();
    return 0;
}

static float smooth_db(float prev, float cur) {
    float dec = prev - 3.0f;
    float v = cur > dec ? cur : dec;
    return v < -100.0f ? -100.0f : v;
}

static DWORD WINAPI mixer_thread(LPVOID param) {
    BcAudioEngine *eng = (BcAudioEngine *)param;
    (void)SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    DspState sys_dsp = { .gate_open = true, .gate_gain = 1.0f, .noise_floor = 0.002f, .ns_gain = 1.0f };
    DspState mic_dsp = { .gate_open = true, .gate_gain = 1.0f, .noise_floor = 0.002f, .ns_gain = 1.0f };
    float sys_blk[BC_BLOCK_SAMPLES];
    float mic_blk[BC_BLOCK_SAMPLES];
    float mix_blk[BC_BLOCK_SAMPLES];
    float mon_blk[BC_BLOCK_SAMPLES];
    float duck_gain = 1.0f;
    bool sys_primed = false;
    bool mic_primed = false;

    LARGE_INTEGER qpf = {0}, qpc_start = {0}, qpc_now = {0};
    QueryPerformanceFrequency(&qpf);
    QueryPerformanceCounter(&qpc_start);
    HANDLE htimer = CreateWaitableTimerExW(NULL, NULL, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS);
    if (!htimer) htimer = CreateWaitableTimerW(NULL, FALSE, NULL);
    LONGLONG qpc_per_block = qpf.QuadPart / 100LL;
    uint64_t block_no = 0;

    while (!InterlockedCompareExchange(&eng->stop, 0, 0)) {
        AcquireSRWLockShared(&eng->cfg_lock);
        BcAudioChannelConfig sc = eng->sys_cfg;
        BcAudioChannelConfig mc = eng->mic_cfg;
        ReleaseSRWLockShared(&eng->cfg_lock);

        size_t scnt = ring_count(&eng->sys_ring);
        if (!sys_primed) {
            if (scnt >= BC_BLOCK_SAMPLES * 3u) sys_primed = true;
        }
        if (sys_primed) {
            if (!ring_pop_if_ready(&eng->sys_ring, sys_blk, BC_BLOCK_SAMPLES)) {
                sys_primed = false;
            }
        } else {
            memset(sys_blk, 0, sizeof(sys_blk));
        }

        size_t mcnt = ring_count(&eng->mic_ring);
        if (!mic_primed) {
            if (mcnt >= BC_BLOCK_SAMPLES * 3u) mic_primed = true;
        }
        if (mic_primed) {
            if (!ring_pop_if_ready(&eng->mic_ring, mic_blk, BC_BLOCK_SAMPLES)) {
                mic_primed = false;
            }
        } else {
            memset(mic_blk, 0, sizeof(mic_blk));
        }

        ChanMeter mm = dsp_process(&mic_dsp, &mc, mic_blk, BC_BLOCK_FRAMES);

        if (sc.ducking_enabled && !mc.muted) {
            float mrms = mm.rms_l_db > mm.rms_r_db ? mm.rms_l_db : mm.rms_r_db;
            float tgt = mrms > -36.0f ? 0.25f : 1.0f;
            for (size_t i = 0; i < BC_BLOCK_FRAMES; i++) {
                duck_gain += (tgt - duck_gain) * 0.01f;
                sys_blk[i * 2] *= duck_gain;
                sys_blk[i * 2 + 1] *= duck_gain;
            }
        } else {
            duck_gain = 1.0f;
        }

        ChanMeter sm = dsp_process(&sys_dsp, &sc, sys_blk, BC_BLOCK_FRAMES);

        AcquireSRWLockExclusive(&eng->meter_lock);
        if (sc.muted) {
            eng->meters.sys_peak_l_db = -100.0f;
            eng->meters.sys_peak_r_db = -100.0f;
            eng->meters.sys_rms_l_db = -100.0f;
            eng->meters.sys_rms_r_db = -100.0f;
            eng->meters.sys_comp_reduction_db = 0.0f;
            eng->meters.sys_gate_open = false;
        } else {
            eng->meters.sys_peak_l_db = smooth_db(eng->meters.sys_peak_l_db, sm.peak_l_db);
            eng->meters.sys_peak_r_db = smooth_db(eng->meters.sys_peak_r_db, sm.peak_r_db);
            eng->meters.sys_rms_l_db = smooth_db(eng->meters.sys_rms_l_db, sm.rms_l_db);
            eng->meters.sys_rms_r_db = smooth_db(eng->meters.sys_rms_r_db, sm.rms_r_db);
            eng->meters.sys_comp_reduction_db = sm.comp_gr_db;
            eng->meters.sys_gate_open = sm.gate_open;
        }
        if (mc.muted) {
            eng->meters.mic_peak_l_db = -100.0f;
            eng->meters.mic_peak_r_db = -100.0f;
            eng->meters.mic_rms_l_db = -100.0f;
            eng->meters.mic_rms_r_db = -100.0f;
            eng->meters.mic_comp_reduction_db = 0.0f;
            eng->meters.mic_gate_open = false;
        } else {
            eng->meters.mic_peak_l_db = smooth_db(eng->meters.mic_peak_l_db, mm.peak_l_db);
            eng->meters.mic_peak_r_db = smooth_db(eng->meters.mic_peak_r_db, mm.peak_r_db);
            eng->meters.mic_rms_l_db = smooth_db(eng->meters.mic_rms_l_db, mm.rms_l_db);
            eng->meters.mic_rms_r_db = smooth_db(eng->meters.mic_rms_r_db, mm.rms_r_db);
            eng->meters.mic_comp_reduction_db = mm.comp_gr_db;
            eng->meters.mic_gate_open = mm.gate_open;
        }
        ReleaseSRWLockExclusive(&eng->meter_lock);

        bool mon_s = (sc.monitor_mode == 1 || sc.monitor_mode == 2);
        bool mon_m = (mc.monitor_mode == 1 || mc.monitor_mode == 2);
        if (mon_s || mon_m) {
            for (size_t i = 0; i < BC_BLOCK_SAMPLES; i++) {
                float v = (mon_s ? sys_blk[i] : 0.0f) + (mon_m ? mic_blk[i] : 0.0f);
                if (v > 1.0f) v = 1.0f; else if (v < -1.0f) v = -1.0f;
                mon_blk[i] = v;
            }
            ring_push(&eng->mon_ring, mon_blk, BC_BLOCK_SAMPLES);
        }

        if (eng->record_enabled) {
            bool out_s = (sc.monitor_mode != 1);
            bool out_m = (mc.monitor_mode != 1);
            for (size_t i = 0; i < BC_BLOCK_SAMPLES; i++) {
                float v = (out_s ? sys_blk[i] : 0.0f) + (out_m ? mic_blk[i] : 0.0f);
                if (v > 1.0f) v = 1.0f; else if (v < -1.0f) v = -1.0f;
                mix_blk[i] = v;
            }
            ring_push(&eng->mix_out, mix_blk, BC_BLOCK_SAMPLES);
            if (InterlockedCompareExchange(&eng->active_tracks, 0, 0) > 1) {
                ring_push(&eng->sys_out, sys_blk, BC_BLOCK_SAMPLES);
                ring_push(&eng->mic_out, mic_blk, BC_BLOCK_SAMPLES);
                ring_push(&eng->mix2_out, mix_blk, BC_BLOCK_SAMPLES);
            }
        }

        block_no++;
        QueryPerformanceCounter(&qpc_now);
        LONGLONG target = qpc_start.QuadPart + (LONGLONG)block_no * qpc_per_block;
        LONGLONG rem = target - qpc_now.QuadPart;
        if (rem > 0) {
            LONGLONG wait_100ns = (rem * 10000000LL) / qpf.QuadPart;
            if (htimer && wait_100ns > 5000LL) {
                LARGE_INTEGER due;
                due.QuadPart = -wait_100ns;
                if (SetWaitableTimer(htimer, &due, 0, NULL, NULL, FALSE)) {
                    WaitForSingleObject(htimer, 50);
                }
            }
        } else if (-rem > qpc_per_block * 5LL) {
            qpc_start.QuadPart = qpc_now.QuadPart - (LONGLONG)block_no * qpc_per_block;
        }
    }
    if (htimer) CloseHandle(htimer);
    return 0;
}

static bool monitor_is_on(BcAudioEngine *eng) {
    AcquireSRWLockShared(&eng->cfg_lock);
    bool on = (eng->sys_cfg.monitor_mode == 1 || eng->sys_cfg.monitor_mode == 2 ||
               eng->mic_cfg.monitor_mode == 1 || eng->mic_cfg.monitor_mode == 2);
    ReleaseSRWLockShared(&eng->cfg_lock);
    return on;
}

static DWORD WINAPI monitor_thread(LPVOID param) {
    BcAudioEngine *eng = (BcAudioEngine *)param;
    (void)CoInitializeEx(NULL, COINIT_MULTITHREADED);
    while (!InterlockedCompareExchange(&eng->stop, 0, 0)) {
        if (!monitor_is_on(eng)) {
            sleep_cancel(&eng->stop, 100);
            continue;
        }
        IMMDeviceEnumerator *en = NULL;
        IMMDevice *dev = NULL;
        IAudioClient *client = NULL;
        IAudioRenderClient *rc = NULL;
        HANDLE ev = CreateEventW(NULL, FALSE, FALSE, NULL);
        WAVEFORMATEXTENSIBLE wf;
        fill_waveformat_f32(&wf);
        UINT32 buf_frames = 0;

        if (SUCCEEDED(CoCreateInstance(&BC_CLSID_MMDeviceEnumerator, NULL, CLSCTX_ALL, &BC_IID_IMMDeviceEnumerator, (void **)&en)) && en &&
            SUCCEEDED(IMMDeviceEnumerator_GetDefaultAudioEndpoint(en, eRender, eConsole, &dev)) && dev &&
            SUCCEEDED(IMMDevice_Activate(dev, &BC_IID_IAudioClient, CLSCTX_ALL, NULL, (void **)&client)) && client &&
            SUCCEEDED(IAudioClient_Initialize(client, AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                200000, 0, &wf.Format, NULL)) &&
            SUCCEEDED(IAudioClient_SetEventHandle(client, ev)) &&
            SUCCEEDED(IAudioClient_GetBufferSize(client, &buf_frames)) &&
            SUCCEEDED(IAudioClient_GetService(client, &BC_IID_IAudioRenderClient, (void **)&rc)) && rc) {
            BYTE *init_b = NULL;
            if (SUCCEEDED(IAudioRenderClient_GetBuffer(rc, buf_frames, &init_b))) {
                memset(init_b, 0, (size_t)buf_frames * BC_CH * sizeof(float));
                IAudioRenderClient_ReleaseBuffer(rc, buf_frames, 0);
            }
            if (SUCCEEDED(IAudioClient_Start(client))) {
                while (!InterlockedCompareExchange(&eng->stop, 0, 0) && monitor_is_on(eng)) {
                    WaitForSingleObject(ev, 25);
                    UINT32 pad = 0;
                    if (FAILED(IAudioClient_GetCurrentPadding(client, &pad))) break;
                    UINT32 avail = buf_frames > pad ? (buf_frames - pad) : 0;
                    if (avail > 0) {
                        BYTE *dst = NULL;
                        if (SUCCEEDED(IAudioRenderClient_GetBuffer(rc, avail, &dst))) {
                            ring_pop(&eng->mon_ring, (float *)dst, (size_t)avail * BC_CH);
                            IAudioRenderClient_ReleaseBuffer(rc, avail, 0);
                        }
                    }
                }
                IAudioClient_Stop(client);
            }
        }
        if (rc) IAudioRenderClient_Release(rc);
        if (client) IAudioClient_Release(client);
        if (dev) IMMDevice_Release(dev);
        if (en) IMMDeviceEnumerator_Release(en);
        if (ev) CloseHandle(ev);
        sleep_cancel(&eng->stop, 200);
    }
    CoUninitialize();
    return 0;
}

BcAudioEngine *bc_audio_engine_start(bool record_enabled) {
    BcAudioEngine *eng = (BcAudioEngine *)calloc(1, sizeof(BcAudioEngine));
    if (!eng) return NULL;
    eng->record_enabled = record_enabled;
    eng->active_tracks = 1;
    InitializeSRWLock(&eng->cfg_lock);
    InitializeSRWLock(&eng->meter_lock);
    default_chan_cfg(&eng->sys_cfg);
    default_chan_cfg(&eng->mic_cfg);
    eng->meters.sys_peak_l_db = -100.0f;
    eng->meters.sys_peak_r_db = -100.0f;
    eng->meters.sys_rms_l_db = -100.0f;
    eng->meters.sys_rms_r_db = -100.0f;
    eng->meters.mic_peak_l_db = -100.0f;
    eng->meters.mic_peak_r_db = -100.0f;
    eng->meters.mic_rms_l_db = -100.0f;
    eng->meters.mic_rms_r_db = -100.0f;
    eng->meters.sys_gate_open = true;
    eng->meters.mic_gate_open = true;

    ring_init(&eng->sys_ring, BC_CAP_RING_SAMPLES);
    ring_init(&eng->mic_ring, BC_CAP_RING_SAMPLES);
    ring_init(&eng->mon_ring, BC_CAP_RING_SAMPLES);
    ring_init(&eng->mix_out, BC_OUT_RING_SAMPLES);
    ring_init(&eng->sys_out, BC_OUT_RING_SAMPLES);
    ring_init(&eng->mic_out, BC_OUT_RING_SAMPLES);
    ring_init(&eng->mix2_out, BC_OUT_RING_SAMPLES);

    eng->threads[0] = CreateThread(NULL, 0, sys_cap_thread, eng, 0, NULL);
    eng->threads[1] = CreateThread(NULL, 0, mic_cap_thread, eng, 0, NULL);
    eng->threads[2] = CreateThread(NULL, 0, mixer_thread, eng, 0, NULL);
    eng->threads[3] = CreateThread(NULL, 0, monitor_thread, eng, 0, NULL);
    return eng;
}

void bc_audio_engine_stop(BcAudioEngine *eng) {
    if (!eng) return;
    InterlockedExchange(&eng->stop, 1);
}

void bc_audio_engine_destroy(BcAudioEngine *eng) {
    if (!eng) return;
    InterlockedExchange(&eng->stop, 1);
    for (int i = 0; i < 4; i++) {
        if (eng->threads[i]) {
            WaitForSingleObject(eng->threads[i], 3000);
            CloseHandle(eng->threads[i]);
            eng->threads[i] = NULL;
        }
    }
    ring_free(&eng->sys_ring);
    ring_free(&eng->mic_ring);
    ring_free(&eng->mon_ring);
    ring_free(&eng->mix_out);
    ring_free(&eng->sys_out);
    ring_free(&eng->mic_out);
    ring_free(&eng->mix2_out);
    free(eng);
}

void bc_audio_engine_set_channel(BcAudioEngine *eng, uint32_t ch, const BcAudioChannelConfig *cfg) {
    if (!eng || !cfg) return;
    AcquireSRWLockExclusive(&eng->cfg_lock);
    if (ch == 0) eng->sys_cfg = *cfg;
    else eng->mic_cfg = *cfg;
    ReleaseSRWLockExclusive(&eng->cfg_lock);
}

void bc_audio_engine_meters(BcAudioEngine *eng, BcAudioMeters *out) {
    if (!eng || !out) return;
    AcquireSRWLockShared(&eng->meter_lock);
    *out = eng->meters;
    ReleaseSRWLockShared(&eng->meter_lock);
}

static FloatRing *select_out_ring(BcAudioEngine *eng, uint32_t track_index) {
    if (track_index > 0 && eng && InterlockedCompareExchange(&eng->active_tracks, 0, 0) < (LONG)(track_index + 1)) {
        InterlockedExchange(&eng->active_tracks, (LONG)(track_index + 1));
    }
    if (track_index == 1) return &eng->sys_out;
    if (track_index == 2) return &eng->mic_out;
    if (track_index == 3) return &eng->mix2_out;
    return &eng->mix_out;
}

size_t bc_audio_engine_available(BcAudioEngine *eng, uint32_t track_index) {
    if (!eng) return 0;
    return ring_count(select_out_ring(eng, track_index));
}

bool bc_audio_engine_try_pop_track_1024(BcAudioEngine *eng, uint32_t track_index, int16_t *dst_i16_2048) {
    if (!eng || !dst_i16_2048) return false;
    float tmp[2048];
    if (!ring_pop_if_ready(select_out_ring(eng, track_index), tmp, 2048)) {
        return false;
    }
    for (size_t i = 0; i < 2048; i++) {
        float s = tmp[i];
        if (s > 1.0f) s = 1.0f; else if (s < -1.0f) s = -1.0f;
        dst_i16_2048[i] = (int16_t)(s * 32767.0f);
    }
    return true;
}

void bc_audio_engine_pop_track_1024(BcAudioEngine *eng, uint32_t track_index, int16_t *dst_i16_2048) {
    if (!eng || !dst_i16_2048) return;
    float tmp[2048];
    ring_pop(select_out_ring(eng, track_index), tmp, 2048);
    for (size_t i = 0; i < 2048; i++) {
        float s = tmp[i];
        if (s > 1.0f) s = 1.0f; else if (s < -1.0f) s = -1.0f;
        dst_i16_2048[i] = (int16_t)(s * 32767.0f);
    }
}
