<p align="center"><img src="assets/vein.png" alt="vein logo" width="160"></p>

<h1 align="center">vein</h1>

<p align="center">A lightweight (~2.3 MB), native Windows screen recorder and livestream studio written in <a href="https://github.com/anomalyco/blood">Blood</a> and C23 — zero FFmpeg, Qt, Electron, or OpenSSL dependencies.</p>

## Features

- **Zero-Copy GPU Capture:** DXGI Desktop Duplication with a 3-slot D3D11 NV12 render-target ring (BT.709), cached `ID3D11VideoProcessorInputView`, and single-pass GPU crop, scale, and BGRA→NV12 conversion through `ID3D11VideoProcessor`. Automatically detects native monitor resolution and falls back to GDI when duplication isn't available.
- **Decoupled Async Hardware Encoding:** Separate high-priority capture and encode threads paced by QPC waitable timers, feeding hardware async Media Foundation encoders (H.264 / HEVC / AV1 via `IMFDXGIDeviceManager` + `MFCreateDXGISurfaceBuffer`) with CBR rate control, a 2-second GOP, no B-frames, and low-latency mode (with automatic software fallback). Supports 1–4 AAC audio tracks (Mix, Desktop, Mic, Mix backup).
- **Crash-Resilient Direct-to-Disk Recording:** Streams fragmented ISO-BMFF MP4 (`ftyp`/`moov` + `moof`/`mdat`) directly to disk for flat RAM usage on multi-GB recordings. Automatically scans and repairs crash-cut recordings on startup. Includes pause/resume with timestamp shifting, keyframe-aligned **Replay Buffer** saving, and PNG screenshots.
- **Low-Latency Streaming & Security:** Non-blocking RTMP and RTMPS (Windows Schannel SSPI TLS) to Twitch, YouTube, Facebook Live, Kick, TikTok LIVE, or any custom server—running independently or simultaneously alongside local recording from a shared encode session. Features congestion frame dropping with keyframe resync, live kbps/dropped-frame telemetry, optional go-live confirmation, and **Windows DPAPI** encryption for stored stream keys.
- **Real-Time WASAPI Audio Engine:** 4-thread WASAPI pipeline active in both standby and recording—desktop loopback (auto-following the default Windows output), per-app process loopback (**include and exclude** modes), microphone capture, and on-demand audio monitoring (`Off` / `Monitor Only` / `Mon + Out`). Includes a 10 ms stereo DSP mixer with noise suppression, noise gate, compressor, sidechain ducking, and 60 Hz peak-hold meters.
- **Native Studio UI:** Built directly on Blood `pkg/ui` (D3D12 + DirectWrite) in a pure red-and-black layout with a non-blocking double-buffered 16:9 live preview (60 fps standby / 30 fps active), draggable `ui.kit.slider` faders, Scenes / Sources / Audio Mixer / Controls docks, live process CPU & disk telemetry, window geometry persistence, and 12 UI languages.

## Benchmarks

Verified with the built-in 10-second `--selftest` hardware pipeline harness (DXGI zero-copy NV12 → async Media Foundation → direct-to-disk fragmented MP4 + live preview + WASAPI AAC):

| Profile | Codec & Bitrate | Audio Tracks | Captured (10 s) | Sustained Rate |
|---|---|---|---|---|
| Native / 1080p60 | H.264 @ 12 Mbps | 2 | 562 video / 878 audio | ~60 fps |
| 1440p60 | H.264 @ 20 Mbps | 2 | 559 video / 872 audio | ~56 fps |
| 1440p60 | HEVC @ 16 Mbps | 2 | 533 video / 832 audio | ~53 fps |
| 4K60 | H.264 @ 35 Mbps | 1 | 511 video / 399 audio | ~51 fps |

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
blood build vein.main --release --lto=thin -o dist/vein.exe
