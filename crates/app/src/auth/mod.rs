//! The auth subject: users and API keys. The HTTP boundary — extractors,
//! OAuth + device-code flows — lives in `server::auth`.

pub mod api_key;
pub mod user;

pub use api_key::ApiKey;
pub use user::{User, UserListItem, UserPatch};
