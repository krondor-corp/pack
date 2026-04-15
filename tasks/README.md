# Agent Task Coordination

This directory coordinates work between parallel Claude Code agents to prevent conflicts.

## Rules

1. **Claim before you touch.** Before editing any file, list it under "Files I'm actively editing" in your task file.
2. **One owner per file.** If another agent's task file lists a file, **do not edit it**. Read-only is fine.
3. **Check before starting.** Read all `tasks/*.md` files before beginning work to see what's claimed.
4. **Update status.** Keep your task file current — mark items done, update what's left.
5. **Signal completion.** Set `## Status: DONE` when finished so files become available.

## Task File Format

Each agent gets one file: `tasks/agent-<N>-<short-name>.md`

```markdown
# Agent N: Short Description

## Status: NOT STARTED | IN PROGRESS | BLOCKED | DONE

## What I'm doing
One paragraph summary of the work.

## Files I'm actively editing (DO NOT TOUCH)
- `path/to/file` — what you're changing (status: done|in progress|todo)

## Dependencies
- List anything you need from another agent before you can proceed.

## What's done
- Completed items

## What's left
- Remaining items
```

## Conflict Resolution

- If two agents need the same file, the one who claimed it first wins.
- If you're blocked on another agent's file, add it to `## Dependencies` and set status to BLOCKED.
- The orchestrator (main conversation) will resolve conflicts.

## Research

Shared research lives in `research/`. Any agent can read it. To add research, name your file descriptively and don't overwrite existing files.
