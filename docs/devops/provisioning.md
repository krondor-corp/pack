# Provisioning

Ansible turns the fresh droplet into a hardened host. One playbook —
`make bootstrap` (→ `bin/playbook bootstrap`) — owns the whole job: system
dependencies (Docker among them), the **users**, and the firewall.

## The root-once flow

A fresh droplet has exactly one login: `root`, with the terraform-generated
key. So the **first** run is:

```bash
ANSIBLE_SSH_USER=root make bootstrap
```

That run creates the real users and then **disables root login**. From then on
the playbook connects as `admin`, and re-running is just `make bootstrap` —
it's idempotent; run it whenever provisioning changes.

Getting the order wrong is self-explaining: `root` refused = the box is
already bootstrapped (connect as `admin`); `admin` refused = it isn't yet
(connect as `root`).

## The two users

`project.users` defines them, and the split is deliberate:

| User | For | Notes |
|---|---|---|
| `admin` | humans + ansible | sudo; what `./bin/ssh` gives you |
| `kamal` | deploys only | what Kamal connects as; docker access, no more |

Deploys never run as a human user, and humans never deploy over the deploy
user's identity.

## How it connects

`bin/playbook` targets `credentials.server.ip` and authenticates with
`credentials.ssh.private_key` — both `tf://` reads
([infrastructure](infrastructure.md)), loaded into a temporary agent via
`confit ssh`. There's no inventory file to keep in sync and no key on disk;
ansible follows wherever terraform last put the server.

Pass extra ansible args through `ARGS` (e.g. limit a run to a tag:
`make bootstrap ARGS="--tags firewall"`).
