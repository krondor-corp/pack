# Deploys (Kamal)

Services deploy with [Kamal](https://kamal-deploy.org/): build the image, push
it to Docker Hub, run it on the droplet behind kamal-proxy (SSL +
healthchecks), with Postgres as a Kamal **accessory** on the same box.

```bash
make deploy-setup            # first time: kamal server bootstrap + boot the Postgres accessory
make deploy                  # deploy EVERY service (enumerated from confit [services.*])
make deploy SERVICE=app      # deploy just one
make deploy-logs             # tail the production app logs
./bin/kamal app rollback     # back out the last release
./bin/kamal app details      # container + health state
```

A **service** is a key under `[services.*]` in `confit.toml` (domain + port)
plus a Kamal config at `config/deploy/<service>.yml`. Pack has **two public
surfaces, each its own service, domain, and container** behind the one proxy:

| Service | Domain | Port | Image |
|---|---|---|---|
| `web` | `pack.krondor.org` (root) | 8080 | Jekyll build → nginx (`web/Dockerfile`) |
| `app` | `app.pack.krondor.org` | 3000 | multi-stage Rust build (repo-root `Dockerfile`) |

`app` is the only stateful one — its Postgres accessory
(`paradedb/paradedb:0.24.1-pg17` = stock PG17 + pgvector + pg_search, bound to
`127.0.0.1:5432` on the host, reachable
from the app container as `pack-app-postgres:5432`). `web` is static: build
in-image, serve with nginx, no accessories, no secrets.

On boot the app runs its migrations before serving traffic; migrations
`CREATE EXTENSION` both `vector` and `pg_search`, which is why the accessory
image must ship both — and why the accessory `cmd` pins
`shared_preload_libraries=pg_search` (a reused data volume keeps its
pre-ParadeDB `postgresql.conf`, which doesn't preload it).

## Adding a service (surface)

The whole flow hangs off the `[services.*]` entry:

1. **`confit.toml`** — add `[services.<name>]` with `domain` (+ `port`).
2. **`make infra ARGS="apply"`** — the DNS record appears (records are derived
   from services; see [infrastructure](infrastructure.md)).
3. **`config/deploy/<name>.yml`** — the Kamal config, ERB-resolving its facts
   from the same service entry.
4. **`make deploy SERVICE=<name>`** — deploy it (first deploy of a fresh
   server needs `make deploy-setup` once).

## Config stays DRY through confit

The Kamal YAML is ERB that **shells out to confit** for every fact it needs —
image name, server IP, domain, port:

```yaml
proxy:
  host: <%= `confit resolve services.app.domain`.strip %>
servers:
  web:
    - <%= `confit --set stage=production resolve credentials.server.ip`.strip %>
```

So `confit.toml` remains the single source of truth; the deploy config never
repeats an IP, a domain, or a name. (Corollary: resolving must *work* in the
deploy shell — see how it connects below.)

Secrets follow the same rule: `.kamal/secrets` is a mapping of env-var name →
`confit resolve --reveal …`, evaluated **at deploy time** on the machine
running kamal. `credentials.app.*` point at `openv://`, so with
`--set stage=production` the reads hit the **production** 1Password
Environment ([dx/secrets](../dx/secrets.md)). Secrets live in 1Password until
the moment they're injected into the running container's env.

What the app container gets:

| Var | Source | Notes |
|---|---|---|
| `VOYAGE_API_KEY` | secret (production Environment) | embeddings |
| `GOOGLE_O_AUTH_CLIENT_ID` / `_SECRET` | secret (production Environment) | redirect URI is `https://app.pack.krondor.org/auth/google/callback` |
| `DATABASE_URL` | clear, in `app.yml` | points at the accessory |
| `HOST_NAME` / `DOCS_URL` | clear, derived from `[services.*]` domains | |
| `SERVICE_SECRET` | **deliberately absent** | the app generates one at boot; sessions don't survive a restart — set it explicitly only if that ever matters |

## How it connects

`bin/kamal` re-execs itself under `confit ssh`, which loads the
terraform-generated deploy key (`credentials.ssh.private_key`, a `tf://`
read) into a temporary agent. Kamal then connects as the **`kamal` user** —
the deploy-only identity from [provisioning](provisioning.md). No key files,
no `~/.ssh` state.

## The proxy

kamal-proxy routes by Host header, terminates SSL (Let's Encrypt) for both
domains, and gates `app` deploys on the `/_status/livez` healthcheck: a
container that doesn't come up healthy never receives traffic, and the old one
keeps serving.

## CI

`cd.yml` deploys on **push to main** — a paths filter maps changed files to
services (manual dispatch with a service picker stays available). It calls
the reusable `deploy.yml`, which installs kamal + confit + `op` + terraform and
authenticates 1Password with the **`OP_SERVICE_ACCOUNT_TOKEN`** repo secret —
`tf://`, `op://`, and `openv://` reads all work headlessly from there. CI does
exactly what you'd do locally — same wrapper, same config — with a service
account instead of the desktop app.

The one sharp edge: `op environment` (the `openv://` source) is **beta-only**
in the 1Password CLI, so `deploy.yml` pins a beta version — see the comment
there before touching it. First-time server setup (`make deploy-setup`) stays
manual; CI only runs `deploy`.

## Troubleshooting

- **Pull fails with auth error** — `DOCKER_HUB_TOKEN` missing/expired in the
  `cloud-providers` vault, or `docker_hub_username` doesn't match the image
  owner.
- **Healthcheck fails** — `/_status/livez` must return 200. Check
  `make deploy-logs`; usual culprits are an unreachable `DATABASE_URL` (is the
  accessory booted?) or a failed migration (the process exits before serving).
- **"Extension 'vector'/'pg_search' is not available"** — wrong accessory
  image; confirm `paradedb/paradedb:*-pg17` in `app.yml` and reboot the
  accessory. "must be loaded via shared_preload_libraries" means the `cmd`
  flag is missing.
- **Cert issuance hangs** — the domain must resolve to the droplet and 80/443
  must be reachable from outside; `dig` + `curl http://…` from off the box.
- **Sessions invalidate on every deploy** — expected; see `SERVICE_SECRET`
  above.
