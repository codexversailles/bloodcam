<p align="center"><img src="assets/veinstudio.png" alt="VeinStudio logo" width="160"></p>

# VeinStudio

A lightweight, native Windows screen recorder and livestream studio, written in [Blood](https://github.com/anomalyco/blood) with a C23 media engine. One toolchain, one small executable, and no runtime beyond the system MSVC CRT.

## Features

- **Capture:** DXGI Desktop Duplication, with GPU crop, scale and BGRA→NV12 conversion through `ID3D11VideoProcessor`. Falls back to GDI when duplication isn't available.
- **Encoding:** Media Foundation H.264 / HEVC / AV1 with CBR rate control, a 2-second GOP, no B-frames and low-latency mode. AAC audio on 1–4 tracks.
- **Recording:** Fragmented MP4 that survives crashes and can be repaired after one. Pause/resume and PNG screenshots.
- **Streaming:** RTMP and RTMPS (Schannel TLS) to Twitch, YouTube, Facebook Live, Kick, TikTok LIVE or any custom server. Lost frames are recovered at the next keyframe, and live kbps and dropped-frame stats are shown.
- **Audio:** Real-time WASAPI desktop loopback, per-app process loopback and microphone. Per-channel noise suppression, gate, compressor, ducking, peak/RMS meters and monitoring output.
- **Studio UI:** Native Blood `pkg/ui` (D3D12 + DirectWrite) in a red-and-black layout with a live 16:9 preview, Scenes / Sources / Audio Mixer / Controls docks, Settings, Audio Filters, Stats and Profiles. 12 UI languages.

## Requirements

- Windows 10/11 x86-64
- [Blood](https://github.com/anomalyco/blood) `0.0.29`
- LLVM / Clang 23 (`clang.exe`, `lld-link.exe`)
- Visual C++ runtime (`VCRUNTIME140.dll`)

## Build

```powershell
$env:PATH = "$HOME\.blood\0.0.29\bin;$HOME\.llvm\LLVM\bin;$env:PATH"
$env:BLOOD_CC = "$HOME\.llvm\LLVM\bin\clang.exe"

blood check
blood test
New-Item -ItemType Directory -Force -Path dist | Out-Null
blood build veinstudio.main --release --lto=thin -o dist/veinstudio.exe
```

## Usage

```powershell
.\dist\veinstudio.exe                 # launch the studio
.\dist\veinstudio.exe --version       # print version and capabilities
.\dist\veinstudio.exe --selftest 3 dist/test.mp4 preview=10 shot tracks=2
```

`--selftest` options: `<seconds> <out.mp4>`, `pause`, `720`, `replay`, `preview[=N]`, `shot`, `region`, `webcam`, `tracks=1..4` and `codec=h264|hevc|av1`.

To stream, open **Settings → Stream**, choose a service, enter the server URL and stream key, then press **Start Streaming**.

Settings are saved to `%APPDATA%\veinstudio\settings.json`, or next to the executable in portable mode. Recordings are saved to `recordings/veinstudio-<timestamp>.mp4`.

## Layout

| Path | Contents |
|---|---|
| `src/main.blood` | Entrypoint, CLI, `--selftest` harness |
| `src/ui/` | Studio UI: theme, state, docks, dialogs, event loop |
| `pkg/bc_core/` | Pure domain logic (`caps: []`): config, profiles, scenes, hotkeys, QR, i18n |
| `pkg/bc_proto/` | MP4 muxer, replay buffer, output router, RTMP, local ingest, overlays |
| `pkg/bc_ffi/` | C-ABI bindings and the C23 engine in `c/` (capture, Media Foundation, WASAPI, RTMP/TLS, OS, session) |

## Status

Early development. Planned next:

- Interactive preview transforms
- Multi-layer scene compositing
- Replay buffer saving
- Global hotkeys
- Tray icon
- Browser/phone sources
- MSI installer
