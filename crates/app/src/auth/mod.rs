//! The auth subject: users, API keys, session/bearer extractors, and the
//! OAuth + device-code login flows.

pub mod api_key;
pub mod device;
mod extract;
mod google;
mod logout;
pub mod user;

pub use api_key::ApiKey;
pub use extract::{router, Caller, Claims, OptionalUser, RequireAdmin, RequireUser};
pub use user::{User, UserListItem, UserPatch};
