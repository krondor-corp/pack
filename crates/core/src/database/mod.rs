pub mod models;
pub mod types;

use std::ops::Deref;
use std::time::Duration;

use sqlx::postgres::{PgConnectOptions, PgPool, PgPoolOptions};
use sqlx::{ConnectOptions, Executor};
use tracing::log::LevelFilter;

/// Server-side statement timeout applied to every pooled connection. A runaway
/// query shouldn't wedge a handler indefinitely or starve the pool (T-053).
/// Generous enough for bulk embeddings and migrations — see
/// `PgPoolOptions::after_connect` usage below.
const STATEMENT_TIMEOUT_MS: u64 = 60_000;

#[derive(Clone, Debug)]
pub struct Database(PgPool);

impl Database {
    pub async fn connect(database_url: &str) -> Result<Self, DatabaseSetupError> {
        let options: PgConnectOptions = database_url
            .parse()
            .map_err(DatabaseSetupError::Unavailable)?;

        let options = options
            .log_statements(LevelFilter::Trace)
            .log_slow_statements(LevelFilter::Warn, Duration::from_millis(100));

        let pool = PgPoolOptions::new()
            .min_connections(1)
            .max_connections(16)
            .idle_timeout(Duration::from_secs(90))
            .max_lifetime(Duration::from_secs(1_800))
            .after_connect(|conn, _meta| {
                Box::pin(async move {
                    conn.execute(
                        format!("SET statement_timeout = {STATEMENT_TIMEOUT_MS}").as_str(),
                    )
                    .await?;
                    Ok(())
                })
            })
            .connect_with(options)
            .await
            .map_err(DatabaseSetupError::Unavailable)?;

        Ok(Self(pool))
    }

    pub async fn migrate(&self) -> Result<(), DatabaseSetupError> {
        sqlx::migrate!("./migrations")
            .run(&self.0)
            .await
            .map_err(DatabaseSetupError::MigrationFailed)?;
        Ok(())
    }
}

impl Deref for Database {
    type Target = PgPool;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[derive(Debug, thiserror::Error)]
pub enum DatabaseSetupError {
    #[error("migration failed: {0}")]
    MigrationFailed(sqlx::migrate::MigrateError),

    #[error("database unavailable: {0}")]
    Unavailable(sqlx::Error),
}
