//! Per-invocation context: the resolved endpoint + API key + a blocking HTTP
//! client, plus the JSON-RPC call helpers every command uses.

use std::time::Duration;

use reqwest::blocking::Client;
use serde_json::{json, Value};

use crate::cli::config;
use crate::cli::Cli;

// The production app. Dev overrides via --endpoint / PACK_ENDPOINT / the
// config file (precedence in that order, resolved in `Ctx::load`).
const DEFAULT_ENDPOINT: &str = "https://app.pack.krondor.org";

pub struct Ctx {
    pub endpoint: String,
    pub api_key: Option<String>,
    http: Client,
}

#[derive(Debug, thiserror::Error)]
pub enum CtxError {
    #[error("{0}")]
    Config(#[from] config::ConfigError),
    #[error("building http client: {0}")]
    Client(reqwest::Error),
}

impl Ctx {
    /// Resolve endpoint + key with precedence flags > env > config file.
    /// (clap already folds `--endpoint`/`PACK_ENDPOINT` into `cli.endpoint`.)
    pub fn load(cli: &Cli) -> Result<Self, CtxError> {
        let file = config::load()?;
        let endpoint = cli
            .endpoint
            .clone()
            .or(file.endpoint)
            .unwrap_or_else(|| DEFAULT_ENDPOINT.to_string());
        let api_key = cli.api_key.clone().or(file.api_key);
        let http = Client::builder().build().map_err(CtxError::Client)?;
        Ok(Ctx {
            endpoint,
            api_key,
            http,
        })
    }

    /// POST a JSON-RPC 2.0 request to `{endpoint}/rpc`, returning `result`.
    /// Gives up after `timeout` when one is set.
    fn call_within(
        &self,
        method: &str,
        params: Value,
        timeout: Option<Duration>,
    ) -> Result<Value, RpcError> {
        let url = format!("{}/rpc", self.endpoint.trim_end_matches('/'));
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });

        let mut req = self.http.post(&url).json(&body);
        if let Some(key) = &self.api_key {
            req = req.bearer_auth(key);
        }
        if let Some(timeout) = timeout {
            req = req.timeout(timeout);
        }

        let resp = req.send().map_err(RpcError::Transport)?;
        let status = resp.status();
        if status.as_u16() == 401 {
            return Err(RpcError::Unauthorized);
        }

        let envelope: Value = resp.json().map_err(RpcError::Transport)?;
        if let Some(err) = envelope.get("error").filter(|e| !e.is_null()) {
            return Err(RpcError::Rpc {
                code: err.get("code").and_then(Value::as_i64).unwrap_or(0),
                message: err
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown error")
                    .to_string(),
            });
        }
        if !status.is_success() {
            return Err(RpcError::Status(status.as_u16()));
        }
        Ok(envelope.get("result").cloned().unwrap_or(Value::Null))
    }

    /// POST a JSON body to an arbitrary path (for non-RPC endpoints like the
    /// device-auth flow) and return the parsed JSON response.
    pub fn post_json(&self, path: &str, body: Value) -> Result<Value, RpcError> {
        let url = format!("{}{}", self.endpoint.trim_end_matches('/'), path);
        let mut req = self.http.post(&url).json(&body);
        if let Some(key) = &self.api_key {
            req = req.bearer_auth(key);
        }
        let resp = req.send().map_err(RpcError::Transport)?;
        let status = resp.status();
        if !status.is_success() {
            return Err(RpcError::Status(status.as_u16()));
        }
        resp.json().map_err(RpcError::Transport)
    }

    /// Typed call over a `pack_api::Method` contract: the method name and the
    /// output type both come from `M`, so a call can't name one method and
    /// send another's params.
    pub fn call_typed<M: pack_api::Method>(&self, input: &M) -> Result<M::Output, RpcError> {
        self.call_typed_within(input, None)
    }

    /// As [`Ctx::call_typed`], giving up after `timeout` when one is set. For
    /// callers that must not hold their host up, like an agent hook.
    pub fn call_typed_within<M: pack_api::Method>(
        &self,
        input: &M,
        timeout: Option<Duration>,
    ) -> Result<M::Output, RpcError> {
        let params = serde_json::to_value(input).map_err(RpcError::Encode)?;
        let result = self.call_within(M::NAME, params, timeout)?;
        serde_json::from_value(result).map_err(RpcError::Decode)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RpcError {
    #[error("request failed: {0}")]
    Transport(reqwest::Error),
    #[error("not authenticated — set --api-key or run `pack login`")]
    Unauthorized,
    #[error("server returned HTTP {0}")]
    Status(u16),
    #[error("rpc error {code}: {message}")]
    Rpc { code: i64, message: String },
    #[error("encoding request: {0}")]
    Encode(serde_json::Error),
    #[error("decoding response: {0}")]
    Decode(serde_json::Error),
}
