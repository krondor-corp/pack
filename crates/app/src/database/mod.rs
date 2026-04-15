pub mod models {
    pub use pack_core::database::models::{
        ApiKey, ChatCompletion, ChatCompletionPatch, ChatCompletionStatus, ChatError, ChatMessage,
        ChatMessageRole, ChatThread, ChatThreadPatch, ContentPart, User, UserListItem, UserPatch,
    };
}

// Re-export Database from pack-core for use across the app
pub use pack_core::database::{Database, DatabaseSetupError};
