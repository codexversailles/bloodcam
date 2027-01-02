---
type: object
cluster: core
universe: live
status: verified
entity: pkg/bc_core/config.blood
verified_at: bbe19f2
---

# Config

Application settings schema (`bc_core.Config`) serialized as JSON to `%APPDATA%\vein\settings.json` or portable `settings.json` next to `vein.exe`.

## Why this shape

Zero-capability (`caps: []`) schema allows unit-testing bitrate scaling, resolution clamping, and path resolution without disk I/O.

## Shape

- `Config`: `version`, `language`, `active_profile`, `active_scene`, `window: Option<WindowPlacement>`, `output: OutputConfig`, `stream: StreamConfig` (incl. `confirm_stream`), `system_audio`, `mic_audio`.
- `StreamTarget.key_dpapi_b64`: holds hex-encoded Windows DPAPI ciphertext (never plaintext stream key).
- `resolve_settings_path(exe_dir, portable_exists, appdata_dir)`.

Citations: `pkg/bc_core/config.blood:174`, `pkg/bc_core/config.blood:275`

## Connected to

- **owns:** `OutputConfig`, `StreamConfig`, `ChannelSettings`, `WindowPlacement`
- **owned-by:** `StudioState` (`src/ui/state.blood`)
- **joins:** `profiles.blood` (copies `output` and `stream` fields)
- **looks-like-but-is-not:** `BcSessionConfig` (flat C-ABI runtime struct, not persisted)

## If you change this

- **Hits:** `src/ui/app.blood` (`load_persisted_settings`, `save_persisted_settings`), `src/ui/dialogs.blood`, `pkg/bc_core/config_tests.blood`, existing user `%APPDATA%\vein\settings.json` decoding.
- **Does not hit:** `pkg/bc_ffi/c/*.c` (reads values passed via `BcSessionConfig` and `BcAudioChannelConfig`).

## Surfaces

| Surface | Role |
|---|---|
| `src/ui/app.blood` | loads on startup, writes atomically on dirty/exit |
| `%APPDATA%\vein\settings.json` | persisted user file (or portable beside exe) |

## See

- Source: `pkg/bc_core/config.blood`
