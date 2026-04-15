#!/usr/bin/env bash
set -e

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
PROJECT_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
MIGRATIONS_DIR="$PROJECT_DIR/crates/core/migrations"

# Colors
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m'

# Configuration
PG_HOST="${PG_HOST:-localhost}"
PG_PORT="${PG_PORT:-5433}"
PG_USER="${PG_USER:-postgres}"
PG_PASSWORD="${PG_PASSWORD:-postgres}"
PROJECT_NAME="${PROJECT_NAME:-pack}"

# Derive DB name from branch
get_branch_name() {
    git -C "$PROJECT_DIR" rev-parse --abbrev-ref HEAD 2>/dev/null || echo "main"
}

sanitize() {
    echo "$1" | sed 's/[^a-zA-Z0-9]/_/g' | sed 's/__*/_/g' | sed 's/^_//;s/_$//'
}

get_db_name() {
    local branch_name
    branch_name=$(get_branch_name)
    local db_suffix
    db_suffix=$(sanitize "$branch_name")
    echo "${PROJECT_NAME}_${db_suffix}"
}

get_db_url() {
    local db_name="$1"
    echo "postgres://${PG_USER}:${PG_PASSWORD}@${PG_HOST}:${PG_PORT}/${db_name}"
}

# Check if database exists
db_exists() {
    local db_name="$1"
    PGPASSWORD="$PG_PASSWORD" psql -h "$PG_HOST" -p "$PG_PORT" -U "$PG_USER" -lqt 2>/dev/null | \
        cut -d \| -f 1 | grep -qw "$db_name"
}

# Create database if it doesn't exist
ensure_database() {
    local db_name="$1"
    if ! db_exists "$db_name"; then
        echo "Creating database: $db_name"
        PGPASSWORD="$PG_PASSWORD" createdb -h "$PG_HOST" -p "$PG_PORT" -U "$PG_USER" "$db_name" 2>/dev/null || \
            PGPASSWORD="$PG_PASSWORD" psql -h "$PG_HOST" -p "$PG_PORT" -U "$PG_USER" -c "CREATE DATABASE \"$db_name\";" 2>/dev/null
        echo -e "${GREEN}Created database: $db_name${NC}"
    else
        echo "Database exists: $db_name"
    fi
}

# Apply migrations via sqlx-cli (pure SQL, no cargo build).
# MUST run before any `cargo run` on a fresh DB — apalis-postgres uses
# `sqlx::query_file!` macros that hit the DB at compile time and fail
# with "relation apalis.jobs does not exist" against an un-migrated DB.
run_migrations() {
    local db_url="$1"
    if ! command -v sqlx >/dev/null 2>&1; then
        echo -e "${RED}sqlx-cli not found. Install: cargo install sqlx-cli --no-default-features --features postgres${NC}"
        exit 1
    fi
    echo "Applying migrations (sqlx-cli)..."
    DATABASE_URL="$db_url" sqlx migrate run --source "$MIGRATIONS_DIR"
}

# Clear stale apalis worker state left over from a crashed or force-killed
# previous instance. Runs before `cargo run --bin pack-app` on every boot so
# registration never collides on `WORKER_ALREADY_EXISTS`.
#
# The `apalis.jobs.lock_by` FK references `apalis.workers.id`, so a naive
# DELETE on workers fails if any job was mid-flight at kill time. UPDATE the
# lock_by/lock_at to NULL first — unlocked jobs go back to Pending and the
# freshly-registered workers pick them up on boot.
reset_workers() {
    local db_url="$1"
    echo "Resetting stale apalis workers..."
    PGPASSWORD="$PG_PASSWORD" psql "$db_url" -v ON_ERROR_STOP=1 <<'SQL'
\echo 'unlocking in-flight jobs:'
UPDATE apalis.jobs SET lock_by = NULL, lock_at = NULL WHERE lock_by IS NOT NULL;
\echo 'deleting stale worker rows:'
DELETE FROM apalis.workers;
SQL
}

COMMAND=""
MIGRATION_NAME=""
SQL_QUERY=""
TAB_OUTPUT=false

# Parse arguments
while [[ $# -gt 0 ]]; do
    case $1 in
    -t)
        TAB_OUTPUT=true
        shift
        ;;
    -n)
        MIGRATION_NAME="$2"
        shift 2
        ;;
    setup | reset | reset-workers | migrate | seed | query | info | clean | nuke | endpoint)
        COMMAND="$1"
        shift
        if [[ "$COMMAND" == "query" && $# -gt 0 && ! "$1" =~ ^- ]]; then
            SQL_QUERY="$1"
            shift
        fi
        ;;
    *)
        echo "Unknown option: $1"
        echo ""
        echo "Usage: $0 [command] [options]"
        echo ""
        echo "Commands:"
        echo "  setup          - Create branch database, run migrations, and seed"
        echo "  migrate        - Create a new migration file"
        echo "  seed           - Seed the database"
        echo "  reset          - Drop and recreate branch database"
        echo "  reset-workers  - Clear stale apalis worker state (safe pre-boot sweep)"
        echo "  clean          - Drop the current branch's database"
        echo "  query          - Run a SQL query against the current branch's database"
        echo "  info           - Show current database info"
        echo "  nuke           - Drop ALL project databases"
        echo ""
        echo "Options:"
        echo "  -n NAME  - Migration name (for migrate command)"
        echo "  -t       - Tab-separated output (for query command)"
        exit 1
        ;;
    esac
done

if [[ -z "$COMMAND" ]]; then
    echo "Error: No command specified"
    echo "Usage: $0 [command] — run '$0 help' for details"
    exit 1
fi

DB_NAME=$(get_db_name)
DB_URL=$(get_db_url "$DB_NAME")

case "$COMMAND" in
endpoint)
    echo "$DB_URL"
    ;;
info)
    echo "Branch:   $(get_branch_name)"
    echo "Database: $DB_NAME"
    echo "URL:      $DB_URL"
    if db_exists "$DB_NAME"; then
        echo ""
        echo "Tables:"
        PGPASSWORD="$PG_PASSWORD" psql -h "$PG_HOST" -p "$PG_PORT" -U "$PG_USER" -d "$DB_NAME" -c "\dt" 2>/dev/null || true
    else
        echo -e "${YELLOW}Database does not exist yet. Run: $0 setup${NC}"
    fi
    ;;
setup)
    echo "Setting up database..."
    ensure_database "$DB_NAME"
    run_migrations "$DB_URL"
    echo "Running seed..."
    DATABASE_URL="$DB_URL" \
        cargo run --bin seed --manifest-path "$PROJECT_DIR/Cargo.toml" -- all
    echo -e "${GREEN}Setup complete: $DB_NAME${NC}"
    ;;
migrate)
    echo "Creating migration..."
    if [[ -z "$MIGRATION_NAME" ]]; then
        echo "Error: migration name required. Use: $0 migrate -n <name>"
        exit 1
    fi
    TS=$(date -u +%Y%m%d%H%M%S)
    FILENAME="${TS}_${MIGRATION_NAME}.up.sql"
    touch "$MIGRATIONS_DIR/$FILENAME"
    echo -e "${GREEN}Created: $MIGRATIONS_DIR/$FILENAME${NC}"
    echo "Edit the file, then restart the app to apply."
    ;;
seed)
    echo "Seeding database..."
    ensure_database "$DB_NAME"
    run_migrations "$DB_URL"
    DATABASE_URL="$DB_URL" \
        cargo run --bin seed --manifest-path "$PROJECT_DIR/Cargo.toml" -- all
    echo -e "${GREEN}Seeding complete${NC}"
    ;;
reset-workers)
    if ! db_exists "$DB_NAME"; then
        echo -e "${RED}Database does not exist: $DB_NAME${NC}"
        echo "Run: $0 setup"
        exit 1
    fi
    reset_workers "$DB_URL"
    echo -e "${GREEN}Workers reset${NC}"
    ;;
reset)
    echo -e "${YELLOW}Resetting database: $DB_NAME${NC}"
    if db_exists "$DB_NAME"; then
        PGPASSWORD="$PG_PASSWORD" dropdb -h "$PG_HOST" -p "$PG_PORT" -U "$PG_USER" "$DB_NAME" 2>/dev/null || \
            PGPASSWORD="$PG_PASSWORD" psql -h "$PG_HOST" -p "$PG_PORT" -U "$PG_USER" -c "DROP DATABASE \"$DB_NAME\";" 2>/dev/null
    fi
    ensure_database "$DB_NAME"
    run_migrations "$DB_URL"
    echo "Running seed..."
    DATABASE_URL="$DB_URL" \
        cargo run --bin seed --manifest-path "$PROJECT_DIR/Cargo.toml" -- all
    echo -e "${GREEN}Reset complete${NC}"
    ;;
clean)
    echo "Cleaning database: $DB_NAME"
    if db_exists "$DB_NAME"; then
        PGPASSWORD="$PG_PASSWORD" dropdb -h "$PG_HOST" -p "$PG_PORT" -U "$PG_USER" "$DB_NAME" 2>/dev/null || \
            PGPASSWORD="$PG_PASSWORD" psql -h "$PG_HOST" -p "$PG_PORT" -U "$PG_USER" -c "DROP DATABASE \"$DB_NAME\";" 2>/dev/null
        echo -e "${GREEN}Dropped: $DB_NAME${NC}"
    else
        echo "Database does not exist: $DB_NAME"
    fi
    ;;
query)
    if [[ -z "$SQL_QUERY" ]]; then
        echo "Error: No SQL query provided"
        echo "Usage: $0 query \"SQL\" [-t]"
        exit 1
    fi
    if ! db_exists "$DB_NAME"; then
        echo -e "${RED}Database does not exist: $DB_NAME${NC}"
        echo "Run: $0 setup"
        exit 1
    fi
    if [[ "$TAB_OUTPUT" == "true" ]]; then
        PGPASSWORD="$PG_PASSWORD" psql -h "$PG_HOST" -p "$PG_PORT" -U "$PG_USER" -d "$DB_NAME" -t -A -F $'\t' -c "$SQL_QUERY"
    else
        PGPASSWORD="$PG_PASSWORD" psql -h "$PG_HOST" -p "$PG_PORT" -U "$PG_USER" -d "$DB_NAME" -c "$SQL_QUERY"
    fi
    ;;
nuke)
    echo -e "${RED}Dropping ALL ${PROJECT_NAME}_* databases${NC}"
    PGPASSWORD="$PG_PASSWORD" psql -h "$PG_HOST" -p "$PG_PORT" -U "$PG_USER" -lqt 2>/dev/null | \
        cut -d \| -f 1 | grep "${PROJECT_NAME}_" | while read -r db; do
            db=$(echo "$db" | xargs)
            if [[ -n "$db" ]]; then
                echo "Dropping: $db"
                PGPASSWORD="$PG_PASSWORD" dropdb -h "$PG_HOST" -p "$PG_PORT" -U "$PG_USER" "$db" 2>/dev/null || true
            fi
        done
    echo -e "${GREEN}All project databases nuked${NC}"
    ;;
esac
