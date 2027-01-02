<p align="center"><img src="assets/vein.png" alt="vein logo" width="160"></p>

<h1 align="center"><img src="assets/vein-wordmark.svg" alt="vein" height="64"></h1>

<p align="center">A fast, lightweight (~2.3 MB) Windows screen recorder and livestream studio written in <a href="https://github.com/anomalyco/blood">Blood</a> and C — no FFmpeg, Qt, Electron, or external plugins required.</p>

## Features

- **GPU-Accelerated Capture:** Captures your screen and scales it directly on your graphics card with minimal CPU usage. Automatically detects your monitor's native resolution and falls back cleanly if hardware capture isn't available.
- **Hardware Video & Multi-Track Audio:** Records and streams using your GPU's built-in H.264, HEVC, or AV1 encoder (with a software fallback) tuned for low-latency live video. Supports up to 4 separate audio tracks (Full Mix, Desktop, Mic, and Backup Mix) for easier editing.
- **Crash-Safe Recording & Instant Replay:** Writes MP4 recordings straight to disk so memory stays flat even during hours-long sessions. If your PC crashes or loses power, incomplete recordings are automatically repaired the next time you open the app. Includes pause/resume, instant **Replay Buffer** saving, and PNG screenshots.
- **Live Streaming & Built-In Security:** Stream directly to Twitch, YouTube, Facebook Live, Kick, TikTok LIVE, or any custom RTMP/RTMPS server—on its own or while recording at the same time. Recovers cleanly from dropped frames, displays live bitrate and drop stats, offers an optional go-live confirmation prompt, and encrypts saved stream keys using your Windows account.
- **Real-Time Audio Mixer:** Captures desktop audio (automatically following your default output device), microphone input, and per-app audio—letting you record a single app or exclude specific apps (like Discord or music) from your mix. Includes live audio monitoring, noise suppression, noise gate, compressor, ducking, and smooth peak-hold meters.
- **Native Studio Interface:** Clean red-and-black Windows studio layout with a crisp `1280×720` 16:9 live preview (`30 fps` low-CPU standby, `20 fps` while active), unclipped 8-handle drag/resize/Alt-crop gizmo, magnetic snap guides, **Add Source** picker & per-kind **Source Properties** (Display, Window, Webcam, Image, Text), draggable volume sliders, Scenes / Sources / Audio Mixer / Controls panels, 4-section **Stats** dashboard (CPU, 3D GPU, RAM, disk, video/capture, recording, and stream), remembered window position, and 12 interface languages.

## Performance

Measured with the built-in 10-second hardware self-test (live screen capture, GPU encoding, live preview, and multi-track audio written straight to MP4):

| Preset | Codec & Bitrate | Audio Tracks | Sustained Speed |
|---|---|---|---|
| Native / 1080p60 | H.264 @ 12 Mbps | 2 | ~60 fps |
| 1440p60 | H.264 @ 20 Mbps | 2 | ~56 fps |
| 1440p60 | HEVC @ 16 Mbps | 2 | ~53 fps |
| 4K60 | H.264 @ 35 Mbps | 1 | ~51 fps |

## Requirements

- Windows 10 or Windows 11 (64-bit)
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
```

## Usage

```powershell
.\dist\vein.exe                 # launch the studio
.\dist\vein.exe --version       # show version and hardware info
.\dist\vein.exe --selftest 3 dist/test.mp4 preview=10 shot tracks=2
```

- **Going live:** Open **Settings → Stream**, pick a platform, paste your server URL and stream key, then click **Start Streaming**.
- **Where files go:** Settings are saved to `%APPDATA%\vein\settings.json`, or next to `vein.exe` if you prefer portable mode. Recordings save to `recordings/vein-<timestamp>.mp4` and instant replays to `recordings/replay-<timestamp>.mp4`.
- **Self-test flags (`--selftest`):** `<seconds> <out.mp4>`, `pause`, `720`, `1080`, `1440`, `4k`, `native`, `60`, `br=<mbps>`, `replay`, `preview[=N]`, `shot`, `region`, `webcam`, `tracks=1..4`, `codec=h264|hevc|av1`.

- **Capture Sources:** Supports **Display Capture** (DXGI Desktop Duplication), **Window Capture** (`PrintWindow` with fallback), **Webcam** (Media Foundation background reader), **Image Overlay** (native file picker), and **Text Overlay** (`DrawTextW`). Default single-display scenes stay on the zero-copy GPU fast path.

## Project Layout

| Path | What's inside |
|---|---|
| `src/main.blood` | App startup, command-line options, and built-in self-test |
| `src/ui/` | Studio window, theme, docks, dialogs, and controls |
| `pkg/bc_core/` | Core app logic: settings, profiles, scenes, hotkeys, QR codes, and 12 languages |
| `pkg/bc_proto/` | MP4 recording & repair, replay buffer, streaming protocols, local ingest, and overlays |
| `pkg/bc_ffi/` | Native Windows C engine for screen capture, GPU encoding, audio, networking, and OS tools |

| `map/` | System map (`AGENTS.md`, `objects/`, `processes/`, `effects/`) — module roles and change-impact index |

## Status

In active development (all 34 automated tests passing). Recently completed:

- Milestone 1: persistent DPAPI-encrypted settings & profiles, live Replay Buffer, startup MP4 repair, go-live confirm modal, embedded icon, and window position memory
- Milestone 2: Webcam (`bc_camera.c`), Window, Image, and Text sources, interactive 8-handle preview drag/resize/Alt-crop, Source Properties modal, `"No source"` empty state, low-CPU `1280×720` preview, and 4-section Stats dashboard (CPU, 3D GPU, RAM, disk, recording, and stream)

Coming next:

- D3D11 multi-layer shader compositor & live scene transitions (`Cut`, `Fade`, `Slide`)
- Global hotkeys & system tray icon
- Multistreaming & TikTok LIVE studio controls
- Browser overlays & phone camera sources
- Windows installer (MSI)

## Credits

**vein** builds on the design and engineering foundation of these open-source MIT-licensed projects:

- **[Tinycorder](https://github.com/25Dark25/Tinycorder)** by **Darkk** ([@25Dark25](https://github.com/25Dark25)) — lightweight screen recorder foundation (hardware H.264 to MP4, desktop audio and mic, replay buffer, and global hotkeys).
- **[RustKam](https://github.com/IbnkbarProject/RustKam)** by **ibnkbar_** ([@IbnkbarProject](https://github.com/IbnkbarProject)) — lightweight native screen recorder and livestream studio foundation (multi-scene studio workflow, GPU capture pipeline, hardware encoding, audio mixer, and live streaming).

## License

Licensed under the [MIT License](LICENSE) © 2027 Lance Andre G. Fermo ([@codexversailles](https://github.com/codexversailles)).
