//! Seed binary: populates a branch database with demo users, tags, and the
//! markdown corpus under `fixtures/seed/`. See `docs/dx/seeding.md`
//! for the full flow (sentinel refs, passes, idempotency).

use std::collections::HashMap;

use pack_app::auth::{ApiKey, User, UserPatch};
use pack_app::db::types::Email;
use pack_app::db::Database;
use pack_app::fs::tags::{parse as parse_tag, TagDefinition};
use pack_app::fs::FsNode;
use pack_app::fs::FsPath;

struct UserSeed {
    email: &'static str,
    name: &'static str,
    is_admin: bool,
}

const USERS: &[UserSeed] = &[UserSeed {
    email: "al@krondor.org",
    name: "Al",
    is_admin: true,
}];

struct TagSeed {
    name: &'static str,
    color: &'static str,
    description: &'static str,
}

const TAGS: &[TagSeed] = &[
    TagSeed {
        name: "reading",
        color: "#8b5cf6",
        description: "Books, essays, long-form reading.",
    },
    TagSeed {
        name: "coffee",
        color: "#92400e",
        description: "Brewing, dialling, cafés, beans.",
    },
    TagSeed {
        name: "recipes",
        color: "#f59e0b",
        description: "Cooking, baking, brewing — anything with steps.",
    },
    TagSeed {
        name: "rust",
        color: "#f97316",
        description: "Rust language, idioms, crates.",
    },
    TagSeed {
        name: "architecture",
        color: "#64748b",
        description: "Systems shape — services, runtime, boundaries.",
    },
    TagSeed {
        name: "postgres",
        color: "#336791",
        description: "PostgreSQL — internals, queries, operations.",
    },
    TagSeed {
        name: "debugging",
        color: "#dc2626",
        description: "War stories, root-cause notes, incident post-mortems.",
    },
    TagSeed {
        name: "ambient",
        color: "#6366f1",
        description: "Ambient and drone music — listening notes.",
    },
    TagSeed {
        name: "philosophy",
        color: "#14b8a6",
        description: "Philosophy of language, mind, ethics.",
    },
    TagSeed {
        name: "travel",
        color: "#10b981",
        description: "Trips, walks, places.",
    },
];

struct DocSeed {
    path: &'static str,
    content: &'static str,
    tags: &'static [&'static str],
}

/// Corpus of demo-quality markdown docs shipped with the seed.
///
/// Source markdown lives under `fixtures/seed/notes/**` at the repo root.
/// Cross-references are encoded in the source as `{{REF:/path/to/doc.md}}`
/// sentinels and substituted with `ref:doc:<uuid>` after first-pass writes.
const CORPUS: &[DocSeed] = &[
    // A published user skill: the app serves it to agents as an MCP prompt.
    DocSeed {
        path: "/reading-log.skill.md",
        content: include_str!("../../../fixtures/seed/notes/reading-log.skill.md"),
        tags: &[],
    },
    DocSeed {
        path: "/intro.md",
        content: include_str!("../../../fixtures/seed/notes/intro.md"),
        tags: &["reading"],
    },
    DocSeed {
        path: "/reading-log-2026.md",
        content: include_str!("../../../fixtures/seed/notes/reading-log-2026.md"),
        tags: &["reading"],
    },
    DocSeed {
        path: "/notes/coffee/v60-dial.md",
        content: include_str!("../../../fixtures/seed/notes/notes/coffee/v60-dial.md"),
        tags: &["coffee", "recipes"],
    },
    DocSeed {
        path: "/notes/coffee/tea-switch.md",
        content: include_str!("../../../fixtures/seed/notes/notes/coffee/tea-switch.md"),
        tags: &["coffee"],
    },
    DocSeed {
        path: "/recipes/bread/overnight-boule.md",
        content: include_str!("../../../fixtures/seed/notes/recipes/bread/overnight-boule.md"),
        tags: &["recipes"],
    },
    DocSeed {
        path: "/notes/rust/async-cancellation.md",
        content: include_str!("../../../fixtures/seed/notes/notes/rust/async-cancellation.md"),
        tags: &["rust", "architecture"],
    },
    DocSeed {
        path: "/notes/rust/service-traits.md",
        content: include_str!("../../../fixtures/seed/notes/notes/rust/service-traits.md"),
        tags: &["rust", "architecture"],
    },
    DocSeed {
        path: "/notes/postgres/mvcc-notes.md",
        content: include_str!("../../../fixtures/seed/notes/notes/postgres/mvcc-notes.md"),
        tags: &["postgres", "debugging"],
    },
    DocSeed {
        path: "/notes/postgres/tuning-recipes.md",
        content: include_str!("../../../fixtures/seed/notes/notes/postgres/tuning-recipes.md"),
        tags: &["postgres", "recipes"],
    },
    DocSeed {
        path: "/debugging/war-stories/the-missing-index.md",
        content: include_str!(
            "../../../fixtures/seed/notes/debugging/war-stories/the-missing-index.md"
        ),
        tags: &["debugging", "postgres"],
    },
    DocSeed {
        path: "/notes/ambient/listening-log.md",
        content: include_str!("../../../fixtures/seed/notes/notes/ambient/listening-log.md"),
        tags: &["ambient"],
    },
    DocSeed {
        path: "/notes/ambient/eno-oblique-strategies.md",
        content: include_str!(
            "../../../fixtures/seed/notes/notes/ambient/eno-oblique-strategies.md"
        ),
        tags: &["ambient", "philosophy"],
    },
    DocSeed {
        path: "/travel/japan/tokyo-coffee-2025.md",
        content: include_str!("../../../fixtures/seed/notes/travel/japan/tokyo-coffee-2025.md"),
        tags: &["travel", "coffee"],
    },
    DocSeed {
        path: "/travel/portugal/lisbon-walks.md",
        content: include_str!("../../../fixtures/seed/notes/travel/portugal/lisbon-walks.md"),
        tags: &["travel"],
    },
    DocSeed {
        path: "/philosophy/wittgenstein/language-games.md",
        content: include_str!(
            "../../../fixtures/seed/notes/philosophy/wittgenstein/language-games.md"
        ),
        tags: &["philosophy"],
    },
];

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();

    let database_url = std::env::var("DATABASE_URL").expect("DATABASE_URL must be set");

    let db = Database::connect(&database_url)
        .await
        .expect("failed to connect to database");

    db.migrate().await.expect("failed to run migrations");

    if let Err(e) = run(&db).await {
        tracing::error!("seeding failed: {e}");
        std::process::exit(1);
    }
    tracing::info!("seeding complete");
}

async fn run(db: &Database) -> anyhow::Result<()> {
    seed_users(db).await?;
    // Seed tags + corpus under the first admin user's pack.
    let admin = USERS
        .iter()
        .find(|u| u.is_admin)
        .expect("at least one admin seed user");
    let user_id = User::find_by_email(&Email::parse(admin.email).expect("valid seed email"), db)
        .await?
        .expect("seed_users just wrote this user")
        .id();
    seed_tags(db, user_id).await?;
    seed_corpus(db, user_id).await?;
    seed_dev_api_key(db, user_id).await?;
    Ok(())
}

/// The variable `bin/db.sh` passes the dev API key in.
const DEV_API_KEY_VAR: &str = "PACK_DEV_API_KEY";

/// Give the admin the API key named by `PACK_DEV_API_KEY`, so a local agent
/// can reach this database's app over `/mcp` without a login (`make
/// mcp-dev`). Only `bin/db.sh` sets the variable; without it no key is made.
async fn seed_dev_api_key(db: &Database, user_id: uuid::Uuid) -> anyhow::Result<()> {
    let Ok(token) = std::env::var(DEV_API_KEY_VAR) else {
        return Ok(());
    };
    anyhow::ensure!(
        token.starts_with("pk_"),
        "{DEV_API_KEY_VAR} must start with pk_"
    );
    ApiKey::ensure(db, user_id, "local dev (seed)", &token).await?;
    tracing::info!("dev api key ready");
    Ok(())
}

async fn seed_users(db: &Database) -> anyhow::Result<()> {
    for seed in USERS {
        let patch = UserPatch {
            name: Some(seed.name.into()),
            is_admin: Some(seed.is_admin),
        };

        let email = Email::parse(seed.email).expect("valid seed email");
        match User::find_by_email(&email, db).await? {
            Some(existing) => {
                if existing.name() != seed.name || existing.is_admin() != seed.is_admin {
                    tracing::info!(email = seed.email, "updating user");
                    existing.patch(patch, db).await?;
                } else {
                    tracing::info!(email = seed.email, "user unchanged, skipping");
                }
                if seed.is_admin {
                    User::approve(
                        User::find_by_email(&email, db)
                            .await?
                            .expect("just-updated user")
                            .id(),
                        db,
                    )
                    .await?;
                }
            }
            None => {
                tracing::info!(email = seed.email, "creating user");
                let user = User::create(&email, seed.name, db).await?;
                let id = user.id();
                user.patch(patch, db).await?;
                if seed.is_admin {
                    User::approve(id, db).await?;
                }
            }
        }
    }

    Ok(())
}

async fn seed_tags(db: &Database, user_id: uuid::Uuid) -> anyhow::Result<()> {
    let existing: std::collections::HashSet<String> = TagDefinition::list(user_id, db)
        .await?
        .into_iter()
        .map(|t| t.name().to_string())
        .collect();

    for tag in TAGS {
        if existing.contains(tag.name) {
            tracing::info!(tag = tag.name, "tag exists, skipping");
            continue;
        }
        tracing::info!(tag = tag.name, "creating tag");
        TagDefinition::create(
            &parse_tag(tag.name).expect("valid seed tag name"),
            tag.color,
            Some(tag.description),
            user_id,
            db,
        )
        .await?;
    }

    Ok(())
}

async fn seed_corpus(db: &Database, user_id: uuid::Uuid) -> anyhow::Result<()> {
    // Pass 1 — write each doc with sentinels intact, collect path -> uuid map.
    let mut ids: HashMap<&'static str, uuid::Uuid> = HashMap::new();
    for doc in CORPUS {
        let path =
            FsPath::new(doc.path).map_err(|e| anyhow::anyhow!("bad path {}: {e}", doc.path))?;
        let node = FsNode::write(db, &path, Some(doc.content), user_id).await?;
        ids.insert(doc.path, node.id());
        tracing::info!(path = doc.path, id = %node.id(), "wrote doc (pass 1)");
    }

    // Pass 2 — substitute {{REF:/...}} sentinels with `ref:doc:<uuid>` and
    // re-write any doc whose content actually changed.
    for doc in CORPUS {
        let resolved = substitute_refs(doc.content, &ids);
        if resolved == doc.content {
            continue;
        }
        let path =
            FsPath::new(doc.path).map_err(|e| anyhow::anyhow!("bad path {}: {e}", doc.path))?;
        FsNode::write(db, &path, Some(&resolved), user_id).await?;
        tracing::info!(path = doc.path, "rewrote doc with resolved refs (pass 2)");
    }

    // Pass 3 — tag assignment. Requires tag_definition rows from seed_tags.
    for doc in CORPUS {
        let id = ids[doc.path];
        let tags: Vec<_> = doc
            .tags
            .iter()
            .map(|s| parse_tag(s).expect("valid seed tag name"))
            .collect();
        FsNode::set_tags(db, id, &tags, user_id).await?;
    }

    // No indexing pass: every write above left its document in the index
    // backlog, and the app's drain picks it up on its next tick.

    tracing::info!(count = CORPUS.len(), "corpus seeded");
    Ok(())
}

fn substitute_refs(content: &str, ids: &HashMap<&'static str, uuid::Uuid>) -> String {
    let mut out = content.to_string();
    for (path, id) in ids {
        let sentinel = format!("{{{{REF:{path}}}}}");
        let replacement = format!("ref:doc:{id}");
        out = out.replace(&sentinel, &replacement);
    }
    out
}
