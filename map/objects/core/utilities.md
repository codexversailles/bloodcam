---
type: object
cluster: core
universe: ghost
status: verified
entity: pkg/bc_core/hotkeys.blood
verified_at: bbe19f2
---

# Hotkeys / QR / i18n

Pure domain modules in `pkg/bc_core/`: `hotkeys.blood` (dual-combo + PTT reducer, `ghost`), `qr.blood` (V1–4 QR matrix encoder, `ghost`), and `i18n.blood` (12-language lookup table, partially wired).

## Why this shape

Keeping lookup tables and algorithmic encoders in `caps: []` ensures fast, deterministic tests with zero OS dependencies.

## Shape

- `pkg/bc_core/hotkeys.blood`: action enum, chord validation, push-to-talk refcount (no Win32 `RegisterHotKey` yet).
- `pkg/bc_core/qr.blood`: GF(256) Reed-Solomon QR encoder (no Phone Pairing UI yet).
- `pkg/bc_core/i18n.blood`: 12 languages (`en`, `es`, `de`, `fr`, `id`, `it`, `ja`, `pl`, `pt-BR`, `ru`, `zh-Hans`, `zh-Hant`); partially used in `docks.blood` / `dialogs.blood`.

Citations: `pkg/bc_core/hotkeys.blood:1`, `pkg/bc_core/qr.blood:1`, `pkg/bc_core/i18n.blood:1`

## Connected to

- **owns:** `Language`, `UiKey`, `QrMatrix`, hotkey reducers
- **owned-by:** `StudioState.lang` (for i18n only)
- **joins:** `src/ui/docks.blood`, `src/ui/dialogs.blood`
- **looks-like-but-is-not:** Win32 `RegisterHotKey` backend (not yet implemented)

## If you change this

- **Hits:** `pkg/bc_core/{hotkeys,qr,i18n}_tests.blood`, `src/ui/ui_tests.blood` (12-language render test).
- **Does not hit:** `pkg/bc_ffi/c/*.c`.

## Surfaces

| Surface | Role |
|---|---|
| `src/ui/docks.blood`, `src/ui/dialogs.blood` | reads `bc_core.tr(...)` for translated keys |

## See

- Source: `pkg/bc_core/i18n.blood`
