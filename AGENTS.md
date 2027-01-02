# vein

Lightweight native Windows screen recorder and livestream studio built with **Blood `0.0.29`** and **C23**.

## Where things live

| Folder / File | Purpose |
|---|---|
| `src/main.blood` | CLI entrypoint (`--version`, `--selftest`, GUI studio launch) |
| `src/ui/` | Native Blood `pkg/ui` studio interface (pure red & black, D3D12) |
| `pkg/bc_core/` | Zero-capability (`caps: []`) domain logic (config, profiles, scenes, i18n) |
| `pkg/bc_proto/` | MP4 muxer, replay buffer, output router, overlays, protocol state machines |
| `pkg/bc_ffi/` | C-ABI bindings (`native.blood`) and C23 engine (`c/*.c`) |
| `map/` | [System map](map/AGENTS.md) — nouns, verbs, universes, and change-impact index |

## Route by task

| Task | Go to |
|---|---|
| Understand what a module is or what a change hits | [map/AGENTS.md](map/AGENTS.md) |
| Check change impact before editing | [map/effects/CONTEXT.md](map/effects/CONTEXT.md) |
| Build / test commands | `blood check` · `blood test` · `blood build vein.main --release --lto=thin -o dist/vein.exe` |

## Rules

- `dist/vein.exe` uses PE GUI subsystem `2` (patch bytes after `blood build` so no terminal opens).
- Blood `extern service` slices (`[T]`) automatically pass `(ptr, size_t)` to C — never duplicate length args.
- Do not write comments in `.blood`, `.c`, or `.h` files.
- After every addition or change to the project, update `map/` (relevant object/process/effect cards and `_index.md`) alongside `HANDOFF.md`.
