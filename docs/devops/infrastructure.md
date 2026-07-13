# Infrastructure

Terraform, with state in **Terraform Cloud** — nothing is clicked together in
a console, and no state file lives on a laptop.

## Terraform Cloud

`make tfc` (→ `bin/tfc`) talks to the TFC API directly: it ensures the
organization (`project.tfc_org`) exists and creates **one workspace per
stage**, named `{project}-{stage}` (`pack-production`). The token comes from
the vault (`credentials.cloud.tfc_token`) — nothing is configured
interactively. `bin/tfc status` shows what exists.

Projects **share the `krondor-corp` org** and namespace by workspace — TFC's
free tier caps organizations-created-per-user (a 409 the API raises *before*
the name-conflict check), so one-org-per-project doesn't scale. Note
`backend.tf` hardcodes the org (backend blocks can't interpolate); it must
match `project.tfc_org` by hand.

## Stages

Each stage is a self-contained root under `iac/stages/<stage>/` (today:
`production`) composed from shared modules. `make infra ARGS="plan"` (→
`bin/iac`) is a thin `terraform -chdir` wrapper that injects the TFC token per
invocation — you never `terraform login`.

What a stage provisions:

- the **droplet** + a **firewall** (SSH/HTTP/HTTPS only),
- a DigitalOcean **project** grouping the resources,
- **Cloudflare DNS** A records for the service domains — **derived, not
  listed**: `bin/iac` enumerates `[services.*]` in `confit.toml` and passes
  each service's `domain` to terraform, which makes one A record per service
  (`pack.krondor.org` for `web`, `app.pack.krondor.org` for `app`). Adding a
  surface's DNS = adding its `[services.<name>]` entry and applying; there is
  no hand-maintained record list and no separate DNS step,
- the **SSH keypair** — generated *by terraform*, held in state, never on disk
  or in a vault.

## The `tf://` loop

The stage's outputs (`server_ip`, `ssh_private_key`, `ssh_public_key`) feed
straight back into config via confit's `tf` provider:

```toml
[credentials.server]
ip = "tf://server_ip"

[credentials.ssh]
private_key = "secret://tf://ssh_private_key"
public_key = "tf://ssh_public_key"
```

Each `tf://` read runs `terraform output` against the stage remotely (through
TFC), so **the infrastructure is the source of truth for its own facts**:
ansible targets `credentials.server.ip`, `bin/ssh` and kamal load the key from
`credentials.ssh.*`, and none of them break when the droplet is rebuilt — the
next resolve picks up the new outputs.

Three consequences worth knowing:

- `tf://` resolution needs the TFC token and a network hop; a broken TFC token
  surfaces as *config* failures in ansible/kamal/ssh, not as terraform errors.
- `tf://` is **stage-parameterized** (`-chdir=iac/stages/{stage}`), and the
  default stage is `development` — which has no terraform. Anything that reads
  `tf://` values must pin `--set stage=production`; the deploy-facing wrappers
  (`bin/playbook`, `bin/kamal`, `bin/ssh`, `make validate`) all do.
- Rebuilding the droplet rotates the host's identity but **not** the SSH
  keypair (it's independent state) — SSH keeps working; only the host key
  changes.
