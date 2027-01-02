---
type: object
cluster: core
universe: ghost
status: verified
entity: pkg/bc_core/scene.blood
verified_at: bbe19f2
---

# Scene

Domain model for scenes, layers, transforms, crops, transitions, and 8-handle preview hit-testing (`bc_core.Scene`).

## Why this shape

Pure math in `caps: []` allows property-testing crop/resize/snap invariants with `std.Tape`. Currently **UI list state only**: the C23 engine captures one full display regardless of `Scene` items (planned wiring in Milestone 2 & 3).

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
