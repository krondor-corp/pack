# Secrets & environments (1Password)

How dev secrets reach the app. Everything is wired through
[`confit`](https://confit.krondor.org) (`confit.toml`); **no secrets live in
the repo**, and the one `.env.dev` file on disk is generated, git-ignored, and
re-materialized on every `make dev`.

## Where secrets live

App secrets (`VOYAGE_API_KEY`; in production also
`GOOGLE_O_AUTH_CLIENT_ID/SECRET` — local dev signs in with the dev login and
needs no OAuth client) live in a
**1Password Environment** per stage (`pack-development`, `pack-production`)
and are referenced as `openv://NAME`. The `openv://` source runs
`op environment read <id>` **once**, gets the whole Environment as dotenv,
caches it, and serves every key from that single call.

This repo only reads the development Environment. Production secrets and the
cloud credentials (Docker Hub, Cloudflare, DigitalOcean, Terraform Cloud)
are resolved by krondor's infrastructure repo.

## The load-bearing rules

(Same rules muze learned; abbreviated — see muze `docs/dx/secrets.md` for the
war stories.)

- **Variable names in the Environment match the env-var names 1:1** — that's
  the whole mapping.
- **The stage → Environment mapping happens in the load command's shell**
  (`[sources.openv]` in `confit.toml`): plain `{vars.stage}` interpolation +
  `$(confit resolve …)`. Nested `{a.{b}}` paths and derived vars do NOT work
  in source loads.
- **A new app secret is two edits**: add the variable in the 1Password
  Environment *and* an `openv://NAME` line under `[env.dev]` (and, if deploys
  need it, the same in the infrastructure repo's deploy config).
  Rotating is zero edits.

## How dev actually runs

`make dev` **materializes** the profile once — `confit export env.dev -o
.env.dev` (also available standalone as `make env`) — then cargo-watch runs
with that file sourced. 1Password's biometric prompt fires once per
`make dev`, not per rebuild. Delete `.env.dev` or re-run `make env` to
refresh; the file is git-ignored and mode 0600.

Headless shells (coding agents, CI) can't approve the biometric prompt — run
`make env` from a terminal where the 1Password desktop app can prompt, then
agents can use the pre-exported `.env.dev`.

## First-time setup (per stage)

Needs 1Password CLI ≥ `2.33` (`op environment` is beta).

1. In the 1Password app: Developer → View Environments → **New environment** →
   `pack-<stage>`.
2. Add the variables (names = env-var names): `VOYAGE_API_KEY`, and for a
   stage that signs in with Google, `GOOGLE_O_AUTH_CLIENT_ID` and
   `GOOGLE_O_AUTH_CLIENT_SECRET`.
3. Manage environment → **Copy environment ID** → paste into
   `[op.environments]` in `confit.toml` (replacing the `REVIEW_…`
   placeholder for that stage).
4. Verify: `confit resolve env.dev.VOYAGE_API_KEY --reveal`, then
   `make dev`.

## Deploys

Deploy-time secrets are resolved by the infrastructure repo, against the production
Environment. Nothing in this repo reads it.
