# Kamal deployment

Pack deploys as **two Kamal services on one server** — `app` (the axum binary) and `web` (the static Jekyll front page + docs, nginx) — one Kamal config each under `config/deploy/<service>.yml`, driven by `confit keys services`. Zero-downtime rolling restart, Let's Encrypt SSL via Kamal's proxy, Postgres co-located as a Kamal accessory, secrets resolved from `confit.toml` (1Password `op://` + terraform `tf://` references) via `.kamal/secrets` at deploy time.

## Quick reference

```bash
make deploy-setup   # first time only: `./bin/bootstrap` — server bootstrap + boot Postgres accessory
make deploy         # build, push, rolling restart
make deploy-logs    # follow production logs
./bin/kamal app rollback    # revert to previous release
./bin/kamal app app exec -i bash   # shell into the running container
```

All three `make` targets are thin wrappers over `./bin/kamal app <cmd>`. There is no stage argument — the stage comes from confit vars (`[vars] stage` in `confit.toml`, overridable with `confit --set stage=...`).

## What ships

- **Service name:** `<PROJECT_NAME>-rust` (so `pack` for this repo).
- **Image:** `<DOCKER_HUB_USERNAME>/pack`, built from the repo-root `Dockerfile` (multi-stage Rust 1.89 → `debian:bookworm-slim`, `EXPOSE 3000`, `CMD ["pack-app"]`).
- **Server:** single host, SSH via the key from terraform output `ssh_private_key` (`credentials.ssh.private_key` in `confit.toml`) — `bin/kamal` re-execs itself under `confit ssh --key credentials.ssh.private_key`, which loads the key into a temporary SSH agent.
- **Proxy:** Kamal-managed, Let's Encrypt SSL, healthcheck on `/_status/livez`.
- **Postgres accessory:** `pgvector/pgvector:pg17`, bound to `127.0.0.1:5432` on the host, reachable from the app container via the internal Docker DNS name `pack-rust-postgres:5432`.

## Config file

`config/deploy/app.yml` (and `web.yml`) — ERB-templated. Each templated value shells out to `confit resolve` inline (`project.name`, `credentials.cloud.docker_hub_username`, `credentials.server.ip`, `services.app.domain`, …), so you never edit them by hand — change `confit.toml` instead.

### Required 1Password secrets (vault `pack-production`)

`.kamal/secrets` resolves these through confit at deploy time; Kamal's `env.secret` picks them up from that file.

| Secret | Used by |
|---|---|
| `DOCKER_HUB_USERNAME` / `DOCKER_HUB_TOKEN` | Registry login. `DOCKER_HUB_USERNAME` is a cloud-vault secret; `DOCKER_HUB_TOKEN` is per-stage. |
| `GOOGLE_O_AUTH_CLIENT_ID` / `GOOGLE_O_AUTH_CLIENT_SECRET` | Google login. Redirect URI is `https://$HOST_NAME/auth/google/callback`. |
| `ANTHROPIC_API_KEY` | LLM completions (agent/MCP surfaces). |
| `VOYAGE_API_KEY` | Embeddings (voyage-context-3). |

### Non-secret runtime config

| Var | Value | Notes |
|---|---|---|
| `LISTEN_ADDRESS` | `0.0.0.0:3000` | Kamal proxy terminates TLS in front of this. |
| `HOST_NAME` | `https://pack.krondor.org` (prod) | Derived from `services.app.domain` in `confit.toml` (which interpolates `project.dns_root_zone`). |
| `LOG_LEVEL` | `info` | |
| `ANTHROPIC_MODEL` | `claude-sonnet-4-6` (default) | Override in `env.clear` if you want a different model. |
| `VOYAGE_EMBEDDING_MODEL` | `voyage-context-3` (default) | |

## First deploy

```bash
# 1. Prereqs: terraform-applied server, DNS pointed at the server IP, 1P vaults
#    populated (pack-production + cloud-providers).
confit validate    # sanity-check: every value in confit.toml resolves

# 2. Bootstrap the server (./bin/bootstrap). Installs Docker via Kamal.
#    Boots the Postgres accessory. Only run once per server.
make deploy-setup

# 3. First deploy — every service (`make deploy`), or one: make deploy SERVICE=app
make deploy
```

Pack's startup runs `sqlx::migrate!` against `DATABASE_URL` before serving traffic. The embeddings migration issues `CREATE EXTENSION IF NOT EXISTS vector;`, so pgvector must be present — the `pgvector/pgvector:pg17` accessory image satisfies that.

## Iterative deploy

```bash
make deploy                        # build + push + rolling restart
make deploy-logs                   # tail (Ctrl-C to stop)
./bin/kamal app rollback           # back out the last release
./bin/kamal app details            # container + health state
./bin/kamal app audit              # deployment history
```

## Accessory management

```bash
./bin/kamal app accessory boot postgres
./bin/kamal app accessory logs postgres
./bin/kamal app accessory exec postgres -- psql -U postgres db
./bin/kamal app accessory stop postgres
```

Data lives in the named Docker volume `data` on the server — `accessory stop` preserves it; `accessory remove` wipes it.

## Troubleshooting

**Pull fails with auth error.** `DOCKER_HUB_TOKEN` missing from the `pack-production` vault, or the cloud-vault's `DOCKER_HUB_USERNAME` doesn't match the image owner.

**Healthcheck fails.** `/_status/livez` must return 200. Check `./bin/kamal app app logs` — common culprits: `DATABASE_URL` unreachable (is the accessory booted?), or a failed migration (the process exits before serving).

**"Extension 'vector' is not available."** The accessory image is wrong — confirm `image: pgvector/pgvector:pg17` in `app.yml` and `accessory reboot postgres`.

**Cert issuance hangs.** Let's Encrypt needs the public DNS record for `$HOST_NAME` to resolve to `SERVER_IP` and ports 80/443 reachable. `dig pack.krondor.org` and `curl http://pack.krondor.org` from outside the server.

**Session JWTs invalid after every deploy.** Expected — `SERVICE_SECRET` is generated at startup when not set, so it rotates on restart. Set it explicitly if you want persistence.

## Out of scope for this doc

For local development, see [`docs/development/LOCAL.md`](../development/LOCAL.md).
