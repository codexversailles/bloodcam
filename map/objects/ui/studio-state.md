---
type: object
cluster: ui
universe: live
status: verified
entity: src/ui/state.blood
verified_at: bbe19f2
---

# StudioState & StudioMsg

Unidirectional UI state (`StudioState`), action enum (`StudioMsg`), modal enum (`StudioModal`), and pure reducer (`studio_reduce`) for the **vein** studio window.

## Why this shape

Separating pure state reduction from side effects (`app.blood`) lets headless `ui.FakeShell` tests verify recording/streaming/confirm-stream/mixer/TikTok transitions and all 12 languages + 11 modals in milliseconds.

## Shape

- `StudioModal`: `None`, `Settings(SettingsTab)`, `AudioFilters(u32)`, `Stats`, `Profiles`, `TikTok`, `ConfirmStream`, `AddSource`, `SourceProperties(u64)`.
- Dirty flags & pending commands: `settings_dirty`, `audio_dirty`, `scene_dirty`, `pending_sources_refresh`, `pending_pick_image`, `pending_rec_toggle`, `pending_pause_toggle`, `pending_stream_toggle`, `pending_replay_toggle`, `pending_replay_save`, `pending_screenshot`, `pending_loopback_refresh`.
- Interactive preview drag state: `drag_active`, `drag_crop_mode`, `drag_handle` (`56.0` canvas-px handle hit radius), `drag_start_rect`, `drag_start_crop`, `snap_guide_x`, `snap_guide_y`. `AddSource` auto-opens `StudioModal.SourceProperties(selected_source)`.
- Stereo L/R peak-hold fields: `sys_peak_hold_{l,r}_db`, `mic_peak_hold_{l,r}_db`.

Citations: `src/ui/state.blood:21`, `src/ui/state.blood:40`, `src/ui/state.blood:97`, `src/ui/state.blood:353`

## Connected to

- **owns:** `Config`, `ProfileStore`, `Scene` list, meters, telemetry
- **owned-by:** `run_studio_ui` (`src/ui/app.blood`)
- **joins:** `src/ui/docks.blood`, `src/ui/dialogs.blood`, `src/ui/ui_tests.blood`
- **looks-like-but-is-not:** `BcSession` (native runtime engine)

## If you change this

- **Hits:** `src/ui/app.blood`, `src/ui/docks.blood`, `src/ui/dialogs.blood`, `src/ui/ui_tests.blood`.
- **Does not hit:** `pkg/bc_ffi/c/*.c`.

## Surfaces

| Surface | Role |
|---|---|
| `src/ui/app.blood` | executes pending side effects on every 16 ms tick |
| `src/ui/ui_tests.blood` | tests reducer invariants headlessly |

## See

- Source: `src/ui/state.blood`
