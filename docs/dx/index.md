# Developer experience (dx)

How to work *on* pack locally — the dev loop and the tooling.

- **[secrets.md](./secrets.md)** — how secrets reach the app: 1Password
  Environments (`openv://`) for per-stage app secrets, the vault (`op://`) for
  cloud/infra, all through confit.
- **[dev-ports.md](./dev-ports.md)** — how local dev ports are chosen (the
  per-project + per-worktree scheme) so many projects and worktrees coexist on
  one machine.

Related: [development/LOCAL.md](../development/LOCAL.md) for the day-to-day
commands, `docs/deployment/` for the deploy side.
