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
    #[arg(long, global = true, env = "PACK_ENDPOINT")]
    pub endpoint: Option<String>,

    /// API key bearer token (overrides config + PACK_API_KEY)
    #[arg(long, global = true, env = "PACK_API_KEY")]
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
