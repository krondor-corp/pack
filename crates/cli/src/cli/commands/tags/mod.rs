//! `pack tags …` — tag registry operations.

pub mod list;

use crate::cli::op::command_enum;

command_enum! {
    #[derive(clap::Subcommand)]
    pub enum TagsCommand {
        /// List tag definitions
        List(list::List),
    }
}
