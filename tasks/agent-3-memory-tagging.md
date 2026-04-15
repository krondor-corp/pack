# Agent 3: Memory Tagging Backend Spec

## Status: DONE (spec draft — awaiting review)

## What I'm doing
Designing the tagging backend for the pack Memory system. Scope is limited to
Memories and memory extraction (chunking, embedding, tag-filtered retrieval).
Facts / fact-extraction are explicitly out of scope for this pass per the
orchestrator.

Output is a design doc in `research/memory-tagging.md`. No code changes yet —
implementation will be split into downstream tickets once the spec is agreed.

## Files I'm actively editing (DO NOT TOUCH)
- `research/memory-tagging.md` — new design doc (status: in progress)
- `tasks/agent-3-memory-tagging.md` — this file (status: in progress)

## Files I'm reading (non-exclusive)
- `crates/core/src/database/models/fs_node.rs`
- `crates/core/src/database/types/fs_path.rs`
- `research/pg-fs-schema.md`

## Dependencies
- None for the spec itself.
- Implementation will depend on pgvector being available in the target Postgres.

## What's done
- Oriented on repo layout, pg-fs model, and the level-2 context doc provided by
  the orchestrator.

## What's left
- Finish the design doc.
- Leave clearly-marked open questions for the orchestrator and future agents.
