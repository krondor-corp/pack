//! `whoami` — the authenticated caller's identity. No input beyond the
//! resolved user, so it also serves as the transport-wiring smoke test.

use async_trait::async_trait;
use serde_json::{json, Value};

use pack_api::auth::WhoAmIOutput;

use crate::server::procedures::{Ctx, Procedure, ProcedureError};

pub use pack_api::auth::WhoAmI;

#[async_trait]
impl Procedure for WhoAmI {
    fn description() -> &'static str {
        "Returns the authenticated caller's identity: email, name, admin flag, \
         and approval status."
    }

    fn input_schema() -> Value {
        json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false,
        })
    }

    async fn run(self, ctx: &Ctx<'_>) -> Result<WhoAmIOutput, ProcedureError> {
        Ok(WhoAmIOutput {
            email: ctx.user.email().to_string(),
            name: ctx.user.name().to_string(),
            is_admin: ctx.user.is_admin(),
            approved: ctx.user.is_approved(),
        })
    }
}
