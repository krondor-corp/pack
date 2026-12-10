# Documentation guidelines

How we write and organize docs — so a teammate or agent knows where a thing
goes and where to find it. Read this before adding a doc.

## Two audiences, two homes

| | Where | For | Voice |
|---|---|---|---|
| **Internal docs** | `docs/` | teammates + agents working *on* pack | precise, technical, links to code |
| **External site** | `web/` | people *using* pack | plain language, task-oriented, no internals |

Never mix them. Schema, ports, and architecture never go in the site's docs;
how to tag a document in plain words never goes in `docs/`. Curating the site
has its own rules — see [web.md](web.md).

## The `docs/` modules

Each module is a **folder with an `index.md`** plus topic files. Pick by what
the doc is *about*:

| Module | What belongs here |
|---|---|
| [`product/`](../product/index.md) | What pack **is and does** — the domain ideas: pg-fs, chunking, tags/refs, the agent surface, auth & ownership. |
| [`ui/`](../ui/index.md) | How the **frontend** is built — the askama/htmx shell and the WASM islands. |
| [`patterns/`](../patterns/index.md) | **Code/architecture** patterns — the runtime model and the conventions changes must follow. |
| [`dx/`](../dx/index.md) | **Developer experience** — the local dev loop: getting started, ports, secrets, branch DBs, seeding. Working *on* the repo, not the code's design. |
| [`design/`](../design/index.md) | **Proposals for work not built yet** — the roadmap and its design docs. The one module exempt from "match reality"; a doc leaves when its work ships. |
| `_guidelines/` | This — how the docs themselves work. |

When unsure, ask what the reader is trying to *do*: understand the product
(`product`), build UI (`ui`), structure code (`patterns`), run it locally
(`dx`). Shipping and operating it is documented in krondor's
infrastructure repo.

## Conventions

- **Describe the pattern, not the tree.** Never document what an agent discovers
  by `ls` or reading files — directory layout, file lists, naming, "module X
  contains Y". Document the **non-obvious**: the rules, invariants, gotchas, and
  *why* — the things you can't infer from looking. A doc that tours the codebase
  is worse than none; it goes stale and wastes the reader's time.
- **Lowercase filenames.** No `UPPERCASE` names (`PATTERNS.md`, `KAMAL.md`).
- **A module's index is `index.md`**, never `README.md`.
- **A module = a folder + `index.md` + topic files.** The index orients and
  links; topics go deep.
- **Match reality.** Docs describe what's *actually built*, not aspirations —
  stale/vaporware docs are worse than none. When code changes, the doc changes.
- **Keep concerns separated.** UI out of `product`; dev-loop out of
  `patterns`; internal detail out of the external site.
- **Link to code**, not paste it — code drifts; a path or symbol stays useful.
