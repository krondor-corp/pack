# Docs

Internal, developer-facing documentation. End-user help lives on the
[`web/`](../web) site (served at `pack.krondor.org/docs`). New to writing docs
here? Start with the [**guidelines**](_guidelines/index.md) — what goes where,
and how to curate the public site.

## Product

| Doc | What |
|-----|------|
| [Product](product/index.md) | What pack is and does — [pg-fs](product/pg-fs.md), [chunking & embeddings](product/chunking-and-embeddings.md), [tags & refs](product/tags-and-refs.md), [agents & MCP](product/agents-and-mcp.md), [auth & ownership](product/authentication-and-ownership.md) |

## UI

| Doc | What |
|-----|------|
| [UI](ui/index.md) | How the frontend is built — server-rendered askama/htmx shell + Rust/WASM islands |

## Patterns

| Doc | What |
|-----|------|
| [Architecture](patterns/architecture.md) | The runtime model — services, AppState, tasks, events, the HTTP shape |
| [Conventions](patterns/conventions.md) | The rules changes must follow — models, handlers, procedures, tasks, the CI gate |

## Developer experience

| Doc | What |
|-----|------|
| [Getting started](dx/getting-started.md) | Install, seed, first document, first search |
| [Local development](dx/local.md) | The daily loop — commands, branch DBs, migrations, troubleshooting |
| [Secrets & environments](dx/secrets.md) | 1Password Environments (`openv://`) for app secrets, the vault (`op://`) for cloud/infra — via confit |
| [Dev ports](dx/dev-ports.md) | How local dev ports are chosen so many projects + worktrees coexist on one machine |
| [Seeding](dx/seeding.md) | How `fixtures/seed/` + the seed binary populate a branch DB |
| [Agents & MCP setup](dx/mcp.md) | Pointing coding agents at production pack — per-profile keys, committed `.mcp.json` |

## DevOps

| Doc | What |
|-----|------|
| [Infrastructure](devops/infrastructure.md) | Terraform Cloud + `iac/` — droplet, firewall, DNS, the `tf://` loop |
| [Provisioning](devops/provisioning.md) | Ansible bootstrap — fresh droplet → hardened host |
| [Deploys](devops/deploy.md) | Kamal — building, shipping, and running the `app` and `web` services |
