---
name: pack architecture plan
description: Plan for building pack - Rust/Axum pg-fs web app with Google OAuth and PostgreSQL
type: project
---

## Pack: Context Management Platform

### What We're Building
A Rust/Axum web app that provides a hosted pg-fs (PostgreSQL filesystem) with a web UI for browsing, creating, and editing documents. Google OAuth for auth. Eventually becomes an agent context management platform.

### Key Changes from Template

1. **SQLite → PostgreSQL** (SQLx with postgres feature)
2. **Widget model → FsNode model** (port pg-fs schema)
3. **Widget pages → File browser UI** (tree view, editor, viewer)
4. **Keep**: Google OAuth, admin pages, SSE, background tasks, Askama templates
5. **Add**: Branch-based DB creation from py/ patterns
6. **Branding**: "pack" - dark/modern theme for context management

### Architecture

```
rust/
├── Cargo.toml                # Workspace
├── crates/
│   ├── app/                  # Main web app
│   │   ├── src/
│   │   │   ├── database/
│   │   │   │   └── models/
│   │   │   │       ├── user.rs      # Keep
│   │   │   │       └── fs_node.rs   # NEW: pg-fs model
│   │   │   ├── http/
│   │   │   │   └── html/
│   │   │   │       ├── admin/       # Keep (different layout)
│   │   │   │       └── files/       # NEW: file browser
│   │   │   └── ...
│   │   ├── migrations/
│   │   │   ├── 001_create_users.sql
│   │   │   └── 002_create_fs_nodes.sql  # pg-fs schema
│   │   └── templates/
│   │       ├── pages/
│   │       │   ├── admin/           # Keep
│   │       │   └── files/           # NEW: browser, editor
│   │       └── ...
│   └── pg-fs/                # Optional: standalone crate
├── bin/
│   └── db.sh                 # Branch-based DB management
└── Makefile
```

### Database Schema

Port the pg-fs `fs_node` table + triggers to SQLx PostgreSQL migrations.
Keep `users` table from existing template.
Drop `widgets` table.

### UI Pages

- `/` - Landing/login
- `/files` - File browser (tree + content view)
- `/files/*path` - View/edit specific file
- `/_admin/` - Admin dashboard (keep, separate layout)

### Branding

- Name: "pack"
- Theme: Dark mode default, modern/minimal
- Colors: Deep blue/indigo primary, subtle accents
