use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::FromRef;
use pack_core::refs::{DocResolver, DocSearch, RefEntity, RefRegistry, RefSearchRegistry};

use crate::ai::{Ai, AiSetupError};
use crate::config::Config;
use crate::database::Database;
use crate::events::EventBus;
use crate::http::mcp::tools::{
    FsCatTool, FsEditTool, FsFindByTagsTool, FsLsTool, FsRmTool, FsStatTool, FsWriteTool,
    ListTagsTool, SearchDocumentsTool, SetTagsTool,
};
use crate::http::mcp::{PingTool, ToolRegistry};
use crate::sync::DocSyncManager;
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
    pub tools: ToolRegistry,
    pub refs: Arc<RefRegistry>,
    pub ref_search: Arc<RefSearchRegistry>,
}

#[derive(Debug, thiserror::Error)]
pub enum AppStateSetupError {
    #[error("database setup failed: {0}")]
    Database(#[from] crate::database::DatabaseSetupError),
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

        let tools = ToolRegistry::builder()
            .with(PingTool)
            .with(FsLsTool)
            .with(FsCatTool)
            .with(FsStatTool)
            .with(FsFindByTagsTool)
            .with(FsWriteTool)
            .with(FsEditTool)
            .with(FsRmTool)
            .with(SearchDocumentsTool)
            .with(ListTagsTool)
            .with(SetTagsTool)
            .build();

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
            tools,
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
