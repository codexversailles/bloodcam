---
type: object
cluster: engine
universe: live
status: verified
entity: pkg/bc_ffi/c/bc_mf.c
verified_at: bbe19f2
---

# BcVideoEncoder & BcAacEncoder

Media Foundation hardware async H.264/HEVC/AV1 video encoder (`MFT_ENUM_FLAG_HARDWARE` + `IMFDXGIDeviceManager` + `IMFMediaEventGenerator` + `MFCreateDXGISurfaceBuffer`) with automatic sync software fallback, plus 1–4 track AAC encoders.

## Why this shape

- Prefers hardware async MFTs on the capture GPU (`CBR`, 2 s GOP, 0 B-frames, low-latency, `QualityVsSpeed=33`) so encoding runs in 1–3 ms off-CPU.
- Calls `IMFActivate::ShutdownObject()` on close to avoid ~120 MB/session VRAM leaks.
- Reuses `avcc_buf` across frames and sizes `out_buf_size` floor to `1 MB` for `>=1440p`.

## Shape

- `bc_mf_video_open`, `bc_mf_video_is_d3d11`, `bc_mf_video_encode_d3d11`, `bc_mf_video_encode_nv12`, `bc_mf_video_flush`, `bc_mf_video_copy_config`, `bc_mf_video_close`.
- `bc_mf_aac_open`, `bc_mf_aac_encode_i16`, `bc_mf_aac_flush`, `bc_mf_aac_close`.

Citations: `pkg/bc_ffi/c/bc_mf.c:305`, `pkg/bc_ffi/c/bc_mf.c:460`, `pkg/bc_ffi/c/bc_mf.c:580`

## Connected to

- **owns:** `IMFTransform`, `IMFMediaEventGenerator`, `IMFDXGIDeviceManager`, `avcc_buf`
- **owned-by:** `BcSession` (`pkg/bc_ffi/c/bc_session.c`)
- **joins:** `BcDxgiCap` (zero-copy `ID3D11Texture2D` input)
- **looks-like-but-is-not:** `bc_proto/mp4.blood` (muxes output bytes; does not encode)

## If you change this

- **Hits:** `pkg/bc_ffi/c/bc_session.c`, `avcC` SPS/PPS in MP4 & RTMP sequence headers, stream bitrate/GOP stability.
- **Does not hit:** `src/ui/*`, `pkg/bc_core/*`.

## Surfaces

| Surface | Role |
|---|---|
| `encode_worker` | submits NV12 GPU textures & 1024-sample stereo PCM |

## See

- Source: `pkg/bc_ffi/c/bc_mf.c`
