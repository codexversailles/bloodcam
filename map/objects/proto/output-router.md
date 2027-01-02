---
type: object
cluster: proto
universe: live
status: verified
entity: pkg/bc_proto/outputs.blood
verified_at: bbe19f2
---

# OutputRouter

Coordinates live MP4 recording (pause/resume DTS shifting, keyframe-gated resume) alongside the keyframe-aligned `ReplayRing` buffer.

## Why this shape

Sharing one `OutputRouter` lets **Start Recording** and **Replay Buffer** run simultaneously from the same encoded packet stream without re-encoding or wiping an armed replay clip.

## Shape

- `OutputRouter`: `has_file`, `muxer: FragmentedMuxer`, `has_replay`, `replay: ReplayRing`, `replay_cfg`, `paused`, `waiting_keyframe`, `fragment_interval_frames` (60).
- `router_new`, `router_start_file`, `router_enable_replay`, `router_set_paused`, `router_push_sample`, `router_save_replay_file`, `router_finish_file`.

Citations: `pkg/bc_proto/outputs.blood:3`, `pkg/bc_proto/outputs.blood:80`, `pkg/bc_proto/outputs.blood:122`

## Connected to

- **owns:** `FragmentedMuxer`, `ReplayRing`
- **owned-by:** `run_studio_ui` (`src/ui/app.blood`) and `run_selftest` (`src/main.blood`)
- **joins:** `bc_session.c` (source of encoded packets via `session_pop_packet`)
- **looks-like-but-is-not:** `bc_rtmp.c` (live streaming bypasses `OutputRouter` and receives packets directly from `encode_worker`)

## If you change this

- **Hits:** `src/ui/app.blood` (recording & replay lifecycle), `src/main.blood` (`--selftest`), `pkg/bc_proto/outputs_tests.blood`.
- **Does not hit:** live RTMP streaming (`bc_session_attach_rtmp`).

## Surfaces

| Surface | Role |
|---|---|
| `src/ui/app.blood` | feeds encoded packets, flushes fragments to disk, saves replay MP4 |

## See

- Source: `pkg/bc_proto/outputs.blood`
