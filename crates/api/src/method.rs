//! Procedure method names — the JSON-RPC `method` strings, shared by the
//! server registry and clients so the two never drift.

pub const PING: &str = "ping";
pub const FS_LS: &str = "fs_ls";
pub const FS_CAT: &str = "fs_cat";
pub const FS_STAT: &str = "fs_stat";
pub const FS_FIND_BY_TAGS: &str = "fs_find_by_tags";
pub const FS_WRITE: &str = "fs_write";
pub const FS_EDIT: &str = "fs_edit";
pub const FS_RM: &str = "fs_rm";
pub const SEARCH_DOCUMENTS: &str = "search_documents";
pub const LIST_TAGS: &str = "list_tags";
pub const GET_TAGS: &str = "get_tags";
pub const CREATE_TAG: &str = "create_tag";
pub const SET_TAGS: &str = "set_tags";
