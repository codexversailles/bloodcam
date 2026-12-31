# BloodShot — Project Specification & Architecture Plan

## 1. Purpose & Scope

**BloodShot** is a lightweight, native Windows screen recorder and livestream studio written in **[Blood v0.0.29](https://github.com/anomalyco/blood)** paired with a narrow **Rust C-ABI hardware engine (`bs_native`)** for Windows COM, WinRT, Direct3D 11, Media Foundation, WASAPI, real-time audio DSP, and OS security primitives.

### Product Targets
- **Single portable Windows x86-64 executable (`bloodshot.exe`):** No administrator rights required, no bundled browser engine, portable `settings.json` support alongside `%APPDATA%\bloodshot`.
- **Low-overhead GPU-resident pipeline:** Captured desktop and window textures stay on the GPU across Direct3D 11 scene composition, HLSL motion blur, color conversion, and hardware encoding (NVENC, Intel Quick Sync, AMD AMF).
- **Familiar studio layout & matte-charcoal identity:** Clean broadcast control-room UI designed for compact side-by-side use (`900×620` minimum window), dark matte-charcoal palette, clear LIVE/REC status at a glance, and 12 interface languages.
- **Full creator workflow:** Multi-scene compositor, 8-handle interactive preview canvas, H.264/HEVC/AV1 recording, crash-cut MP4 repair, replay buffer, RTMP/RTMPS multistreaming with stream delay, TikTok LIVE integration, phone camera companion, headless Microsoft Edge browser sources, on-demand Font Browser, per-channel DSP + RNNoise, 4-track audio, global hotkeys + push-to-talk, system tray, DPAPI stream-key encryption, and post-record FFmpeg 1440p/4K upscale.

---

## 2. Architecture & Language Boundary

Blood owns deterministic domain logic, scene geometry, configuration, container muxing/repair, streaming wire protocols, structured concurrency, studio UI (`pkg/ui`), and application orchestration. Rust (`bs_native`, compiled to a static library `bs_native.lib` and linked via `pkg/bs_ffi`) owns Windows COM/WinRT vtables, GPU textures/shaders, hardware MFT codecs, lock-free real-time WASAPI/RNNoise audio threads, and audited Windows OS cryptography (DPAPI + Schannel TLS).

```mermaid
flowchart TD
    subgraph Blood["Blood Workspace (toolchain 0.0.29)"]
        APP["bloodshot (root binary)\nStudio UI (pkg/ui) + --selftest CLI + Task Orchestrator"]
        CORE["pkg/bs_core (caps: [])\nConfig, Profiles, Scene Graph, Transforms, QR, 12-Lang i18n"]
        PROTO["pkg/bs_proto (caps: Fs, Net, Clock, Random)\nMP4 Mux/Repair, Replay Ring, RTMP/Ingest, TikTok, Fonts, Upscale"]
        FFI["pkg/bs_ffi (extern service BsNative)\n@repr(C) ABI Types & Safe Opaque Handles"]
    end

    subgraph Rust["Rust Static Engine (native/ -> bs_native.lib)"]
        CAP["Capture\nWindows.Graphics.Capture, DXGI Duplication, MF Webcam, Edge CDP"]
        COMP["D3D11 Compositor\nMulti-Scene Render, HLSL Motion Blur, NV12/P010, Preview Downsample"]
        ENC["Media Foundation\nNVENC / QSV / AMF / SW Encoders (H.264, HEVC, AV1, AAC) + Phone Decode"]
        AUD["Real-Time Audio\nWASAPI System & Process Loopback, Mic, Monitor, DSP + nnnoiseless"]
        OS["Windows OS & Security\nSchannel TLS, DPAPI, Global Hotkeys, Tray Icon, File Dialogs, Mutex"]
    end

    APP --> CORE
    APP --> PROTO
    APP --> FFI
    PROTO --> CORE
    FFI == "Static C ABI (bs_*)" ==> CAP
    FFI == "Static C ABI (bs_*)" ==> COMP
    FFI == "Static C ABI (bs_*)" ==> ENC
    FFI == "Static C ABI (bs_*)" ==> AUD
    FFI == "Static C ABI (bs_*)" ==> OS
    CAP -- "ID3D11Texture2D (GPU)" --> COMP
    COMP -- "NV12 / P010 GPU Sample" --> ENC
    ENC -- "Encoded NAL / AAC Packets (Ring Queue)" --> FFI
    AUD -- "PCM -> AAC / Meter Snapshots" --> ENC
```

### Workspace Layout

```text
bloodshot/
├── bloodshot.code-workspace      # Multi-root VS Code / Antigravity project file & build tasks
├── workspace.blood               # Blood 0.0.29 workspace manifest
├── package.blood                 # Root binary package (`bloodshot.main`) + Windows PE metadata
├── package.lock                  # Locked Blood package graph (`ui`, `ui.app`, etc.)
├── PROJECT.md                    # Master specification & phased plan (this file)
├── HANDOFF.md                    # Engineering bootstrap, module plan & Gate A/B decisions
├── src/
│   ├── main.blood                # Entrypoint, `--selftest` CLI mode, studio runtime host
│   ├── ui_smoke.blood            # Verified Windows D3D12 + DirectWrite `pkg/ui` smoke test
│   └── ui/                       # Studio UI views, docks, canvas hit-testing, dialogs
├── pkg/
│   ├── bs_core/                  # Pure zero-capability (`caps: []`) domain & math package
│   │   ├── package.blood
│   │   ├── config.blood          # Settings schema, portable detection, defaults
│   │   ├── profiles.blood        # Named profile CRUD, import/export
│   │   ├── scene.blood           # Scene graph, Composition, 8-handle resize/crop/snap math
│   │   ├── hotkeys.blood         # Dual-combo bindings & push-to-talk state model
│   │   ├── qr.blood              # QR code matrix encoder for phone pairing
│   │   └── i18n/                 # 12-language translation tables & fallback lookup
│   ├── bs_proto/                 # Containers, streaming protocols & background jobs
│   │   ├── package.blood
│   │   ├── mp4.blood             # Regular/fragmented MP4 muxer, 1-4 audio tracks, crash repair
│   │   ├── replay.blood          # Keyframe-aligned in-memory replay buffer muxer
│   │   ├── rtmp.blood            # RTMP/RTMPS client, AMF0, multistream fan-out, stream delay
│   │   ├── rtmp_ingest.blood     # Local RTMP ingest server
│   │   ├── tiktok.blood          # TikTok LIVE room setup & game/category search
│   │   ├── phone.blood           # Phone companion control protocol
│   │   ├── fonts.blood           # On-demand font catalog search & download
│   │   ├── upscale.blood         # Post-record FFmpeg 1440p/4K Lanczos + CAS job runner
│   │   └── update.blood          # Release check & pending MSI handoff on exit
│   └── bs_ffi/                   # Blood <-> Rust C-ABI declarations
│       ├── package.blood
│       └── native.blood          # `@repr(C)` structs/enums & `extern service BsNative`
└── native/                       # Rust `bs_native` staticlib crate
    ├── Cargo.toml
    └── src/
        ├── lib.rs                # Exported `extern "C" fn bs_*` surface & handle table
        ├── capture.rs            # WGC + DXGI Desktop Duplication + webcam + headless Edge
        ├── compositor.rs         # Direct3D 11 multi-scene compositor & HLSL shaders
        ├── mf.rs                 # Media Foundation H.264/HEVC/AV1/AAC MFTs & phone decode
        ├── audio.rs              # WASAPI loopback/process-loopback/mic/monitor + DSP + RNNoise
        └── os.rs                 # Schannel TLS, DPAPI, tray, global hotkeys, dialogs, single-instance
```

---

## 3. C-ABI Contract Principles (`bs_ffi` ↔ `bs_native`)

1. **Opaque `u64` handles, never raw COM pointers:** Rust owns all COM interfaces (`ID3D11Device`, `IDXGIOutputDuplication`, `IMFTransform`, `IAudioClient`) inside a generation-indexed slab and exposes non-zero `u64` handles wrapped in Blood `@repr(transparent) struct Handle { priv raw: u64 }`.
2. **Pull/drain queues instead of cross-thread C callbacks:** Real-time WASAPI audio threads, WGC frame callbacks, and Media Foundation async MFT threads never invoke Blood functions directly. Instead, `bs_native` pushes encoded video/audio packets, peak/RMS meter snapshots, preview frames, and hotkey/tray events into bounded lock-free ring queues; Blood drains them from `std.tasks` workers and the UI tick.
3. **Flat `@repr(C)` value types & explicit buffer pinning:** Cross-ABI structs use fixed-width primitives (`u8`, `u16`, `u32`, `u64`, `i32`, `f32`, `bool` normalized to `0`/`1`). Slice views (`[u8]` / `mut [u8]`) are borrowed only for the duration of the synchronous `extern service` call; any retained buffer is copied on entry or pinned via `defer keep(buf)`.
4. **OS-audited TLS & secret storage via `bs_native`:** Because Blood's native TLS/crypto packages are marked pre-alpha/unaudited (or require bundling AWS-LC), `bs_native` exposes thin `bs_tls_*` stream operations over Windows **Schannel** and `bs_dpapi_protect` / `bs_dpapi_unprotect` over Windows **DPAPI**, keeping `bloodshot.exe` small while giving RTMPS, TikTok HTTPS, and saved stream keys OS-level cryptography.

### Core C-ABI Function Groups

| Prefix | Responsibility |
|---|---|
| `bs_abi_*`, `bs_query_*`, `bs_probe_*` | ABI handshake, GPU adapter enumeration, hardware encoder capability discovery |
| `bs_source_*` | Enumerate monitors, windows, webcams, audio endpoints, and running processes (for per-app audio) |
| `bs_session_*` | Start/stop capture + D3D11 compositor + MFT encoder session, update `Composition` scene layout, snapshot PNG, poll preview frame / shared DXGI surface, pop encoded NAL/AAC packets |
| `bs_audio_*` | Start/stop WASAPI inputs & monitor output, configure per-channel DSP + RNNoise + 4-track routing mask, read peak/RMS meters |
| `bs_decode_*` | Hardware Media Foundation H.264/HEVC decoder for incoming phone camera streams |
| `bs_browser_*` | Spawn/manage isolated headless Microsoft Edge browser-source processes |
| `bs_tls_*`, `bs_dpapi_*` | Windows Schannel TLS client streams and DPAPI secret encryption/decryption |
| `bs_shell_*` | Single-instance activation, Win32 global hotkeys + push-to-talk polling, tray icon state (`Idle`/`Rec`/`Live`), native file/folder dialogs |

---

## 4. Design & UX Specification

### Color Tokens
- **Surfaces:** `void #1E1F22`, `base #26272C`, `surface #2C2D31`, `raised #33343A`, `overlay #3B3D45`, `selected #3B3E48`
- **Borders:** `hairline #43454E`, `hairline-strong #555863`
- **Text:** `text #F2F3F5`, `text-secondary #B5BAC1`, `text-faint #80848E`, `on-fill #FFFFFF`
- **Accents & Status:** `primary-fill #3175C5` (`hover #4289DB`, `pressed #2762A8`), `slate-blue #4782D6` (`bright #639AF0`, `wash #2E3A4D`), `tally-red #C93B46` (`hover #DA4A55`, `pressed #A82E38`, `bright #ED5E68`, `wash #47262B`), `caution-amber #E5B021` (`wash #463A1D`), `meter-green #43B581` (`dim #243D31`, `amber-dim #463A1D`, `red-dim #47262B`)
- **Geometry & Type:** Radii `0 / 2 / 4 / 6 / 9 px`; spacing `2 / 4 / 6 / 8 / 12 / 16 px`; proportional UI `10.5–16 px` with system CJK fallback; monospace telemetry `11.5 px`.

### Layout & Interactions
- **Minimum window size:** `900×620` (default `1180×800`), persistent position/maximize state.
- **Canonical dock order:** Menu Bar (top); Interactive Preview Canvas (center, 8 resize handles, drag-move, crop, transform/arrange, region pick); bottom docks left-to-right: **Scenes → Sources → Audio Mixer → Controls**; Status Bar (bottom telemetry: LIVE/REC elapsed, FPS, CPU/encoder, dropped frames).
- **Secondary windows/dialogs:** Settings (General, Stream, Output, Audio, Video, Hotkeys), Source Properties, Audio Filters (DSP per channel), Stats, Font Browser (searchable combo), Profiles, TikTok LIVE login & room setup, Phone & Phone Pro pairing.
- **Localization:** 12 languages (`en`, `es`, `de`, `fr`, `id`, `it`, `ja`, `pl`, `pt_br`, `ru`, `zh_hans`, `zh_hant`).

---

## 5. Architecture Decisions (Closed in Phase 0)

| Gate | Decision | Status |
|---|---|---|
| **Gate A: Windows `pkg/ui`** | Blood `pkg/ui` (`v0.0.29`) builds and runs natively on Windows (D3D12 + DirectWrite + DirectComposition + UIA, 1.48 MB smoke binary). Studio UI is built natively in Blood `pkg/ui` (`src/ui/`). | **Passed & Locked** |
| **Gate B: MSVC CRT Linkage** | Blood `v0.0.29` links the dynamic MSVC CRT (`/MD`, `VCRUNTIME140.dll`). `native/Cargo.toml` stays on default dynamic CRT so `bs_native.lib` links cleanly with zero CRT conflicts. | **Passed & Locked** |
| **Gate C: Pre-1.0 Blood Churn** | Compiler version pinned to `toolchain: "0.0.29"` in `workspace.blood` with locked `package.lock`. | **Mitigated** |

---

## 6. Phased Execution Plan & Verification Milestones

### Phase 0 — Toolchain Bootstrap & Decision Gates *(Complete)*
- Installed LLVM 23.1.7 (`clang.exe`, `lld-link.exe`) and Blood `v0.0.29`.
- Built `bs_native.lib` and verified end-to-end Blood ↔ Rust FFI link (`dist/bloodshot.exe`, 121.5 KB) and CRT linkage (Gate B).
- Verified Blood `pkg/ui` Windows D3D12 + DirectWrite window (`dist/ui_smoke.exe`, 1.48 MB) (Gate A).

### Phase 1 — `bs_core`: Config, Profiles, Scene Graph, QR & i18n
- Implement `config.blood`, `profiles.blood`, `scene.blood`, `hotkeys.blood`, `qr.blood`, and `i18n/` (12 languages) in `pkg/bs_core` (`caps: []`).
- Write deterministic unit tests and `std.Tape` property-based tests for canvas aspect scaling, 8-handle resize/crop clamping, and config round-tripping.
- **Exit Evidence:** `blood test bs_core` passes 100% offline with zero host capabilities.

### Phase 2 — `bs_proto` (Containers): MP4 Muxer, Multi-Track, Replay & Crash Repair
- Implement regular & fragmented ISO-BMFF MP4 muxing (H.264/HEVC/AV1 + 1–4 AAC audio tracks), replay ring muxing, and crash-cut MP4 repair in `pkg/bs_proto/{mp4,replay}.blood` over `std.sys.Fs`.
- Verify crash recovery under `std.sys.MemFs` with `std.Tape` randomized truncation property tests.
- **Exit Evidence:** `blood test bs_proto` muxes playable 1–4 track MP4s and repairs arbitrarily truncated fragmented MP4s without panicking or trapping.

### Phase 3 — `bs_native` Media Engine & `--selftest` Headless Recording Pipeline
- Implement `native/src/{capture,compositor,mf,audio,os}.rs` behind the `bs_*` C-ABI ring queues.
- Wire `src/main.blood` with a headless `--selftest` CLI harness (`seconds`, `out.mp4`, `pause`, `720`, `replay`, `preview=N`, `shot`, `region`, `webcam`, `tracks=1..4`, `window=TEXT`, `codec=h264|hevc|av1`).
- **Exit Evidence:** `bloodshot.exe --selftest 3 test.mp4 pause replay preview shot tracks=2` produces valid `test.mp4` (~2s duration, 2 audio tracks), `test-replay.mp4`, and `test-shot.png`.

### Phase 4 — `bs_proto` (Streaming): RTMP/RTMPS, Multistream, Ingest & TikTok LIVE
- Implement `rtmp.blood` (AMF0, chunk streams, Enhanced-RTMP HEVC/AV1, stream delay queue, multi-target fan-out) using `std.tasks` + `bs_tls_*` (Windows Schannel).
- Implement `rtmp_ingest.blood` (local RTMP server) and `tiktok.blood` (Edge CDP `ws://` login + room/category setup).
- **Exit Evidence:** Deterministic mock-socket RTMP tests in `blood test`, plus live loopback streaming from `bs_proto.rtmp` into `bs_proto.rtmp_ingest`.

### Phase 5 — Studio Desktop UI & Windows Shell Integration
- Build the complete matte-charcoal studio UI in `pkg/ui`: Menu Bar, 8-handle interactive Preview Canvas, Scenes/Sources/Audio Mixer/Controls docks, Status Bar, and Settings/Properties/Filters/Stats/Profiles/TikTok dialogs.
- Integrate `bs_shell_*` (single-instance activation, global hotkeys + push-to-talk, system tray `REC`/`LIVE` badge, native file dialogs, DPAPI stream-key encryption).
- **Exit Evidence:** Full interactive studio session at `900×620` and `1180×800`, headless UI tests via `ui.FakeShell`, <1% idle CPU, zero dropped frames during 60 fps recording + streaming.

### Phase 6 — Companion Sources, Post-Processing & Release Packaging
- Implement `phone.blood` + hardware MF phone decode + QR pairing UI, headless Edge browser sources, on-demand Font Browser, background FFmpeg 1440p/4K Lanczos + CAS upscale, and release updater.
- Add WiX v6 per-user MSI packaging (`installer/bloodshot.wxs`, `build.ps1`, `check-runtime.ps1`).
- **Exit Evidence:** Standalone `bloodshot.exe` + per-user MSI passing automated installer tests.
