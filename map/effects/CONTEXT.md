# Effects — Change-Impact Index

Look up what you are changing to see the exact cards to open before editing.

| If you are changing... | Open these cards | Do NOT assume affected |
|---|---|---|
| Screen capture, window capture, text overlay, or NV12 ring | [capture.md](../objects/engine/capture.md), [capture-encode.md](../processes/capture-encode.md) | `bc_proto/rtmp.blood` |
| Webcam capture (`IMFSourceReader`) | [camera.md](../objects/engine/camera.md), [session.md](../objects/engine/session.md) | `mp4-muxer.md` |
| H.264/HEVC encoder, bitrate, or GPU MFT fallback | [encoder.md](../objects/engine/encoder.md), [capture-encode.md](../processes/capture-encode.md) | `config.md` unless adding a field |
| Threading, QPC pacing, or preview snapshot copy | [session.md](../objects/engine/session.md), [capture-encode.md](../processes/capture-encode.md), [stream-rtmp.md](../processes/stream-rtmp.md) | `profiles.md` |
| Live RTMP/RTMPS streaming or queue drops | [rtmp.md](../objects/engine/rtmp.md), [stream-rtmp.md](../processes/stream-rtmp.md) | [ghost-protocols.md](../objects/proto/ghost-protocols.md) |
| WASAPI audio capture, mixer rings, or choppy audio | [audio.md](../objects/engine/audio.md), [audio-mix.md](../processes/audio-mix.md) | `capture.md`, `mp4-muxer.md` |
| Fragmented MP4 recording or crash repair | [mp4-muxer.md](../objects/proto/mp4-muxer.md), [output-router.md](../objects/proto/output-router.md), [record-mp4.md](../processes/record-mp4.md) | `rtmp.md` |
| Replay buffer start/save/stop | [output-router.md](../objects/proto/output-router.md), [record-mp4.md](../processes/record-mp4.md), [studio-state.md](../objects/ui/studio-state.md) | `rtmp.md` |
| Settings JSON schema or DPAPI stream key | [config.md](../objects/core/config.md), [os.md](../objects/engine/os.md), [persist-settings.md](../processes/persist-settings.md) | `encoder.md`, `audio.md` |
| Profiles JSON persistence | [profiles.md](../objects/core/profiles.md), [persist-settings.md](../processes/persist-settings.md) | `capture.md` |
| Scenes, sources, or layer transforms | [scene.md](../objects/core/scene.md), [studio-docks.md](../objects/ui/studio-docks.md), [studio-state.md](../objects/ui/studio-state.md) | `mp4-muxer.md` |
| Audio sliders, stereo meters, or mixer dock | [studio-docks.md](../objects/ui/studio-docks.md), [studio-state.md](../objects/ui/studio-state.md), [audio-mix.md](../processes/audio-mix.md) | `encoder.md` |
| Settings / ConfirmStream / Studio modals | [studio-dialogs.md](../objects/ui/studio-dialogs.md), [studio-state.md](../objects/ui/studio-state.md) | `bc_os.c` |
| Atomic writes, DPAPI, or raw MP4 file handles | [os.md](../objects/engine/os.md), [persist-settings.md](../processes/persist-settings.md), [record-mp4.md](../processes/record-mp4.md) | `ghost-protocols.md` |
| Shared utility types in `bc_core` | [utilities.md](../objects/core/utilities.md) | `bc_ffi/c/` |
| Blood protocol state machines (unwired) | [ghost-protocols.md](../objects/proto/ghost-protocols.md) | Live `bc_rtmp.c` |
