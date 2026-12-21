pub mod commands;
pub mod config;
pub mod ctx;
pub mod op;
pub mod ui;

use clap::Parser;

use commands::{agent, auth, doc, hook, search, tags, version};
use op::command_enum;

#[derive(Parser)]
#[command(
    name = "pack",
    about = "Command-line client for the Pack RPC surface",
    version,
    disable_help_subcommand = true
)]
pub struct Cli {
    /// Server base URL (overrides config + PACK_ENDPOINT)
    #[arg(long, global = true, env = "PACK_ENDPOINT", hide_env_values = true)]
    pub endpoint: Option<String>,

    /// API key bearer token (overrides config + PACK_API_KEY)
    #[arg(long, global = true, env = "PACK_API_KEY", hide_env_values = true)]
    pub api_key: Option<String>,

    /// Plain output — no color or symbols on status lines (for scripts)
    #[arg(long, global = true)]
    pub plain: bool,

    #[command(subcommand)]
    pub command: Command,
}

command_enum! {
    #[derive(clap::Subcommand)]
    pub enum Command {
        /// Connect a coding agent to Pack (install or remove its hooks)
        #[command(subcommand)]
        Agent(agent::AgentCommand),
        /// Log in and inspect the current identity
        #[command(subcommand)]
        Auth(auth::AuthCommand),
        /// Read, browse, create, organize and edit documents
        #[command(subcommand)]
        Doc(doc::DocCommand),
        /// Tag registry operations
        #[command(subcommand)]
        Tags(tags::TagsCommand),
        /// Entry points a coding agent's hooks call; not run by hand
        #[command(subcommand)]
        Hook(hook::HookCommand),
        /// Search documents, or their passages with --chunks
        Search(search::Search),
        /// Print version information
        Version(version::Version),
    }
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::Cli;

    /// Help must never echo an env var's value (`[env: PACK_API_KEY=pk_…]`):
    /// agents run `--help` and the key lands in their transcripts. Every arg
    /// read from the environment, anywhere in the tree, hides its value.
    #[test]
    fn env_args_hide_their_values() {
        fn walk(cmd: &clap::Command, path: &str) {
            for arg in cmd.get_arguments() {
                if arg.get_env().is_some() {
                    assert!(
                        arg.is_hide_env_values_set(),
                        "`{path} --{}` reads {:?} but shows its value in help; add hide_env_values = true",
                        arg.get_id(),
                        arg.get_env().unwrap(),
                    );
                }
            }
            for sub in cmd.get_subcommands() {
                walk(sub, &format!("{path} {}", sub.get_name()));
            }
        }
        walk(&Cli::command(), "pack");
    }
}
