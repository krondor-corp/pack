//! `pack hook …` — the commands a coding agent's hooks run. Installed by
//! `pack agent install`; they read the agent's hook event on stdin.

pub mod prompt;

use crate::cli::op::command_enum;

command_enum! {
    #[derive(clap::Subcommand)]
    pub enum HookCommand {
        /// On a user message: search Pack and print matching passages
        Prompt(prompt::Prompt),
    }
}
