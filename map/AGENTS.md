# vein — System Map

Walkable record library of nouns (`objects/`), verbs (`processes/`), and change-impact index (`effects/`) for the **vein** repo (`bbe19f2`). Source code stays the source of truth; this map only cites it.

## Name collisions

| Product word | Repo / code name | Note |
|---|---|---|
| `vein` | folder `scratch/bloodcam/` | Historical workspace directory name |
| `vein` internals | `bc_core`, `bc_proto`, `bc_ffi`, `bc_*` | Historical package and C-ABI prefix |
| live RTMP streaming | `pkg/bc_ffi/c/bc_rtmp.c` | Live transport (`pkg/bc_proto/rtmp.blood` is `ghost`) |
| `Settings` | `%APPDATA%\vein\settings.json` | Portable `settings.json` next to `vein.exe` overrides |

## Where things live

| Path | What it holds |
|---|---|
| [CONTEXT.md](CONTEXT.md) | Universes (`live`, `leftover`, `ghost`) and how to walk |
| [_meta/schema.md](_meta/schema.md) | Closed node types and frontmatter rules |
| [objects/CONTEXT.md](objects/CONTEXT.md) | Noun clusters (`core`, `engine`, `proto`, `ui`) |
| [processes/](processes/) | Real runtime movements |
| [effects/CONTEXT.md](effects/CONTEXT.md) | Change-impact index |
| `_templates/` | Blank starters (`object.md`, `process.md`) |
| `_tools/` | Index & link check scripts |
