# Design

Proposals for work that is **not built yet**. Every other `docs/` module
describes what exists; this one describes what we intend, so the "match
reality" rule in the [guidelines](../_guidelines/index.md) is inverted here:
a design doc is deleted, or folded into the module it belongs to, when its
work ships.

Each doc states its decisions, what it depends on, and what is still open.
Decisions marked **decided** were made by the owner; anything under "Open
questions" is not settled.

## Where this is going

Pack is one place for two kinds of writing:

- **Internal context**: what you and your agents reason about and record.
  Private, never leaves Pack.
- **A published wiki**: what you tell the world. Lives in a GitHub repo as
  Markdown files, and whatever builds from that repo is the publication.

Agents work on both through MCP. They can also change a published file the
ordinary way, in a pull request against the repo, and the merge lands in
Pack.

## Roadmap

In dependency order. Each step is shippable on its own.

| # | Step | Doc | State |
|---|---|---|---|
| 1 | **Indexing drain.** Source-version backlogs replace the job queue. | [chunking and embeddings](../product/chunking-and-embeddings.md) | Built on `index-drain` |
| 2 | **Tree storage.** `parent_id` + `name`, derived `path`, soft delete. | [tree-storage.md](tree-storage.md) | Built on `index-drain` |
| 3 | **Room persistence.** The live room becomes the only writer of content. | [document-api.md](document-api.md#the-live-room-is-the-single-writer) | Built on `index-drain` |
| 4 | **Document API.** Entity-shaped procedures, path-or-id addressing, two search entry points. | [document-api.md](document-api.md) | Built on `index-drain` |
| 5 | **Mounts, inbound.** GitHub App, webhook, a mounted folder mirrors a repo directory. | [github-sync.md](github-sync.md) | Designed |
| 6 | **Mounts, outbound.** Pack edits become commits; conflicts become pull requests. | [github-sync.md](github-sync.md#outbound) | Designed |
| 7 | **Protected branches.** A rolling pull request per mount when direct commits are refused. | [github-sync.md](github-sync.md#protected-branches) | Designed |
| 8 | **Publish controls.** Key capability for writing inside a mount, sync status in the UI, link handling. | [github-sync.md](github-sync.md#who-may-publish) | Designed |

What each step needs from the ones before it:

- **5 needs 2 and 3.** A file deleted in the repo archives a document, which
  needs soft delete. A merged change has to reach an open editor, which
  needs the room to be the writer.
- **6 needs 1.** The outbound backlog compares against `source_version`.
- **8 needs 4.** The key capability is checked in the procedures.

Step 5 is useful by itself: it delivers "a merge persists to Pack" with the
mounted folder read-only from Pack's side.

## Agent hooks

A separate track from the steps above; it depends only on step 4. The CLI
installs hooks into a coding agent's settings
([agents and MCP](../product/agents-and-mcp.md#agent-hooks)).

| # | Step | State |
|---|---|---|
| A | **Retrieval on each prompt.** `pack agent install claude` adds a `UserPromptSubmit` hook that runs `search_chunks` and injects the passages. | Built on `index-drain` |
| B | **A relevance floor for retrieval.** Injected passages should be ones that answer the prompt, not ones that share a word with it. Needs a floor on the lexical source, or a rerank step. | Not designed |
| C | **Session preamble.** A `SessionStart` hook that injects what Pack holds about the current repo, once, instead of per prompt. | Not designed |
| D | **Memory interception.** Mirror what the agent writes to its own memory directory into Pack. | Investigated, not designed |
| E | **Other agents.** Codex CLI and Gemini CLI appear to have an equivalent prompt hook that can inject context; Cursor's is not confirmed to. | Needs verification against their docs |

What is known for D, from Claude Code's hook reference:

- There is no event for a memory write. The route is a `PostToolUse` hook
  matched on `Write|Edit`, filtered to paths under the memory directory
  (`<config dir>/projects/<project>/memory/`, movable with the
  `autoMemoryDirectory` setting). Its input carries the file path, and the
  content for a write.
- `PreCompact` and `Stop` receive the transcript path and could harvest
  from the conversation instead. `SessionEnd` allows 1.5s by default, too
  short to rely on.
- Open: whether mirrored memories are one-way copies into a per-agent
  folder, or whether Pack becomes the source of truth for the memory
  directory. Open: which key profile stamps them, so they stay separable
  from the owner's own notes.

## Distillation

A separate track; it depends only on step 1. Pack distills what its
documents and agent sessions say into short records an agent can be given,
and keeps them current. None of it is designed yet. This records the
direction and what the research behind it found.

| # | Step | State |
|---|---|---|
| F | **Facts.** A third drain pass extracts standalone statements from each document, embeds them, and serves them through `search_facts`. Opt-in per profile, read-only in the UI. | Not designed |
| G | **Observations and corrections.** Two record kinds agents write through procedures. A correction holds the situation, what was done, what was wanted, the rule it generalizes to, and the session it came from. | Not designed |
| H | **Session harvest.** Corrections are read from session transcripts, where the owner pushes back, instead of relying on agents to report their own mistakes. Shares the route in hook step D. | Not designed |
| I | **Export.** Episodes, extractions and verdicts as JSONL, filtered by tag and kind. | Not designed |

**Decided:** fact distillation is prototyped inside this roadmap. Training
models on what Pack holds is a separate project that consumes step I.

Proposed shape for F, not settled:

- **Facts are a generation per document, like chunks.** A changed document
  is re-extracted whole, its source links are replaced, and a fact left
  with no source is archived. The write path never decides between update
  and supersede.
- **Provenance is a junction** from fact to document, heading path and
  supporting quote, not a foreign key to a chunk.
- **Tags come only from the registry.** Tag descriptions go in the
  extraction prompt, and a fact inherits the effective tags of its
  sources. A small fixed `kind` (preference, pattern, correction) sits
  beside tags, because tags say what a fact is about and not what sort of
  statement it is.
- **A validity window, not time decay.** A fact is true from one point
  until it is contradicted.
- **Hybrid search**, the same lexical and vector fusion chunks use.
- **Dismissals stick.** A fact the owner dismisses is not re-extracted.
- **Everything is kept for step I:** each extraction's input and output,
  and each verdict (confirmed, dismissed, edited).
- **Records written from a session carry the session id and the context
  that session ran with.**

What the research found:

- **No framework fits.** Mem0, Graphiti, Letta, LangMem and Cognee are
  Python services or runtimes with their own stores; Graphiti needs a
  graph database. The Rust crates found are young or storage-only. Pack
  needs one structured-output model call, one table and one prompt.
- **Borrowed:** add-only extraction with dedup afterwards
  ([Mem0](https://mem0.ai/blog/mem0-the-token-efficient-memory-algorithm)),
  a prescribed ontology and validity windows
  ([Graphiti](https://help.getzep.com/graphiti/core-concepts/custom-entity-and-edge-types)),
  and an infrequent consolidation pass kept apart from the write path.
- **Facts have to earn their place.** Plain files with search do well on
  retrieval benchmarks
  ([Letta](https://www.letta.com/blog/benchmarking-ai-agent-memory)).
  Updated facts are where plain retrieval is weakest. F ships with a small
  question set that compares `search_facts` against `search_chunks`.
- **The judging steps sit behind one trait:** tag, classify, verify
  against the source, same-as, contradicts. An LLM implements it first.
  [Jev](https://typesafe.ai/blog/introducing-system-one-models-and-jev)
  is a candidate second implementation; it returns typed decisions and
  cannot write fact text, so it does not replace extraction.

How this relates to training, which is out of scope here:

- **They are different extractions over the same sessions.** Context is a
  rule attached to a prompt and changed at once. Training takes an
  episode (situation, actions, outcome) and produces weights.
- **They are coupled anyway.** The attached context is part of every
  training input. One correction yields both a rule and a labelled
  episode. A rule that stays unchanged is a candidate to move into
  weights; one that keeps changing stays in context.
- **The first models worth training are Pack's own** extractor and
  tagger, from the pairs and verdicts step I exports.
- **[nit](https://github.com/krondor-corp/nit) owns the episode side**:
  workers, sessions, and threads kept for good. A merge with Pack is
  intended eventually and not designed. It would make Pack the context
  store nit's roadmap currently rules out.

On job queues: step 1 removed Apalis from indexing because the backlog is
derivable from the row, and a queue was a second record that could
disagree with it. Extraction in F is the same kind of work and belongs in
the drain. Discrete events with no row to derive them from (exports,
training runs, nit's worktree setup and PR watching) are real jobs, and a
queue on Postgres is the right tool if they arrive.

Open questions:

- Which model provider does extraction. It is Pack's first LLM dependency
  and sends document text to a third party.
- Whether observations and corrections are documents with a tag, or their
  own table.
- Whether facts are shown beside their source document or only in search.
- When consolidation runs, and whether it is needed at all.

## Dogfood

The first mount is this repo's `web/_docs/` on `main`: the public site's
pages become documents in a Pack folder, and editing either side updates the
other.

The second is `docs/` itself. These design docs are written as local files
because Pack cannot hold them yet. Once mounts exist, they move into a
mounted folder and are edited through Pack.

## Docs

- [github-sync.md](github-sync.md) — mounts, the sync contract, conflicts,
  protected branches, the GitHub App, who may publish.
- [tree-storage.md](tree-storage.md) — how the folder tree is stored.
- [document-api.md](document-api.md) — the procedure surface and the
  single-writer rule for content.
