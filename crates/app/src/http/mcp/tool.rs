//! Trait + registry for MCP tools.
//!
//! Each tool impls [`Tool`], is registered at app boot, and dispatched by
//! [`ToolRegistry::call`] when a client invokes `tools/call`.

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{json, Value};

use crate::database::models::User;
use crate::state::AppState;

/// Error returned by a tool. `code` maps to JSON-RPC error codes at the
/// handler boundary; `-32602` for invalid arguments, `-32603` for internal.
#[derive(Debug, thiserror::Error)]
pub enum ToolError {
    #[error("invalid arguments: {0}")]
    InvalidArgs(String),
    #[error("internal: {0}")]
    Internal(String),
}

impl ToolError {
    pub fn code(&self) -> i32 {
        match self {
            ToolError::InvalidArgs(_) => -32602,
            ToolError::Internal(_) => -32603,
        }
    }
}

#[async_trait]
pub trait Tool: Send + Sync {
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    fn input_schema(&self) -> Value;
    async fn call(&self, user: &User, args: &Value, state: &AppState) -> Result<Value, ToolError>;
}

/// Registry of all tools available to MCP clients on this server.
#[derive(Default, Clone)]
pub struct ToolRegistry {
    tools: Arc<HashMap<String, Arc<dyn Tool>>>,
}

impl ToolRegistry {
    pub fn builder() -> ToolRegistryBuilder {
        ToolRegistryBuilder::default()
    }

    pub fn list(&self) -> Vec<Value> {
        let mut entries: Vec<_> = self.tools.values().collect();
        entries.sort_by_key(|t| t.name().to_string());
        entries
            .into_iter()
            .map(|t| {
                json!({
                    "name": t.name(),
                    "description": t.description(),
                    "inputSchema": t.input_schema(),
                })
            })
            .collect()
    }

    /// Flat view of tools suitable for binding into model-facing tool definitions
    /// (e.g. rig `ToolDefinition`). Sorted by name to match `list` ordering.
    pub fn specs(&self) -> Vec<ToolSpec> {
        let mut entries: Vec<_> = self.tools.values().collect();
        entries.sort_by_key(|t| t.name().to_string());
        entries
            .into_iter()
            .map(|t| ToolSpec {
                name: t.name().to_string(),
                description: t.description().to_string(),
                schema: t.input_schema(),
            })
            .collect()
    }

    pub async fn call(
        &self,
        name: &str,
        user: &User,
        args: &Value,
        state: &AppState,
    ) -> Result<Value, ToolError> {
        let tool = self
            .tools
            .get(name)
            .ok_or_else(|| ToolError::InvalidArgs(format!("unknown tool: {name}")))?;
        tool.call(user, args, state).await
    }
}

/// Plain-data summary of a registered tool. Used by adapters (e.g. chat ↔ rig)
/// that need tool metadata without coupling to the `Tool` trait's async surface.
#[derive(Debug, Clone)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub schema: Value,
}

#[derive(Default)]
pub struct ToolRegistryBuilder {
    tools: HashMap<String, Arc<dyn Tool>>,
}

impl ToolRegistryBuilder {
    pub fn with<T: Tool + 'static>(mut self, tool: T) -> Self {
        self.tools.insert(tool.name().to_string(), Arc::new(tool));
        self
    }

    pub fn build(self) -> ToolRegistry {
        ToolRegistry {
            tools: Arc::new(self.tools),
        }
    }
}

/// Hello-world tool that echoes the authenticated user's email.
pub struct PingTool;

#[async_trait]
impl Tool for PingTool {
    fn name(&self) -> &str {
        "ping"
    }

    fn description(&self) -> &str {
        "Returns pong and the authenticated user email."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false,
        })
    }

    async fn call(
        &self,
        user: &User,
        _args: &Value,
        _state: &AppState,
    ) -> Result<Value, ToolError> {
        Ok(json!({
            "content": [
                { "type": "text", "text": format!("pong — {}", user.email()) }
            ],
            "isError": false,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_lists_registered_tools_sorted() {
        let registry = ToolRegistry::builder().with(PingTool).build();
        let list = registry.list();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0]["name"], "ping");
        assert_eq!(list[0]["inputSchema"]["type"], "object");
    }

    #[test]
    fn tool_error_codes() {
        assert_eq!(ToolError::InvalidArgs("x".into()).code(), -32602);
        assert_eq!(ToolError::Internal("x".into()).code(), -32603);
    }

    #[test]
    fn registry_rejects_unknown_tool() {
        let registry = ToolRegistry::builder().with(PingTool).build();
        assert!(registry.tools.get("not-a-tool").is_none());
        assert!(registry.tools.contains_key("ping"));
    }
}
