//! `ping` — minimal reference procedure. Concrete `Input`/`Output` structs,
//! no dependencies beyond the authenticated user. Serves as the template for
//! real procedures and proves the transport wiring end to end.

use async_trait::async_trait;
use serde_json::{json, Value};

use pack_api::ping::{PingInput, PingOutput};

use super::{schema_of, Ctx, Procedure, ProcedureError};

pub struct Ping;

impl Ping {
    /// The wire name — referenced by the MCP catalogue and by other
    /// procedures' descriptions, so it lives in one place.
    pub const NAME: &'static str = "ping";
}

#[async_trait]
impl Procedure for Ping {
    type Input = PingInput;
    type Output = PingOutput;

    fn name(&self) -> &'static str {
        Self::NAME
    }

    fn description(&self) -> &'static str {
        "Returns pong and the authenticated user email."
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false,
        })
    }

    fn output_schema(&self) -> Option<Value> {
        Some(schema_of::<PingOutput>())
    }

    async fn run(&self, ctx: &Ctx<'_>, _input: PingInput) -> Result<PingOutput, ProcedureError> {
        Ok(PingOutput {
            message: "pong".to_string(),
            user: ctx.user.email().to_string(),
        })
    }
}
