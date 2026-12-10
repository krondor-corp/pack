# Developer experience (dx)

How to work *on* pack locally — the dev loop, the tooling, and the
step-by-step for common dev tasks, as opposed to how the product itself is
built (that's [product/](../product/index.md) and
[patterns/](../patterns/index.md)).

- **[getting-started.md](./getting-started.md)** — first pass end-to-end:
  install, seed, first document, first search, first agent.
- **[local.md](./local.md)** — the daily loop: commands, branch databases,
  migrations, running one test, troubleshooting.
- **[secrets.md](./secrets.md)** — how secrets reach the app: 1Password
  Environments (`openv://`) for per-stage app secrets, through confit.
- **[dev-ports.md](./dev-ports.md)** — how local dev ports are chosen (the
  per-project + per-worktree scheme) so many projects and worktrees coexist on
  one machine.
- **[seeding.md](./seeding.md)** — how `fixtures/seed/` and the seed binary
  populate a branch database.
- **[mcp.md](./mcp.md)** — pointing coding agents at production pack: one
  API key per profile, keys in the shell profile, a committed `.mcp.json`
  per repo (worktree-proof).

Not to be confused with:

- **[patterns/](../patterns/index.md)** — code/architecture patterns.
- **[product/](../product/index.md)** — what the product is and does.
- **[releases.md](./releases.md)** — the release train: conventional
  commits, the release PR, CLI binaries, the app image.
- Shipping and operating it lives in krondor's infrastructure repo.
- **`web/`** — end-user product help.
