use askama::Template;
use axum::extract::{Query, State};
use axum::response::{Html, IntoResponse};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use crate::database::models::UserListItem;
use crate::http::auth::RequireAdmin;
use crate::http::html::{is_htmx, wrap_bare};
use crate::state::AppState;

const SPARKLINE_BUCKET_MIN: i64 = 5;
const SPARKLINE_BUCKETS: usize = 12; // 12 * 5min = 1h
const RECENT_FAILURE_LIMIT: i64 = 50;

#[derive(Deserialize)]
pub struct JobsFilter {
    user_id: Option<Uuid>,
}

#[derive(Template)]
#[template(path = "pages/admin/jobs.html")]
struct AdminJobsTemplate {
    summary: Vec<SummaryRow>,
    totals_by_status: Vec<(String, i64)>,
    failures: Vec<FailureRow>,
    users: Vec<UserOption>,
    selected_user: Option<Uuid>,
    total_jobs: i64,
}

struct SummaryRow {
    job_type: String,
    pending: i64,
    queued: i64,
    running: i64,
    done: i64,
    failed: i64,
    killed: i64,
    last_seen: Option<String>,
    spark_points: String, // space-separated "x,y" for polyline
    spark_max: i64,
}

struct FailureRow {
    job_type: String,
    status: String,
    attempts: i32,
    max_attempts: i32,
    run_at: String,
    error: String,
    detail: Option<String>,
}

struct UserOption {
    id: Uuid,
    email: String,
    selected: bool,
}

#[derive(sqlx::FromRow)]
struct CountRow {
    job_type: String,
    status: String,
    count: i64,
    last_seen: Option<DateTime<Utc>>,
}

#[derive(sqlx::FromRow)]
struct ThroughputRow {
    job_type: String,
    bucket: DateTime<Utc>,
    count: i64,
}

#[derive(sqlx::FromRow)]
struct RawFailure {
    job_type: String,
    status: String,
    attempts: i32,
    max_attempts: i32,
    run_at: DateTime<Utc>,
    last_result: Option<Value>,
    job: Vec<u8>,
}

pub async fn handler(
    RequireAdmin(_admin): RequireAdmin,
    State(state): State<AppState>,
    Query(filter): Query<JobsFilter>,
    request: axum::http::Request<axum::body::Body>,
) -> impl IntoResponse {
    let db = &*state.database;
    let selected_user = filter.user_id;

    // --- counts by (job_type, status)
    let count_sql = if selected_user.is_some() {
        scoped_count_sql()
    } else {
        global_count_sql()
    };
    let mut count_q = sqlx::query_as::<_, CountRow>(count_sql);
    if let Some(uid) = selected_user {
        count_q = count_q.bind(uid);
    }
    let counts: Vec<CountRow> = count_q.fetch_all(db).await.unwrap_or_default();

    // --- completion throughput (last hour)
    let throughput_sql = if selected_user.is_some() {
        scoped_throughput_sql()
    } else {
        global_throughput_sql()
    };
    let mut thr_q = sqlx::query_as::<_, ThroughputRow>(throughput_sql);
    if let Some(uid) = selected_user {
        thr_q = thr_q.bind(uid);
    }
    let throughput: Vec<ThroughputRow> = thr_q.fetch_all(db).await.unwrap_or_default();

    // --- recent failures
    let failures_sql = if selected_user.is_some() {
        scoped_failures_sql()
    } else {
        global_failures_sql()
    };
    let mut fail_q = sqlx::query_as::<_, RawFailure>(failures_sql);
    if let Some(uid) = selected_user {
        fail_q = fail_q.bind(uid);
    }
    fail_q = fail_q.bind(RECENT_FAILURE_LIMIT);
    let raw_failures: Vec<RawFailure> = fail_q.fetch_all(db).await.unwrap_or_default();

    // --- assemble per-type summary
    let summary = build_summary(counts, throughput);
    let totals_by_status = totals(&summary);
    let total_jobs = totals_by_status.iter().map(|(_, n)| n).sum();

    let failures: Vec<FailureRow> = raw_failures.into_iter().map(to_failure_view).collect();

    // --- user options for filter
    let users = crate::database::models::User::list(&state.database)
        .await
        .unwrap_or_default();
    let users = users
        .into_iter()
        .map(|u: UserListItem| UserOption {
            selected: Some(u.id()) == selected_user,
            id: u.id(),
            email: u.email().to_string(),
        })
        .collect();

    let tmpl = AdminJobsTemplate {
        summary,
        totals_by_status,
        failures,
        users,
        selected_user,
        total_jobs,
    };
    let html = tmpl.render().unwrap_or_default();

    if is_htmx(&request) {
        return Html(html).into_response();
    }
    Html(wrap_bare("Admin · Jobs", html)).into_response()
}

fn build_summary(counts: Vec<CountRow>, throughput: Vec<ThroughputRow>) -> Vec<SummaryRow> {
    use std::collections::BTreeMap;

    let mut by_type: BTreeMap<String, SummaryRow> = BTreeMap::new();

    for c in counts {
        let row = by_type
            .entry(c.job_type.clone())
            .or_insert_with(|| SummaryRow {
                job_type: c.job_type.clone(),
                pending: 0,
                queued: 0,
                running: 0,
                done: 0,
                failed: 0,
                killed: 0,
                last_seen: None,
                spark_points: String::new(),
                spark_max: 0,
            });
        match c.status.as_str() {
            "Pending" => row.pending += c.count,
            "Queued" => row.queued += c.count,
            "Running" => row.running += c.count,
            "Done" => row.done += c.count,
            "Failed" => row.failed += c.count,
            "Killed" => row.killed += c.count,
            _ => {}
        }
        if let Some(ts) = c.last_seen {
            let fmt = ts.format("%Y-%m-%d %H:%M UTC").to_string();
            match &row.last_seen {
                Some(existing) if existing.as_str() > fmt.as_str() => {}
                _ => row.last_seen = Some(fmt),
            }
        }
    }

    // bucket throughput into fixed-width spark arrays
    let mut spark: std::collections::HashMap<String, [i64; SPARKLINE_BUCKETS]> =
        std::collections::HashMap::new();
    let now = Utc::now();
    for t in throughput {
        let minutes_ago = (now - t.bucket).num_minutes();
        if minutes_ago < 0 || minutes_ago >= (SPARKLINE_BUCKETS as i64 * SPARKLINE_BUCKET_MIN) {
            continue;
        }
        let idx = (SPARKLINE_BUCKETS as i64 - 1 - (minutes_ago / SPARKLINE_BUCKET_MIN)) as usize;
        if idx >= SPARKLINE_BUCKETS {
            continue;
        }
        let arr = spark.entry(t.job_type).or_insert([0i64; SPARKLINE_BUCKETS]);
        arr[idx] += t.count;
    }

    for (job_type, row) in by_type.iter_mut() {
        if let Some(arr) = spark.get(job_type) {
            let max = *arr.iter().max().unwrap_or(&0);
            row.spark_max = max;
            if max > 0 {
                let w = 120.0_f32;
                let h = 24.0_f32;
                let step = w / ((SPARKLINE_BUCKETS - 1) as f32).max(1.0);
                let points: Vec<String> = arr
                    .iter()
                    .enumerate()
                    .map(|(i, v)| {
                        let x = (i as f32) * step;
                        let y = h - ((*v as f32) / (max as f32)) * h;
                        format!("{x:.1},{y:.1}")
                    })
                    .collect();
                row.spark_points = points.join(" ");
            }
        }
    }

    by_type.into_values().collect()
}

fn totals(summary: &[SummaryRow]) -> Vec<(String, i64)> {
    let mut pending = 0i64;
    let mut queued = 0i64;
    let mut running = 0i64;
    let mut done = 0i64;
    let mut failed = 0i64;
    let mut killed = 0i64;
    for r in summary {
        pending += r.pending;
        queued += r.queued;
        running += r.running;
        done += r.done;
        failed += r.failed;
        killed += r.killed;
    }
    vec![
        ("Pending".to_string(), pending),
        ("Queued".to_string(), queued),
        ("Running".to_string(), running),
        ("Done".to_string(), done),
        ("Failed".to_string(), failed),
        ("Killed".to_string(), killed),
    ]
}

fn to_failure_view(raw: RawFailure) -> FailureRow {
    let error = raw
        .last_result
        .as_ref()
        .and_then(|v| v.get("Err").or_else(|| v.get("error")))
        .and_then(|v| v.as_str().map(String::from).or_else(|| Some(v.to_string())))
        .unwrap_or_else(|| "(no error detail)".to_string());
    FailureRow {
        job_type: raw.job_type.clone(),
        status: raw.status,
        attempts: raw.attempts,
        max_attempts: raw.max_attempts,
        run_at: raw.run_at.format("%Y-%m-%d %H:%M:%S UTC").to_string(),
        error,
        detail: extract_detail(&raw.job_type, &raw.job),
    }
}

fn extract_detail(job_type: &str, job_bytes: &[u8]) -> Option<String> {
    let value: Value = serde_json::from_slice(job_bytes).ok()?;
    if job_type.contains("ChunkAndEmbedTask") {
        let id = value.get("fs_node_id")?.as_str()?;
        let short: String = id.chars().take(8).collect();
        return Some(format!("fs_node {short}…"));
    }
    if let Some(uid) = value.get("user_id").and_then(|v| v.as_str()) {
        let short: String = uid.chars().take(8).collect();
        return Some(format!("user {short}…"));
    }
    None
}

fn global_count_sql() -> &'static str {
    "SELECT job_type, status, COUNT(*) AS count, MAX(run_at) AS last_seen \
     FROM apalis.jobs \
     GROUP BY job_type, status"
}

fn scoped_count_sql() -> &'static str {
    "SELECT j.job_type, j.status, COUNT(*) AS count, MAX(j.run_at) AS last_seen \
     FROM apalis.jobs j \
     LEFT JOIN fs_node fs ON fs.id = NULLIF(j.job->>'fs_node_id', '')::uuid \
     WHERE NULLIF(j.job->>'user_id', '')::uuid = $1 OR fs.user_id = $1 \
     GROUP BY j.job_type, j.status"
}

fn global_throughput_sql() -> &'static str {
    "SELECT job_type, date_trunc('minute', done_at) \
         - make_interval(mins => EXTRACT(MINUTE FROM done_at)::int % 5) AS bucket, \
         COUNT(*) AS count \
     FROM apalis.jobs \
     WHERE done_at > now() - interval '1 hour' \
     GROUP BY job_type, bucket"
}

fn scoped_throughput_sql() -> &'static str {
    "SELECT j.job_type, date_trunc('minute', j.done_at) \
         - make_interval(mins => EXTRACT(MINUTE FROM j.done_at)::int % 5) AS bucket, \
         COUNT(*) AS count \
     FROM apalis.jobs j \
     LEFT JOIN fs_node fs ON fs.id = NULLIF(j.job->>'fs_node_id', '')::uuid \
     WHERE j.done_at > now() - interval '1 hour' \
       AND (NULLIF(j.job->>'user_id', '')::uuid = $1 OR fs.user_id = $1) \
     GROUP BY j.job_type, bucket"
}

fn global_failures_sql() -> &'static str {
    "SELECT job_type, status, attempts, max_attempts, run_at, last_result, job \
     FROM apalis.jobs \
     WHERE status IN ('Failed', 'Killed') \
     ORDER BY run_at DESC LIMIT $1"
}

fn scoped_failures_sql() -> &'static str {
    "SELECT j.job_type, j.status, j.attempts, j.max_attempts, j.run_at, \
            j.last_result, j.job \
     FROM apalis.jobs j \
     LEFT JOIN fs_node fs ON fs.id = NULLIF(j.job->>'fs_node_id', '')::uuid \
     WHERE j.status IN ('Failed', 'Killed') \
       AND (NULLIF(j.job->>'user_id', '')::uuid = $1 OR fs.user_id = $1) \
     ORDER BY j.run_at DESC LIMIT $2"
}
