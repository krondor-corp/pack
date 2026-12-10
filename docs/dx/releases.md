# Releases

One train, run by [release-plz](https://release-plz.dev) (`release-plz.toml`,
`.github/workflows/release-plz.yml`). Merging to main never releases by
itself; merging the release PR does.

```
merge to main ──► release-plz refreshes the standing release PR
                  (version bump + CHANGELOG.md, nothing released)

merge that PR ──► release-plz tags pack-v<version>
                        │
                        ├─► release-cli.yml   CLI binaries + GitHub Release
                        └─► images.yml        ghcr.io/krondor-corp/pack-app:<version>
```

## Commit conventions

Commits are [conventional](https://www.conventionalcommits.org/). PRs are
squash-merged, so **the PR title is the commit** and must carry the prefix.

| Prefix | Use for | Version bump while 0.x | From 1.0 |
|--------|---------|------------------------|----------|
| `fix:` | Bug fixes | Patch (0.1.0 → 0.1.1) | Patch |
| `feat:` | New features | Patch (0.1.0 → 0.1.1) | Minor |
| `feat!:` / `fix!:` / `BREAKING CHANGE:` in the body | Breaking changes | Minor (0.1.0 → 0.2.0) | Major |
| `refactor:` `perf:` `docs:` `test:` `chore:` `ci:` | Everything else | Patch | Patch |

A crate is only bumped when a commit touches it (or, for the CLI, `pack-api`:
the two share a version). A change to the app alone releases nothing.

A scope is welcome: `feat(cli): …`, `fix(search): …`.

## What is versioned

- **`pack-cli`** — the `pack` binary. Tagged `pack-v<version>`; that tag is
  the one the pipeline keys on.
- **`pack-api`** — the wire shapes the CLI is built on. Kept at the same
  version as the CLI (a version group), tagged `pack-api-v<version>`, which
  triggers nothing.
- **`pack-app`** and **`pack-wasm`** are never versioned: the app ships
  continuously as an image.

Nothing is published to crates.io, so release-plz runs in git-only mode: a
crate's last released version is its newest tag.

## The CLI release

`release-cli.yml` builds `pack` for macOS (arm64, x64) and Linux (x64, arm64)
and creates the GitHub Release with the binaries
(`pack-<os>-<arch>-<version>`) and `checksums.txt`. `install.sh` downloads
from there:

```bash
curl -fsSL https://raw.githubusercontent.com/krondor-corp/pack/main/install.sh | sh
curl -fsSL … | sh -s -- --version 0.2.0
```

To rebuild a release (a flaky runner): Actions → Release CLI → Run workflow
with the version. It builds from the existing tag and re-uploads.

## The app image

`images.yml` publishes `ghcr.io/krondor-corp/pack-app`:

| Tag | When |
|-----|------|
| `latest`, `sha-<commit>` | every push to main that touches more than docs or the site |
| `<version>` | every `pack-v*` tag |

The image carries a `service=pack` label, which Kamal checks on a pull-only
deploy. Publishing is where this repo stops; deploying is the infrastructure
repo's job.

## The site

`pages.yml` builds `web/` (front page + `/docs`, Jekyll) and publishes it to
GitHub Pages at `pack.krondor.org` on every push to main that touches `web/`.
It is not versioned and not part of the release train.

## Secrets

- `RELEASE_PAT` — release-plz pushes the release PR and the tags with it.
  Tags pushed with the default `GITHUB_TOKEN` never trigger other workflows,
  so without it the CLI and image builds would not start.
