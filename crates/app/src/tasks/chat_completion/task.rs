//! `ChatCompletionTask` — drive a pending `ChatCompletion` through its
//! tool-use loop on the Apalis queue.
//!
//! The heavy lifting lives in [`CompletionRunner`]. This task is a thin
//! Apalis wrapper: load the user, hand the runner the full [`AppState`],
//! swallow runtime errors.
//!
//! Why errors are swallowed rather than returned: `CompletionRunner::run`
//! already persists `Failed` + `error_kind` + `error_message` onto the
//! `chat_completion` row when the loop blows up. If we returned the error
//! to Apalis, the default retry policy would re-drive the completion,
//! duplicate assistant messages, and stomp the terminal row. Log once,
//! let the UI read the persisted failure via SSE.

use apalis::prelude::*;
use apalis_postgres::PostgresStorage;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::chat::CompletionRunner;
use crate::database::models::User;
use crate::database::Database;
use crate::state::AppState;
use crate::tasks::{Task, TaskContext};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatCompletionTask {
    pub completion_id: Uuid,
    pub user_id: Uuid,
}

impl ChatCompletionTask {
    pub fn new(completion_id: Uuid, user_id: Uuid) -> Self {
        Self {
            completion_id,
            user_id,
        }
    }
}

impl Task for ChatCompletionTask {
    const WORKER_NAME: &'static str = "chat_completion";

    fn register(monitor: Monitor, ctx: &TaskContext) -> Monitor {
        let pool = (*ctx.db).clone();
        let state = ctx.state.clone();
        monitor.register(move |_| {
            let storage: PostgresStorage<ChatCompletionTask> = PostgresStorage::new(&pool);
            WorkerBuilder::new(Self::WORKER_NAME)
                .backend(storage)
                .data(state.clone())
                .build(run)
        })
    }

    async fn push(self, db: &Database) -> Result<(), anyhow::Error> {
        let mut storage: PostgresStorage<ChatCompletionTask> = PostgresStorage::new(db);
        storage.push(self).await?;
        Ok(())
    }
}

async fn run(task: ChatCompletionTask, state: Data<AppState>) {
    let completion_id = task.completion_id;
    let user = match User::find_by_id(task.user_id, &state.database).await {
        Ok(Some(u)) => u,
        Ok(None) => {
            tracing::error!(
                user_id = %task.user_id,
                %completion_id,
                "chat_completion task: user not found, skipping"
            );
            return;
        }
        Err(e) => {
            tracing::error!(
                error = %e,
                user_id = %task.user_id,
                %completion_id,
                "chat_completion task: failed to load user"
            );
            return;
        }
    };

    let runner = CompletionRunner::new(&state);
    if let Err(e) = runner.run(completion_id, &user).await {
        tracing::error!(
            error = %e,
            %completion_id,
            "chat_completion task: runner returned error (already persisted onto row)"
        );
    }
}
