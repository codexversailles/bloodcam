---
type: object
cluster: core
universe: live
status: verified
entity: pkg/bc_core/profiles.blood
verified_at: bbe19f2
---

# ProfileStore

Named presets (`bc_core.ProfileStore`) storing `output` and `stream` snapshots, persisted atomically to `profiles.json` next to `settings.json`.

## Why this shape

Separating `ProfileStore` from `Config` lets users switch complete output/stream setups without overwriting window placement, audio levels, or language.

## Shape

- `Profile`: `name`, `output: OutputConfig`, `stream: StreamConfig`.
- `ProfileStore`: `profiles: Vec<Profile>`.
- Helpers: `capture_profile`, `apply_profile`, `upsert_profile`, `delete_profile`, `export_profile_json`, `import_profile_json`.

Citations: `pkg/bc_core/profiles.blood:3`, `pkg/bc_core/profiles.blood:10`

## Connected to

- **owns:** `Profile` entries
- **owned-by:** `StudioState` (`src/ui/state.blood`)
- **joins:** `config.blood` (`OutputConfig`, `StreamConfig`)
- **looks-like-but-is-not:** `Scene` (layout layers, not encoder/stream presets)

## If you change this

- **Hits:** `src/ui/app.blood` (`profiles_path_for`, load/save), `src/ui/dialogs.blood` (`draw_profiles_modal`), `%APPDATA%\vein\profiles.json`.
- **Does not hit:** `pkg/bc_ffi/c/*.c`.

## Surfaces

| Surface | Role |
|---|---|
| `src/ui/app.blood` | loads/saves `profiles.json` atomically |
| `src/ui/dialogs.blood` | displays & switches profiles |

## See

- Source: `pkg/bc_core/profiles.blood`
