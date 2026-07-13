//! `pack auth …` — log in and inspect the current identity.

pub mod login;
pub mod whoami;

use crate::cli::op::command_enum;

command_enum! {
    #[derive(clap::Subcommand)]
    pub enum AuthCommand {
        /// Log in via device authorization (opens a browser to approve)
        Login(login::Login),
        /// Print the authenticated caller's identity
        Whoami(whoami::Whoami),
    }
}
