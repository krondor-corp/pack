# Complete Setup Walkthrough

This guide walks you through the complete setup process for deploying the generic template from scratch.

## Overview

Pack deploys as a **containerized Rust application** with everything driven from one config file. The stack provides:

- **A single Rust/Axum application** - built from the repo-root `Dockerfile`
- **Container-first deployment** - Portable, reproducible builds with Docker
- **Infrastructure as Code** - Terraform for server provisioning
- **Automated secrets management** - confit resolving 1Password (`op://`) and terraform (`tf://`) references from `confit.toml`
- **Zero-downtime deployments** - Kamal orchestration

This walkthrough will guide you through:
1. Prerequisites and account setup
2. 1Password vault configuration
3. Terraform Cloud setup
4. Infrastructure deployment
5. Application deployment

**Time estimate**: 1-2 hours for first-time setup

## Prerequisites

### Required Accounts

1. **1Password account** with CLI installed (`op`)
   - Individual or Teams account
   - CLI tool: https://1password.com/downloads/command-line/

2. **Terraform Cloud account** (free tier)
   - Sign up at: https://app.terraform.io/

3. **Digital Ocean account** with API token
   - Sign up at: https://www.digitalocean.com/
   - Create API token in Settings → API

4. **Cloudflare account** managing your DNS zone
   - Sign up at: https://www.cloudflare.com/
   - Add your domain to Cloudflare

5. **Docker Hub account** (or GitHub Container Registry)
   - Sign up at: https://hub.docker.com/
   - Create access token in Settings → Security

### Required Tools

Install these tools on your development machine:

```bash
# macOS
brew install --cask 1password-cli
brew install terraform
gem install kamal

# Verify installations
op --version
terraform --version
kamal version
confit --version   # confit must be on your PATH — every bin/ script reads confit.toml through it
```

### Domain Setup

You need a domain name managed by Cloudflare:

1. Register a domain (NameCheap, Google Domains, etc.)
2. Point nameservers to Cloudflare
3. Verify domain is active in Cloudflare dashboard

## Step 1: Configure Project Settings

### 1.1 Edit `confit.toml`

This is the single source of truth for your project configuration:

```bash
# Edit the file
vim confit.toml
```

Set these values in the `[project]`, `[vaults]`, and `[services.*]` sections:

```toml
[project]
name = "pack"                       # project name (image + container prefix)
dns_zone = "yourdomain.com"         # parent Cloudflare zone
dns_root_zone = "pack.yourdomain.com"  # production hostname
tfc_org = "pack-org"                # must be globally unique on Terraform Cloud
admin_email = "you@yourdomain.com"

[vaults]
cloud = "cloud-providers"           # 1Password vault for cloud credentials
app = "pack-{vars.stage}"           # per-stage app vault, e.g. pack-production

[services.app]
domain = "{project.dns_root_zone}"
port = 3000
```

**Important**:
- `project.tfc_org` must be globally unique (it becomes your TFC org name)
- `{ref}` values interpolate other config keys — `vaults.app` expands to `pack-production` when `vars.stage` is `production`
- The `[credentials.*]` sections reference these vaults via `op://` URIs; `secret://` marks values that confit masks in output

### 1.2 Verify Configuration

```bash
# Verify values resolve
confit resolve project.name
confit resolve project.dns_root_zone
confit keys services
```

## Step 2: 1Password Setup

### 2.1 Create Cloud Providers Vault

Create a vault for cloud provider credentials:

```bash
# Create vault
op vault create "cloud-providers"

# Or use an existing vault and update `vaults.cloud` in confit.toml
```

### 2.2 Add Cloud Provider Credentials

Add credentials to the cloud-providers vault. The item/field names below are what the `[credentials.cloud]` section of `confit.toml` resolves via `op://` URIs:

**Terraform Cloud API Token:**
```bash
op item create \
  --category=login \
  --title=TERRAFORM_CLOUD_API_TOKEN \
  --vault=cloud-providers \
  credential=<your-terraform-cloud-token>
```

Get token from: https://app.terraform.io/app/settings/tokens

**Docker Hub:**
```bash
op item create \
  --category=login \
  --title=DOCKER_HUB_TOKEN \
  --vault=cloud-providers \
  credential=<your-docker-token>
```

(Your Docker Hub *username* is not a secret — set it directly as `credentials.cloud.docker_hub_username` in `confit.toml`.)

**Digital Ocean:**
```bash
op item create \
  --category=login \
  --title=DO_API_TOKEN \
  --vault=cloud-providers \
  credential=<your-do-token>
```

**Cloudflare:**
```bash
op item create \
  --category=login \
  --title=CLOUDFLARE_API_TOKEN \
  --vault=cloud-providers \
  username=<your-cloudflare-account-id> \
  credential=<your-cloudflare-token>
```

### 2.3 Create Stage-Specific Vaults

Create vaults for each deployment stage:

```bash
# Production vault
op vault create "<project-name>-production"

# Staging vault (optional)
op vault create "<project-name>-staging"

# Development vault (for local dev)
op vault create "<project-name>-development"
```

### 2.4 Add Application Secrets

Add application-specific secrets to stage vaults. These are the items the `[credentials.app]` section of `confit.toml` resolves:

**Google OAuth:**
```bash
op item create \
  --category=login \
  --title=GOOGLE_O_AUTH_CLIENT \
  --vault=<project>-production \
  username=<your-google-client-id> \
  credential=<your-google-client-secret>
```

Get credentials from: https://console.cloud.google.com/apis/credentials

**LLM + embedding API keys:**
```bash
op item create --category=login --title=ANTHROPIC \
  --vault=<project>-production credential=<your-anthropic-api-key>

op item create --category=login --title=VOYAGE_AI \
  --vault=<project>-production credential=<your-voyage-api-key>
```

### 2.5 Verify 1Password Setup

```bash
# Test reading credentials (--reveal unmasks secret:// values)
confit resolve credentials.cloud.docker_hub_token --reveal
confit resolve credentials.cloud.digitalocean_token --reveal

# Or validate that every value in confit.toml resolves
confit validate
```

See the `[vaults]` and `[credentials.*]` sections of `confit.toml` for the full vault structure.

## Step 3: Terraform Cloud Setup

### 3.1 Create Organization and Workspaces

```bash
# Create TFC org and workspaces (org name + token come from confit)
./bin/tfc setup
```

This creates:
- TFC organization: `project.tfc_org` from `confit.toml`
- Workspaces:
  - `container-registry` - Docker Hub repos
  - `production` - Production infrastructure

### 3.2 Verify TFC Setup

```bash
# Check status
./bin/tfc status

# Should show:
# ✓ Organization exists
# ✓ Workspaces created
```

## Step 4: Infrastructure Deployment

### 4.1 Deploy Container Registry

First, create Docker Hub repositories:

```bash
# Initialize Terraform
./bin/iac container-registry init

# Review plan
./bin/iac container-registry plan

# Deploy
./bin/iac container-registry apply
```

This creates Docker Hub repos for each service.

### 4.2 Deploy Production Infrastructure

```bash
# Initialize Terraform
./bin/iac production init

# Review plan
./bin/iac production plan

# Deploy infrastructure
./bin/iac production apply
```

This creates:
- Digital Ocean droplet (server)
- SSH keys for access
- Cloudflare DNS records
- Firewall rules

**Note**: First apply may take 5-10 minutes.

### 4.3 Verify Infrastructure

```bash
# Get infrastructure outputs
./bin/iac production output

# Should show:
# server_ip = "xxx.xxx.xxx.xxx"
# ssh_connect_command = "ssh ..."
# dns_records = { ... }

# Test SSH access (server IP + deploy key come from terraform via confit)
./bin/ssh
# Should connect to server
```

Once terraform has applied, `tf://` values in `confit.toml` (`credentials.server.ip`, `credentials.ssh.private_key`) resolve from its outputs.

## Step 5: Application Deployment

### 5.1 Bootstrap Server

**First time only** - setup Kamal infrastructure on server:

```bash
# Bootstrap server (installs Docker via Kamal, boots the Postgres accessory)
make deploy-setup      # runs ./bin/bootstrap
```

### 5.2 Deploy the App

```bash
# Deploy (stage comes from confit vars — no stage argument)
make deploy            # runs ./bin/kamal app deploy

# Verify
curl https://pack.yourdomain.com/_status/livez
# Should return 200
```

### 5.3 Verify Deployment

```bash
# Container + health state
./bin/kamal app details

# View logs
make deploy-logs       # runs ./bin/kamal app app logs -f

# Check SSL certificates
curl -I https://pack.yourdomain.com
# Should show: HTTP/2 200
```

See [KAMAL.md](../deployment/KAMAL.md) for deployment details.

## Step 6: Verification and Testing

### 6.1 Test Services

Visit your deployed service:

- **App**: https://pack.yourdomain.com
- **Health**: https://pack.yourdomain.com/_status/livez

### 6.2 Monitor Resources

```bash
# SSH to server
./bin/ssh

# Check resource usage
docker stats

# Should show all containers running with reasonable CPU/RAM
```

### 6.3 Test OAuth

1. Visit: https://pack.yourdomain.com/auth/google/login
2. Should redirect to Google login
3. After auth, redirects back to app

## Common Issues

### "TFC organization already exists"

Someone else is using that org name. Change `project.tfc_org` in `confit.toml`.

### "DNS records not propagating"

Wait 5-10 minutes for Cloudflare DNS propagation. Check with:
```bash
dig yourdomain.com
```

### "Cannot connect to server via SSH"

Check firewall allows your IP:
```bash
# Get your IP
curl ifconfig.me

# Add to firewall in Digital Ocean dashboard
```

### "Container won't start"

Check logs:
```bash
./bin/kamal app app logs
```

Common issues:
- Missing 1Password items behind `[credentials.app]` (run `confit validate`)
- Postgres accessory not booted
- Health check endpoint not responding

### "SSL certificate not issued"

Ensure:
- DNS points to server (check with `dig`)
- Port 80/443 open in firewall
- Valid email in Kamal config

## Next Steps

After successful deployment:

1. **Set up monitoring**
   - Uptime Robot for health checks
   - Sentry for error tracking
   - Log aggregation (if needed)

2. **Configure backups**
   - Database backups (the Postgres accessory's `data` volume)
   - Secret backups (1Password handles this; `confit.toml` is committed)

3. **Set up CI/CD** (optional)
   - GitHub Actions for automated deploys
   - Run tests before deployment

4. **Scale as needed**
   - Upgrade droplet size in Terraform
   - Add more servers for load balancing

5. **Customize your application**
   - Modify the Rust code
   - Add new features
   - Deploy updates with `make deploy` (or `./bin/kamal app deploy`)

## Development Workflow

For local development:

```bash
# Install dependencies
make install

# Build the WASM islands (once, and after changes under crates/app/wasm)
make wasm

# Run the dev server
make dev
```

See [LOCAL.md](../development/LOCAL.md) for development guide.

## Resources

- `confit.toml` — the config file everything reads from (providers, project, vaults, credentials)
- [Deployment Guide](../deployment/KAMAL.md)
- [Development Guide](../development/LOCAL.md)
- [Frontend Guide](../development/FRONTEND.md)
- [DevOps Philosophy](../dev-ops/index.md)

## Support

For issues:
- Check troubleshooting sections in each guide
- Review Kamal logs: `./bin/kamal app app logs`
- Check infrastructure: `./bin/iac production output`
- Verify config + secrets: `confit validate`, or `confit resolve <ref> --reveal` for a single value

## Cost Estimate

Running this stack:
- **Digital Ocean Droplet** (s-1vcpu-1gb): $6/month
- **Cloudflare DNS**: Free
- **Terraform Cloud**: Free (up to 500 resources)
- **1Password**: Varies by plan

**Total minimum**: ~$6-15/month
