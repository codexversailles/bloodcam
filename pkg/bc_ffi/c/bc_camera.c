#include "bc_internal.h"
#include <mfapi.h>
#include <mfidl.h>
#include <mfreadwrite.h>
#include <mferror.h>

static const GUID BC_MF_DEVSOURCE_ATTR_SOURCE_TYPE =
    {0xc60ac5fe, 0x252a, 0x478f, {0xa0, 0xef, 0xbc, 0x8f, 0xa5, 0xf7, 0xca, 0xd3}};
static const GUID BC_MF_DEVSOURCE_ATTR_VIDCAP_GUID =
    {0x8ac3587a, 0x4ae7, 0x42d8, {0x99, 0xe0, 0x0a, 0x60, 0x13, 0xee, 0xf9, 0x0f}};
static const GUID BC_MF_DEVSOURCE_ATTR_FRIENDLY_NAME =
    {0x60d0e559, 0x52f8, 0x4fa2, {0xbb, 0xce, 0xac, 0xdb, 0x34, 0xa8, 0xec, 0x01}};
static const GUID BC_MF_MT_MAJOR_TYPE =
    {0x48eba18e, 0xf8c9, 0x4687, {0xbf, 0x11, 0x0a, 0x74, 0xc9, 0xf9, 0x6a, 0x8f}};
static const GUID BC_MF_MT_SUBTYPE =
    {0xf7e34c9a, 0x42e8, 0x4714, {0xb7, 0x4b, 0xcb, 0x29, 0xd7, 0x2c, 0x35, 0xe5}};
static const GUID BC_MF_MT_FRAME_SIZE =
    {0x1652c33d, 0xd6b2, 0x4012, {0xb8, 0x34, 0x72, 0x03, 0x08, 0x49, 0xa3, 0x7d}};
static const GUID BC_MFMediaType_Video =
    {0x73646976, 0x0000, 0x0010, {0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71}};
static const GUID BC_MFVideoFormat_RGB32 =
    {0x00000016, 0x0000, 0x0010, {0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71}};
static const GUID BC_MFVideoFormat_ARGB32 =
    {0x00000015, 0x0000, 0x0010, {0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71}};
static const GUID BC_MF_SOURCE_READER_ENABLE_VIDEO_PROC =
    {0xfb394f3d, 0xccf1, 0x42ee, {0xbb, 0xb3, 0xf9, 0xb8, 0x45, 0xd5, 0x68, 0x1d}};
static const GUID BC_IID_IMFMediaSource =
    {0x279a808d, 0xaec7, 0x40c8, {0x9c, 0x6b, 0xa6, 0xb4, 0x92, 0xc7, 0x8a, 0x66}};

static uint32_t enum_vidcap_devices(IMFActivate ***out_acts) {
    *out_acts = NULL;
    IMFAttributes *attrs = NULL;
    if (FAILED(MFCreateAttributes(&attrs, 1)) || !attrs) return 0;
    HRESULT hr = IMFAttributes_SetGUID(attrs, &BC_MF_DEVSOURCE_ATTR_SOURCE_TYPE, &BC_MF_DEVSOURCE_ATTR_VIDCAP_GUID);
    UINT32 count = 0;
    if (SUCCEEDED(hr)) {
        hr = MFEnumDeviceSources(attrs, out_acts, &count);
    }
    IMFAttributes_Release(attrs);
    if (FAILED(hr)) {
        *out_acts = NULL;
        return 0;
    }
    return count;
}

static void free_vidcap_devices(IMFActivate **acts, uint32_t count) {
    if (!acts) return;
    for (uint32_t i = 0; i < count; i++) {
        if (acts[i]) IMFActivate_Release(acts[i]);
    }
    CoTaskMemFree(acts);
}

uint32_t bc_camera_count(void) {
    HRESULT co = CoInitializeEx(NULL, COINIT_MULTITHREADED);
    (void)MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET);
    IMFActivate **acts = NULL;
    uint32_t count = enum_vidcap_devices(&acts);
    free_vidcap_devices(acts, count);
    if (SUCCEEDED(co)) CoUninitialize();
    return count;
}

uint32_t bc_camera_name(uint32_t index, uint8_t *out_ptr, size_t out_cap) {
    if (!out_ptr || out_cap == 0) return 0;
    HRESULT co = CoInitializeEx(NULL, COINIT_MULTITHREADED);
    (void)MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET);
    IMFActivate **acts = NULL;
    uint32_t count = enum_vidcap_devices(&acts);
    uint32_t written = 0;
    if (index < count && acts[index]) {
        WCHAR *wname = NULL;
        UINT32 wlen = 0;
        if (SUCCEEDED(IMFActivate_GetAllocatedString(acts[index], &BC_MF_DEVSOURCE_ATTR_FRIENDLY_NAME, &wname, &wlen)) && wname) {
            int n = WideCharToMultiByte(CP_UTF8, 0, wname, (int)wlen, (char *)out_ptr, (int)out_cap, NULL, NULL);
            if (n > 0) written = (uint32_t)n;
            CoTaskMemFree(wname);
        }
    }
    free_vidcap_devices(acts, count);
    if (SUCCEEDED(co)) CoUninitialize();
    return written;
}

struct BcCamera {
    uint32_t index;
    volatile LONG stop;
    HANDLE thread;
    SRWLOCK lock;
    uint8_t *bgra;
    size_t cap;
    uint32_t width;
    uint32_t height;
    uint64_t seq;
};

static DWORD WINAPI camera_worker(LPVOID param) {
    BcCamera *cam = (BcCamera *)param;
    HRESULT co = CoInitializeEx(NULL, COINIT_MULTITHREADED);
    (void)MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET);

    IMFActivate **acts = NULL;
    uint32_t count = enum_vidcap_devices(&acts);
    if (cam->index >= count || !acts[cam->index]) {
        free_vidcap_devices(acts, count);
        if (SUCCEEDED(co)) CoUninitialize();
        return 0;
    }

    IMFMediaSource *src = NULL;
    HRESULT hr = IMFActivate_ActivateObject(acts[cam->index], &BC_IID_IMFMediaSource, (void **)&src);
    free_vidcap_devices(acts, count);
    if (FAILED(hr) || !src) {
        if (SUCCEEDED(co)) CoUninitialize();
        return 0;
    }

    IMFAttributes *rattrs = NULL;
    (void)MFCreateAttributes(&rattrs, 1);
    if (rattrs) {
        (void)IMFAttributes_SetUINT32(rattrs, &BC_MF_SOURCE_READER_ENABLE_VIDEO_PROC, 1);
    }
    IMFSourceReader *reader = NULL;
    hr = MFCreateSourceReaderFromMediaSource(src, rattrs, &reader);
    if (rattrs) IMFAttributes_Release(rattrs);
    if (FAILED(hr) || !reader) {
        IMFMediaSource_Shutdown(src);
        IMFMediaSource_Release(src);
        if (SUCCEEDED(co)) CoUninitialize();
        return 0;
    }

    IMFMediaType *mt = NULL;
    if (SUCCEEDED(MFCreateMediaType(&mt)) && mt) {
        (void)IMFMediaType_SetGUID(mt, &BC_MF_MT_MAJOR_TYPE, &BC_MFMediaType_Video);
        (void)IMFMediaType_SetGUID(mt, &BC_MF_MT_SUBTYPE, &BC_MFVideoFormat_RGB32);
        if (FAILED(IMFSourceReader_SetCurrentMediaType(reader, (DWORD)MF_SOURCE_READER_FIRST_VIDEO_STREAM, NULL, mt))) {
            (void)IMFMediaType_SetGUID(mt, &BC_MF_MT_SUBTYPE, &BC_MFVideoFormat_ARGB32);
            (void)IMFSourceReader_SetCurrentMediaType(reader, (DWORD)MF_SOURCE_READER_FIRST_VIDEO_STREAM, NULL, mt);
        }
        IMFMediaType_Release(mt);
    }

    uint32_t w = 640, h = 480;
    IMFMediaType *cur = NULL;
    if (SUCCEEDED(IMFSourceReader_GetCurrentMediaType(reader, (DWORD)MF_SOURCE_READER_FIRST_VIDEO_STREAM, &cur)) && cur) {
        UINT64 sz = 0;
        if (SUCCEEDED(IMFMediaType_GetUINT64(cur, &BC_MF_MT_FRAME_SIZE, &sz))) {
            uint32_t cw = (uint32_t)(sz >> 32);
            uint32_t ch = (uint32_t)(sz & 0xFFFFFFFFu);
            if (cw >= 2 && ch >= 2) { w = cw; h = ch; }
        }
        IMFMediaType_Release(cur);
    }

    while (!InterlockedCompareExchange(&cam->stop, 0, 0)) {
        DWORD stream_idx = 0, flags = 0;
        LONGLONG ts = 0;
        IMFSample *sample = NULL;
        hr = IMFSourceReader_ReadSample(reader, (DWORD)MF_SOURCE_READER_FIRST_VIDEO_STREAM, 0, &stream_idx, &flags, &ts, &sample);
        if (FAILED(hr)) {
            Sleep(16);
            continue;
        }
        if (flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED) {
            IMFMediaType *nc = NULL;
            if (SUCCEEDED(IMFSourceReader_GetCurrentMediaType(reader, (DWORD)MF_SOURCE_READER_FIRST_VIDEO_STREAM, &nc)) && nc) {
                UINT64 sz = 0;
                if (SUCCEEDED(IMFMediaType_GetUINT64(nc, &BC_MF_MT_FRAME_SIZE, &sz))) {
                    uint32_t cw = (uint32_t)(sz >> 32);
                    uint32_t ch = (uint32_t)(sz & 0xFFFFFFFFu);
                    if (cw >= 2 && ch >= 2) { w = cw; h = ch; }
                }
                IMFMediaType_Release(nc);
            }
        }
        if (sample) {
            IMFMediaBuffer *buf = NULL;
            if (SUCCEEDED(IMFSample_ConvertToContiguousBuffer(sample, &buf)) && buf) {
                BYTE *ptr = NULL;
                DWORD max_len = 0, cur_len = 0;
                if (SUCCEEDED(IMFMediaBuffer_Lock(buf, &ptr, &max_len, &cur_len)) && ptr && cur_len >= (DWORD)(w * h * 4)) {
                    size_t need = (size_t)w * (size_t)h * 4;
                    AcquireSRWLockExclusive(&cam->lock);
                    if (cam->cap < need) {
                        uint8_t *nb = (uint8_t *)realloc(cam->bgra, need);
                        if (nb) { cam->bgra = nb; cam->cap = need; }
                    }
                    if (cam->bgra && cam->cap >= need) {
                        memcpy(cam->bgra, ptr, need);
                        for (size_t px = 3; px < need; px += 4) cam->bgra[px] = 255u;
                        cam->width = w;
                        cam->height = h;
                        cam->seq++;
                    }
                    ReleaseSRWLockExclusive(&cam->lock);
                    IMFMediaBuffer_Unlock(buf);
                }
                IMFMediaBuffer_Release(buf);
            }
            IMFSample_Release(sample);
        } else {
            Sleep(8);
        }
    }

    IMFSourceReader_Release(reader);
    IMFMediaSource_Shutdown(src);
    IMFMediaSource_Release(src);
    if (SUCCEEDED(co)) CoUninitialize();
    return 0;
}

BcCamera *bc_camera_open(uint32_t index) {
    BcCamera *cam = (BcCamera *)calloc(1, sizeof(BcCamera));
    if (!cam) return NULL;
    cam->index = index;
    InitializeSRWLock(&cam->lock);
    cam->thread = CreateThread(NULL, 0, camera_worker, cam, 0, NULL);
    if (!cam->thread) {
        free(cam);
        return NULL;
    }
    return cam;
}

bool bc_camera_read_latest(BcCamera *cam, uint8_t **buf, size_t *cap_bytes, uint32_t *out_w, uint32_t *out_h) {
    if (!cam || !buf || !cap_bytes || !out_w || !out_h) return false;
    AcquireSRWLockShared(&cam->lock);
    if (cam->seq == 0 || !cam->bgra || cam->width == 0 || cam->height == 0) {
        ReleaseSRWLockShared(&cam->lock);
        return false;
    }
    size_t need = (size_t)cam->width * (size_t)cam->height * 4;
    if (*cap_bytes < need) {
        uint8_t *nb = (uint8_t *)realloc(*buf, need);
        if (!nb) {
            ReleaseSRWLockShared(&cam->lock);
            return false;
        }
        *buf = nb;
        *cap_bytes = need;
    }
    memcpy(*buf, cam->bgra, need);
    *out_w = cam->width;
    *out_h = cam->height;
    ReleaseSRWLockShared(&cam->lock);
    return true;
}

void bc_camera_close(BcCamera *cam) {
    if (!cam) return;
    InterlockedExchange(&cam->stop, 1);
    if (cam->thread) {
        WaitForSingleObject(cam->thread, 1500);
        CloseHandle(cam->thread);
    }
    free(cam->bgra);
    free(cam);
}
