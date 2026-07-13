# Secrets & environments (1Password)

How dev secrets reach the app. Everything is wired through
[`confit`](https://confit.krondor.org) (`confit.toml`); **no secrets live in
the repo**, and the one `.env.dev` file on disk is generated, git-ignored, and
re-materialized on every `make dev`.

## Two homes, split by whether a secret varies per stage

| Kind | Example | Home | confit reference |
|------|---------|------|------------------|
| **App secrets** (per-stage) | `VOYAGE_API_KEY`, `GOOGLE_O_AUTH_CLIENT_ID/SECRET` | a **1Password Environment** per stage (`pack-development`, `pack-production`) | `openv://NAME` |
| **Cloud / infra** (stage-invariant) | Docker Hub, Cloudflare, DigitalOcean, Terraform Cloud tokens | the **1Password vault** `cloud-providers` | `op://vault/item/field` |

Two different 1Password features, two different confit mechanisms:

- **`op://` provider** — one `op read` per key. Right for individual vault items.
- **`openv://` source** — runs `op environment read <id>` **once**, gets the
  whole Environment as dotenv, caches it, and serves every `openv://` key from
  that single call. Right for the app's env-var set.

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
  need it, `[credentials.app]` + the service's Kamal `env.secret` list).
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
2. Add the variables (names = env-var names): `VOYAGE_API_KEY`,
   `GOOGLE_O_AUTH_CLIENT_ID`, `GOOGLE_O_AUTH_CLIENT_SECRET`.
3. Manage environment → **Copy environment ID** → paste into
   `[op.environments]` in `confit.toml` (replacing the `REVIEW_…`
   placeholder for that stage).
4. Verify: `confit resolve env.dev.GOOGLE_O_AUTH_CLIENT_ID --reveal`, then
   `make dev`.

## Deploys

`.kamal/secrets` resolves `credentials.app.*` (which point at `openv://`) with
`--set stage=production` — so deploys read the **production** Environment, on
the machine running kamal, at deploy time. That machine can be headless: a
1Password **service account** (`OP_SERVICE_ACCOUNT_TOKEN`) can read
Environments too, provided the CLI is a beta that ships `op environment`
(≥ 2.35.0-beta.01 — CI pins one; see `.github/workflows/deploy.yml`).
