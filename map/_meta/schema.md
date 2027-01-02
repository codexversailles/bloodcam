# Schema

Closed node types for `map/`:

## `object`

Frontmatter:
- `type: object`
- `cluster: core | engine | proto | ui`
- `universe: live | leftover | ghost`
- `status: stub | verified | stale`
- `entity: <relative path to owning file>`
- `verified_at: <commit>` (required when `status: verified`)

Required headings: one-sentence summary, `Why this shape`, `Shape`, `Connected to`, `If you change this` (`Hits` / `Does not hit`), `Surfaces`, `See`.

## `process`

Frontmatter:
- `type: process`
- `status: stub | verified | stale`
- `consumes: [object links]`
- `produces: [object links]`

Required headings: one-sentence summary, `Input -> Movement -> Output`, `Why this shape`, `Steps`, `If you change this`, `Surfaces`, `See`.
