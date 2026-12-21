use std::net::SocketAddr;
use std::sync::Arc;

use crate::fs::refs::{DocResolver, DocSearch, RefEntity, RefRegistry, RefSearchRegistry};
use axum::extract::FromRef;

use crate::ai_ml::{Ai, AiSetupError};
use crate::config::{AuthConfig, Config};
use crate::db::Database;
use crate::events::EventBus;
use crate::fs::sync::DocSyncManager;
use crate::server::http::auth::device::DeviceStore;
use crate::server::http::mcp::McpServer;
use crate::server::procedures::{self, ProcedureRegistry};

#[derive(Clone)]
pub struct AppState {
    pub database: Database,
    pub listen_address: SocketAddr,
    pub host_name: String,
    pub auth: AuthConfig,
    pub service_secret: String,
    pub docs_url: Option<String>,
    pub events: EventBus,
    pub sync: DocSyncManager,
    pub ai: Ai,
    pub mcp: McpServer,
    pub procedures: ProcedureRegistry,
    pub device: DeviceStore,
    pub refs: Arc<RefRegistry>,
    pub ref_search: Arc<RefSearchRegistry>,
}

#[derive(Debug, thiserror::Error)]
pub enum AppStateSetupError {
    #[error("database setup failed: {0}")]
    Database(#[from] crate::db::DatabaseSetupError),
    #[error("ai setup failed: {0}")]
    Ai(#[from] AiSetupError),
}

impl AppState {
    pub async fn from_config(config: &Config) -> Result<Self, AppStateSetupError> {
        let database = Database::connect(&config.database_url).await?;
        database.migrate().await?;
        let events = EventBus::new(256);
        let sync = DocSyncManager::new(database.clone(), events.clone());
        let ai = Ai::from_config(config)?;

        let mut refs = RefRegistry::new();
        refs.register(RefEntity::Doc, Box::new(DocResolver::new(database.clone())));

        let mut ref_search = RefSearchRegistry::new();
        ref_search.register(RefEntity::Doc, Box::new(DocSearch::new(database.clone())));

        // Procedures are the single definition, registered once. The /rpc
        // transport serves them all raw; the MCP server exposes an opt-in
        // catalogue of them as tools to agents.
        let procedures = procedures::registry();
        let mcp = McpServer::new(
            procedures.clone(),
            &[
                pack_api::auth::whoami::NAME,
                pack_api::documents::get::NAME,
                pack_api::documents::list::NAME,
                pack_api::documents::ls::NAME,
                pack_api::search::documents::NAME,
                pack_api::search::chunks::NAME,
                pack_api::documents::create::NAME,
                // update_document carries tags and lock state: agents freeze
                // finalized docs with `locked: true`.
                pack_api::documents::update::NAME,
                pack_api::documents::mkdir::NAME,
                pack_api::documents::mv::NAME,
                pack_api::documents::copy::NAME,
                pack_api::documents::rm::NAME,
                pack_api::documents::patch::NAME,
                pack_api::documents::replace::NAME,
                pack_api::documents::insert::NAME,
                pack_api::documents::section::NAME,
                // list_skills tells an agent what skills exist and whether
                // each is served; set_skill names and describes one.
                pack_api::skills::list::NAME,
                pack_api::skills::set::NAME,
                pack_api::tags::list::NAME,
                // get_tags pairs with update_document's replace-semantics
                // `tags`: agents read a node's tags before replacing them.
                pack_api::tags::get::NAME,
            ],
        );

        Ok(Self {
            database,
            listen_address: config.listen_address,
            host_name: config.host_name.clone(),
            auth: config.auth.clone(),
            service_secret: config.service_secret.clone(),
            docs_url: config.docs_url.clone(),
            events,
            sync,
            ai,
            mcp,
            procedures,
            device: DeviceStore::new(),
            refs: Arc::new(refs),
            ref_search: Arc::new(ref_search),
        })
    }
}

impl FromRef<AppState> for Database {
    fn from_ref(state: &AppState) -> Self {
        state.database.clone()
    }
}
