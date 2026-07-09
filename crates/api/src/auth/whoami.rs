//! `whoami` wire contract: method name, input, and output.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const NAME: &str = "whoami";

/// The authenticated caller's identity — no input.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct WhoAmI {}

impl crate::Method for WhoAmI {
    const NAME: &'static str = NAME;
    type Output = WhoAmIOutput;
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WhoAmIOutput {
    pub email: String,
    pub name: String,
    pub is_admin: bool,
    /// True once an admin has approved the account.
    pub approved: bool,
}
