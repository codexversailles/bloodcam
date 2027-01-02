---
type: object
cluster: engine
universe: live
status: verified
entity: pkg/bc_ffi/c/bc_rtmp.c
verified_at: bbe19f2
---

# RtmpPub

Non-blocking background RTMP (`rtmp://` Winsock2 TCP) & RTMPS (`rtmps://` Schannel SSPI TLS) publisher with `CONDITION_VARIABLE` wakeups, keyframe resync after congestion drops, zero-based timestamps, and `512 KB` send buffers.

## Why this shape

Receives packets directly from `encode_worker` via `bc_session_attach_rtmp` (bypassing the Blood UI tick loop) so streaming stays steady under load.

## Shape

- `RTMP_MAX_QUEUE = 512`, `RTMP_CHUNK_OUT = 4096`.
- `bc_rtmp_start`, `bc_rtmp_set_video_config`, `bc_rtmp_push_packet`, `bc_rtmp_status`, `bc_rtmp_stop`.
- States: `0` idle, `1` connecting, `2` live, `3` error.

Citations: `pkg/bc_ffi/c/bc_rtmp.c:3`, `pkg/bc_ffi/c/bc_rtmp.c:384`, `pkg/bc_ffi/c/bc_rtmp.c:543`

## Connected to

- **owns:** worker thread, `RtmpOutPkt` queue, transport socket / TLS handle
- **owned-by:** global `g_rtmp_slots[8]`, attached to `BcSession.rtmp_handle`
- **joins:** `bc_os.c` (Schannel TLS with reusable `tx_buf`)
- **looks-like-but-is-not:** `pkg/bc_proto/rtmp.blood` (`ghost` tested Blood state machine)

## If you change this

- **Hits:** `pkg/bc_ffi/c/bc_session.c`, `pkg/bc_ffi/c/bc_os.c` (TLS transport), `src/ui/app.blood` (status/error handling).
- **Does not hit:** `pkg/bc_proto/mp4.blood`, `pkg/bc_proto/outputs.blood`.

## Surfaces

| Surface | Role |
|---|---|
| `encode_worker` | pushes H.264/HEVC/AV1 + Track 1 AAC packets directly |
| `src/ui/app.blood` | polls `BcRtmpStatus` (state, kbps, dropped frames) |

## See

- Source: `pkg/bc_ffi/c/bc_rtmp.c`
