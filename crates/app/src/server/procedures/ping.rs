//! `ping` — minimal reference procedure. Concrete `Input`/`Output` structs,
//! no dependencies beyond the authenticated user. Serves as the template for
//! real procedures and proves the transport wiring end to end.

use async_trait::async_trait;
use serde_json::{json, Value};

use pack_api::ping::PingOutput;

use super::{Ctx, Procedure, ProcedureError};

pub use pack_api::ping::Ping;

#[async_trait]
impl Procedure for Ping {
    fn description() -> &'static str {
        "Returns pong and the authenticated user email."
    }

    fn input_schema() -> Value {
        json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false,
        })
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<PingOutput, ProcedureError> {
        Ok(PingOutput {
            message: "pong".to_string(),
            user: ctx.user.email().to_string(),
        })
    }
}
