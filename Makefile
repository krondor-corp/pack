ARGS ?=

PROJECT_ROOT := $(shell pwd)
DB_SCRIPT := ./bin/db.sh

.PHONY: help
help: ## Show this help message
	@echo 'Usage: make [target]'
	@echo ''
	@echo 'Available targets:'
	@echo '  dev:        Run the dev server with hot reload (confit secrets)'
	@echo '  check:      Check all Rust code'
	@echo '  install:    Install dependencies'
	@echo '  build:      Build all Rust packages'
	@echo '  test:       Run all tests'
	@echo '  lint:       Run clippy linter'
	@echo '  fmt:        Format code'
	@echo '  fmt-check:  Check code formatting'
	@echo '  db-setup:   Create DB, migrate, and seed for current branch'
	@echo '  db-reset:   Drop, recreate, migrate, and seed'
	@echo '  db-seed:    Seed the database'
	@echo '  db-query:   Run SQL (e.g. make db-query SQL="SELECT * FROM users")'
	@echo '  db-info:    Show current branch database info'
	@echo '  db-clean:   Delete current branch database'
	@echo '  db-nuke:    Delete ALL databases'
	@echo '  db-migrate: Create a new migration (e.g. make db-migrate NAME=add_foo)'
	@echo '  clean:      Clean build artifacts'

.PHONY: dev wiki
DEV_PORT ?= 9090

wiki: ## Serve the Jekyll wiki at http://localhost:4000
	@$(MAKE) -C wiki serve

dev: db-setup db-reset-workers ## Run the dev server with hot reload (confit secrets)
	@confit log "Starting on http://localhost:$(DEV_PORT) ..."
	@env DATABASE_URL=$$(./bin/db.sh endpoint) \
	     LISTEN_ADDRESS=127.0.0.1:$(DEV_PORT) \
	     HOST_NAME=http://localhost:$(DEV_PORT) \
	     SERVICE_SECRET=dev-secret-change-in-prod \
	     confit --set stage=development run --upper credentials.app -- \
	     cargo watch -w crates -w crates/app/static -w crates/app/templates -x "run --bin pack-app"

.PHONY: db-reset-workers
db-reset-workers: ## Clear stale apalis worker state (pre-boot safety sweep)
	@$(DB_SCRIPT) reset-workers

# -- Deploy targets --

.PHONY: deploy
deploy: ## Deploy the web app to production via Kamal
	@./bin/kamal app deploy

.PHONY: deploy-setup
deploy-setup: ## First-time bootstrap: install Docker + boot the Postgres accessory
	@./bin/bootstrap

.PHONY: deploy-logs
deploy-logs: ## Tail the production app logs
	@./bin/kamal app app logs -f

# -- Database targets (delegate to bin/db.sh) --

.PHONY: db-setup
db-setup: ## Create DB, run migrations, seed
	@$(DB_SCRIPT) setup

.PHONY: db-reset
db-reset: ## Drop DB, recreate, migrate, seed
	@$(DB_SCRIPT) reset

.PHONY: db-seed
db-seed: ## Seed the database
	@$(DB_SCRIPT) seed

.PHONY: db-clean
db-clean: ## Delete current branch's database
	@$(DB_SCRIPT) clean

.PHONY: db-nuke
db-nuke: ## Delete ALL databases
	@$(DB_SCRIPT) nuke

.PHONY: db-info
db-info: ## Show current database info
	@$(DB_SCRIPT) info

.PHONY: db-query
db-query: ## Run SQL query (use SQL="..." argument)
	@$(DB_SCRIPT) query "$(SQL)"

.PHONY: db-migrate
db-migrate: ## Create a new migration file (use NAME=... argument)
	@$(DB_SCRIPT) migrate -n "$(NAME)"

# -- Standard targets --

.PHONY: check
check: ## Check all Rust code
	cargo check --all

.PHONY: install
install: ## Install dependencies
	cargo fetch

.PHONY: validate
validate: ## Validate that all confit config values resolve
	@confit validate

.PHONY: services
services: ## List configured services
	@confit keys services

.PHONY: build
build: ## Build all Rust packages
	cargo build --all

.PHONY: wasm
wasm: ## Build the browser WASM islands into static/wasm (needs wasm-pack)
	@wasm-pack build crates/app/wasm --target web --release \
		--out-dir ../static/wasm --out-name pack_wasm --no-typescript
	@rm -f crates/app/static/wasm/.gitignore crates/app/static/wasm/package.json

.PHONY: wasm-crdt
wasm-crdt: ## Rebuild the editor's CRDT bundle into static/crdt (after crates/crdt changes)
	@wasm-pack build crates/crdt --target web --release \
		--out-dir ../app/static/crdt --out-name pack_crdt --no-typescript \
		-- --features wasm
	@rm -f crates/app/static/crdt/.gitignore crates/app/static/crdt/package.json

.PHONY: test
test: ## Run all tests (unit + integration)
	@DATABASE_URL=$$(./bin/db.sh endpoint) cargo test --all -- --test-threads=1

.PHONY: lint
lint: ## Run clippy linter
	cargo clippy --all -- -D warnings

.PHONY: fmt
fmt: ## Format code
	cargo fmt --all

.PHONY: fmt-check
fmt-check: ## Check code formatting
	cargo fmt --all -- --check

.PHONY: types
types: ## Run type checking (alias for check)
	@$(MAKE) check

.PHONY: clean
clean: ## Clean build artifacts
	cargo clean
