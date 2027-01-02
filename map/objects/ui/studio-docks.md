---
type: object
cluster: ui
universe: live
status: verified
entity: src/ui/docks.blood
verified_at: bbe19f2
---

# Studio Chrome & Docks

Top menu bar, 16:9 live preview stage, 4 equal-height bottom docks (`Scenes`, `Sources`, `Audio Mixer`, `Controls`), and status bar rendered in Blood `pkg/ui`.

## Why this shape

Pure red-and-black studio layout (`theme.blood`) with zero white/green/amber tokens and zero dot glyphs: uses Blood's native draggable **`ui.kit.slider`** and smooth 64-step stereo crimson peak-hold meters.

## Shape

- `draw_menu_bar` + floating `draw_menu_popup` (rendered in `studio_stack` overlay so opening File/View/Profile never shifts the preview), `draw_preview_stage` (shows `"No source"` when active scene has 0 items; `ui.View.on_drag` + `ui.canvas` with `ctx.clear_clip()` for unclipped outline + 8-handle gizmo extending past the black frame border, crop border highlight, and snap guides), `draw_meter_channel` (32 zero-gap rects per channel), `draw_mixer_strip`, `draw_scenes_dock`, `draw_sources_dock` (`"No source"` when empty, `＋` → `AddSource`, `⚙` → `SourceProperties`), `draw_mixer_dock`, `draw_controls_dock`, `draw_status_bar`.
- Requires `ui.tokens` dep in `package.blood` for `ui.tokens.Theme.Dark` passed to `ui.kit.slider`.

Citations: `src/ui/docks.blood:44`, `src/ui/docks.blood:193`, `src/ui/docks.blood:315`, `src/ui/docks.blood:500`

## Connected to

- **owns:** layout & view declarations only
- **owned-by:** `draw_studio` (`src/ui/app.blood`)
- **joins:** `src/ui/theme.blood`, `src/ui/state.blood`, `ui.kit.slider`
- **looks-like-but-is-not:** `src/ui/dialogs.blood` (floating modal overlays)

## If you change this

- **Hits:** `src/ui/ui_tests.blood` (headless layout check across 12 languages at `900×620`), live GUI visuals.
- **Does not hit:** `pkg/bc_ffi/c/*.c`.

## Surfaces

| Surface | Role |
|---|---|
| `src/ui/app.blood` | renders every frame at up to 60 Hz |

## See

- Source: `src/ui/docks.blood`
