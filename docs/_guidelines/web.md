# Curating the external site

The [`web/`](../../web) directory is pack's **public face** — a Jekyll site
serving the front page at `pack.krondor.org` and end-user docs under `/docs`.
It is not developer documentation. Getting this wrong is the most common way
the site goes bad, so the rules are strict.

## Who it's for

Someone deciding whether to use pack, or using it — writing notes, tagging
them, pointing an agent at their knowledge base. They have never seen the code
and never will.

## Rules

- **Plain language, task-oriented.** "Write a note," "tag a folder," "connect
  Claude Desktop" — not entities and endpoints.
- **No internals, ever.** No schema, table names, ports, tech stack (axum,
  sqlx, pgvector, apalis…), or links into `docs/`. If a sentence would only
  make sense to a developer, cut it. (Exception: the MCP page necessarily
  names the `/mcp` URL and bearer auth — the minimum a user needs to connect
  a client, nothing more.)
- **Only what's actually shipped.** Describe features that exist in the running
  product. No roadmap-as-fact, no half-built flows. Verify against the app,
  not intentions.
- **Match the current domain.** When the product changes, the site changes.
  Renamed a concept, changed a flow? The site is part of the change.

Internal, developer-facing docs live in `docs/` — see the
[guidelines](index.md).

## How it's built

Jekyll. Source you edit:

| Path | What |
|---|---|
| `web/_docs/*.md` | the doc pages (one per topic, permalink `/docs/<slug>/`) |
| `web/_data/nav.yml` | the docs sidebar nav (matches page slugs) |
| `web/_layouts/home.html` | the front page (hero + features) |
| `web/index.md` | the home page (uses the `home` layout) |
| `web/docs.md` | the `/docs/` index listing the collection |

Run and build:

```
make web                              # serve with live reload (port from bin/config)
cd web && bundle exec jekyll build    # one-off build into _site/ (gitignored)
```

In production the site is GitHub Pages: `.github/workflows/pages.yml` builds
`web/` and publishes it to `pack.krondor.org` on every push to main that
touches `web/`. The DNS record lives in krondor's infrastructure repo.
