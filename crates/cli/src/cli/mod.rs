pub mod commands;
pub mod config;
pub mod ctx;
pub mod op;
pub mod ui;

use clap::Parser;

use commands::{
    cat, edit, find_by_tags, list_tags, login, ls, ping, rm, search, set_tags, stat, version, write,
};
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

    #[command(subcommand)]
    pub command: Command,
}

command_enum! {
    #[derive(clap::Subcommand)]
    pub enum Command {
        /// Health check — returns pong and your identity
        Ping(ping::Ping),
        /// List a directory
        Ls(ls::Ls),
        /// Read a document
        Cat(cat::Cat),
        /// Show a path's metadata (no content)
        Stat(stat::Stat),
        /// Find documents by tag overlap
        FindByTags(find_by_tags::FindByTags),
        /// Create or overwrite a document
        Write(write::Write),
        /// Replace a unique substring in a document
        Edit(edit::Edit),
        /// Delete a document
        Rm(rm::Rm),
        /// Semantic search over indexed documents
        Search(search::Search),
        /// List tag definitions
        ListTags(list_tags::ListTags),
        /// Replace the tag set on a document
        SetTags(set_tags::SetTags),
        /// Log in via device authorization (opens a browser to approve)
        Login(login::Login),
        /// Print version information
        Version(version::Version),
    }
}
