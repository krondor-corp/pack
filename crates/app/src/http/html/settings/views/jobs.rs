use askama::Template;
use axum::extract::State;
use axum::response::{Html, IntoResponse};
use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::http::auth::RequireUser;
use crate::http::html::{is_htmx, wrap_bare};
use crate::state::AppState;

#[derive(Template)]
#[template(path = "pages/settings/jobs.html")]
struct SettingsJobsTemplate {
    pending: Vec<JobRow>,
    running: Vec<JobRow>,
    recent: Vec<JobRow>,
    debounced_count: usize,
}

struct JobRow {
    job_type: String,
    status: String,
    attempts: i32,
    run_at: String,
    done_at: Option<String>,
    detail: Option<String>,
}

#[derive(sqlx::FromRow)]
struct RawJob {
    job_type: String,
    status: String,
    attempts: i32,
    run_at: DateTime<Utc>,
    done_at: Option<DateTime<Utc>>,
    job: Vec<u8>,
}

pub async fn handler(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    request: axum::http::Request<axum::body::Body>,
) -> impl IntoResponse {
    // Scope jobs to the caller:
    //   - tasks that embed `user_id` directly (ChatCompletionTask, GenerateThreadTitleTask)
    //   - tasks keyed off an `fs_node_id` owned by the caller (ChunkAndEmbedTask)
    // Tasks without a user anchor (KeepalivePingTask) are excluded from this view.
    let rows: Vec<RawJob> = sqlx::query_as(
        "SELECT j.job_type, j.status, j.attempts, j.run_at, j.done_at, j.job \
         FROM apalis.jobs j \
         LEFT JOIN fs_node fs \
             ON fs.id = NULLIF(j.job->>'fs_node_id', '')::uuid \
         WHERE ( \
                NULLIF(j.job->>'user_id', '')::uuid = $1 \
                OR fs.user_id = $1 \
              ) \
           AND ( \
                j.status IN ('Pending', 'Running') \
                OR (j.done_at IS NOT NULL AND j.done_at > now() - interval '1 hour') \
              ) \
         ORDER BY \
            CASE j.status WHEN 'Running' THEN 0 WHEN 'Pending' THEN 1 ELSE 2 END, \
            j.run_at DESC \
         LIMIT 100",
    )
    .bind(user.id())
    .fetch_all(&*state.database)
    .await
    .unwrap_or_default();

    let mut pending = Vec::new();
    let mut running = Vec::new();
    let mut recent = Vec::new();

    for raw in rows {
        let row = to_view(raw);
        match row.status.as_str() {
            "Running" => running.push(row),
            "Pending" => pending.push(row),
            _ => recent.push(row),
        }
    }

    let debounced_count = 0; // TODO: chunker to expose TaskProducer::pending_chunk_embeds()

    let tmpl = SettingsJobsTemplate {
        pending,
        running,
        recent,
        debounced_count,
    };
    let html = tmpl.render().unwrap_or_default();

    if is_htmx(&request) {
        return Html(html).into_response();
    }
    Html(wrap_bare("Settings · Jobs", html)).into_response()
}

fn to_view(raw: RawJob) -> JobRow {
    let run_at = raw.run_at.format("%Y-%m-%d %H:%M:%S UTC").to_string();
    let done_at = raw
        .done_at
        .map(|t| t.format("%Y-%m-%d %H:%M:%S UTC").to_string());
    let detail = extract_detail(&raw.job_type, &raw.job);
    JobRow {
        job_type: raw.job_type,
        status: raw.status,
        attempts: raw.attempts,
        run_at,
        done_at,
        detail,
    }
}

fn extract_detail(job_type: &str, job_bytes: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(job_bytes).ok()?;
    if job_type.contains("ChunkAndEmbedTask") {
        let id = value.get("fs_node_id")?.as_str()?;
        let short: String = id.chars().take(8).collect();
        return Some(format!("fs_node {short}…"));
    }
    None
}
