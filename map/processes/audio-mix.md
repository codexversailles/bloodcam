---
type: process
status: verified
consumes:
  - ../objects/engine/audio.md
  - ../objects/engine/session.md
produces:
  - ../objects/engine/audio.md
  - ../objects/ui/studio-docks.md
---

# audio-mix

Captures desktop loopback and microphone audio over WASAPI, aligns both streams with a high-resolution timer and jitter pre-buffer, mixes per-track DSP rings every 10 ms, and feeds both AAC encoding and live stereo peak-hold meters.

## Input → Movement → Output

Input is raw PCM from WASAPI system loopback (`sys_cap_thread`) and microphone capture (`mic_cap_thread`). `mixer_thread` wakes on a high-resolution waitable timer, mixes 480-sample (10 ms) blocks through gain/mute/DSP into dedicated output rings (`mix_out`, `sys_out`, `mic_out`, and Track 4 `mix2_out`), and optionally routes to `monitor_thread`. Output is atomic 1024-sample stereo frames popped into AAC encoders by `bc_audio_engine_try_pop_track_1024` plus smoothed stereo peak/RMS levels read by the UI mixer dock.

## Why this shape

Windows `Sleep(5)` actually sleeps ~15.6 ms, starving a 10 ms audio mixer and causing choppy stream/recording audio. Using event-driven capture (with high-resolution waitable timer fallback), a dedicated `mix2_out` ring for Track 4, and atomic 1024-sample pops keeps every encoder track synchronized without underruns.

## Steps

1. Loopback and mic capture threads (`pkg/bc_ffi/c/bc_audio.c:566`, `582`) use `AUDCLNT_STREAMFLAGS_EVENTCALLBACK` (`pkg/bc_ffi/c/bc_audio.c:465`, `480`) with a high-resolution waitable timer fallback (`pkg/bc_ffi/c/bc_audio.c:508`).
2. `mixer_thread` (`pkg/bc_ffi/c/bc_audio.c:600`, spawned at `842`) runs on a high-resolution waitable timer (`pkg/bc_ffi/c/bc_audio.c:616`).
3. Track 4 gets its own `mix2_out` ring (`pkg/bc_ffi/c/bc_audio.c:430`, `722`, `838`, `868`, `890`) so two mix tracks do not steal samples from each other.
4. `monitor_thread` (`pkg/bc_ffi/c/bc_audio.c:754`) drives optional audio monitoring via event-driven WASAPI render (`pkg/bc_ffi/c/bc_audio.c:775`).
5. `bc_session.c` pops full 1024-sample frames atomically using `bc_audio_engine_try_pop_track_1024` (`pkg/bc_ffi/c/bc_audio.c:899`, called at `pkg/bc_ffi/c/bc_session.c:158` and `392`).

## If you change this

- **Hits:** [audio.md](../objects/engine/audio.md), [session.md](../objects/engine/session.md), [studio-docks.md](../objects/ui/studio-docks.md)
- **Does not hit:** [capture.md](../objects/engine/capture.md), [rtmp.md](../objects/engine/rtmp.md), [mp4-muxer.md](../objects/proto/mp4-muxer.md)

## Surfaces

| Surface | Role |
|---|---|
| `sys_cap_thread` / `mic_cap_thread` (`bc_audio.c`) | Live WASAPI capture |
| `mixer_thread` (`bc_audio.c`) | 10 ms DSP mix into 4 track rings |
| `monitor_thread` (`bc_audio.c`) | Optional headphone monitoring output |
| `encode_worker` (`bc_session.c`) | Consumes 1024-sample frames for AAC |
| `src/ui/docks.blood` | Renders stereo 64-step crimson peak-hold meters |

## See

- Objects: [audio.md](../objects/engine/audio.md), [session.md](../objects/engine/session.md), [studio-docks.md](../objects/ui/studio-docks.md)
- Source: `pkg/bc_ffi/c/bc_audio.c`, `pkg/bc_ffi/c/bc_session.c`
