# Chat app — design bones

**Author:** mcp worker · **Date:** 20260414 · **Status:** design, unimplemented

A user-facing chat page at `/chat` that talks to Anthropic Claude. Claude is given our existing MCP `Tool`s as native Anthropic tools so it can browse and search the document store to answer. The chat is the first consumer of the agentic tool-loop; the MCP server remains the alternate surface for external clients.

**Constraint from the user:** keep it light. Hello-world-y UI is fine. The *bones* must be solid — schema, engine, event plumbing — so we can grow without re-architecting.

**Reference pattern:** https://github.com/amiller68/generic/tree/main/py · `apps/py-app` (FastAPI/HTMX/SSE) + `packages/py-core/ai_ml/chat/`. We steal three ideas verbatim: the thread/message/completion data model, `ThreadManager` as single owner of state transitions, and `Completion` as a durable record per turn.

---

## 1. What ships (Phase 0 → Phase 3)

| Phase | Deliverable | Lands when |
|---|---|---|
| 0 | Thread/message/completion schema + `ChatThreadManager` + one-shot non-streaming completion via rig, no tools. Page renders static thread. | Dep: T-007 |
| 1 | **Non-streaming** tool-use loop: Claude replies → we execute tool_use blocks against `ToolRegistry` → append tool_result → call again until `stop_reason == end_turn`. Full MCP tool registry wired in. | Dep: Phase 0 |
| 2 | Apalis `ChatCompletionTask` — engine runs in a worker, not the request handler. Cancellation between tool iterations. | Dep: Phase 1 |
| 3 | (Optional) Streaming — replace the blocking `messages.create` with SSE parsing so users see text appear token-by-token. Pure UX upgrade; no schema or engine changes. | Deferred — not a priority |
| 4 | (Optional) `AsyncToolExecution` table — tool can dispatch its own job and return a pending marker; next user turn re-hydrates the result into context. | Parked until a tool demands it |

Each phase is a separate task under `.coord/tasks/`. Phases 3–4 are explicitly parked.

---

## 2. Data model

Three tables, one migration file. UUIDv7 throughout (matches existing project convention).

### `chat_thread`

```sql
CREATE TABLE chat_thread (
    id          UUID PRIMARY KEY,
    user_id     UUID NOT NULL REFERENCES "user"(id) ON DELETE CASCADE,
    title       TEXT NOT NULL DEFAULT 'New chat',
    archived_at TIMESTAMPTZ,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
CREATE INDEX chat_thread_user_idx ON chat_thread(user_id) WHERE archived_at IS NULL;
```

### `chat_completion`

One row per *assistant turn*. Durable = cancellable, auditable, retryable.

```sql
CREATE TYPE chat_completion_status AS ENUM
    ('pending', 'running', 'succeeded', 'failed', 'cancelled');

CREATE TABLE chat_completion (
    id               UUID PRIMARY KEY,
    thread_id        UUID NOT NULL REFERENCES chat_thread(id) ON DELETE CASCADE,
    status           chat_completion_status NOT NULL DEFAULT 'pending',
    model            TEXT NOT NULL,
    prompt_snapshot  JSONB NOT NULL,          -- message history at dispatch time
    input_tokens     INT,
    output_tokens    INT,
    latency_ms       INT,
    error_kind       TEXT,                    -- e.g. 'anthropic_rate_limited', 'tool_failed'
    error_message    TEXT,
    error_details    JSONB,
    cancel_requested_at TIMESTAMPTZ,          -- set by /cancel handler, polled by engine
    started_at       TIMESTAMPTZ,
    finished_at      TIMESTAMPTZ,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
CREATE INDEX chat_completion_thread_idx ON chat_completion(thread_id, created_at DESC);
-- One active completion per thread (pending|running):
CREATE UNIQUE INDEX chat_completion_active_uidx
    ON chat_completion(thread_id)
    WHERE status IN ('pending', 'running');
```

### `chat_message`

Normal columns for role/FKs/timestamps. The *content blocks* — and only the content blocks — live in a JSONB `parts` column, because that's the part of the shape where per-row variance and future churn actually lives (text vs tool_use vs tool_result today; thinking / images / cache tomorrow). No separate tool-call table; `parts` are the source of truth.

```sql
CREATE TYPE chat_message_role AS ENUM ('user', 'assistant', 'tool');

CREATE TABLE chat_message (
    id             UUID PRIMARY KEY,
    thread_id      UUID NOT NULL REFERENCES chat_thread(id) ON DELETE CASCADE,
    completion_id  UUID REFERENCES chat_completion(id) ON DELETE SET NULL,
    role           chat_message_role NOT NULL,
    parts          JSONB NOT NULL,            -- [{type: "text", text: ...} | {type: "tool_use", id, name, input} | {type: "tool_result", tool_use_id, content, is_error}]
    created_at     TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
CREATE INDEX chat_message_thread_idx ON chat_message(thread_id, created_at);
```

**Rust types** (in `crates/app/src/database/models/chat/`):

```rust
// Our canonical shape. Informed by rig's Message/Content types, but it's ours —
// templates, events, tests, and adapters all bind to this.
#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentPart {
    Text       { text: String },
    ToolUse    { id: String, name: String, input: Value },
    ToolResult { tool_use_id: String, content: String, is_error: bool },
}
```

**Why our own shape, not rig's directly:**
- rig is a dependency whose types can churn between minor versions; our DB rows are forever.
- We already know we may have to bypass rig for features it doesn't cover well (tool-use details today, streaming tomorrow). Owning the shape means the storage format doesn't move when the wire layer does.
- Provider-neutrality is inherited from rig's design (which already abstracts across Anthropic/OpenAI/etc.), not copied from its types. We stay neutral by keeping the enum small and adding variants only as we actually need them.
- Converting rig ↔ `ContentPart` is one small module (`chat/adapter.rs`) with `From` impls — the compiler tells us when rig adds a variant we haven't mapped.

JSONB on `parts` keeps the schema flexible as we add variants (e.g. `Thinking { text }`, `Image { ... }`) without a migration per block type.

---

## 3. Module layout

```
crates/app/src/
├── chat/
│   ├── mod.rs              # re-exports
│   ├── thread_manager.rs   # ChatThreadManager: create, load, append_message, start_completion
│   ├── engine.rs           # CompletionRunner: runs one turn against Claude
│   ├── anthropic.rs        # Thin streaming client — direct HTTP, see §5
│   └── tools.rs            # Adapter: ToolRegistry → Anthropic `tools` array
├── tasks/
│   └── chat_completion/
│       ├── mod.rs
│       └── task.rs         # ChatCompletionTask — Phase 2
├── database/models/
│   └── chat/
│       ├── mod.rs
│       ├── thread.rs       # ChatThread + Patch
│       ├── completion.rs   # ChatCompletion + Patch
│       ├── message.rs      # ChatMessage + ContentPart enum
│       └── error.rs        # ChatError
├── events/mod.rs           # add ChatEvent variant
└── http/html/chat/
    ├── mod.rs              # router() + AppLayout integration
    ├── views/
    │   ├── index.rs        # GET /chat — thread list + empty pane
    │   └── thread.rs       # GET /chat/:thread_id  (also re-entry for ?completion_id=)
    └── actions/
        ├── create_thread.rs  # POST /chat
        ├── send_message.rs   # POST /chat/:thread_id/messages
        ├── cancel.rs         # POST /chat/completions/:id/cancel
        └── archive.rs        # POST /chat/:thread_id/archive
```

Templates mirror existing html/files pattern: `templates/pages/chat/{index.html, thread.html}` + `templates/partials/chat/{message.html, tool_call.html, completion_status.html}`.

---

## 4. Core types

### `ChatThreadManager`

Single owner of DB writes. Every chat operation goes through here so we can enforce the "one active completion per thread" invariant in one place.

```rust
pub struct ChatThreadManager<'a> { db: &'a Database }

impl ChatThreadManager<'_> {
    pub async fn create_thread(&self, user: &User) -> Result<ChatThread, ChatError>;
    pub async fn load_thread(&self, thread_id: Uuid, user: &User) -> Result<ThreadSnapshot, ChatError>;
    pub async fn list_threads(&self, user: &User) -> Result<Vec<ChatThread>, ChatError>;

    /// Appends the user message AND a pending completion atomically.
    /// Returns the new completion so a task can be dispatched.
    pub async fn send_user_message(
        &self,
        thread_id: Uuid,
        user: &User,
        text: &str,
    ) -> Result<(ChatMessage, ChatCompletion), ChatError>;

    pub async fn request_cancel(&self, completion_id: Uuid, user: &User) -> Result<(), ChatError>;
}

pub struct ThreadSnapshot {
    pub thread: ChatThread,
    pub messages: Vec<ChatMessage>,
    pub active_completion: Option<ChatCompletion>,
}
```

### `CompletionRunner`

The agentic loop. Lives in `chat/engine.rs`. Phase 0 synchronous, Phase 2 runs inside an Apalis task.

```rust
pub struct CompletionRunner {
    db: Database,
    ai: Ai,
    tools: ToolRegistry,
    events: EventBus,
}

impl CompletionRunner {
    /// Claim the completion (pending → running), drive the Claude loop,
    /// persist messages, publish events, mark succeeded/failed/cancelled.
    pub async fn run(&self, completion_id: Uuid, user: User) -> Result<(), ChatError>;
}
```

Loop sketch (Phase 1, non-streaming):

```
load thread + history
mark completion 'running', publish CompletionStarted
loop {
    response = anthropic.messages_create(history, tools)
    persist assistant message (content = response.content)
    publish ChatEvent::AssistantMessage

    if response.stop_reason == ToolUse:
        for block in response.content where block == ToolUse {id, name, input}:
            publish ToolStarted
            result = tools.call(name, &user, &input, &state)  [in-process, not HTTP /mcp]
            publish ToolCompleted | ToolFailed
            append `tool` role message with ToolResult{tool_use_id: id, ...}
        check cancel_requested_at — if set, break
        continue  // next iteration lets Claude see the tool results
    else:  // end_turn | max_tokens | stop_sequence
        break
}
mark completion 'succeeded' with token counts + latency
publish CompletionFinished
```

### Tool reuse — the load-bearing move

Our existing `Tool` trait already has the right shape:

```rust
// crates/app/src/http/mcp/tool.rs
async fn call(&self, user: &User, args: &Value, state: &AppState) -> Result<Value, ToolError>;
```

The chat engine takes the *same* `ToolRegistry` from `AppState` and calls `registry.call(name, user, args, state)` directly — no HTTP round-trip through `/mcp`. Implications:

- One tool implementation powers both the MCP server and the chat.
- Adding a tool = one `impl Tool` block, gets both surfaces for free.
- Anthropic's "tools" array is built by iterating the registry: `{ name, description, input_schema }` — fields already exist on the trait.
- Tool results are already JSON; they become the `content` of a `tool_result` block.
- The `content` block Anthropic emits for us is `[{type:"text", text:"..."}, {isError:...}]`; we unwrap and stringify.

---

## 5. LLM client — rig, with our types at the boundary

**Default: use rig's `CompletionModel` (already in `AppState.ai`) for the non-streaming `messages.create` call.** Tool-use support in rig covers what we need for Phase 1. We *do not* let rig's types leak past the adapter.

Adapter module `crates/app/src/chat/adapter.rs` owns the full conversion:

```rust
// Our -> rig (outbound: history + new message + tool specs)
fn to_rig_message(m: &ChatMessage) -> rig::completion::message::Message;
fn to_rig_tools(registry: &ToolRegistry) -> Vec<rig::completion::ToolDefinition>;

// rig -> ours (inbound: assistant response)
fn from_rig_response(r: rig::completion::CompletionResponse<...>) -> AssistantTurn;

pub struct AssistantTurn {
    pub parts: Vec<ContentPart>,   // Text | ToolUse
    pub stop_reason: StopReason,   // EndTurn | ToolUse | MaxTokens | Other(String)
    pub usage: Option<Usage>,
}
```

`CompletionRunner` only speaks `ChatMessage` / `ContentPart` / `AssistantTurn`. It never imports `rig::completion::message::*` outside this adapter.

**Fallback plan, not a first move:** if rig's tool-use or streaming API proves too thin for a future phase, we replace `chat/adapter.rs` with a direct `reqwest` client against `/v1/messages`. Nothing above the adapter changes, because nothing above it depends on rig.

**Phase 0 shortcut:** pass `tools: []` — no tool handling required yet. Validates adapter + request/response plumbing before Phase 1 wires the tool loop in.

Streaming is deferred to Phase 3 (§1). §4, §6, §7, §8 are streaming-agnostic — the engine publishes events between iterations, not between tokens, and the UI replaces message bubbles wholesale. When we add streaming, it's a change inside `CompletionRunner::run` + the adapter; `ContentPart` and everything that reads it stays put.

---

## 6. Events & SSE

Extend `AppEvent` with a `ChatEvent` variant:

```rust
#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChatEvent {
    CompletionStarted   { completion_id: Uuid, thread_id: Uuid },
    AssistantMessage    { completion_id: Uuid, message_id: Uuid },     // swap-in the full message HTML
    ToolStarted         { completion_id: Uuid, tool_call_id: String, name: String, args_preview: Value },
    ToolCompleted       { completion_id: Uuid, tool_call_id: String, result_preview: String },
    ToolFailed          { completion_id: Uuid, tool_call_id: String, error: String },
    CompletionFinished  { completion_id: Uuid },
    CompletionCancelled { completion_id: Uuid },
    CompletionFailed    { completion_id: Uuid, error: String },
}
```

All scoped to `Scope::User(user.id)` via the existing `EventBus`. SSE stream at `/_events` already filters by scope.

**HTMX binding** (py-style, matches existing stack):
- Message stream container: `<div hx-ext="sse" sse-connect="/_events" sse-swap="completion:{id}:append" hx-swap="beforeend">` — each `AssistantMessage` / `ToolStarted` / `ToolCompleted` event ships a small HTML fragment (rendered server-side) that gets appended.
- Status banner: `sse-swap="completion:{id}:status"` — swaps the running/succeeded/failed/cancelled badge.

Without streaming we don't need per-message token-level updates — each event is a whole bubble or card. Refresh-to-reconnect works because the completion's persisted messages are loaded on page render and SSE only delivers *new* events after that point.

---

## 7. Routes

```
GET    /chat                              -- list threads + new-thread form
POST   /chat                              -- create thread, 303 → /chat/:id
GET    /chat/:thread_id                   -- render messages; auto-attach SSE if active completion
POST   /chat/:thread_id/messages          -- append user message, start completion, 303 → /chat/:id?completion_id=...
POST   /chat/completions/:id/cancel       -- set cancel_requested_at, 303 → thread
POST   /chat/:thread_id/archive           -- soft delete thread
```

Navigation-driven state (py pattern): the active completion is determined by `?completion_id=` on the URL. Reloading the page reconnects SSE to the same completion. POST responses 303 back to the thread URL with the completion query param so browser history doesn't break.

---

## 8. Background task — Phase 2

```rust
// crates/app/src/tasks/chat_completion/task.rs
#[derive(Serialize, Deserialize)]
pub struct ChatCompletionTask { pub completion_id: Uuid, pub user_id: Uuid }

impl Task for ChatCompletionTask {
    const WORKER_NAME: &'static str = "chat_completion";
    fn register(monitor: Monitor, ctx: &TaskContext) -> Monitor { /* boilerplate */ }
    async fn push(self, db: &Database) -> Result<(), anyhow::Error> { /* boilerplate */ }
}
```

Handler flow:
1. `ChatThreadManager::send_user_message` persists user msg + pending completion.
2. Handler dispatches `ChatCompletionTask { completion_id, user_id }`.
3. Handler returns 303 immediately.
4. Worker loads completion, resolves user, runs `CompletionRunner::run`.

Matches the existing `ChunkAndEmbedTask` shape; nothing new.

---

## 9. Security & auth

- Every `/chat*` route gates on `RequireUser`. Thread rows scoped to `user_id`; `ChatThreadManager` filters by user in every query.
- Tool calls inside the engine pass the *thread owner* as `user` to `Tool::call`. Tools already use `user` for anything sensitive (nothing sensitive yet, but the plumbing is there).
- Cancellation: only the thread owner can cancel.
- **Prompt-injection surface:** documents returned by `fs_cat` / `search_documents` are untrusted content being fed to the LLM as tool results. Acceptable for a single-user admin chat; flag for review before any multi-tenant or delegated-access expansion.

---

## 10. What's explicitly NOT in scope

- Editing or regenerating prior messages / branching conversations.
- File/image attachments in user messages.
- Streaming `thinking` blocks (defer until Claude's extended-thinking is worth surfacing).
- Multi-user thread sharing or admin visibility into other users' chats.
- Rate limiting (add when we see actual abuse).
- Cost tracking beyond `input_tokens`/`output_tokens` (enough for a dashboard later).
- Per-user tool restrictions (ACLs). Flag: `fs_cat` currently has no scoping — all users see all docs. Fine for now; the chat app inherits that.
- Client-side optimistic rendering. HTMX form-submit → 303 → re-render is good enough.

---

## 11. Open questions

1. **Thread titles** — auto-generate from first user message with a cheap second Claude call (py does this), or just keep `"New chat"` until the user renames? Defer, go with latter for Phase 0.
2. **History truncation** — at some token budget we'll need to summarise old turns. Not a Phase 0–2 concern.
3. **Tool schema surface** — do we expose the raw `input_schema` from our `Tool` trait to Claude, or trim it (e.g. strip descriptions, add chat-specific prompts)? Default: raw, see what quality looks like, tune after.
4. **`AsyncToolExecution` (Phase 3)** — the py repo's trick for tools that take minutes. Our current tools are all sub-second. Park until a slow tool exists.

---

## 12. Phase 0 acceptance (hello-world)

- Migrations land for all three tables.
- `ChatThread`, `ChatCompletion`, `ChatMessage` models with struct-patch.
- `ChatThreadManager` with `create_thread`, `load_thread`, `list_threads`, `send_user_message`.
- `CompletionRunner::run` doing a non-streaming rig call, no tools, persisting an `assistant` text message.
- Pages: `/chat` (thread list + new button), `/chat/:id` (message list + input form).
- POST `/chat/:id/messages` dispatches synchronously (no task yet), redirects back.
- Integration test: create thread → send message → assert assistant reply exists on reload.

Small, honest, and sets up everything else.
