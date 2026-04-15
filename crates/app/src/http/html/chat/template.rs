use askama::Template;
use chrono::{DateTime, Utc};
use uuid::Uuid;

use pack_core::database::models::ContentPart;

// Askama resolves custom filters (e.g. `{{ x|markdown }}`) via a `filters`
// module visible at the derive site. Bring the sibling module into scope.
#[allow(unused_imports)]
use super::filters;

#[derive(Template)]
#[template(path = "pages/chat/index.html")]
pub struct IndexTemplate {
    pub threads: Vec<ThreadSummary>,
}

/// Fragment: recent threads list, rendered into the chat drawer lazily when
/// the user opens the drawer. Same shape the `thread_row.html` partial expects.
#[derive(Template)]
#[template(path = "partials/chat/recent_list.html")]
pub struct RecentListTemplate {
    pub threads: Vec<ThreadSummary>,
}

pub struct ThreadSummary {
    pub id: Uuid,
    pub title: String,
    pub updated_at: DateTime<Utc>,
}

#[derive(Template)]
#[template(path = "pages/chat/thread.html")]
pub struct ThreadTemplate {
    pub thread_id: Uuid,
    pub title: String,
    pub messages: Vec<MessageView>,
}

/// Fragment-only template for the message list. Pushed over SSE whenever a
/// chat event fires for this thread, so the UI can swap the list in place.
#[derive(Template)]
#[template(path = "partials/chat/message_list.html")]
pub struct MessageListTemplate {
    pub messages: Vec<MessageView>,
}

/// Fragment-only: OOB-swapped span that updates the drawer row's title
/// text when `thread_title` lands a new label.
#[derive(Template)]
#[template(path = "partials/chat/thread_title_fragment.html")]
pub struct ThreadTitleFragmentTemplate {
    pub thread_id: Uuid,
    pub title: String,
}

pub struct MessageView {
    pub role: String,
    pub parts: Vec<PartView>,
    pub created_at: DateTime<Utc>,
}

/// One content block, flattened for template rendering. `kind` drives the
/// switch in `partials/chat/message.html`: `text`, `tool_use`, or
/// `tool_result`. Unused fields are empty strings / false so the template
/// can read them unconditionally.
pub struct PartView {
    pub kind: &'static str,
    pub text: String,
    pub tool_name: String,
    pub tool_input: String,
    pub is_error: bool,
}

impl PartView {
    pub fn from_parts(parts: &[ContentPart]) -> Vec<Self> {
        parts
            .iter()
            .map(|p| match p {
                ContentPart::Text { text } => PartView {
                    kind: "text",
                    text: text.clone(),
                    tool_name: String::new(),
                    tool_input: String::new(),
                    is_error: false,
                },
                ContentPart::ToolUse { name, input, .. } => PartView {
                    kind: "tool_use",
                    text: String::new(),
                    tool_name: name.clone(),
                    tool_input: serde_json::to_string_pretty(input)
                        .unwrap_or_else(|_| input.to_string()),
                    is_error: false,
                },
                ContentPart::ToolResult {
                    content, is_error, ..
                } => PartView {
                    kind: "tool_result",
                    text: content.clone(),
                    tool_name: String::new(),
                    tool_input: String::new(),
                    is_error: *is_error,
                },
            })
            .collect()
    }
}
