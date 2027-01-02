---
type: process
status: verified
consumes:
  - ../objects/engine/session.md
  - ../objects/proto/output-router.md
  - ../objects/proto/mp4-muxer.md
produces:
  - ../objects/proto/mp4-muxer.md
  - ../objects/engine/os.md
---

# record-mp4

Streams encoded video and audio packets from the native session queue through `OutputRouter` and `FragmentedMuxer` directly to disk as fragmented MP4, while feeding the in-memory replay buffer.

## Input → Movement → Output

Input is encoded video and AAC packets drained by `src/ui/app.blood` from the native session queue. `OutputRouter` splits each sample into both the replay ring (when active) and `FragmentedMuxer`, which emits MP4 init and fragment byte chunks via `muxer_take_bytes`. Output is a crash-resilient fragmented `.mp4` written straight to disk via `bc_file_write`, plus optional replay `.mp4` saves via `router_save_replay_file`.

## Why this shape

Direct-to-disk fragment draining avoids buffering whole 1440p/4K recordings in RAM. Fragmented MP4 lets startup repair (`repair_mp4_file`) drop an incomplete trailing fragment after an unexpected crash instead of losing the whole recording.

## Steps

1. Recording opens the target file with `BcNative.file_open` (`src/ui/app.blood:752` → `pkg/bc_ffi/c/bc_os.c:319`) and writes the `ftyp`+`moov` header from `muxer_take_bytes` (`src/ui/app.blood:754`-`756` → `pkg/bc_proto/mp4.blood:528`).
2. Each drained packet is routed through `router_push_sample` (`src/ui/app.blood:788` → `pkg/bc_proto/outputs.blood:80`) into the replay ring and `muxer_push` (`pkg/bc_proto/mp4.blood:435`).
3. Completed fragments flush out with `muxer_take_bytes` and `BcNative.file_write` (`src/ui/app.blood:796`-`798` → `pkg/bc_ffi/c/bc_os.c:331`).
4. Stopping flushes remaining samples (`src/ui/app.blood:574`), writes the tail (`src/ui/app.blood:589`-`591`), and closes the handle with `file_close` (`src/ui/app.blood:594`).
5. Saving a replay calls `router_save_replay_file` (`src/ui/app.blood:719` → `pkg/bc_proto/outputs.blood:122`).
6. On startup, incomplete `.mp4` files are repaired via `bc_proto.repair_mp4_file` (`src/ui/app.blood:408` → `pkg/bc_proto/mp4.blood:601`).

## If you change this

- **Hits:** [output-router.md](../objects/proto/output-router.md), [mp4-muxer.md](../objects/proto/mp4-muxer.md), [os.md](../objects/engine/os.md), [studio-state.md](../objects/ui/studio-state.md)
- **Does not hit:** [rtmp.md](../objects/engine/rtmp.md), [ghost-protocols.md](../objects/proto/ghost-protocols.md)

## Surfaces

| Surface | Role |
|---|---|
| `src/ui/app.blood` | Drains session queue and drives `OutputRouter` + `file_write` |
| `pkg/bc_proto/outputs.blood` | Coordinates recording, pause offsets, and replay buffer |
| `pkg/bc_proto/mp4.blood` | Fragmented MP4 muxing and crash-tail repair |
| `pkg/bc_ffi/c/bc_os.c` | Raw Win32 file handle open/write/close |

## See

- Objects: [output-router.md](../objects/proto/output-router.md), [mp4-muxer.md](../objects/proto/mp4-muxer.md), [os.md](../objects/engine/os.md)
- Source: `src/ui/app.blood`, `pkg/bc_proto/outputs.blood`, `pkg/bc_proto/mp4.blood`, `pkg/bc_ffi/c/bc_os.c`
