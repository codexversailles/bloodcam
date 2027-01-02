---
type: process
status: verified
consumes:
  - ../objects/engine/capture.md
  - ../objects/engine/session.md
  - ../objects/engine/encoder.md
produces:
  - ../objects/engine/encoder.md
  - ../objects/ui/studio-state.md
---

# capture-encode

Moves live desktop frames from DXGI Desktop Duplication through a 3-slot D3D11 NV12 ring to the async hardware Media Foundation video encoder and publishes encoded packets plus throttled preview frames.

## Input → Movement → Output

Input is a live monitor output acquired by `BcDxgiCap` in `pkg/bc_ffi/c/bc_capture.c`. `session_worker` captures frames on a QPC-paced loop, copies into the D3D11 Video Processor NV12 ring, and wakes `encode_worker` via a condition variable; preview frames are downscaled separately into double-buffered staging textures. Output is Annex-B/AVCC encoded video packets pushed to the session packet queue (and directly to attached RTMP when live) plus non-blocking RGBA preview snapshots copied into Blood UI state.

## Why this shape

Decoupling capture and encode onto separate threads keeps frame acquisition from stalling when Media Foundation or RTMP blocks. Putting `D3D11_BIND_RENDER_TARGET` on `c->gpu_copy` is mandatory so `CreateVideoProcessorInputView` stays on the GPU instead of falling back to slow GDI CPU copies.

## Steps

1. `session_worker` starts at `pkg/bc_ffi/c/bc_session.c:168` (spawned at `pkg/bc_ffi/c/bc_session.c:499`) and spawns `encode_worker` at `pkg/bc_ffi/c/bc_session.c:302` (`pkg/bc_ffi/c/bc_session.c:132`).
2. `BcDxgiCap` keeps a 3-slot `nv12_tex[3]` ring (`pkg/bc_ffi/c/bc_capture.c:207`, created at `pkg/bc_ffi/c/bc_capture.c:291`) and caches the `CreateVideoProcessorInputView` binding (`pkg/bc_ffi/c/bc_capture.c:303`, `553`).
3. Preview staging uses double-buffered `prev_staging[2]` textures (`pkg/bc_ffi/c/bc_capture.c:218`, `317`-`318`), read non-blocking via `Map` (`pkg/bc_ffi/c/bc_capture.c:472`).
4. `bc_mf.c` prefers hardware async MFTs (`MFT_ENUM_FLAG_HARDWARE` at `pkg/bc_ffi/c/bc_mf.c:66`, `385`; `MF_TRANSFORM_ASYNC_UNLOCK` at `pkg/bc_ffi/c/bc_mf.c:257`) and reuses `avcc_buf` (`pkg/bc_ffi/c/bc_mf.c:97`, `155`-`158`) with automatic software fallback.
5. Blood UI polls throttled preview snapshots through `bc_session_copy_snapshot` (`pkg/bc_ffi/c/bc_session.c:583`).

## If you change this

- **Hits:** [capture.md](../objects/engine/capture.md), [encoder.md](../objects/engine/encoder.md), [session.md](../objects/engine/session.md), [record-mp4.md](record-mp4.md), [stream-rtmp.md](stream-rtmp.md)
- **Does not hit:** [config.md](../objects/core/config.md), [profiles.md](../objects/core/profiles.md), [ghost-protocols.md](../objects/proto/ghost-protocols.md)

## Surfaces

| Surface | Role |
|---|---|
| `session_worker` (`bc_session.c`) | QPC-paced DXGI frame capture and preview staging |
| `encode_worker` (`bc_session.c`) | Async Media Foundation encode + AAC drain + RTMP push |
| `BcNative.session_copy_snapshot` | Feeds preview texture to `src/ui/app.blood` |

## See

- Objects: [capture.md](../objects/engine/capture.md), [encoder.md](../objects/engine/encoder.md), [session.md](../objects/engine/session.md)
- Source: `pkg/bc_ffi/c/bc_capture.c`, `pkg/bc_ffi/c/bc_mf.c`, `pkg/bc_ffi/c/bc_session.c`
