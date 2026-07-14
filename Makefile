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
	@echo '  install-cli: Build + install the pack CLI (~/.cargo/bin/pack)'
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

.PHONY: dev web env

web: ## Serve the Jekyll site (front page + docs) locally with live reload
	@WEB_PORT=$$(bash -c 'source bin/config && echo $$WEB_PORT'); \
	 $(MAKE) -C web serve PORT=$$WEB_PORT

env: ## Materialize the dev env profile to .env.dev (one 1Password prompt)
	@confit export env.dev --reveal --format dotenv -o .env.dev
	@confit log --ok "wrote .env.dev"

dev: db-setup db-reset-workers env ## Run the app (hot reload) + site, ports from bin/config
	@APP_PORT=$$(bash -c 'source bin/config && echo $$APP_PORT'); \
	 WEB_PORT=$$(bash -c 'source bin/config && echo $$WEB_PORT'); \
	 confit log "app:  http://localhost:$$APP_PORT"; \
	 confit log "site: http://localhost:$$WEB_PORT (docs at /docs)"; \
	 trap 'kill 0' EXIT INT TERM; \
	 $(MAKE) -C web serve PORT=$$WEB_PORT & \
	 bash -c 'set -a; source .env.dev; set +a; \
	   exec cargo watch -w crates -w crates/app/static -w crates/app/templates -x "run --bin pack-app"' & \
	 wait

.PHONY: db-reset-workers
db-reset-workers: ## Clear stale apalis worker state (pre-boot safety sweep)
	@$(DB_SCRIPT) reset-workers

# -- Deploy targets --

.PHONY: deploy
deploy: ## Deploy every service (or one: make deploy SERVICE=app)
	@if [ -n "$(SERVICE)" ]; then \
		./bin/kamal $(SERVICE) deploy; \
	else \
		for svc in $$(confit keys services); do \
			echo "→ deploying $$svc"; \
			./bin/kamal $$svc deploy; \
		done; \
	fi

.PHONY: bootstrap
bootstrap: ## Provision the server (packages, Docker, users, SSH, firewall)
	@./bin/playbook bootstrap $(ARGS)

.PHONY: deploy-setup
deploy-setup: ## Kamal-side setup: server bootstrap + boot the Postgres accessory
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

.PHONY: install-cli
install-cli: ## Build and install the pack CLI into ~/.cargo/bin
	cargo install --path crates/cli --locked

.PHONY: validate
validate: ## Validate all config values resolve (production stage — tf:// and deploy creds are per-stage)
	@confit --set stage=production validate

.PHONY: infra
infra: ## Run terraform (usage: make infra ARGS="plan" or ARGS="apply")
	@./bin/iac production $(ARGS)

.PHONY: tfc
tfc: ## Setup Terraform Cloud org and workspaces
	@./bin/tfc setup

.PHONY: services
services: ## List configured services
	@confit keys services

.PHONY: build
build: ## Build all Rust packages
	cargo build --all

.PHONY: wasm
wasm: ## Build the browser bundle (islands + CRDT) into static/wasm (needs wasm-pack)
	@wasm-pack build crates/app/wasm --target web --release \
		--out-dir ../static/wasm --out-name pack_wasm --no-typescript \
		-- --features islands
	@rm -f crates/app/static/wasm/.gitignore crates/app/static/wasm/package.json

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
