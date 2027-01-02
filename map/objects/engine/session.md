---
type: object
cluster: engine
universe: live
status: verified
entity: pkg/bc_ffi/c/bc_session.c
verified_at: bbe19f2
---

# BcSession

Runtime session coordinator running decoupled `session_worker` (DXGI capture + 60 fps QPC standby / 30 fps rec preview) and `encode_worker` (zero-copy MF GPU encode + AAC + direct RTMP push) threads, plus a `2048`-slot packet pull queue.

## Why this shape

Decoupling capture/VideoProcessorBlt from hardware encoding pushed `1440p60` from ~38 → ~60 fps (+48%) and `4K60` from ~23 → ~55 fps (+125%).

## Shape

- `BC_MAX_PKT_Q = 2048` (~8 s buffer at 60 fps + 4 audio tracks).
- Lazy `bc_bgra_to_rgba` inside `bc_session_copy_snapshot` (reads `prev_buf` directly).
- `bc_session_start`, `bc_session_stop`, `bc_session_destroy`, `bc_session_attach_rtmp`, `bc_session_set_scene`, `bc_session_pop_packet`, `bc_session_copy_preview`, `bc_session_audio_meters`.
- Preserves the zero-copy DXGI -> NV12 GPU fast path when the scene is a single full-canvas uncropped `DisplayCapture`; composites visible `Display`, `Window`, `Webcam`, and `Text` layers in z-order otherwise.
- Standby preview runs at `1280x720` @ 60 fps (`timeout_ms=0` non-blocking under high-res QPC timer, skips `memcpy` when `out_info->seq == s->prev_seq`, re-composites on `scene_ver` change, blank frame when `scene_explicit && scene_count == 0`); recording/streaming preview runs at `1280x720` @ 20 fps; `blit_layer_bgra` uses 16.16 fixed-point integer scaling.

Citations: `pkg/bc_ffi/c/bc_session.c:5`, `pkg/bc_ffi/c/bc_session.c:132`, `pkg/bc_ffi/c/bc_session.c:175`

## Connected to

- **owns:** `BcDxgiCap`, `BcVideoEncoder`, `BcAacEncoder[4]`, `BcAudioEngine`, packet queue
- **owned-by:** global `g_sessions[8]`
- **joins:** `RtmpPub` (attached via `rtmp_handle`), `src/ui/app.blood`, `src/main.blood`
- **looks-like-but-is-not:** `OutputRouter` (Blood-side MP4/replay coordinator)

## If you change this

- **Hits:** `pkg/bc_ffi/native.blood`, `src/ui/app.blood`, `src/main.blood` (`--selftest`), all capture/encode/audio/stream paths.
- **Does not hit:** `pkg/bc_core/*`.

## Surfaces

| Surface | Role |
|---|---|
| `src/ui/app.blood` | manages Standby (60 fps) & Encode sessions |
| `src/main.blood` | runs headless `--selftest` |

## See

- Source: `pkg/bc_ffi/c/bc_session.c`
