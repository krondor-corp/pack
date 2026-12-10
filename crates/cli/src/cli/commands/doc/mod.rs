//! `pack doc …` — read, browse, create, organize and edit documents.
//!
//! A `<document>` argument is a path or an id; an id survives a rename.

pub mod cp;
pub mod create;
pub mod get;
pub mod insert;
pub mod list;
pub mod ls;
pub mod mkdir;
pub mod mv;
pub mod patch;
pub mod replace;
pub mod rm;
pub mod section;
pub mod update;

use crate::cli::op::command_enum;

command_enum! {
    #[derive(clap::Subcommand)]
    pub enum DocCommand {
        /// Read a document
        Get(get::Get),
        /// List documents, one page at a time
        List(list::List),
        /// Browse a folder
        Ls(ls::Ls),
        /// Create a document (a taken path is refused)
        Create(create::Create),
        /// Change a document's tags or lock state
        Update(update::Update),
        /// Create a folder
        Mkdir(mkdir::Mkdir),
        /// Move or rename a document or folder
        Mv(mv::Mv),
        /// Copy a document
        Cp(cp::Cp),
        /// Remove a document or folder
        Rm(rm::Rm),
        /// Replace a snippet of a document
        Patch(patch::Patch),
        /// Replace a document's whole content
        Replace(replace::Replace),
        /// Insert text into a document
        Insert(insert::Insert),
        /// Rewrite or delete the section under a heading
        Section(section::Section),
    }
}
