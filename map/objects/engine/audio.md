---
type: object
cluster: engine
universe: live
status: verified
entity: pkg/bc_ffi/c/bc_audio.c
verified_at: bbe19f2
---

# BcAudioEngine

4-thread real-time WASAPI audio engine (Desktop Loopback, Per-App Process Loopback, Mic Capture, Monitor Render) + 10 ms stereo DSP mixer (noise suppression, gate, compressor, ducking, peak/RMS meters) + 4 independent output PCM rings.

## Why this shape

- Mic uses event-driven WASAPI (`AUDCLNT_STREAMFLAGS_EVENTCALLBACK`); desktop loopback uses a **3 ms high-res waitable timer** (replaces coarse 15.6 ms `Sleep(5)` that caused choppy dropouts).
- **30 ms jitter pre-buffer** (`3 × 10 ms` blocks) prevents immediate underrun clicks on `sys_ring` / `mic_ring`.
- Track 4 has its own `mix2_out` ring and `bc_audio_engine_try_pop_track_1024` only pops complete 1024-sample stereo frames.

## Shape

- Output rings: `mix_out` (T1), `sys_out` (T2), `mic_out` (T3), `mix2_out` (T4).
- `bc_audio_engine_start`, `bc_audio_engine_set_channel`, `bc_audio_engine_meters`, `bc_audio_engine_try_pop_track_1024`.

Citations: `pkg/bc_ffi/c/bc_audio.c:416`, `pkg/bc_ffi/c/bc_audio.c:479`, `pkg/bc_ffi/c/bc_audio.c:605`, `pkg/bc_ffi/c/bc_audio.c:833`

## Connected to

- **owns:** 4 WASAPI/mixer threads, capture/output `FloatRing`s, DSP state
- **owned-by:** `BcSession` (`pkg/bc_ffi/c/bc_session.c`)
- **joins:** `src/ui/app.blood` (syncs `BcAudioChannelConfig`, reads `BcAudioMeters`)
- **looks-like-but-is-not:** `bc_core.ChannelSettings` (UI/config representation)

## If you change this

- **Hits:** `pkg/bc_ffi/c/bc_session.c`, `pkg/bc_ffi/c/bc_internal.h`, audio smoothness in MP4 & RTMP, mixer meters.
- **Does not hit:** `pkg/bc_ffi/c/bc_capture.c`, `pkg/bc_ffi/c/bc_mf.c`.

## Surfaces

| Surface | Role |
|---|---|
| `encode_worker` | drains complete 1024-sample frames into AAC encoders |
| `src/ui/app.blood` | polls live L/R peak meters at 60 Hz |

## See

- Source: `pkg/bc_ffi/c/bc_audio.c`
