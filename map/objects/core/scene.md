---
type: object
cluster: core
universe: live
status: verified
entity: pkg/bc_core/scene.blood
verified_at: m2
---

# Scene

Domain model for scenes, layers, transforms, crops, transitions, and 8-handle preview hit-testing (`bc_core.Scene`), now wired live into both the interactive preview gizmo and `bc_session_set_scene`.

## Why this shape

Pure math in `caps: []` allows property-testing crop/resize/snap invariants with `std.Tape` while driving live interactive preview drag, 8-handle resize, Alt-crop, magnetic snapping, and multi-layer scene sync to C23.

## Shape

- `Scene`, `SceneItem`, 9 `LayerKind` variants, `Transform`, `Crop`, `TransitionKind`.
- 8-handle hit-testing and magnetic edge snapping helpers.

Citations: `pkg/bc_core/scene.blood:1`

## Connected to

- **owns:** `SceneItem` list
- **owned-by:** `StudioState.scenes`
- **joins:** `src/ui/docks.blood` (Scenes & Sources docks)
- **looks-like-but-is-not:** `BcDxgiCap` (which captures a raw monitor today, not scene layers)

## If you change this

- **Hits:** `pkg/bc_core/scene_tests.blood`, `src/ui/state.blood`, `src/ui/docks.blood`.
- **Does not hit:** `pkg/bc_ffi/c/bc_capture.c` (not yet connected to scene layers).

## Surfaces

| Surface | Role |
|---|---|
| `src/ui/docks.blood` | displays/edits list state only |

## See

- Source: `pkg/bc_core/scene.blood`
