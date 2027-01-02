---
type: object
cluster: engine
universe: live
status: verified
entity: pkg/bc_ffi/c/bc_capture.c
verified_at: bbe19f2
---

# BcDxgiCap

DXGI Desktop Duplication + `ID3D11VideoProcessor` GPU capture pipeline outputting a 3-slot zero-copy BT.709 NV12 render-target ring and double-buffered `DO_NOT_WAIT` preview staging textures (with GDI fallback).

## Why this shape

- `c->gpu_copy` **must** include `D3D11_BIND_RENDER_TARGET` or `CreateVideoProcessorInputView` fails with `E_INVALIDARG` (`0x80070057`), forcing slow CPU GDI fallback.
- `ID3D10Multithread::SetMultithreadProtected(TRUE)` enables safe sharing of the D3D11 device with Media Foundation (`IMFDXGIDeviceManager`).
- 3-slot `nv12_tex[3]` + cached VPIVs + `prev_staging[2]` avoid GPU-CPU stalls at 1080p60/1440p60/4K60.

## Shape

- `bc_dxgi_open`, `bc_dxgi_close`, `bc_dxgi_device`, `bc_dxgi_capture_nv12_gpu`, `bc_dxgi_capture_preview_bgra`, `bc_source_display_size`, `bc_gdi_capture_bgra`.
- Milestone 2 additions: `bc_source_window_hwnd`, `bc_win_capture_bgra` (`PrintWindow` with `BitBlt` fallback), and `bc_render_text_bgra` (`DrawTextW`).
- Preview VideoProcessor uses `D3D11_VIDEO_USAGE_OPTIMAL_QUALITY` for sharp scaling.

Citations: `pkg/bc_ffi/c/bc_capture.c:147`, `pkg/bc_ffi/c/bc_capture.c:193`, `pkg/bc_ffi/c/bc_capture.c:268`, `pkg/bc_ffi/c/bc_capture.c:386`

## Connected to

- **owns:** `ID3D11Device`, `IDXGIOutputDuplication`, `nv12_tex[3]`, `prev_staging[2]`
- **owned-by:** `BcSession` (`pkg/bc_ffi/c/bc_session.c`)
- **joins:** `BcVideoEncoder` (shares `ID3D11Device` and NV12 textures zero-copy)
- **looks-like-but-is-not:** `bc_core.Scene` (no multi-layer compositing yet)

## If you change this

- **Hits:** `pkg/bc_ffi/c/bc_session.c`, `pkg/bc_ffi/c/bc_mf.c` (shared D3D11 device/NV12), preview FPS/smoothness.
- **Does not hit:** `pkg/bc_core/*`, `pkg/bc_proto/*`.

## Surfaces

| Surface | Role |
|---|---|
| `session_worker` | captures frames on GPU |
| `encode_worker` | reads NV12 textures zero-copy |

## See

- Source: `pkg/bc_ffi/c/bc_capture.c`
