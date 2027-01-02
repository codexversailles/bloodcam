---
type: object
cluster: proto
universe: live
status: verified
entity: pkg/bc_proto/mp4.blood
verified_at: bbe19f2
---

# FragmentedMuxer

Fragmented ISO-BMFF MP4 writer (`ftyp`/`moov`/`mvex` + `moof`/`mdat`) with H.264/HEVC/AV1 + 1–4 AAC tracks, `muxer_set_video_config`, `muxer_take_bytes` for streaming disk writes, and crash-cut tail repair.

## Why this shape

Fragmented MP4 survives abrupt crashes; `muxer_set_video_config` rebuilds `moov` with real SPS/PPS (`avcC`) once MF emits its first keyframe; `muxer_take_bytes` keeps RAM flat by draining each fragment straight to C23 `bc_file_write`.

## Shape

- `FragmentedMuxer`, `Mp4Config`, `MediaSample`, `RepairReport`.
- `muxer_start`, `muxer_set_video_config`, `muxer_push`, `muxer_flush_fragment`, `muxer_take_bytes`, `muxer_finish`.
- `repair_mp4_file(path) -> RepairReport` (`dropped_tail_bytes > 0` signals repaired tail).

Citations: `pkg/bc_proto/mp4.blood:48`, `pkg/bc_proto/mp4.blood:470`, `pkg/bc_proto/mp4.blood:528`, `pkg/bc_proto/mp4.blood:595`

## Connected to

- **owns:** ISO-BMFF box buffer (`m.out`)
- **owned-by:** `OutputRouter` (`pkg/bc_proto/outputs.blood`)
- **joins:** `src/ui/app.blood` (drains bytes to `bc_file_write`), `repair_recordings_on_startup`
- **looks-like-but-is-not:** `bc_rtmp.c` FLV muxer (live streaming path)

## If you change this

- **Hits:** `pkg/bc_proto/mp4_tests.blood`, `pkg/bc_proto/outputs.blood`, `src/ui/app.blood`, `src/main.blood` (`--selftest`).
- **Does not hit:** `pkg/bc_ffi/c/bc_rtmp.c`.

## Surfaces

| Surface | Role |
|---|---|
| `src/ui/app.blood` | writes `ftyp+moov` + `moof+mdat` fragments directly to disk |
| `recordings/*.mp4` | output and startup crash-repair target |

## See

- Source: `pkg/bc_proto/mp4.blood`
