#include "bc_internal.h"
#include <mfapi.h>
#include <mfidl.h>
#include <mftransform.h>
#include <mferror.h>
#include <strmif.h>
#include <codecapi.h>

static const GUID BC_IID_ICodecAPI =
    {0x901db4c7, 0x31ce, 0x41a2, {0x85, 0xdc, 0x8f, 0xa0, 0xbf, 0x41, 0xb8, 0xda}};
static const GUID BC_IID_IMFMediaEventGenerator =
    {0x2cd0bd52, 0xbcd5, 0x4b89, {0xb6, 0x2c, 0xea, 0xdc, 0x0c, 0x03, 0x1e, 0x7d}};
static const GUID BC_IID_IMF2DBuffer =
    {0x7dc9d5f9, 0x9ed9, 0x44ec, {0x9b, 0xbf, 0x06, 0x00, 0xbb, 0x58, 0x9f, 0xbb}};
static const GUID BC_IID_ID3D11Texture2D =
    {0x6f15aaf2, 0xd208, 0x4e89, {0x9a, 0xb4, 0x48, 0x95, 0x35, 0xd3, 0x4f, 0x9c}};
static const GUID BC_CODECAPI_RateControlMode =
    {0x1c0608e9, 0x370c, 0x4710, {0x8a, 0x58, 0xcb, 0x61, 0x81, 0xc8, 0x02, 0x99}};
static const GUID BC_CODECAPI_MeanBitRate =
    {0xf7222374, 0x2144, 0x4815, {0xb5, 0x50, 0xa3, 0x7f, 0x8e, 0x12, 0xee, 0x52}};
static const GUID BC_CODECAPI_MaxBitRate =
    {0x9651eae4, 0x39b9, 0x4ebf, {0x85, 0xef, 0xd7, 0xf4, 0x44, 0xec, 0x74, 0x65}};
static const GUID BC_CODECAPI_BufferSize =
    {0x0db96574, 0xb6a4, 0x4c8b, {0x81, 0x06, 0x37, 0x73, 0xde, 0x03, 0x10, 0xcd}};
static const GUID BC_CODECAPI_GopSize =
    {0x95f31b26, 0x95a4, 0x41aa, {0x93, 0x03, 0x24, 0x6a, 0x7f, 0xc6, 0xee, 0xf1}};
static const GUID BC_CODECAPI_BPictureCount =
    {0x8d390aac, 0xdc5c, 0x4200, {0xb5, 0x7f, 0x81, 0x4d, 0x04, 0xba, 0xba, 0xb2}};
static const GUID BC_CODECAPI_LowLatencyMode =
    {0x9c27891a, 0xed7a, 0x40e1, {0x88, 0xe8, 0xb2, 0x27, 0x27, 0xa0, 0x24, 0xee}};
static const GUID BC_CODECAPI_QualityVsSpeed =
    {0x98332df8, 0x03cd, 0x476b, {0x89, 0xfa, 0x3f, 0x9e, 0x44, 0x2d, 0xec, 0x9f}};
static const GUID BC_CODECAPI_ForceKeyFrame =
    {0x398c1b98, 0x8353, 0x475a, {0x9e, 0xf2, 0x8f, 0x26, 0x5d, 0x26, 0x03, 0x45}};
static const GUID BC_MFT_FRIENDLY_NAME =
    {0x314ffbae, 0x5b41, 0x4c95, {0x9c, 0x19, 0x4e, 0x7d, 0x58, 0x6f, 0xac, 0xe3}};

static void codec_set_u32(ICodecAPI *api, const GUID *key, uint32_t val) {
    VARIANT v = {0};
    v.vt = VT_UI4;
    v.ulVal = val;
    (void)ICodecAPI_SetValue(api, key, &v);
}

static void codec_set_bool(ICodecAPI *api, const GUID *key, bool val) {
    VARIANT v = {0};
    v.vt = VT_BOOL;
    v.boolVal = val ? VARIANT_TRUE : VARIANT_FALSE;
    (void)ICodecAPI_SetValue(api, key, &v);
}

static void ensure_mf(void) {
    static volatile LONG inited = 0;
    if (InterlockedCompareExchange(&inited, 1, 0) == 0) {
        (void)MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET);
    }
}

static const GUID *codec_subtype(uint32_t codec) {
    if (codec == 1) return &MFVideoFormat_HEVC;
    if (codec == 2) return &MFVideoFormat_AV1;
    return &MFVideoFormat_H264;
}

bool bc_mf_probe_hw_h264(void) {
    ensure_mf();
    MFT_REGISTER_TYPE_INFO out_info = { MFMediaType_Video, MFVideoFormat_H264 };
    IMFActivate **acts = NULL;
    UINT32 count = 0;
    HRESULT hr = MFTEnumEx(MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER, NULL, &out_info, &acts, &count);
    bool found = SUCCEEDED(hr) && count > 0;
    if (acts) {
        for (UINT32 i = 0; i < count; i++) {
            if (acts[i]) IMFActivate_Release(acts[i]);
        }
        CoTaskMemFree(acts);
    }
    return found;
}

struct BcVideoEncoder {
    IMFTransform *mft;
    IMFMediaEventGenerator *evgen;
    IMFDXGIDeviceManager *dxgi_mgr;
    IMFActivate *act;
    bool is_async;
    bool is_d3d11;
    bool need_input_ready;
    uint32_t width;
    uint32_t height;
    uint32_t fps;
    uint32_t codec;
    bool provides_samples;
    uint32_t out_buf_size;
    uint64_t in_frame_index;
    uint64_t frame_index;
    uint8_t vps[256];
    size_t vps_len;
    uint8_t sps[256];
    size_t sps_len;
    uint8_t pps[256];
    size_t pps_len;
    uint8_t *avcc_buf;
    size_t avcc_cap;
};

static size_t find_start_code(const uint8_t *buf, size_t len, size_t pos, size_t *sc_len) {
    while (pos + 3 <= len) {
        if (buf[pos] == 0 && buf[pos + 1] == 0) {
            if (buf[pos + 2] == 1) { *sc_len = 3; return pos; }
            if (pos + 4 <= len && buf[pos + 2] == 0 && buf[pos + 3] == 1) { *sc_len = 4; return pos; }
        }
        pos++;
    }
    *sc_len = 0;
    return len;
}

static int pull_video_mft_once(BcVideoEncoder *e, BcPacketEmitFn emit, void *ctx) {
    MFT_OUTPUT_DATA_BUFFER odb = {0};
    IMFSample *alloc_sample = NULL;
    if (!e->provides_samples) {
        if (FAILED(MFCreateSample(&alloc_sample))) return -1;
        IMFMediaBuffer *mb = NULL;
        if (FAILED(MFCreateMemoryBuffer(e->out_buf_size > 262144 ? e->out_buf_size : 262144, &mb))) {
            IMFSample_Release(alloc_sample);
            return -1;
        }
        IMFSample_AddBuffer(alloc_sample, mb);
        IMFMediaBuffer_Release(mb);
        odb.pSample = alloc_sample;
    }
    DWORD status = 0;
    HRESULT hr = IMFTransform_ProcessOutput(e->mft, 0, 1, &odb, &status);
    if (odb.pEvents) IMFCollection_Release(odb.pEvents);
    if (hr == MF_E_TRANSFORM_NEED_MORE_INPUT) {
        if (alloc_sample) IMFSample_Release(alloc_sample);
        return 0;
    }
    if (hr == MF_E_TRANSFORM_STREAM_CHANGE) {
        if (alloc_sample) IMFSample_Release(alloc_sample);
        IMFMediaType *mt = NULL;
        if (SUCCEEDED(IMFTransform_GetOutputAvailableType(e->mft, 0, 0, &mt)) && mt) {
            IMFTransform_SetOutputType(e->mft, 0, mt, 0);
            IMFMediaType_Release(mt);
        }
        return 2;
    }
    if (FAILED(hr) || !odb.pSample) {
        if (alloc_sample) IMFSample_Release(alloc_sample);
        return -1;
    }

    IMFMediaBuffer *cbuf = NULL;
    if (SUCCEEDED(IMFSample_ConvertToContiguousBuffer(odb.pSample, &cbuf)) && cbuf) {
        BYTE *ptr = NULL;
        DWORD cur_len = 0;
        if (SUCCEEDED(IMFMediaBuffer_Lock(cbuf, &ptr, NULL, &cur_len)) && ptr && cur_len > 0) {
            size_t need_avcc = (size_t)cur_len + 128u;
            if (e->avcc_cap < need_avcc) {
                uint8_t *nb = (uint8_t *)realloc(e->avcc_buf, need_avcc);
                if (nb) { e->avcc_buf = nb; e->avcc_cap = need_avcc; }
            }
            uint8_t *avcc = e->avcc_buf;
            size_t avcc_len = 0;
            bool keyframe = false;
            if (avcc && e->avcc_cap >= need_avcc) {
                size_t pos = 0;
                while (pos < cur_len) {
                    size_t sc = 0;
                    size_t start = find_start_code(ptr, cur_len, pos, &sc);
                    if (sc == 0) break;
                    size_t nal_start = start + sc;
                    size_t next_sc = 0;
                    size_t next = find_start_code(ptr, cur_len, nal_start, &next_sc);
                    size_t nal_len = next - nal_start;
                    if (nal_len > 0) {
                        const uint8_t *nal = ptr + nal_start;
                        if (e->codec == 0) {
                            uint8_t nt = nal[0] & 0x1F;
                            if (nt == 7 && nal_len <= sizeof(e->sps)) {
                                memcpy(e->sps, nal, nal_len);
                                e->sps_len = nal_len;
                            } else if (nt == 8 && nal_len <= sizeof(e->pps)) {
                                memcpy(e->pps, nal, nal_len);
                                e->pps_len = nal_len;
                            } else {
                                if (nt == 5) keyframe = true;
                                avcc[avcc_len++] = (uint8_t)((nal_len >> 24) & 0xFF);
                                avcc[avcc_len++] = (uint8_t)((nal_len >> 16) & 0xFF);
                                avcc[avcc_len++] = (uint8_t)((nal_len >> 8) & 0xFF);
                                avcc[avcc_len++] = (uint8_t)(nal_len & 0xFF);
                                memcpy(avcc + avcc_len, nal, nal_len);
                                avcc_len += nal_len;
                            }
                        } else {
                            uint8_t nt = (nal[0] >> 1) & 0x3F;
                            if (e->codec == 1 && nt == 32 && nal_len <= sizeof(e->vps)) {
                                memcpy(e->vps, nal, nal_len);
                                e->vps_len = nal_len;
                            } else if (e->codec == 1 && nt == 33 && nal_len <= sizeof(e->sps)) {
                                memcpy(e->sps, nal, nal_len);
                                e->sps_len = nal_len;
                            } else if (e->codec == 1 && nt == 34 && nal_len <= sizeof(e->pps)) {
                                memcpy(e->pps, nal, nal_len);
                                e->pps_len = nal_len;
                            } else {
                                if (nt >= 16 && nt <= 21) keyframe = true;
                                avcc[avcc_len++] = (uint8_t)((nal_len >> 24) & 0xFF);
                                avcc[avcc_len++] = (uint8_t)((nal_len >> 16) & 0xFF);
                                avcc[avcc_len++] = (uint8_t)((nal_len >> 8) & 0xFF);
                                avcc[avcc_len++] = (uint8_t)(nal_len & 0xFF);
                                memcpy(avcc + avcc_len, nal, nal_len);
                                avcc_len += nal_len;
                            }
                        }
                    }
                    pos = next;
                }
                if (avcc_len > 0 && emit) {
                    uint32_t dur90 = 90000u / (e->fps > 0 ? e->fps : 30u);
                    BcEncodedPacket pkt = {
                        .track_id = 1,
                        .dts = e->frame_index * (uint64_t)dur90,
                        .duration = dur90,
                        .keyframe = keyframe,
                        .data = avcc,
                        .len = avcc_len
                    };
                    e->frame_index++;
                    emit(ctx, &pkt);
                }
            }
            IMFMediaBuffer_Unlock(cbuf);
        }
        IMFMediaBuffer_Release(cbuf);
    }
    IMFSample_Release(odb.pSample);
    return 1;
}

static void drain_video_mft(BcVideoEncoder *e, BcPacketEmitFn emit, void *ctx) {
    for (;;) {
        int r = pull_video_mft_once(e, emit, ctx);
        if (r <= 0) break;
    }
}

static BcVideoEncoder *try_open_video_mft(
    IMFActivate *act,
    bool hardware,
    uint32_t width,
    uint32_t height,
    uint32_t fps,
    uint32_t bitrate_bps,
    uint32_t codec,
    void *d3d_device
) {
    IMFTransform *mft = NULL;
    if (FAILED(IMFActivate_ActivateObject(act, &IID_IMFTransform, (void **)&mft)) || !mft) {
        return NULL;
    }
    IMFDXGIDeviceManager *mgr = NULL;
    IMFMediaEventGenerator *evgen = NULL;
    IMFMediaType *out_mt = NULL;
    IMFMediaType *in_mt = NULL;
    bool is_async = false;
    bool is_d3d11 = false;

    IMFAttributes *attrs = NULL;
    if (SUCCEEDED(IMFTransform_GetAttributes(mft, &attrs)) && attrs) {
        UINT32 async_v = 0;
        if (SUCCEEDED(IMFAttributes_GetUINT32(attrs, &MF_TRANSFORM_ASYNC, &async_v)) && async_v != 0) {
            if (FAILED(IMFAttributes_SetUINT32(attrs, &MF_TRANSFORM_ASYNC_UNLOCK, 1))) {
                IMFAttributes_Release(attrs);
                goto fail;
            }
            is_async = true;
        }
        IMFAttributes_Release(attrs);
    }

    if (hardware && d3d_device) {
        UINT reset_token = 0;
        if (SUCCEEDED(MFCreateDXGIDeviceManager(&reset_token, &mgr)) && mgr) {
            if (SUCCEEDED(IMFDXGIDeviceManager_ResetDevice(mgr, (IUnknown *)d3d_device, reset_token)) &&
                SUCCEEDED(IMFTransform_ProcessMessage(mft, MFT_MESSAGE_SET_D3D_MANAGER, (ULONG_PTR)mgr))) {
                is_d3d11 = true;
            } else {
                IMFDXGIDeviceManager_Release(mgr);
                mgr = NULL;
            }
        }
    }

    ICodecAPI *capi = NULL;
    if (SUCCEEDED(IMFTransform_QueryInterface(mft, &BC_IID_ICodecAPI, (void **)&capi)) && capi) {
        uint32_t gop = (fps > 0 ? fps : 30u) * 2u;
        uint32_t vbv = bitrate_bps / 4u;
        if (vbv < 250000u) vbv = 250000u;
        codec_set_u32(capi, &BC_CODECAPI_RateControlMode, 0u);
        codec_set_u32(capi, &BC_CODECAPI_MeanBitRate, bitrate_bps);
        codec_set_u32(capi, &BC_CODECAPI_MaxBitRate, bitrate_bps);
        codec_set_u32(capi, &BC_CODECAPI_BufferSize, vbv);
        codec_set_u32(capi, &BC_CODECAPI_GopSize, gop);
        codec_set_u32(capi, &BC_CODECAPI_BPictureCount, 0u);
        codec_set_u32(capi, &BC_CODECAPI_QualityVsSpeed, 33u);
        codec_set_bool(capi, &BC_CODECAPI_LowLatencyMode, true);
        ICodecAPI_Release(capi);
    }

    if (FAILED(MFCreateMediaType(&out_mt))) goto fail;
    IMFMediaType_SetGUID(out_mt, &MF_MT_MAJOR_TYPE, &MFMediaType_Video);
    IMFMediaType_SetGUID(out_mt, &MF_MT_SUBTYPE, codec_subtype(codec));
    IMFMediaType_SetUINT32(out_mt, &MF_MT_AVG_BITRATE, bitrate_bps);
    IMFMediaType_SetUINT32(out_mt, &MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive);
    IMFMediaType_SetUINT64(out_mt, &MF_MT_FRAME_SIZE, ((uint64_t)width << 32) | height);
    IMFMediaType_SetUINT64(out_mt, &MF_MT_FRAME_RATE, ((uint64_t)fps << 32) | 1ULL);
    IMFMediaType_SetUINT64(out_mt, &MF_MT_PIXEL_ASPECT_RATIO, (1ULL << 32) | 1ULL);
    IMFMediaType_SetUINT32(out_mt, &MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709);
    IMFMediaType_SetUINT32(out_mt, &MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709);
    IMFMediaType_SetUINT32(out_mt, &MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709);
    IMFMediaType_SetUINT32(out_mt, &MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235);
    if (codec == 0) IMFMediaType_SetUINT32(out_mt, &MF_MT_MPEG2_PROFILE, 100);
    if (FAILED(IMFTransform_SetOutputType(mft, 0, out_mt, 0))) goto fail;

    for (DWORD i = 0; i < 32; i++) {
        IMFMediaType *cand = NULL;
        if (FAILED(IMFTransform_GetInputAvailableType(mft, 0, i, &cand)) || !cand) break;
        GUID sub = {0};
        if (SUCCEEDED(IMFMediaType_GetGUID(cand, &MF_MT_SUBTYPE, &sub)) &&
            memcmp(&sub, &MFVideoFormat_NV12, sizeof(GUID)) == 0) {
            in_mt = cand;
            break;
        }
        IMFMediaType_Release(cand);
    }
    if (!in_mt) {
        if (FAILED(MFCreateMediaType(&in_mt))) goto fail;
        IMFMediaType_SetGUID(in_mt, &MF_MT_MAJOR_TYPE, &MFMediaType_Video);
        IMFMediaType_SetGUID(in_mt, &MF_MT_SUBTYPE, &MFVideoFormat_NV12);
    }
    IMFMediaType_SetUINT32(in_mt, &MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive);
    IMFMediaType_SetUINT64(in_mt, &MF_MT_FRAME_SIZE, ((uint64_t)width << 32) | height);
    IMFMediaType_SetUINT64(in_mt, &MF_MT_FRAME_RATE, ((uint64_t)fps << 32) | 1ULL);
    IMFMediaType_SetUINT64(in_mt, &MF_MT_PIXEL_ASPECT_RATIO, (1ULL << 32) | 1ULL);
    IMFMediaType_SetUINT32(in_mt, &MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709);
    IMFMediaType_SetUINT32(in_mt, &MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235);
    if (FAILED(IMFTransform_SetInputType(mft, 0, in_mt, 0))) goto fail;

    IMFMediaType_Release(out_mt); out_mt = NULL;
    IMFMediaType_Release(in_mt); in_mt = NULL;

    if (is_async) {
        if (FAILED(IMFTransform_QueryInterface(mft, &BC_IID_IMFMediaEventGenerator, (void **)&evgen)) || !evgen) {
            goto fail;
        }
    }

    MFT_OUTPUT_STREAM_INFO osi = {0};
    IMFTransform_GetOutputStreamInfo(mft, 0, &osi);
    if (FAILED(IMFTransform_ProcessMessage(mft, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0))) goto fail;
    if (FAILED(IMFTransform_ProcessMessage(mft, MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0))) goto fail;

    BcVideoEncoder *enc = (BcVideoEncoder *)calloc(1, sizeof(BcVideoEncoder));
    if (!enc) goto fail;
    IMFActivate_AddRef(act);
    enc->mft = mft;
    enc->evgen = evgen;
    enc->dxgi_mgr = mgr;
    enc->act = act;
    enc->is_async = is_async;
    enc->is_d3d11 = is_d3d11;
    enc->need_input_ready = false;
    enc->width = width;
    enc->height = height;
    enc->fps = fps;
    enc->codec = codec;
    enc->provides_samples = (osi.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES)) != 0;
    uint32_t min_out = (width * height >= 2560u * 1440u) ? 1048576u : 262144u;
    enc->out_buf_size = osi.cbSize > min_out ? osi.cbSize : min_out;
    return enc;

fail:
    if (out_mt) IMFMediaType_Release(out_mt);
    if (in_mt) IMFMediaType_Release(in_mt);
    if (evgen) IMFMediaEventGenerator_Release(evgen);
    if (mgr) IMFDXGIDeviceManager_Release(mgr);
    if (mft) IMFTransform_Release(mft);
    IMFActivate_ShutdownObject(act);
    return NULL;
}

BcVideoEncoder *bc_mf_video_open(uint32_t width, uint32_t height, uint32_t fps, uint32_t bitrate_bps, uint32_t codec, void *d3d_device) {
    ensure_mf();
    MFT_REGISTER_TYPE_INFO in_info = { MFMediaType_Video, MFVideoFormat_NV12 };
    MFT_REGISTER_TYPE_INFO out_info = { MFMediaType_Video, *codec_subtype(codec) };
    DWORD passes[2];
    bool hw_pass[2];
    int n_pass = 0;
    if (d3d_device) {
        passes[n_pass] = MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER;
        hw_pass[n_pass] = true;
        n_pass++;
    }
    passes[n_pass] = MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER;
    hw_pass[n_pass] = false;
    n_pass++;

    for (int p = 0; p < n_pass; p++) {
        IMFActivate **acts = NULL;
        UINT32 count = 0;
        if (SUCCEEDED(MFTEnumEx(MFT_CATEGORY_VIDEO_ENCODER, passes[p], &in_info, &out_info, &acts, &count)) && acts) {
            BcVideoEncoder *enc = NULL;
            for (UINT32 i = 0; i < count && !enc; i++) {
                if (acts[i]) {
                    enc = try_open_video_mft(acts[i], hw_pass[p], width, height, fps, bitrate_bps, codec, d3d_device);
                }
            }
            for (UINT32 i = 0; i < count; i++) {
                if (acts[i]) IMFActivate_Release(acts[i]);
            }
            CoTaskMemFree(acts);
            if (enc) return enc;
        }
    }
    bc_set_last_error("No Media Foundation video encoder available");
    return NULL;
}

void bc_mf_video_close(BcVideoEncoder *enc) {
    if (!enc) return;
    if (enc->evgen) IMFMediaEventGenerator_Release(enc->evgen);
    if (enc->mft) IMFTransform_Release(enc->mft);
    if (enc->dxgi_mgr) IMFDXGIDeviceManager_Release(enc->dxgi_mgr);
    if (enc->act) {
        IMFActivate_ShutdownObject(enc->act);
        IMFActivate_Release(enc->act);
    }
    free(enc->avcc_buf);
    free(enc);
}

bool bc_mf_video_is_d3d11(BcVideoEncoder *enc) {
    return enc && enc->is_d3d11;
}

void bc_mf_video_force_keyframe(BcVideoEncoder *enc) {
    if (!enc || !enc->mft) return;
    ICodecAPI *api = NULL;
    if (SUCCEEDED(IMFTransform_QueryInterface(enc->mft, &BC_IID_ICodecAPI, (void **)&api)) && api) {
        codec_set_u32(api, &BC_CODECAPI_ForceKeyFrame, 1);
        ICodecAPI_Release(api);
    }
}

uint32_t bc_encoder_count(uint32_t codec) {
    ensure_mf();
    MFT_REGISTER_TYPE_INFO out_info = { MFMediaType_Video, *codec_subtype(codec) };
    IMFActivate **acts = NULL;
    UINT32 count = 0;
    DWORD flags = MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER;
    if (FAILED(MFTEnumEx(MFT_CATEGORY_VIDEO_ENCODER, flags, NULL, &out_info, &acts, &count)) || !acts) {
        return 0;
    }
    for (UINT32 i = 0; i < count; i++) {
        if (acts[i]) IMFActivate_Release(acts[i]);
    }
    CoTaskMemFree(acts);
    return count;
}

uint32_t bc_encoder_name(uint32_t codec, uint32_t index, uint8_t *out_ptr, size_t out_cap) {
    if (!out_ptr || out_cap == 0) return 0;
    ensure_mf();
    MFT_REGISTER_TYPE_INFO out_info = { MFMediaType_Video, *codec_subtype(codec) };
    IMFActivate **acts = NULL;
    UINT32 count = 0;
    DWORD flags = MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER;
    uint32_t written = 0;
    if (SUCCEEDED(MFTEnumEx(MFT_CATEGORY_VIDEO_ENCODER, flags, NULL, &out_info, &acts, &count)) && acts) {
        if (index < count && acts[index]) {
            WCHAR *wname = NULL;
            UINT32 wlen = 0;
            if (SUCCEEDED(IMFActivate_GetAllocatedString(acts[index], &BC_MFT_FRIENDLY_NAME, &wname, &wlen)) && wname) {
                int n = WideCharToMultiByte(CP_UTF8, 0, wname, (int)wlen, (char *)out_ptr, (int)out_cap, NULL, NULL);
                if (n > 0) written = (uint32_t)n;
                CoTaskMemFree(wname);
            }
        }
        for (UINT32 i = 0; i < count; i++) {
            if (acts[i]) IMFActivate_Release(acts[i]);
        }
        CoTaskMemFree(acts);
    }
    return written;
}

static bool async_wait_for_input(BcVideoEncoder *enc, BcPacketEmitFn emit, void *ctx) {
    int guard = 0;
    while (!enc->need_input_ready && guard++ < 64) {
        IMFMediaEvent *ev = NULL;
        HRESULT hr = IMFMediaEventGenerator_GetEvent(enc->evgen, 0, &ev);
        if (FAILED(hr) || !ev) return false;
        MediaEventType et = 0;
        HRESULT ev_status = S_OK;
        IMFMediaEvent_GetType(ev, &et);
        IMFMediaEvent_GetStatus(ev, &ev_status);
        IMFMediaEvent_Release(ev);
        if (FAILED(ev_status) || et == MEError) return false;
        if (et == METransformNeedInput) {
            enc->need_input_ready = true;
            return true;
        }
        if (et == METransformHaveOutput) {
            (void)pull_video_mft_once(enc, emit, ctx);
        }
    }
    return enc->need_input_ready;
}

static void async_poll_events(BcVideoEncoder *enc, BcPacketEmitFn emit, void *ctx) {
    for (int i = 0; i < 32; i++) {
        IMFMediaEvent *ev = NULL;
        HRESULT hr = IMFMediaEventGenerator_GetEvent(enc->evgen, MF_EVENT_FLAG_NO_WAIT, &ev);
        if (FAILED(hr) || !ev) break;
        MediaEventType et = 0;
        IMFMediaEvent_GetType(ev, &et);
        IMFMediaEvent_Release(ev);
        if (et == METransformNeedInput) {
            enc->need_input_ready = true;
        } else if (et == METransformHaveOutput) {
            (void)pull_video_mft_once(enc, emit, ctx);
        }
    }
}

bool bc_mf_video_encode_d3d11(BcVideoEncoder *enc, void *d3d_tex, BcPacketEmitFn emit, void *ctx) {
    if (!enc || !d3d_tex) return false;
    if (enc->is_async && !async_wait_for_input(enc, emit, ctx)) return false;
    IMFMediaBuffer *buf = NULL;
    HRESULT hr_buf = MFCreateDXGISurfaceBuffer(&BC_IID_ID3D11Texture2D, (IUnknown *)d3d_tex, 0, FALSE, &buf);
    if (FAILED(hr_buf) || !buf) {
        return false;
    }
    IMF2DBuffer *buf2d = NULL;
    if (SUCCEEDED(IMFMediaBuffer_QueryInterface(buf, &BC_IID_IMF2DBuffer, (void **)&buf2d)) && buf2d) {
        DWORD contig = 0;
        if (SUCCEEDED(IMF2DBuffer_GetContiguousLength(buf2d, &contig)) && contig > 0) {
            IMFMediaBuffer_SetCurrentLength(buf, contig);
        }
        IMF2DBuffer_Release(buf2d);
    }
    IMFSample *sample = NULL;
    if (FAILED(MFCreateSample(&sample)) || !sample) {
        IMFMediaBuffer_Release(buf);
        return false;
    }
    IMFSample_AddBuffer(sample, buf);
    IMFMediaBuffer_Release(buf);
    LONGLONG dur = 10000000LL / (LONGLONG)(enc->fps > 0 ? enc->fps : 30u);
    IMFSample_SetSampleTime(sample, (LONGLONG)enc->in_frame_index * dur);
    IMFSample_SetSampleDuration(sample, dur);
    enc->in_frame_index++;
    if (enc->is_async) enc->need_input_ready = false;
    HRESULT hr = IMFTransform_ProcessInput(enc->mft, 0, sample, 0);
    IMFSample_Release(sample);
    if (FAILED(hr) && hr != MF_E_NOTACCEPTING) return false;
    if (enc->is_async) {
        async_poll_events(enc, emit, ctx);
    } else {
        drain_video_mft(enc, emit, ctx);
    }
    return true;
}

bool bc_mf_video_encode_nv12(BcVideoEncoder *enc, const uint8_t *nv12, size_t nv12_len, BcPacketEmitFn emit, void *ctx) {
    if (!enc || !nv12) return false;
    if (enc->is_async && !async_wait_for_input(enc, emit, ctx)) return false;
    IMFSample *sample = NULL;
    IMFMediaBuffer *buf = NULL;
    if (FAILED(MFCreateSample(&sample))) return false;
    if (FAILED(MFCreateMemoryBuffer((DWORD)nv12_len, &buf))) { IMFSample_Release(sample); return false; }
    BYTE *dst = NULL;
    if (SUCCEEDED(IMFMediaBuffer_Lock(buf, &dst, NULL, NULL))) {
        memcpy(dst, nv12, nv12_len);
        IMFMediaBuffer_Unlock(buf);
        IMFMediaBuffer_SetCurrentLength(buf, (DWORD)nv12_len);
    }
    IMFSample_AddBuffer(sample, buf);
    IMFMediaBuffer_Release(buf);
    LONGLONG dur = 10000000LL / (LONGLONG)(enc->fps > 0 ? enc->fps : 30u);
    IMFSample_SetSampleTime(sample, (LONGLONG)enc->in_frame_index * dur);
    IMFSample_SetSampleDuration(sample, dur);
    enc->in_frame_index++;
    if (enc->is_async) enc->need_input_ready = false;
    HRESULT hr = IMFTransform_ProcessInput(enc->mft, 0, sample, 0);
    IMFSample_Release(sample);
    if (FAILED(hr) && hr != MF_E_NOTACCEPTING) return false;
    if (enc->is_async) {
        async_poll_events(enc, emit, ctx);
    } else {
        drain_video_mft(enc, emit, ctx);
    }
    return true;
}

bool bc_mf_video_flush(BcVideoEncoder *enc, BcPacketEmitFn emit, void *ctx) {
    if (!enc) return false;
    IMFTransform_ProcessMessage(enc->mft, MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
    IMFTransform_ProcessMessage(enc->mft, MFT_MESSAGE_COMMAND_DRAIN, 0);
    if (enc->is_async && enc->evgen) {
        for (int i = 0; i < 64; i++) {
            IMFMediaEvent *ev = NULL;
            if (FAILED(IMFMediaEventGenerator_GetEvent(enc->evgen, 0, &ev)) || !ev) break;
            MediaEventType et = 0;
            IMFMediaEvent_GetType(ev, &et);
            IMFMediaEvent_Release(ev);
            if (et == METransformHaveOutput) {
                (void)pull_video_mft_once(enc, emit, ctx);
            } else if (et == METransformDrainComplete || et == MEError) {
                break;
            }
        }
    } else {
        drain_video_mft(enc, emit, ctx);
    }
    return true;
}

size_t bc_mf_video_copy_config(BcVideoEncoder *enc, uint8_t *out, size_t cap) {
    if (!enc || !out) return 0;
    if (enc->codec == 1) {
        if (enc->vps_len == 0 || enc->sps_len < 4 || enc->pps_len == 0) return 0;
        size_t need = 23 + 3 * 5 + enc->vps_len + enc->sps_len + enc->pps_len;
        if (need > cap) return 0;
        size_t p = 0;
        out[p++] = 1;
        out[p++] = 0x01;
        out[p++] = 0x60; out[p++] = 0x00; out[p++] = 0x00; out[p++] = 0x00;
        out[p++] = 0x90; out[p++] = 0x00; out[p++] = 0x00; out[p++] = 0x00; out[p++] = 0x00; out[p++] = 0x00;
        out[p++] = 0x78;
        out[p++] = 0xF0; out[p++] = 0x00;
        out[p++] = 0xFC;
        out[p++] = 0xFD;
        out[p++] = 0xF8;
        out[p++] = 0xF8;
        out[p++] = 0x00; out[p++] = 0x00;
        out[p++] = 0x0F;
        out[p++] = 3;
        out[p++] = 0xA0; out[p++] = 0; out[p++] = 1;
        out[p++] = (uint8_t)((enc->vps_len >> 8) & 0xFF); out[p++] = (uint8_t)(enc->vps_len & 0xFF);
        memcpy(out + p, enc->vps, enc->vps_len); p += enc->vps_len;
        out[p++] = 0xA1; out[p++] = 0; out[p++] = 1;
        out[p++] = (uint8_t)((enc->sps_len >> 8) & 0xFF); out[p++] = (uint8_t)(enc->sps_len & 0xFF);
        memcpy(out + p, enc->sps, enc->sps_len); p += enc->sps_len;
        out[p++] = 0xA2; out[p++] = 0; out[p++] = 1;
        out[p++] = (uint8_t)((enc->pps_len >> 8) & 0xFF); out[p++] = (uint8_t)(enc->pps_len & 0xFF);
        memcpy(out + p, enc->pps, enc->pps_len); p += enc->pps_len;
        return p;
    }
    if (enc->sps_len < 4 || enc->pps_len == 0) return 0;
    size_t need = 11 + enc->sps_len + enc->pps_len;
    if (need > cap) return 0;
    size_t p = 0;
    out[p++] = 1;
    out[p++] = enc->sps[1];
    out[p++] = enc->sps[2];
    out[p++] = enc->sps[3];
    out[p++] = 0xFF;
    out[p++] = 0xE1;
    out[p++] = (uint8_t)((enc->sps_len >> 8) & 0xFF);
    out[p++] = (uint8_t)(enc->sps_len & 0xFF);
    memcpy(out + p, enc->sps, enc->sps_len);
    p += enc->sps_len;
    out[p++] = 1;
    out[p++] = (uint8_t)((enc->pps_len >> 8) & 0xFF);
    out[p++] = (uint8_t)(enc->pps_len & 0xFF);
    memcpy(out + p, enc->pps, enc->pps_len);
    p += enc->pps_len;
    return p;
}

struct BcAacEncoder {
    IMFTransform *mft;
    bool provides_samples;
    uint32_t out_buf_size;
    uint64_t in_sample_index;
    uint64_t sample_index;
};

static void drain_aac_mft(BcAacEncoder *e, uint32_t track_id, BcPacketEmitFn emit, void *ctx) {
    for (;;) {
        MFT_OUTPUT_DATA_BUFFER odb = {0};
        IMFSample *alloc_sample = NULL;
        if (!e->provides_samples) {
            if (FAILED(MFCreateSample(&alloc_sample))) break;
            IMFMediaBuffer *mb = NULL;
            if (FAILED(MFCreateMemoryBuffer(e->out_buf_size > 16384 ? e->out_buf_size : 16384, &mb))) {
                IMFSample_Release(alloc_sample);
                break;
            }
            IMFSample_AddBuffer(alloc_sample, mb);
            IMFMediaBuffer_Release(mb);
            odb.pSample = alloc_sample;
        }
        DWORD status = 0;
        HRESULT hr = IMFTransform_ProcessOutput(e->mft, 0, 1, &odb, &status);
        if (odb.pEvents) IMFCollection_Release(odb.pEvents);
        if (hr == MF_E_TRANSFORM_NEED_MORE_INPUT || FAILED(hr) || !odb.pSample) {
            if (alloc_sample) IMFSample_Release(alloc_sample);
            break;
        }
        IMFMediaBuffer *cbuf = NULL;
        if (SUCCEEDED(IMFSample_ConvertToContiguousBuffer(odb.pSample, &cbuf)) && cbuf) {
            BYTE *ptr = NULL;
            DWORD cur_len = 0;
            if (SUCCEEDED(IMFMediaBuffer_Lock(cbuf, &ptr, NULL, &cur_len)) && ptr && cur_len > 0) {
                if (emit) {
                    BcEncodedPacket pkt = {
                        .track_id = track_id,
                        .dts = e->sample_index * 1024ULL,
                        .duration = 1024u,
                        .keyframe = true,
                        .data = ptr,
                        .len = cur_len
                    };
                    e->sample_index++;
                    emit(ctx, &pkt);
                }
                IMFMediaBuffer_Unlock(cbuf);
            }
            IMFMediaBuffer_Release(cbuf);
        }
        IMFSample_Release(odb.pSample);
    }
}

BcAacEncoder *bc_mf_aac_open(uint32_t bitrate_bps) {
    ensure_mf();
    MFT_REGISTER_TYPE_INFO out_info = { MFMediaType_Audio, MFAudioFormat_AAC };
    IMFActivate **acts = NULL;
    UINT32 count = 0;
    IMFTransform *mft = NULL;
    if (SUCCEEDED(MFTEnumEx(MFT_CATEGORY_AUDIO_ENCODER, MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER, NULL, &out_info, &acts, &count)) && acts) {
        for (UINT32 i = 0; i < count && !mft; i++) {
            IMFActivate_ActivateObject(acts[i], &IID_IMFTransform, (void **)&mft);
        }
        for (UINT32 i = 0; i < count; i++) {
            if (acts[i]) IMFActivate_Release(acts[i]);
        }
        CoTaskMemFree(acts);
    }
    if (!mft) return NULL;

    IMFMediaType *in_mt = NULL;
    IMFMediaType *out_mt = NULL;
    if (FAILED(MFCreateMediaType(&in_mt))) goto fail;
    IMFMediaType_SetGUID(in_mt, &MF_MT_MAJOR_TYPE, &MFMediaType_Audio);
    IMFMediaType_SetGUID(in_mt, &MF_MT_SUBTYPE, &MFAudioFormat_PCM);
    IMFMediaType_SetUINT32(in_mt, &MF_MT_AUDIO_BITS_PER_SAMPLE, 16);
    IMFMediaType_SetUINT32(in_mt, &MF_MT_AUDIO_SAMPLES_PER_SECOND, 48000);
    IMFMediaType_SetUINT32(in_mt, &MF_MT_AUDIO_NUM_CHANNELS, 2);
    IMFMediaType_SetUINT32(in_mt, &MF_MT_AUDIO_BLOCK_ALIGNMENT, 4);
    IMFMediaType_SetUINT32(in_mt, &MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 48000 * 4);
    if (FAILED(IMFTransform_SetInputType(mft, 0, in_mt, 0))) goto fail;

    if (FAILED(MFCreateMediaType(&out_mt))) goto fail;
    IMFMediaType_SetGUID(out_mt, &MF_MT_MAJOR_TYPE, &MFMediaType_Audio);
    IMFMediaType_SetGUID(out_mt, &MF_MT_SUBTYPE, &MFAudioFormat_AAC);
    IMFMediaType_SetUINT32(out_mt, &MF_MT_AUDIO_BITS_PER_SAMPLE, 16);
    IMFMediaType_SetUINT32(out_mt, &MF_MT_AUDIO_SAMPLES_PER_SECOND, 48000);
    IMFMediaType_SetUINT32(out_mt, &MF_MT_AUDIO_NUM_CHANNELS, 2);
    IMFMediaType_SetUINT32(out_mt, &MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bitrate_bps / 8);
    IMFMediaType_SetUINT32(out_mt, &MF_MT_AAC_PAYLOAD_TYPE, 0);
    if (FAILED(IMFTransform_SetOutputType(mft, 0, out_mt, 0))) goto fail;

    IMFMediaType_Release(in_mt);
    IMFMediaType_Release(out_mt);

    MFT_OUTPUT_STREAM_INFO osi = {0};
    IMFTransform_GetOutputStreamInfo(mft, 0, &osi);
    IMFTransform_ProcessMessage(mft, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0);
    IMFTransform_ProcessMessage(mft, MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);

    BcAacEncoder *enc = (BcAacEncoder *)calloc(1, sizeof(BcAacEncoder));
    if (!enc) { IMFTransform_Release(mft); return NULL; }
    enc->mft = mft;
    enc->provides_samples = (osi.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES)) != 0;
    enc->out_buf_size = osi.cbSize > 16384 ? osi.cbSize : 16384;
    return enc;

fail:
    if (in_mt) IMFMediaType_Release(in_mt);
    if (out_mt) IMFMediaType_Release(out_mt);
    IMFTransform_Release(mft);
    return NULL;
}

void bc_mf_aac_close(BcAacEncoder *enc) {
    if (!enc) return;
    if (enc->mft) IMFTransform_Release(enc->mft);
    free(enc);
}

bool bc_mf_aac_encode_i16(BcAacEncoder *enc, uint32_t track_id, const int16_t *pcm_2048, BcPacketEmitFn emit, void *ctx) {
    if (!enc || !pcm_2048) return false;
    IMFSample *sample = NULL;
    IMFMediaBuffer *buf = NULL;
    DWORD bytes = 2048u * 2u;
    if (FAILED(MFCreateSample(&sample))) return false;
    if (FAILED(MFCreateMemoryBuffer(bytes, &buf))) { IMFSample_Release(sample); return false; }
    BYTE *dst = NULL;
    if (SUCCEEDED(IMFMediaBuffer_Lock(buf, &dst, NULL, NULL))) {
        memcpy(dst, pcm_2048, bytes);
        IMFMediaBuffer_Unlock(buf);
        IMFMediaBuffer_SetCurrentLength(buf, bytes);
    }
    IMFSample_AddBuffer(sample, buf);
    IMFMediaBuffer_Release(buf);
    LONGLONG dur = (1024LL * 10000000LL) / 48000LL;
    IMFSample_SetSampleTime(sample, (LONGLONG)enc->in_sample_index * dur);
    IMFSample_SetSampleDuration(sample, dur);
    enc->in_sample_index++;
    HRESULT hr = IMFTransform_ProcessInput(enc->mft, 0, sample, 0);
    IMFSample_Release(sample);
    if (FAILED(hr) && hr != MF_E_NOTACCEPTING) return false;
    drain_aac_mft(enc, track_id, emit, ctx);
    return true;
}

bool bc_mf_aac_flush(BcAacEncoder *enc, uint32_t track_id, BcPacketEmitFn emit, void *ctx) {
    if (!enc) return false;
    IMFTransform_ProcessMessage(enc->mft, MFT_MESSAGE_COMMAND_DRAIN, 0);
    drain_aac_mft(enc, track_id, emit, ctx);
    return true;
}
