# Dev port allocation

How pack picks local dev ports — the scheme survives the two things that break
naive port choices: **many projects on one machine** and **many git worktrees
of one project**. (Same scheme as muze; see muze's `docs/dx/dev-ports.md` for
the full rationale.)

The source of truth is [`bin/config`](../../bin/config); `confit.toml`
(`[worktree]`) and the bin scripts read the values from there.

## The scheme

- **Axis 1 — each project owns a 100-port band.** A base per project, a
  multiple of 100 in a high quiet range (below the ephemeral floor, ≤ ~48000).
  muze owns 42000; **pack owns 43000**. A port tells you what it is at a
  glance: `430xx` is pack.
- **Axis 2 — shared infra vs. per-worktree servers.** One Postgres per
  project on a **fixed** port; worktrees are isolated *inside* it by the
  branch-derived database name (`pack_<branch_slug>`). HTTP servers get a
  **per-worktree slot** (0 on `main`, else a stable 1..9 from the branch
  name via cksum) as the last digit, so two branches can serve at once.

## pack's ports (base 43000)

| Service | Port | Per-worktree? |
|---|---|---|
| Postgres (pgvector) | `43000` | no — shared, isolated by DB name |
| App (axum) | `4305x` | **yes** — `x` = slot |
| Web site (Jekyll, front page + /docs) | `4307x` | **yes** — `x` = slot |

On `main`, slot `0`: app on `43050`, site on `43070`. A feature branch hashing
to slot 7 serves the app on `43057` against the same `43000` Postgres but its
own `pack_<branch>` database.

## Gotcha worth knowing

`bin/config` is sourced by bash (the bin scripts) **and** by confit's `$(…)`
values via `sh`. Slot derivation uses `printf`, not `echo -n` — under `sh`,
`echo -n` prints the literal `-n` and the two paths hash different strings,
silently disagreeing on the slot.

## Adding a service

Give it the next free lane in the band and add it to `bin/config`:

- shared infra → `PORT_BASE + n` (fixed)
- a new HTTP server → `PORT_BASE + <lane> + PORT_SLOT` (per-worktree)

Then expose it in `confit.toml` (`[worktree]` + wherever it's consumed).
