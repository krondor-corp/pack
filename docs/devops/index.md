# DevOps

How pack gets to (and stays in) production. The setup follows the
[krondor generic template](https://github.com/krondor-corp/generic): **one
DigitalOcean droplet**, Terraform for the infrastructure, Ansible to make the
box a server, and **Kamal** to deploy containerized services onto it — with
[`confit`](https://confit.krondor.org) as the glue that lets every layer read
the same config and secrets.

| Article | What |
|---|---|
| [Infrastructure](infrastructure.md) | Terraform Cloud + the `iac/` stages — the droplet, firewall, DNS, and the `tf://` loop back into confit |
| [Provisioning](provisioning.md) | Ansible bootstrap — turning a fresh droplet into a hardened host with the right users |
| [Deploys](deploy.md) | Kamal — building, shipping, and running the `app` and `web` services; secrets at deploy time |

Secrets themselves (1Password, `op://` vs `openv://`) are a dev-loop concern —
see [dx/secrets](../dx/secrets.md).

## Why this stack

All a containerized full-stack app really needs is a DNS provider
(Cloudflare), a box to run containers (a DigitalOcean droplet), and a good
proxy in front (kamal-proxy: host-based routing, Let's Encrypt SSL,
healthcheck-gated rollouts). Kamal earns its place below the
"real orchestration" threshold — it handles image build/push, zero-downtime
restarts, and accessories without a load balancer or a cloud-specific product
to learn.

![basic proxy arch](../assets/proxy.svg)

## The shape

```
Terraform Cloud (state)                    1Password (secrets)
        │                                        │
  make infra ──► droplet + firewall + DNS        │
        │            + generated SSH keys        │
        │                    │                   │
        └── tf:// outputs ───┤                   │
                             ▼                   ▼
                     confit.toml  ◄──── op:// / openv://
                             │
        ┌────────────────────┼──────────────────┐
        ▼                    ▼                  ▼
  make bootstrap        make deploy         make ssh
  (ansible: users,      (kamal + proxy,     (admin shell,
   firewall, deps)       app + web)          tf:// key)
```

The non-obvious idea that makes it hang together: **confit reads terraform
outputs as config** (`credentials.server.ip = tf://server_ip`, the SSH keys
likewise), so provisioning, deploys, and `make ssh` never hardcode an IP or
key — apply new infrastructure and everything downstream follows.

## Zero to deployed (order matters)

1. **Vault + tokens** — the `cloud-providers` 1Password vault holds Docker
   Hub, Cloudflare, DigitalOcean, and Terraform Cloud tokens
   ([dx/secrets](../dx/secrets.md)). `make validate` proves everything
   resolves.
2. **`make tfc`** — creates the Terraform Cloud workspace(s) in the shared
   org.
3. **`make infra ARGS="init|plan|apply"`** — provisions the droplet, firewall,
   DNS records, and SSH keypair ([infrastructure](infrastructure.md)).
4. **`ANSIBLE_SSH_USER=root make bootstrap`** — first-run provisioning; after
   it, root login is gone and it's just `make bootstrap`
   ([provisioning](provisioning.md)).
5. **`make deploy-setup`**, then **`make deploy`** — first deploy of the
   services ([deploys](deploy.md)).

Verify along the way: `./bin/ssh` (step 4),
`https://app.pack.krondor.org/_status/livez` and `https://pack.krondor.org`
(step 5).

## Surfaces

One droplet, one proxy, two services — each owns a domain, and DNS is derived
from the service list ([infrastructure](infrastructure.md)):

- **`web`** → `pack.krondor.org` (root) — static Jekyll site: front page +
  `/docs`
- **`app`** → `app.pack.krondor.org` — the axum app (the stateful one:
  Postgres accessory)

Adding a third is the same recipe — see
[Adding a service](deploy.md#adding-a-service-surface).
