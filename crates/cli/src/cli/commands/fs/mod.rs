//! `pack fs …` — pg-fs operations (read, write, list, tag-filter).

pub mod cat;
pub mod edit;
pub mod find_by_tags;
pub mod ls;
pub mod rm;
pub mod stat;
pub mod write;

use crate::cli::op::command_enum;

command_enum! {
    #[derive(clap::Subcommand)]
    pub enum FsCommand {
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
    }
}
