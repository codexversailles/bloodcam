---
type: object
cluster: proto
universe: ghost
status: verified
entity: pkg/bc_proto/rtmp.blood
verified_at: bbe19f2
---

# Blood Protocol State Machines

Tested Blood protocol state machines in `pkg/bc_proto/`: `rtmp.blood`, `rtmp_ingest.blood`, and `tiktok.blood`. **None of these drive live networking today.**

## Why this shape

Built and tested in Phase 4 for protocol correctness; live RTMP/RTMPS publishing was implemented directly in C23 (`pkg/bc_ffi/c/bc_rtmp.c`) for non-blocking background throughput alongside `encode_worker`.

## Shape

- `pkg/bc_proto/rtmp.blood`: chunking, AMF0, FLV/Enhanced-RTMP, delay queue, multistream router (`ghost`).
- `pkg/bc_proto/rtmp_ingest.blood`: local RTMP ingest state machine (`ghost`).
- `pkg/bc_proto/tiktok.blood`: Edge CDP cookie parser & room payloads (`ghost`).
- `pkg/bc_proto/overlay.blood`: PNG screenshot writer **is `live`** (used by `src/ui/app.blood` and `src/main.blood`).

Citations: `pkg/bc_proto/rtmp.blood:1`, `pkg/bc_proto/rtmp_ingest.blood:1`, `pkg/bc_proto/tiktok.blood:1`, `pkg/bc_proto/overlay.blood:20`

## Connected to

- **owns:** protocol types & unit tests
- **owned-by:** `pkg/bc_proto`
- **joins:** `src/ui/state.blood` (imports `TikTokAuthState` / `TikTokSession` types only)
- **looks-like-but-is-not:** `pkg/bc_ffi/c/bc_rtmp.c` (the actual live RTMP/RTMPS publisher!)

## If you change this

- **Hits:** `pkg/bc_proto/{rtmp,rtmp_ingest,tiktok}_tests.blood`.
- **Does not hit:** live streaming (`pkg/bc_ffi/c/bc_rtmp.c`).

## Surfaces

| Surface | Role |
|---|---|
| `blood test` | exercises state machine unit tests |

## See

- Source: `pkg/bc_proto/rtmp.blood`
