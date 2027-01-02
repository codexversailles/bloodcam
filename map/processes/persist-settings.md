---
type: process
status: verified
consumes:
  - ../objects/core/config.md
  - ../objects/core/profiles.md
  - ../objects/engine/os.md
produces:
  - ../objects/core/config.md
  - ../objects/core/profiles.md
---

# persist-settings

Loads and atomically saves `settings.json` (with DPAPI hex-encrypted stream key) and sibling `profiles.json` from either portable exe directory or `%APPDATA%\vein\`.

## Input → Movement → Output

Input is `StudioState` (`config`, `stream_key`, `profiles`, window rect) or an existing JSON file on disk. On startup, `load_persisted_settings` prefers a portable `settings.json` next to `vein.exe` before `%APPDATA%\vein\settings.json`, unprotects `key_dpapi_b64` via Windows DPAPI, and loads sibling `profiles.json`; on save, `save_persisted_settings` DPAPI-protects the stream key and writes both files atomically. Output is persisted `settings.json` and `profiles.json` safe against partial writes.

## Why this shape

Encrypting the stream key with Windows DPAPI (`CRYPTPROTECT_UI_FORBIDDEN`) avoids storing plaintext secrets on disk while keeping the file self-contained JSON. Atomic write (`bc_os_write_atomic`) prevents a crash mid-save from corrupting user settings or profiles.

## Steps

1. Portable override resolves `settings.json` next to `bc_os_exe_dir` (`pkg/bc_ffi/c/bc_os.c:141`, checked at `src/ui/app.blood:302`), falling back to `bc_os_appdata_dir` (`pkg/bc_ffi/c/bc_os.c:153`).
2. Sibling `profiles.json` path is derived next to `settings.json` (`src/ui/app.blood:285`-`289`).
3. `load_persisted_settings` (`src/ui/app.blood:292`, called at `439`) hex-decodes `key_dpapi_b64` (`src/ui/app.blood:333`-`334`) and calls `dpapi_unprotect` (`src/ui/app.blood:340` → `CryptUnprotectData` at `pkg/bc_ffi/c/bc_os.c:73`).
4. `save_persisted_settings` (`src/ui/app.blood:354`, called at `466` and `529`) calls `dpapi_protect` (`src/ui/app.blood:364` → `CryptProtectData` at `pkg/bc_ffi/c/bc_os.c:56`), hex-encodes into `key_dpapi_b64` (`src/ui/app.blood:366`), and writes via `bc_os_write_atomic` (`pkg/bc_ffi/c/bc_os.c:188`).

## If you change this

- **Hits:** [config.md](../objects/core/config.md), [profiles.md](../objects/core/profiles.md), [os.md](../objects/engine/os.md), [studio-state.md](../objects/ui/studio-state.md)
- **Does not hit:** [capture.md](../objects/engine/capture.md), [audio.md](../objects/engine/audio.md), [rtmp.md](../objects/engine/rtmp.md)

## Surfaces

| Surface | Role |
|---|---|
| `src/ui/app.blood` | Loads on startup; saves on dirty tick and exit |
| `pkg/bc_ffi/c/bc_os.c` | Exe/AppData path resolution, DPAPI, atomic file write |
| `%APPDATA%\vein\{settings,profiles}.json` | Default persisted user config and profiles |

## See

- Objects: [config.md](../objects/core/config.md), [profiles.md](../objects/core/profiles.md), [os.md](../objects/engine/os.md)
- Source: `src/ui/app.blood`, `pkg/bc_ffi/c/bc_os.c`
