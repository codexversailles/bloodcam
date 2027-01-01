# BloodCam — Engineering Handoff (`HANDOFF.md`)

## 1. Workspace Status

The project lives at:
`C:\Users\eijoj\.gemini\antigravity\scratch\bloodcam`

Open `bloodcam.code-workspace` (or set `C:\Users\eijoj\.gemini\antigravity\scratch\bloodcam` as your active workspace) for multi-root navigation across the Blood packages and the Rust `bc_native` engine plus preconfigured build/test tasks.

### Files Created
- `bloodcam.code-workspace` — VS Code / Antigravity workspace project file with 5 build/test tasks (task #1 builds `bc_native` and stages `bc_native.lib` into `pkg/bc_ffi/lib/`) and `*.blood` syntax association.
- `workspace.blood` — Root Blood `0.0.29` workspace (`members: [".", "pkg/*"]`).
- `package.blood`, `package.lock`, `src/main.blood`, & `src/ui_smoke.blood` — Root `bloodcam` executable manifest (with Windows PE `VERSIONINFO`, locked `ui` + `ui.app` `v0.0.29` deps), ABI v1 CLI entrypoint, and verified Windows D3D12/DirectWrite `pkg/ui` smoke test.
- `pkg/bc_core/{package.blood,scene.blood,scene_tests.blood}` — Zero-capability (`caps: []`) core domain package and passing unit test.
- `pkg/bc_proto/{package.blood,mp4.blood}` — Container and network protocol package (`caps: [.Fs, .Net, .Clock, .Random]`).
- `pkg/bc_ffi/{package.blood,native.blood}` — `@repr(C)` ABI types and `shareable extern service BcNative` linking `pkg/bc_ffi/lib/bc_native.lib` (staged from `native/target/release/bc_native.lib`, gitignored) and required Win32 system libraries.
- `native/{Cargo.toml,src/lib.rs}` — Rust `bc_native` (`staticlib` + `cdylib` + `rlib`) C-ABI crate with layout and handshake unit tests.
- `PROJECT.md` — Full architecture specification, C-ABI design, UX token spec, and Phases 0–6 roadmap.

---

## 2. Host Machine Environment Snapshot (Audited 2027-01-01)

| Tool / Component | Status on Host | Details |
|---|---|---|
| OS | Ready | Windows 10/11 x86-64 |
| Rust (`rustc` / `cargo`) | **Installed** | `1.100.1` (`C:\Users\eijoj\.cargo\bin\cargo.exe`) — Rust 2024 edition ready |
| Visual Studio C++ Build Tools | **Installed** | VS 2022 Community (`C:\Program Files\Microsoft Visual Studio\2022\Community`) |
| Git | **Installed** | `git 2.55.0.windows.5` (`core.autocrlf=false`, `core.eol=lf`) |
| LLVM (`clang.exe` / `lld-link.exe`) | **Installed (per-user)** | `clang 23.1.7` unpacked via `msiexec /a` to `C:\Users\eijoj\.llvm\LLVM\bin` (no UAC needed); set `$env:BLOOD_CC = "C:\Users\eijoj\.llvm\LLVM\bin\clang.exe"` |
| Blood Compiler (`blood.exe`) | **Installed** | `blood 0.0.29 (#1d5852f2)` at `C:\Users\eijoj\.blood\0.0.29\bin\blood.exe` |
| GitHub CLI (`gh`) | **Authenticated** | Logged in as `codexversailles`, remote `https://github.com/codexversailles/bloodcam` |
| PowerShell 7 (`pwsh`) | Optional | Windows PowerShell 5.1 is present |

---

## 3. Phase 0 Execution Results (Completed 2027-01-01)

### Gate B — Blood ↔ Rust FFI & MSVC CRT Linkage: **PASSED**
- **Tests:** `cargo test --manifest-path native/Cargo.toml` passed (1/1); `blood test` passed (`executed=1 passed=1 failed=0`).
- **Link & Run:** `blood build bloodcam.main -o dist/bloodcam.exe` produced a **121.5 KB** (`124,416 bytes`) native executable. Running `.\dist\bloodcam.exe` exited `0` with:
  `BloodCam 0.1.0 (native ABI v1, engine 0.1.0, d3d11=true)`.
- **CRT Decision (Locked):** `llvm-objdump -p dist/bloodcam.exe` confirmed Blood `v0.0.29` links the **dynamic MSVC CRT (`/MD`)** (`VCRUNTIME140.dll` + Universal CRT `api-ms-win-crt-*.dll`). Keep `native/Cargo.toml` on Rust's default dynamic CRT (do **not** enable `+crt-static`); handle VC++ runtime checks in Phase 6 packaging (`installer/check-runtime.ps1`).

### Gate A — Windows `pkg/ui` (D3D12 + DirectWrite + DirectComposition): **PASSED**
- **Package Lock:** `blood pkg add ui --allow-ffi --allow-callback blood_ui_live_relayout_cb` and `blood pkg add ui.app --allow-ffi` resolved cleanly into `package.lock` (11 packages at `v0.0.29` commit `e81cbcb1b714`).
- **Build & Runtime:** `blood build bloodcam.ui_smoke.main -o dist/ui_smoke.exe` compiled Blood's C23 Windows shell (`d3d12_win.c`, `text_win.c`, `shell_win.c`, `uia_win.c`) with Clang 23.1.7 into a **1.48 MB** (`1,550,336 bytes`) standalone binary. A live 3-second launch verified real Win32 HWND creation (`title='BloodCam Gate A'`, `WINDOW_ALIVE`, clean stop, zero crashes).
- **UI Host Decision (Locked):** Studio UI will be built natively in Blood `pkg/ui` (`src/ui/`).

### Empirical Blood `v0.0.29` Findings Fixed During Phase 0
1. **`lib_dirs` containment:** Blood rejects `../../native/target/release` in `pkg/bc_ffi/package.blood` (`a path stays inside its package`). Fixed by using `lib_dirs: ["lib"]` and staging `native/target/release/bc_native.lib` → `pkg/bc_ffi/lib/bc_native.lib` (gitignored, automated in `bloodcam.code-workspace` task #1).
2. **Keywords & syntax:** `region` is a reserved keyword (use `r#region` or another name like `crop`); `let mut` was removed (all `let` locals are mutable until borrowed); `std.sys.Stdio.write_out` raises `std.sys.IoError` and must be caught or propagated; `ui.View.label(text)` takes 1 argument while `ui.View.text(key, text, style)` requires an explicit `ui.StyleId`.

---

## 4. Build & Test Commands

Run from `C:\Users\eijoj\.gemini\antigravity\scratch\bloodcam`:

```powershell
$env:PATH = "C:\Users\eijoj\.blood\0.0.29\bin;C:\Users\eijoj\.llvm\LLVM\bin;$env:PATH"
$env:BLOOD_CC = "C:\Users\eijoj\.llvm\LLVM\bin\clang.exe"

blood check
blood test
New-Item -ItemType Directory -Force -Path dist | Out-Null
blood build bloodcam.main --release --lto=thin -o dist/bloodcam.exe
.\dist\bloodcam.exe
```

---

## 5. Subsystem Implementation Map

### A. Pure Blood Domain & Localization (`pkg/bc_core`, `caps: []`) — Phase 1

| Target Module | Responsibilities |
|---|---|
| `pkg/bc_core/config.blood` | Settings schema, defaults, portable vs `%APPDATA%\bloodcam\settings.json` resolution, JSON serialization |
| `pkg/bc_core/scene.blood` | `Scene`, `Item`, `Composition`, crop/stretch/transform math, transition interpolation, 8-handle hit-testing + `std.Tape` property tests |
| `pkg/bc_core/profiles.blood` | Named profile CRUD, switching, import/export validation |
| `pkg/bc_core/qr.blood` | Pure algorithmic QR matrix encoder for phone camera pairing |
| `pkg/bc_core/hotkeys.blood` | Action enum, dual key-chord representation, push-to-talk state transitions |
| `pkg/bc_core/i18n/*.blood` | 12-language static lookup tables (`en`, `es`, `de`, `fr`, `id`, `it`, `ja`, `pl`, `pt_br`, `ru`, `zh_hans`, `zh_hant`) with CJK fallback |

### B. Blood Containers, Streaming & Background Jobs (`pkg/bc_proto`) — Phases 2, 4 & 6

| Target Module | Responsibilities |
|---|---|
| `pkg/bc_proto/mp4.blood` | Regular & fragmented ISO-BMFF writer, H.264/HEVC/AV1 sample descriptions, 1–4 AAC tracks, crash-cut repair (`std.sys.Fs` + `std.sys.MemFs` tests) |
| `pkg/bc_proto/outputs.blood` & `replay.blood` | Encoded packet router (file MP4, pause/resume timestamp shifting, keyframe-aligned replay buffer ring, multistream fan-out) |
| `pkg/bc_proto/rtmp.blood` | RTMP handshake, chunking, AMF0, FLV / Enhanced-RTMP (HEVC/AV1), stream delay queue, concurrent multistream workers (`std.tasks`) over `bc_tls_*` |
| `pkg/bc_proto/rtmp_ingest.blood` | Local TCP/RTMP ingest server over `std.sys.Net` + `std.tasks` |
| `pkg/bc_proto/tiktok.blood` | TikTok LIVE auth (`std.ws` to local Edge CDP `ws://`), room lifecycle, category/game tag search (`std.json` + Schannel HTTPS) |
| `pkg/bc_proto/phone.blood` | Phone companion signaling & framing; hands compressed H.264/HEVC NALs to `bc_decode_*` |
| `pkg/bc_proto/fonts.blood` | On-demand font catalog search, `.ttf`/`.otf` fetch, local cache indexing |
| `pkg/bc_proto/overlay.blood` | PNG/JPEG/WebP/BMP & text overlay layer management for compositor upload |
| `pkg/bc_proto/upscale.blood` | Background `ffmpeg.exe` runner (`std.sys.Process`) for post-record 1440p/4K Lanczos + CAS sharpening |
| `pkg/bc_proto/update.blood` | Release check, MSI verification, pending-install spawn on exit |

### C. Rust Windows Hardware, Audio & OS Engine (`native/` + `pkg/bc_ffi`) — Phases 3, 5 & 6

| Target Module | Responsibilities |
|---|---|
| `native/src/compositor.rs` | Direct3D 11 device/context, multi-scene layer composition, HLSL smooth motion blur, NV12/P010 pass, preview frame export |
| `native/src/mf.rs` | Media Foundation hardware MFT discovery & encoding (NVENC, QSV, AMF, SW fallback for H.264/HEVC/AV1 + AAC) + hardware phone H.264/HEVC decode |
| `native/src/capture.rs` | `Windows.Graphics.Capture`, DXGI Desktop Duplication, and Media Foundation webcam capture |
| `native/src/audio.rs` | Real-time WASAPI capture (system loopback, per-app process loopback, mic), monitoring output, 4-track PCM mixer, per-channel DSP filters + `nnnoiseless` RNNoise |
| `native/src/browser.rs` | Isolated headless Microsoft Edge browser-source lifecycle (`JobObject`-bound) & frame capture |
| `native/src/os.rs` | Single-instance mutex, Windows DPAPI (`CryptProtectData`), Schannel TLS wrapper, Win32 global hotkeys + push-to-talk, tray icon, native file dialogs |

### D. Entrypoint, Self-Test & Studio UI (`src/`) — Phases 3 & 5

| Target Module | Responsibilities |
|---|---|
| `src/main.blood` | Single-instance check, headless `--selftest` CLI harness (Phase 3), main studio window startup, pending update handoff on exit |
| `src/ui/*.blood` | Native Blood `pkg/ui` studio interface (Menu Bar, 8-handle Preview Canvas, Scenes/Sources/Audio Mixer/Controls docks, Status Bar, Settings, Properties, Audio Filters, Stats, Font Browser, Profiles, TikTok, Phone/Phone Pro) |

---

## 6. Blood `v0.0.29` Engineering Guardrails

1. **Root Binary Entry Rule:** Only a package at `.` (or whose package name prefixes root `package.blood`'s `entry`) may `provide { std.sys.Host }` or `provide` FFI services in a binary `main`. Keep `package.blood` at the repository root with `name: "bloodcam"` and `entry: "bloodcam.main"`.
2. **Zero-Capability Core:** Keep `caps: []` and `test_caps: []` in `pkg/bc_core/package.blood`. The compiler statically guarantees no ambient I/O leaks into core state/geometry/config logic.
3. **LF Line Endings:** Blood expects LF (`\n`) line endings and no symlinks on Windows (`bloodcam.code-workspace` sets `"files.eol": "\n"`).
4. **FFI Slice & Out-Param Lifetimes:** In Blood `extern service` calls, `mut x: BcStruct` passes a non-null `BcStruct *`. Always initialize booleans as `0`/`1` and valid enum tags, and never retain a borrowed Blood slice pointer inside `bc_native` after a call returns.
5. **Fast Incremental TDD:** Put sibling `*_tests.blood` files next to every module and use `provide { std.sys.MemFs, std.tasks.Tasks.Deterministic }` so container and protocol tests run in milliseconds without touching disk or real timers.

---

## 7. Progress Log & Next Tasks

### Phase 0 — Complete
- [x] Install `LLVM 23.1.7` (`C:\Users\eijoj\.llvm\LLVM\bin`) and `blood 0.0.29` (`C:\Users\eijoj\.blood\0.0.29\bin`).
- [x] Close **Decision Gate B** (`dist/bloodcam.exe` 121.5 KB linked against `bc_native.lib`; `/MD` dynamic CRT locked).
- [x] Close **Decision Gate A** (`dist/ui_smoke.exe` 1.48 MB opened live Windows D3D12 + DirectWrite window; native `pkg/ui` locked).

### Phase 1 — `pkg/bc_core` (`caps: []`) — Complete
- [x] **Phase 1.1 (`config.blood`, `profiles.blood`):** Implemented `Config` schema (`@derive(std.Json)`), `Quality` power-law bitrate scaling, macroblock-capped 16:9 `canvas_size`, `Resolution` downscaling/clamping, portable vs `%APPDATA%\bloodcam` path resolution, and `ProfileStore` CRUD + JSON import/export.
- [x] **Phase 1.2 (`scene.blood`):** Implemented `Scene`, `SceneItem`, 9 `LayerKind` variants, `Transform`, `Crop`, `Fit`, `MotionBlur` presets, `Composition` compilation, `Cut`/`Fade`/`Slide` transition blending, 8-handle hit-testing/drag-resize/Alt-crop, canvas magnetic snapping, and `std.Tape` property tests.
- [x] **Phase 1.3 (`hotkeys.blood`, `qr.blood`, `i18n.blood`):** Implemented dual-combo hotkey validation + push-to-talk refcount reducer, pure GF(256)/Reed-Solomon QR Version 1–4 matrix encoder, and 12-language localization tables (`en`, `es`, `de`, `fr`, `id`, `it`, `ja`, `pl`, `pt_br`, `ru`, `zh_hans`, `zh_hant`) with placeholder parity tests.
- [x] **Verification:** `blood check` (`ok: check`) and `blood test pkg/bc_core` (**17/17 passed**, 0 failed, `caps: []` zero-capability verified).

### Phase 2 — `pkg/bc_proto` (Containers, Replay & Image Overlays) — Complete
- [x] **Phase 2.1 (`mp4.blood`):** Implemented fragmented ISO-BMFF MP4 muxer (`ftyp`/`moov`/`mvex` + `moof`/`mdat`) supporting H.264 (`avcC`), HEVC (`hvcC`), AV1 (`av1C`), and `1..=4` AAC audio tracks (`mp4a` + `esds`), track inspector (`inspect_mp4_tracks`), and crash-cut tail repair (`repair_mp4_bytes` / `repair_mp4_file`).
- [x] **Phase 2.2 (`replay.blood`, `outputs.blood`, `overlay.blood`):** Implemented keyframe-aligned circular replay buffer (`ReplayRing`), pause/resume timestamp-shifting + keyframe-gated `OutputRouter`, and pure Blood PNG/JPEG/WebP/BMP overlay decoding + PNG screenshot encoding via Blood's first-party `image` package.
- [x] **Verification:** `blood check` (`ok: check`) and `blood test pkg/bc_proto` (**5/5 passed**, including `std.sys.MemFs` crash-cut recovery, `std.Tape` arbitrary byte-truncation property tests, pause/replay router, and PNG round-trip).

### Phase 3 — `bc_native` Media Engine, `bc_ffi` & `--selftest` CLI — Complete
- [x] **Phase 3.1 (`native/src/{os,capture,compositor}.rs`):** Implemented Windows DPAPI secret encryption (`bc_dpapi_*`), Schannel TLS client streams (`bc_tls_*`), single-instance named mutex (`bc_shell_single_instance`), Win32 display/window enumeration & screen capture, D3D11 hardware probe, bilinear scaling, RGBA overlay compositing, and BT.709 RGBA→NV12 conversion.
- [x] **Phase 3.2 (`native/src/{mf,audio,lib}.rs`):** Implemented Media Foundation H.264/HEVC/AV1 video encoders (`MFT_OUTPUT_STREAM_PROVIDES_SAMPLES` + Annex-B → AVCC + SPS/PPS `avcC` extraction), 1–4 track Media Foundation AAC encoders, WASAPI availability probe, and real-time stereo DSP (`nnnoiseless` RNNoise, Noise Gate, Compressor, peak/RMS meters) behind generation-safe opaque handles and pull queues.
- [x] **Phase 3.3 (`pkg/bc_ffi/{package,native}.blood`, `src/main.blood`):** Linked `d3d11`, `dxgi`, `mfplat`, and `mfuuid`, bound the full Phase 3 `BcNative` C-ABI surface, and wired the headless `--selftest` CLI (`seconds`, `out.mp4`, `pause`, `720`, `replay`, `preview[=N]`, `shot`, `region`, `webcam`, `tracks=1..4`, `codec=h264|hevc|av1`).
- [x] **Verification:**
  - `cargo test --manifest-path native/Cargo.toml`: **5/5 passed** (ABI layouts, DPAPI round-trip, RNNoise/Gate/Compressor DSP, Annex-B NAL splitter, live Media Foundation H.264 encode + SPS/PPS extraction).
  - Live `.\dist\bloodcam.exe --selftest 3 dist/selftest.mp4 pause replay preview=10 shot tracks=2`: exited `0`, produced `dist/selftest.mp4` (`281,893 bytes`, 22 video frames, 68 audio frames, 3 tracks: 1 video + 2 AAC), `dist/selftest-replay.mp4` (`618,616 bytes`), `dist/selftest-shot.png` (`1280×720`, `265,926 bytes`), and 24 preview frames.

### Phase 4 — `pkg/bc_proto` (RTMP/RTMPS, Multistream, Local Ingest & TikTok LIVE) — Complete
- [x] **Phase 4.1 (`pkg/bc_proto/rtmp.blood`, `rtmp_tests.blood`):** Implemented `rtmp://` / `rtmps://` URL parsing, C0/C1/C2 handshake framing, AMF0 codec (`connect`, `createStream`, `publish`), Type-0/Type-3 RTMP chunking & reassembly, FLV + Enhanced-RTMP (`hvc1` HEVC, `av01` AV1) video & AAC audio builders, sliding-window `BitrateMeter`, `CongestionController` (non-keyframe dropping under backpressure), `StreamDelayQueue`, and `MultistreamRouter`.
- [x] **Phase 4.2 (`pkg/bc_proto/rtmp_ingest.blood`, `rtmp_ingest_tests.blood`):** Implemented local RTMP ingest server state machine (`AwaitHandshake` → `AwaitC2` → `AwaitConnect` → `AwaitPublish` → `Publishing`), stream-key validation, AMF0 `_result`/`onStatus` responses, and FLV/Enhanced-RTMP media frame extraction.
- [x] **Phase 4.3 (`pkg/bc_proto/tiktok.blood`, `tiktok_tests.blood`):** Implemented isolated Edge CDP launch args & `Network.getAllCookies` JSON-RPC parsing, `sessionid`/`sessionid_ss` cookie validation & header extraction, TikTok LIVE room create/finish payloads & response parsing, and case-insensitive category/game tag search.
- [x] **Verification:** `blood test` (**32/32 passed**, 0 failed, 0 refused — 17 `bc_core` + 15 `bc_proto` tests).

### Phase 5 — Native Blood `pkg/ui` Studio UI (Red & Black) & Shell Integration — Complete
- [x] **Phase 5.1 (`native/src/{lib,os}.rs`, `pkg/bc_ffi/native.blood`):** Added `BcAudioMeters` (`bc_session_audio_meters`), live display/window label enumeration (`bc_source_display_label`, `bc_source_window_title`), and OS shell helpers (`bc_shell_release_instance`, `bc_shell_open_folder`).
- [x] **Phase 5.2 (`src/ui/{theme,state,docks,dialogs,app}.blood`):** Built the native Red & Black Control Room Studio UI in Blood `pkg/ui` — top menu bar with non-blinking tally badge, 16:9 preview stage with transition controls (`Cut`/`Fade`/`Slide`), 4 OBS-familiar bottom docks (`Scenes`, `Sources`, `Audio Mixer` with stereo dB meters & RNNoise/Filters, `Controls`), bottom status bar, and 5 modal overlays (`Settings` with 6 tabs + 12-language switcher, `Audio Filters`, `Stats`, `Profiles`, `TikTok LIVE`).
- [x] **Phase 5.3 (`src/main.blood`, `src/ui/ui_tests.blood`):** Wired `bloodcam.exe` to launch `BloodCam Studio` by default (while preserving `--selftest` and `--version` CLI modes) and added headless `ui.FakeShell` + `ui.Scene.open` layout tests covering all 12 languages at `900×620` and all 10 modal states.
- [x] **Verification:**
  - `cargo test --manifest-path native/Cargo.toml`: **5/5 passed**.
  - `blood test`: **34/34 passed**, 0 failed, 0 refused (17 `bc_core` + 15 `bc_proto` + 2 `bloodcam.ui` tests).
  - `blood build bloodcam.main -o dist/bloodcam.exe`: produced **2.31 MB** (`2,420,224 bytes`) native Windows executable.
  - `.\dist\bloodcam.exe --version`: exited `0` (`BloodCam 0.1.0 (native ABI v1, engine 0.1.0, d3d11=true, displays=1)`).
  - Live 3-second launch of `.\dist\bloodcam.exe`: verified live Win32 D3D12/DirectWrite window (`WINDOW_ALIVE title='BloodCam Studio'`, clean exit, zero crashes).

- [x] **Phase 5.4 — Live DXGI Preview, Studio Polish & Real Recording (`3c2e5eb`..`fcefdf8`):**
  - **Capture & Preview Performance:** Added `DxgiDuplicator` (`IDXGIOutputDuplication` + reusable staging texture + `DXGI_ERROR_WAIT_TIMEOUT` zero-polling idle) with BGRA GDI fallback, area-averaged box-filter downscaling (`scale_pitched_bgra_box`), `preview_only` standby mode (`PixelOrder.Bgra8` `768×432` direct D3D12 upload via `ui.Window.upload_external`), and live Windows `BcTelemetry` (`GetDiskFreeSpaceExW` + `GetSystemTimes`).
  - **Studio UI & Controls:** Matched OBS-familiar Red & Black layout (`File | View | Profile` floating dropdowns, dynamic 16:9 preview + live zoom `%`, rounded `○ Standby` / `● REC` / `● LIVE` / `⏸ Paused` tally pill, 4 equal-height full-width bottom docks with 3px red selection bars, 24-step blood-red Audio Mixer sliders, 2-pane `680×460` floating Settings dialog over scrim, and **Facebook Live** service option).
  - **Real Recording & Screenshots:** Wired **Start/Stop Recording** + **Pause/Resume** to live Media Foundation H.264/HEVC/AV1 + AAC sessions muxed via `bc_proto.OutputRouter` to `recordings/bloodcam-<ts>.mp4`, **File → Take Screenshot** to real PNG output, and **File → Show Recordings** to Explorer.
  - **Verification (`fcefdf8`):** `cargo test` **5/5**, `blood test` **34/34**, `blood build bloodcam.main --release --lto=thin -o dist/bloodcam.exe` (**2.58 MB**, `2,705,408 bytes`), live `PrintWindow` inspection + launch benchmark (`OPEN_MS=1151`, `RAM=138.4 MB`).

- [x] **Phase 5.5 — Real-Time WASAPI Audio Engine (`native/src/{audio,capture,lib}.rs`, `pkg/bc_ffi/native.blood`, `src/ui/{state,docks,dialogs,app}.blood`):**
  - Replaced synthetic audio with a 4-thread real-time WASAPI `AudioEngine` running in **both Standby and Recording**: live Desktop Loopback (`Direction::Render`, automatic Windows default-device following), Per-App Process Loopback (`AudioClient::new_application_loopback_client(pid, include_tree)` include/exclude modes), live Microphone Capture (`Direction::Capture`), 10 ms stereo DSP mixer (`nnnoiseless` RNNoise, Noise Gate, Compressor, gain, mute, sidechain ducking), and on-demand WASAPI Monitor Render output (`Off` / `Monitor Only` / `Mon + Out`).
  - Added `BcAudioChannelConfig`, dual-channel `BcAudioMeters` (`sys_*` + `mic_*`), `bc_session_set_audio_channel`, `bc_audio_device_count`/`name`, and `bc_source_window_pid`, with multi-track AAC routing (Track 1 = Mix, Track 2 = Desktop, Track 3 = Mic, Track 4 = Mix backup).
  - Wired live independent Desktop + Mic meters in Standby and Recording, live slider/mute/RNNoise/gate/compressor/ducking/monitor syncing in `src/ui/app.blood`, live gate/GR readout in Audio Filters, and WASAPI device + per-app loopback target controls in Settings → Audio.
  - **Verification:** `cargo test` **6/6** (0 warnings), `blood test` **34/34**, 2-track `--selftest` MP4 (`360,177 bytes`, 37 video frames, 114 audio frames, 3 tracks), and live release build (`--release --lto=thin`).

- [x] **Phase 5.6 — Live RTMP/RTMPS Publisher & Stream Key Input (`native/src/rtmp.rs`, `native/src/lib.rs`, `pkg/bc_ffi/native.blood`, `src/ui/{state,dialogs,app}.blood`):**
  - Added non-blocking background `rtmp.rs` publisher supporting `rtmp://` (TCP) and `rtmps://` (Schannel TLS — Twitch, YouTube, Facebook Live, Kick, TikTok LIVE, Custom RTMP): C0/C1/C2 handshake, SetChunkSize 4096, AMF0 `connect`/`releaseStream`/`FCPublish`/`createStream`/`publish`, `@setDataFrame`/`onMetaData`, FLV H.264/HEVC/AV1 + AAC sequence headers & media packets, congestion frame dropping, and live `BcRtmpStatus` (state, kbps, dropped frames, bytes sent).
  - Added editable `v.field` inputs for **Ingest Server URL** and **Stream Key** (with Show/Hide masking) in **Settings → Stream**, and wired **Start/Stop Streaming** to a shared encode session so streaming works independently or simultaneously with local MP4 recording.
- [x] **Phase 5.7 (Part 1) — DXGI + D3D11 GPU Compositor for Recording (`native/src/{capture,compositor,lib}.rs`):**
  - Added `D3D11GpuCompositor` (`ID3D11VideoDevice` / `ID3D11VideoProcessor`) performing single-pass GPU crop, scale, alpha-blended multi-layer overlays (`GpuOverlayLayer`), hardware BGRA→NV12 conversion, and GPU preview downscaling (`768×432` BGRA8) directly from `DxgiDuplicator::acquire_gpu_copy` textures (with static-frame GPU reuse and automatic GDI fallback).
  - **Verification:** `cargo test` **7/7**, `blood test` **34/34**, `blood build bloodcam.main --release --lto=thin -o dist/bloodcam.exe`, live `--selftest` with GPU compositor + preview + screenshot (`234,386 bytes`, 20 video frames, 31 audio frames, 7 previews, `1280x720` PNG).

- [x] **Phase 5.8 — Pure Blood + C23 Single-Toolchain Migration (`pkg/bc_ffi/c/*.c`, `pkg/bc_ffi/package.blood`):**
  - Replaced the Rust `native/` crate completely with 6 native C23 `c_sources` (`bc_os.c`, `bc_capture.c`, `bc_audio.c`, `bc_mf.c`, `bc_rtmp.c`, `bc_session.c`) compiled directly by `blood build` via Clang 23.1.7 (`-std=c23`, zero Cargo/Rust dependency, matching Blood `pkg/ui`'s own Windows architecture).
  - Preserved full parity: DXGI Desktop Duplication + `ID3D11VideoProcessor` GPU crop/scale/NV12 + GPU preview, Media Foundation H.264/HEVC/AV1 + multi-track AAC encoders, 4-thread WASAPI Desktop/Per-App Process Loopback/Mic/Monitor + stereo DSP mixer, Windows Schannel SSPI TLS (`rtmps://`) + Winsock2 RTMP publisher, DPAPI, and live Disk/CPU telemetry.
  - Fixed MP4 `moov` `avcC` rebuild (`muxer_set_video_config`) and Blood `[u8]` `(ptr, size_t)` C-ABI alignment.
  - **Verification:** `blood test` **34/34**, `blood build bloodcam.main --release --lto=thin -o dist/bloodcam.exe` (**2.30 MB**, down from 3.61 MB), live 2-track `--selftest` (`308,780 bytes`, `video_frames=31`, `audio_frames=96`, `tracks=3`, `previews=20`, `AVCC_SIZE=50`, `1280×720` PNG), and live GUI launch verified.

### Remaining Parity Backlog & Upcoming Phases
- [ ] **Phase 5.7 (Part 2) — Interactive Preview & Remaining Dialogs:** Wire 8-handle preview drag/resize/Alt-crop, Source Properties dialog, and live Replay Buffer save wiring.
- [ ] **Phase 6:** Companion phone sources, isolated headless Edge browser source, Font Browser, FFmpeg 1440p/4K upscaler, updater, and WiX v6 per-user MSI packaging.
