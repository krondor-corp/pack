pub mod http;
pub mod procedures;
pub mod sse;

use std::time::Duration;

use axum::error_handling::HandleErrorLayer;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::{BoxError, Extension, Router};
use tokio::sync::watch;
use tower::ServiceBuilder;
use tower_http::cors::{Any, CorsLayer};
use tower_http::trace::TraceLayer;

use crate::runtime;
use crate::state::AppState;

pub struct HttpServer;

/// Request-timeout budget for all non-SSE HTTP handlers. SSE streams are
/// long-lived by design and are nested before this layer is applied.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

pub fn build_router(state: AppState) -> Router {
    let cors = CorsLayer::new()
        .allow_methods(Any)
        .allow_headers(Any)
        .allow_origin(Any);

    /* SSE is nested separately so the request-timeout layer below doesn't
    apply to it — SSE streams stay open as long as the client is connected,
    and are wound down via the shutdown_rx Extension in sse::events. */
    let timeout = ServiceBuilder::new()
        .layer(HandleErrorLayer::new(|err: BoxError| async move {
            if err.is::<tower::timeout::error::Elapsed>() {
                (StatusCode::REQUEST_TIMEOUT, "request timed out").into_response()
            } else {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("middleware error: {err}"),
                )
                    .into_response()
            }
        }))
        .timeout(REQUEST_TIMEOUT);

    let non_sse = Router::new()
        .nest("/_status", http::health::router(state.clone()))
        .nest("/auth", http::auth::router(&state))
        .nest("/mcp", http::mcp::router())
        .nest("/rpc", http::rpc::router())
        .nest(http::skills::DISCOVERY_PATH, http::skills::router())
        .merge(http::html::router(state.clone()))
        .layer(timeout);

    Router::new()
        .nest("/_events", sse::router())
        .merge(non_sse)
        .with_state(state)
        .layer(cors)
        .layer(TraceLayer::new_for_http())
}

#[async_trait::async_trait]
impl runtime::Service for HttpServer {
    type State = AppState;

    async fn run(state: Self::State, mut shutdown_rx: watch::Receiver<()>) {
        let addr = state.listen_address;
        /* SSE handlers need to watch shutdown_rx so their streams end on
        signal — without this, every open /_events connection pins axum's
        graceful_shutdown until the 30s force-exit timeout. */
        let app = build_router(state).layer(Extension(shutdown_rx.clone()));

        tracing::info!("listening on {addr}");

        let listener = match tokio::net::TcpListener::bind(addr).await {
            Ok(l) => l,
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                tracing::error!(
                    "failed to bind {addr}: {e} — another process is holding the port. \
                    Free it with: lsof -ti :{} | xargs kill",
                    addr.port()
                );
                return;
            }
            Err(e) => {
                tracing::error!("failed to bind {addr}: {e}");
                return;
            }
        };

        if let Err(e) = axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = shutdown_rx.changed().await;
            })
            .await
        {
            tracing::error!("server error: {e}");
        }
    }
}
