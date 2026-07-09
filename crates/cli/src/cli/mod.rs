pub mod commands;
pub mod config;
pub mod ctx;
pub mod op;
pub mod ui;

use clap::Parser;

use commands::{auth, fs, search, tags, version};
use op::command_enum;

#[derive(Parser)]
#[command(
    name = "pack",
    about = "Command-line client for the Pack RPC surface",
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
        /// Log in and inspect the current identity
        #[command(subcommand)]
        Auth(auth::AuthCommand),
        /// pg-fs operations (read, write, list, tag-filter)
        #[command(subcommand)]
        Fs(fs::FsCommand),
        /// Tag registry operations
        #[command(subcommand)]
        Tags(tags::TagsCommand),
        /// Semantic search over indexed documents
        Search(search::Search),
        /// Print version information
        Version(version::Version),
    }
}
