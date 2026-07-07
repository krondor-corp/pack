pub mod events;

use std::convert::Infallible;

use crate::server::http::auth::RequireUser;
use crate::server::sse::events::Scope;
use crate::state::AppState;
use axum::extract::State;
use axum::response::sse::{Event, Sse};
use axum::routing::get;
use axum::{Extension, Router};
use futures::stream::{Stream, StreamExt};
use tokio::sync::watch;
use tokio_stream::wrappers::BroadcastStream;

pub fn router() -> Router<AppState> {
    Router::new().route("/", get(events))
}

async fn events(
    RequireUser(user): RequireUser,
    State(state): State<AppState>,
    Extension(mut shutdown_rx): Extension<watch::Receiver<()>>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let rx = state.events.subscribe();
    let user_id = user.id();

    /* Terminate the stream when the shutdown signal fires. Without this, the
    stream never ends during server shutdown (the broadcast sender lives in
    AppState, held by every handler), so axum's graceful_shutdown waits out
    the full 30s force-exit timeout. See T-053. */
    let stream = BroadcastStream::new(rx)
        .take_until(async move {
            let _ = shutdown_rx.changed().await;
        })
        .filter_map(move |msg| {
            let envelope_opt = msg.ok();
            let user_id = user_id;
            async move {
                let envelope = envelope_opt?;

                match &envelope.scope {
                    Scope::Broadcast => {}
                    Scope::User(id) => {
                        if user_id != *id {
                            return None;
                        }
                    }
                }

                let json = serde_json::to_string(&envelope.event).ok()?;
                Some(Ok(Event::default().data(json)))
            }
        });

    Sse::new(stream).keep_alive(
        axum::response::sse::KeepAlive::new()
            .interval(std::time::Duration::from_secs(15))
            .text("ping"),
    )
}
