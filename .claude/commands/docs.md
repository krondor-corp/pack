---
description: Navigate project documentation
allowed-tools:
  - Read
  - Glob
---

Navigate and explore project documentation.

## Documentation Structure

Internal docs live in `docs/`, organized as modules (folder + `index.md` +
topic files). End-user help is the `web/` Jekyll site — never mix the two.
`docs/_guidelines/index.md` explains what goes where.

| Module | What |
|--------|------|
| `docs/product/` | What pack is and does — pg-fs, chunking & embeddings, tags & refs, agents & MCP, auth & ownership |
| `docs/ui/` | How the frontend is built — askama/htmx shell + WASM islands |
| `docs/patterns/` | Architecture (runtime model) + conventions (the rules changes must follow) |
| `docs/dx/` | Local dev — getting started, daily loop, secrets, dev ports, seeding |
| `docs/devops/` | Infrastructure (terraform), provisioning (ansible), deploys (kamal) |
| `docs/_guidelines/` | How the docs themselves work; curating the `web/` site |

## Common Lookups

- "How do I set up local dev?" → `docs/dx/getting-started.md`, then `docs/dx/local.md`
- "How do secrets work?" → `docs/dx/secrets.md`
- "Why is the app on port 4305x?" → `docs/dx/dev-ports.md`
- "How does seeding work?" → `docs/dx/seeding.md`
- "What are the code conventions?" → `docs/patterns/conventions.md`
- "How does the runtime fit together?" → `docs/patterns/architecture.md`
- "How do tags/refs/chunks work?" → `docs/product/`
- "What tools do agents get?" → `docs/product/agents-and-mcp.md`
- "How do I deploy?" → `docs/devops/deploy.md`
- "How is the server provisioned?" → `docs/devops/infrastructure.md` + `docs/devops/provisioning.md`
- "Where do end-user docs go?" → `web/_docs/` (see `docs/_guidelines/web.md`)

## Task

$ARGUMENTS

If arguments describe a topic, find and read the relevant doc(s) and
summarize. If no arguments, show the structure above and ask what to explore.
