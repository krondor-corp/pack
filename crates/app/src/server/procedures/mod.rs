//! Procedures: the transport-neutral core of a callable operation.
//!
//! A procedure is a concrete struct with concrete `Input`/`Output` types and a
//! single `run`. It knows nothing about HTTP, JSON-RPC framing, or MCP — it's
//! just the minimal `params -> result` logic. Transports wrap it:
//!
//!   - `http::rpc`  exposes procedures as plain JSON-RPC methods (raw result).
//!   - `http::mcp`  wraps the same procedures as MCP tools (adds the
//!     `content`/`structuredContent`/`isError` envelope) via the blanket
//!     `impl<P: Procedure> Tool for P`.
//!
//! Object safety: [`Procedure`] has associated types so it isn't object-safe.
//! The blanket [`ErasedProcedure`] impl erases the types to `Value -> Value` so
//! procedures can live behind `dyn` in a registry and be dispatched by name.

pub mod auth;
pub mod documents;
pub mod search;
pub mod skills;
pub mod tags;
pub mod workspace;

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::auth::{ApiKey, User};
pub use pack_api::Method;

use crate::fs::tags::Tag;
use crate::state::AppState;

/// Per-call context. Bundles the authenticated principal and shared app state
/// so procedures depend on neither the transport nor the extractor types.
///
/// `api_key` is `Some` only when the caller authenticated with an API key
/// (bearer token); session-cookie callers have `None`. Procedures use it for
/// tag write-stamping — see `ApiKey::tag_names`.
pub struct Ctx<'a> {
    pub user: &'a User,
    pub state: &'a AppState,
    pub api_key: Option<&'a ApiKey>,
}

impl Ctx<'_> {
    /// The API-key write-stamp, applied by every tag-mutating procedure:
    /// a key scoped to profile tags carries them onto each write through it,
    /// so an agent can't forget to label its project. Merges the key's tags
    /// into `names`, sorted and deduped. Session callers pass through as-is.
    pub fn stamp_tags(&self, mut names: Vec<Tag>) -> Vec<Tag> {
        if let Some(key) = self.api_key {
            names.extend(key.tag_names());
        }
        names.sort();
        names.dedup();
        names
    }

    /// True when the caller's API key carries stampable tags.
    pub fn has_stamp(&self) -> bool {
        self.api_key.is_some_and(|k| !k.tags().is_empty())
    }
}

/// Error from a procedure. `code()` maps to JSON-RPC error codes at the
/// transport boundary; `Failed` covers domain failures (not found, conflict, …)
/// in the implementation-defined server-error range.
#[derive(Debug, thiserror::Error)]
pub enum ProcedureError {
    #[error("invalid params: {0}")]
    InvalidParams(String),
    #[error("{0}")]
    Failed(String),
    #[error("internal: {0}")]
    Internal(String),
}

/// Render pg-fs errors as soft (`isError`/`-32000`) procedure failures —
/// the transport adapter owns how domain errors read on the wire.
impl From<crate::fs::FsError> for ProcedureError {
    fn from(e: crate::fs::FsError) -> Self {
        use crate::fs::FsError;
        let msg = match e {
            FsError::NotFound(m) => format!("not found: {m}"),
            FsError::NotADocument(m) => format!("not a document: {m}"),
            FsError::NotAFolder(m) => format!("not a folder: {m}"),
            FsError::NotEmpty(m) => format!("not empty: {m}"),
            FsError::AlreadyExists(m) => format!("already exists: {m}"),
            FsError::InvalidPath(m) => format!("invalid path: {m}"),
            FsError::Locked(m) => {
                format!("locked: {m} — unlock it first (update_document with locked: false)")
            }
            other => format!("fs error: {other}"),
        };
        ProcedureError::Failed(msg)
    }
}

impl From<crate::fs::sync::SyncError> for ProcedureError {
    fn from(e: crate::fs::sync::SyncError) -> Self {
        use crate::fs::sync::SyncError;
        match e {
            SyncError::Fs(e) => e.into(),
            SyncError::Refused(reason) => ProcedureError::Failed(reason),
            SyncError::Locked(id) => ProcedureError::Failed(format!(
                "locked: document {id} — unlock it first (update_document with locked: false)"
            )),
            other => ProcedureError::Failed(other.to_string()),
        }
    }
}

/// Parse a `tags` param into proof-carrying [`Tag`]s, rendering failures as
/// `InvalidParams` (`-32602`) — a malformed tag name is a caller mistake.
pub(in crate::server::procedures) fn parse_tags(
    raw: Vec<String>,
) -> Result<Vec<Tag>, ProcedureError> {
    raw.into_iter()
        .map(|r| {
            crate::fs::tags::parse(&r)
                .map_err(|e| ProcedureError::InvalidParams(format!("invalid tag name: {e}")))
        })
        .collect()
}

/// Parse a `path` param, rendering failures as `InvalidParams` (`-32602`) —
/// a malformed path is a caller mistake, not a domain failure.
pub(in crate::server::procedures) fn parse_path(
    raw: &str,
) -> Result<crate::fs::FsPath, ProcedureError> {
    crate::fs::FsPath::new(raw)
        .map_err(|e| ProcedureError::InvalidParams(format!("invalid path: {e}")))
}

impl ProcedureError {
    pub fn code(&self) -> i32 {
        match self {
            ProcedureError::InvalidParams(_) => -32602,
            ProcedureError::Failed(_) => -32000,
            ProcedureError::Internal(_) => -32603,
        }
    }
}

/// Derive the JSON Schema for a procedure's typed `Output`, for `outputSchema`.
/// Procedures forward to this from `output_schema()`.
pub fn schema_of<T: schemars::JsonSchema>() -> Value {
    serde_json::to_value(schemars::schema_for!(T)).unwrap_or_else(|_| json!({}))
}

/// The server side of a wire [`Method`]: execution plus agent-facing
/// metadata, implemented directly on the op's input struct — the params
/// ARE the op, and `run(self, ctx)` consumes them.
#[async_trait]
pub trait Procedure: Method + 'static {
    fn description() -> &'static str;
    fn input_schema() -> Value;
    fn output_schema() -> Option<Value> {
        Some(schema_of::<Self::Output>())
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<Self::Output, ProcedureError>;
}

/// Zero-sized adapter that lets a [`Procedure`] (whose instances are
/// per-call inputs) live behind `dyn ErasedProcedure` in the registry.
struct Shim<P>(std::marker::PhantomData<fn() -> P>);

/// Object-safe view of a [`Procedure`]: untyped `Value -> Value`, so procedures
/// can be stored behind `dyn` and dispatched by name. Provided automatically
/// for every `Procedure` — you never implement this by hand.
#[async_trait]
pub trait ErasedProcedure: Send + Sync {
    fn name(&self) -> &'static str;
    fn description(&self) -> &'static str;
    fn input_schema(&self) -> Value;
    fn output_schema(&self) -> Option<Value>;
    async fn invoke(&self, ctx: &Ctx<'_>, params: Value) -> Result<Value, ProcedureError>;
}

#[async_trait]
impl<P: Procedure> ErasedProcedure for Shim<P> {
    fn name(&self) -> &'static str {
        P::NAME
    }
    fn description(&self) -> &'static str {
        P::description()
    }
    fn input_schema(&self) -> Value {
        P::input_schema()
    }
    fn output_schema(&self) -> Option<Value> {
        P::output_schema()
    }

    async fn invoke(&self, ctx: &Ctx<'_>, params: Value) -> Result<Value, ProcedureError> {
        // Absent params arrive as null; coerce to `{}` so zero/optional-field
        // input structs deserialize cleanly.
        let params = if params.is_null() {
            Value::Object(serde_json::Map::new())
        } else {
            params
        };
        let input: P = serde_json::from_value(params)
            .map_err(|e| ProcedureError::InvalidParams(e.to_string()))?;
        let output = input.run(ctx).await?;
        serde_json::to_value(output).map_err(|e| ProcedureError::Internal(e.to_string()))
    }
}

/// Name-indexed catalog of procedures, shared by every transport.
#[derive(Default, Clone)]
pub struct ProcedureRegistry {
    procs: Arc<HashMap<&'static str, Arc<dyn ErasedProcedure>>>,
}

impl ProcedureRegistry {
    pub fn builder() -> ProcedureRegistryBuilder {
        ProcedureRegistryBuilder::default()
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn ErasedProcedure>> {
        self.procs.get(name).cloned()
    }

    /// Metadata for every procedure, sorted by name — `{name, description,
    /// inputSchema, outputSchema?}`. Used by transports to advertise methods.
    pub fn list(&self) -> Vec<Value> {
        let mut entries: Vec<_> = self.procs.values().collect();
        entries.sort_by_key(|p| p.name());
        entries
            .into_iter()
            .map(|p| {
                let mut spec = json!({
                    "name": p.name(),
                    "description": p.description(),
                    "inputSchema": p.input_schema(),
                });
                if let Some(output) = p.output_schema() {
                    spec["outputSchema"] = output;
                }
                spec
            })
            .collect()
    }
}

/// The canonical set of procedures, registered once. Both transports build
/// their catalog from this: `/rpc` over the `ProcedureRegistry` directly, and
/// `/mcp` over the same procedures wrapped as `Tool`s.
pub fn registry() -> ProcedureRegistry {
    ProcedureRegistry::builder()
        .with::<auth::whoami::WhoAmI>()
        .with::<documents::get::GetDocument>()
        .with::<documents::list::ListDocuments>()
        .with::<documents::ls::Ls>()
        .with::<documents::create::CreateDocument>()
        .with::<documents::update::UpdateDocument>()
        .with::<documents::mkdir::Mkdir>()
        .with::<documents::mv::Mv>()
        .with::<documents::copy::CopyDocument>()
        .with::<documents::rm::Rm>()
        .with::<documents::patch::PatchDocumentContent>()
        .with::<documents::replace::ReplaceDocumentContent>()
        .with::<documents::insert::InsertDocumentContent>()
        .with::<documents::section::ReplaceDocumentSection>()
        .with::<search::documents::SearchDocuments>()
        .with::<search::chunks::SearchChunks>()
        .with::<skills::list::ListSkills>()
        .with::<skills::set::SetSkill>()
        .with::<tags::list::ListTags>()
        .with::<tags::get::GetTags>()
        .with::<tags::create::CreateTag>()
        .with::<workspace::tree::GetTree>()
        .with::<workspace::versions::ListDocumentVersions>()
        .with::<workspace::versions::RestoreDocumentVersion>()
        .with::<workspace::backlinks::ListDocumentBacklinks>()
        .with::<workspace::chunks::ListDocumentChunks>()
        .build()
}

#[derive(Default)]
pub struct ProcedureRegistryBuilder {
    procs: HashMap<&'static str, Arc<dyn ErasedProcedure>>,
}

impl ProcedureRegistryBuilder {
    pub fn with<P: Procedure>(mut self) -> Self {
        self.procs.insert(
            P::NAME,
            Arc::new(Shim::<P>(std::marker::PhantomData)) as Arc<dyn ErasedProcedure>,
        );
        self
    }

    pub fn build(self) -> ProcedureRegistry {
        ProcedureRegistry {
            procs: Arc::new(self.procs),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::procedures::auth::whoami::WhoAmI;

    #[test]
    fn error_codes_map_to_jsonrpc() {
        assert_eq!(ProcedureError::InvalidParams("x".into()).code(), -32602);
        assert_eq!(ProcedureError::Failed("x".into()).code(), -32000);
        assert_eq!(ProcedureError::Internal("x".into()).code(), -32603);
    }

    #[test]
    fn registry_lists_procedure_metadata() {
        let registry = ProcedureRegistry::builder().with::<WhoAmI>().build();
        let list = registry.list();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0]["name"], "whoami");
        assert_eq!(list[0]["inputSchema"]["type"], "object");
        assert!(list[0]["outputSchema"].is_object());
        assert!(registry.get("whoami").is_some());
        assert!(registry.get("nope").is_none());
    }
}
