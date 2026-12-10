---
description: Review branch changes against project conventions. Use when preparing to merge, checking code quality, or validating changes before PR.
allowed-tools:
  - Bash(git diff:*)
  - Bash(git log:*)
  - Bash(git status)
  - Bash(git branch:*)
  - Read
  - Glob
  - Grep
---

Review the current branch's changes against project conventions before merge.

## Steps

### 1. Gather Context

Read project documentation to understand conventions:
- `CLAUDE.md` — project guide
- `docs/patterns/conventions.md` — the coding conventions

### 2. Collect Changes

Get the full picture of what this branch changes:
```
git log main..HEAD --oneline
git diff main...HEAD --stat
git diff main...HEAD
```
If `main` doesn't exist, try `origin/main`.

### 3. Commit Message Audit

Check each commit message:
```
git log main..HEAD --format="%h %s"
```
Most subjects in this repo are plain sentences, not Conventional Commits. The one place prefixes matter: `.github/workflows/release-pr.yml` only opens a CLI release PR when a commit since the last tag starts with `feat` or `fix`. Otherwise subjects are plain sentences that say what changed for the user or the system (`Tree folders collapse`, `Search: relevance floor + a path arm`). Check that each subject is specific and matches what the commit does.

### 4. Code Review

Review the diff for:
- **Correctness**: Does the logic do what the commit messages claim?
- **Conventions**: Follows `docs/patterns/conventions.md` and the patterns already in the touched module?
- **Error handling**: Appropriate for the context?
- **Security**: No credentials, injection risks, or unsafe operations?
- **Tests**: Are changes covered by tests? Are new tests needed?
- **Dead code**: Any leftover debug code, commented-out blocks, or unused imports?

**Pack-specific:**
- Every query that reads or mutates user data is scoped by `user_id`. Cross-user lookups return `NotFound`.
- Subject modules (`fs/`, `auth/`, `profiles/`, `ai_ml/`) do not import `crate::server`.
- A new agent or browser capability is a procedure in `server/procedures/` with wire shapes in `pack-api`, not a bespoke endpoint.
- HTML handlers: one file per handler, exporting `pub async fn handler`.
- Schema changes come with a forward-only migration. Deletes are soft (`archived_at`).
- Writes to documents respect the lock (`Document` typestate).
- No `println!`, `dbg!`, or `#[allow(dead_code)]`.
- Changes under `crates/app/wasm/` have a rebuilt bundle (`make wasm`).

### 5. Documentation Check

Review documentation for necessary updates:
- `CLAUDE.md` — Does quick reference or project structure need updating?
- `docs/patterns/` — Do any documented patterns or conventions need revision?
- `docs/product/` — Did domain behavior change?
- `docs/dx/` — Did dev commands or the local loop change?

### 6. Skills Check

If behavior changed that affects skills in `.claude/skills/`:
- `/check` — Did build, test, or lint commands change?
- `/review` — Did review criteria or conventions change?
- `/draft` — Did PR workflow change?
- `/db` — Did migration or branch-DB commands change?
- `/e2e` — Did ports, auth, or routes the browser test relies on change?
- `/spawn` — Did worker spawning behavior change?

Skills must stay in sync with actual project behavior.

## Output Format

```
## Commit Messages
- [PASS/FAIL] Format and clarity
- Issues: (list or "None")

## Code Review
- [PASS/WARN/FAIL] Correctness
- [PASS/WARN/FAIL] Conventions
- [PASS/WARN/FAIL] Error handling
- [PASS/WARN/FAIL] Security
- [PASS/WARN/FAIL] Test coverage
- Suggestions: (list or "None")

## Documentation
- [PASS/WARN] Updates needed: (list or "None")

## Skills
- [PASS/WARN] Updates needed: (list or "None")

## Summary
[Overall assessment and recommended actions before merge]
```

Be specific — reference file paths and line numbers where relevant.
