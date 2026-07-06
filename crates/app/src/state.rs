use std::net::SocketAddr;
use std::sync::Arc;

use crate::fs::refs::{DocResolver, DocSearch, RefEntity, RefRegistry, RefSearchRegistry};
use axum::extract::FromRef;

use crate::auth::device::DeviceStore;
use crate::config::Config;
use crate::db::Database;
use crate::events::EventBus;
use crate::fs::search::{Ai, AiSetupError};
use crate::fs::sync::DocSyncManager;
use crate::server::mcp::McpServer;
use crate::server::procedures::{self, ProcedureRegistry};
use crate::tasks::TaskProducer;

#[derive(Clone)]
pub struct AppState {
    pub database: Database,
    pub listen_address: SocketAddr,
    pub host_name: String,
    pub google_client_id: String,
    pub google_client_secret: String,
    pub service_secret: String,
    pub events: EventBus,
    pub tasks: TaskProducer,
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
        let tasks = TaskProducer::new(database.clone());
        let sync = DocSyncManager::new(database.clone(), events.clone(), tasks.clone());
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
                procedures::ping::Ping::NAME,
                procedures::fs::ls::FsLs::NAME,
                procedures::fs::cat::FsCat::NAME,
                procedures::fs::stat::FsStat::NAME,
                procedures::fs::find_by_tags::FsFindByTags::NAME,
                procedures::fs::write::FsWrite::NAME,
                procedures::fs::edit::FsEdit::NAME,
                procedures::fs::rm::FsRm::NAME,
                procedures::search::documents::SearchDocuments::NAME,
                procedures::tags::list::ListTags::NAME,
                // get_tags pairs with replace-semantics set_tags: agents must
                // read a node's current tags before replacing them.
                procedures::tags::get::GetTags::NAME,
                procedures::tags::set::SetTags::NAME,
            ],
        );

        Ok(Self {
            database,
            listen_address: config.listen_address,
            host_name: config.host_name.clone(),
            google_client_id: config.google_client_id.clone(),
            google_client_secret: config.google_client_secret.clone(),
            service_secret: config.service_secret.clone(),
            events,
            tasks,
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
