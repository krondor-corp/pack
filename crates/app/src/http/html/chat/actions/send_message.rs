use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use axum::Form;
use serde::Deserialize;
use uuid::Uuid;

use crate::chat::ChatThreadManager;
use crate::http::auth::RequireUser;
use crate::state::AppState;
use crate::tasks::{ChatCompletionTask, GenerateThreadTitleTask};

#[derive(Deserialize)]
pub struct MessageForm {
    text: String,
}

pub async fn handler(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Path(thread_id): Path<Uuid>,
    Form(form): Form<MessageForm>,
) -> Response {
    let trimmed = form.text.trim();
    if trimmed.is_empty() {
        return Redirect::to(&format!("/chat/{thread_id}")).into_response();
    }

    let manager = ChatThreadManager::with_events(state.database.clone(), state.events.clone());
    let model = state.ai.completion.model.clone();
    match manager
        .send_user_message(thread_id, user.id(), trimmed.to_string(), &model)
        .await
    {
        Ok((_msg, completion)) => {
            let task = ChatCompletionTask::new(completion.id(), user.id());
            if let Err(e) = state.tasks.push(task).await {
                tracing::error!(
                    error = %e,
                    completion_id = %completion.id(),
                    "failed to enqueue chat_completion task"
                );
                return toast_error_response(
                    "Chat failed",
                    "Could not enqueue the completion job — your message was saved but no reply will come. Try again.",
                );
            }
            // Fire-and-forget title generation — worker is idempotent and
            // skips if the thread has already been titled. Enqueue on every
            // message send rather than trying to detect "first message" here;
            // the worker's default-title check is the single source of truth.
            let title_task = GenerateThreadTitleTask::new(thread_id, user.id());
            if let Err(e) = state.tasks.push(title_task).await {
                tracing::error!(
                    error = %e,
                    %thread_id,
                    "failed to enqueue thread_title task"
                );
            }
            Redirect::to(&format!("/chat/{thread_id}")).into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, "send_user_message failed");
            toast_error_response(
                "Chat failed",
                "Your message couldn't be saved. Check the connection and try again.",
            )
        }
    }
}

/// 204 + `HX-Trigger` toast payload. 204 tells htmx to skip the swap so the
/// composer/thread view stays intact; the trigger fires `window.toast(...)`
/// via the global listener wired by integration's toast.js.
fn toast_error_response(title: &str, body: &str) -> Response {
    let payload = serde_json::json!({
        "toast": { "level": "error", "title": title, "body": body }
    })
    .to_string();
    (
        StatusCode::NO_CONTENT,
        [("HX-Trigger", payload.as_str())],
    )
        .into_response()
}
