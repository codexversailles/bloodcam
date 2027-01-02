# Map Context

## Universes

| Universe | Meaning |
|---|---|
| `live` | In force. Implement and cite against these. |
| `leftover` | Still on disk, not the main path. Touch only if that path is in scope. |
| `ghost` | Written or tested in isolation, not wired into the running studio. Do not assume it runs live. |

## How to walk

1. Start at root [AGENTS.md](../AGENTS.md) or [map/AGENTS.md](AGENTS.md).
2. For "what breaks if I touch X?", open [effects/CONTEXT.md](effects/CONTEXT.md).
3. Open only the specific object or process card you need — do not read the whole `objects/` folder.
4. Follow `See:` straight to source files; if a card disagrees with source, source wins.

## Outside consumers

- `%APPDATA%\vein\settings.json` and `%APPDATA%\vein\profiles.json` (read/written by `dist/vein.exe`)
- Portable `settings.json` and `profiles.json` next to `dist/vein.exe`
- `recordings/*.mp4` and `recordings/replay-*.mp4`
- Toolchain: `C:\Users\eijoj\.blood\0.0.29\` and `C:\Users\eijoj\.llvm\LLVM\bin\`
