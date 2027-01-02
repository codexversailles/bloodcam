---
type: object
cluster: ui
universe: live
status: verified
entity: src/ui/dialogs.blood
verified_at: bbe19f2
---

# Studio Modals & Theme

Floating modal dialogs (`Settings` 6 tabs at `720×490`, `AudioFilters`, `Stats`, `Profiles`, `TikTok`, `ConfirmStream`) in `src/ui/dialogs.blood` styled by pure red-and-black tokens in `src/ui/theme.blood`.

## Why this shape

Centralizing all color/spacing/border/radius styles in `theme.blood` keeps pure red-and-black visual consistency across every bar, dock, slider, meter, and dialog.

## Shape

- `draw_settings_modal`, `draw_filters_modal`, `draw_stats_modal` (4-section readable dashboard: System CPU/GPU/RAM/Disk, Video & Capture, Recording, Stream), `draw_profiles_modal`, `draw_tiktok_modal`, `draw_confirm_stream_modal`, `draw_add_source_modal`, `draw_source_properties_modal`, `draw_active_modal`.
- Note: `draw_tiktok_modal` sign-in is currently a `ghost` UI placeholder (`@vein_studio`).

Citations: `src/ui/dialogs.blood:40`, `src/ui/dialogs.blood:412`, `src/ui/dialogs.blood:452`, `src/ui/theme.blood:3`

## Connected to

- **owns:** modal UI declarations & visual tokens
- **owned-by:** `draw_studio` (`src/ui/app.blood`)
- **joins:** `src/ui/state.blood`
- **looks-like-but-is-not:** `src/ui/docks.blood`

## If you change this

- **Hits:** `src/ui/ui_tests.blood` (all 11 modals rendered headlessly), live GUI appearance.
- **Does not hit:** `pkg/bc_ffi/c/*.c`.

## Surfaces

| Surface | Role |
|---|---|
| `src/ui/app.blood` | overlays active modal over scrim when `s.modal != .None` |

## See

- Source: `src/ui/dialogs.blood`
