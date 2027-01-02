---
type: process
status: verified
consumes:
  - ../objects/engine/session.md
  - ../objects/engine/rtmp.md
  - ../objects/core/config.md
produces:
  - ../objects/engine/rtmp.md
---

# stream-rtmp

Pushes live encoded video and AAC packets directly from the native encoder thread into the C23 RTMP/RTMPS publisher queue and transmits them over TCP/Schannel TLS with keyframe resync on backpressure.

## Input → Movement → Output

Input is an attached `rtmp_handle` plus encoded H.264/HEVC video and AAC audio packets produced inside `encode_worker`. `bc_session_attach_rtmp` wires the publisher straight to the encoder thread so packets bypass the UI poll loop, enqueue into a 512-slot ring buffer, and drain on `rtmp_worker`. Output is live FLV-wrapped RTMP/RTMPS frames sent over a 512 KB `SO_SNDBUF` socket to the configured ingest endpoint.

## Why this shape

Routing live stream packets through the UI thread introduced jitter and stalls. Attaching `RtmpPub` directly to `encode_worker` and bounding the queue (`RTMP_MAX_QUEUE = 512`) with drop-to-keyframe resync keeps latency bounded when the network slows down.

## Steps

1. Blood UI confirms streaming and calls `BcNative.session_attach_rtmp(state.active_handle, rh_id)` (`src/ui/app.blood:648` → `pkg/bc_ffi/c/bc_session.c:653`).
2. `bc_rtmp.c` opens the socket with enlarged send buffer `SO_SNDBUF` (`pkg/bc_ffi/c/bc_rtmp.c:187`), spawns `rtmp_worker` (`pkg/bc_ffi/c/bc_rtmp.c:384`, `583`), and sends the AMF `publish` command (`pkg/bc_ffi/c/bc_rtmp.c:358`).
3. `bc_rtmp_push_packet` (`pkg/bc_ffi/c/bc_rtmp.c:601`) appends packets into the `RTMP_MAX_QUEUE` (`512`) ring (`pkg/bc_ffi/c/bc_rtmp.c:4`, `289`, `607`-`625`), dropping oldest packets on overflow.
4. `rtmp_worker` pops from `q_head` (`pkg/bc_ffi/c/bc_rtmp.c:444`) and writes over TCP or Schannel TLS.
5. Stopping streaming detaches via `session_attach_rtmp(state.active_handle, 0)` (`src/ui/app.blood:665`).

## If you change this

- **Hits:** [rtmp.md](../objects/engine/rtmp.md), [session.md](../objects/engine/session.md), [studio-dialogs.md](../objects/ui/studio-dialogs.md)
- **Does not hit:** [mp4-muxer.md](../objects/proto/mp4-muxer.md), [ghost-protocols.md](../objects/proto/ghost-protocols.md) (`pkg/bc_proto/rtmp.blood` is not the live transport)

## Surfaces

| Surface | Role |
|---|---|
| `src/ui/app.blood` | Connects/attaches/detaches RTMP handle on Start/Stop Streaming |
| `pkg/bc_ffi/c/bc_session.c` | Direct encoder-thread packet push when attached |
| `pkg/bc_ffi/c/bc_rtmp.c` | Live RTMP/RTMPS handshake, queue, and socket worker |

## See

- Objects: [rtmp.md](../objects/engine/rtmp.md), [session.md](../objects/engine/session.md), [config.md](../objects/core/config.md)
- Source: `pkg/bc_ffi/c/bc_rtmp.c`, `pkg/bc_ffi/c/bc_session.c`, `src/ui/app.blood`
