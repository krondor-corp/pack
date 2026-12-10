---
description: Push current branch and create a draft PR. Use when ready to share work for review or collaborate on a branch.
allowed-tools:
  - Bash(git:*)
  - Bash(gh pr:*)
  - Bash(gh repo:*)
  - Read
  - Glob
  - Grep
---

Create a draft pull request for the current branch.

## Steps

1. Get the current branch name:
   ```
   git branch --show-current
   ```

2. Check for uncommitted changes:
   ```
   git status --porcelain
   ```
   If there are uncommitted changes (modified, added, or untracked files):
   a. Run `make fmt` and `cargo clippy --workspace --all-targets -- -D warnings`
   b. Stage all changes: `git add -A`
   c. Create a commit with a descriptive message based on the changes
   d. Use a conventional commit subject (`feat:`, `fix:`, `docs:`, `refactor:`, `test:`, `chore:`, `ci:`); it drives the release version and changelog (see `docs/dx/releases.md`)

3. Check if the branch has an upstream:
   ```
   git status -sb
   ```
   - If no upstream: `git push -u origin <branch>`
   - If upstream exists: `git push`

4. The base branch is `main`. If the current branch is `main`, stop and create a feature branch first. Never push to `main` directly.

5. Gather context — commits unique to this branch:
   ```
   git log <base>..HEAD --oneline
   ```

6. Create a draft PR:
   ```
   gh pr create --draft --base <base>
   ```
   - Title: descriptive of what the branch accomplishes
   - Body: summarize ALL changes based on the commits

7. Return the PR URL to the user.

## Important

- **Commit ALL uncommitted changes** before pushing — don't leave anything behind
- Do NOT use `--no-verify` when pushing — let git hooks run
- If the linter/formatter finds issues, fix them before committing
