//! `pack tags …` — tag registry operations.

pub mod list;
pub mod set;

use crate::cli::op::command_enum;

command_enum! {
    #[derive(clap::Subcommand)]
    pub enum TagsCommand {
        /// List tag definitions
        List(list::List),
        /// Replace the tag set on a document
        Set(set::Set),
    }
}
