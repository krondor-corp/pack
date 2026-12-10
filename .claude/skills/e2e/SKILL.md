---
name: e2e
description: Run end-to-end browser tests against the Pack dev server using Playwright MCP
disable-model-invocation: true
allowed-tools: Bash mcp__playwright__browser_navigate mcp__playwright__browser_take_screenshot mcp__playwright__browser_snapshot mcp__playwright__browser_click mcp__playwright__browser_type mcp__playwright__browser_fill_form mcp__playwright__browser_press_key mcp__playwright__browser_run_code mcp__playwright__browser_console_messages mcp__playwright__browser_network_requests mcp__playwright__browser_close mcp__playwright__browser_tabs mcp__playwright__browser_evaluate mcp__playwright__browser_wait_for Read Grep Glob
argument-hint: [url-or-description]
---

# E2E Testing with Playwright MCP

You are testing the Pack dev app using Playwright MCP browser tools. The Playwright MCP server is not configured by this repo (`.mcp.json` only defines `pack`). If the `mcp__playwright__*` tools are missing, say so and stop.

The app port depends on the worktree (4305x, see `docs/dx/dev-ports.md`). Get it first and use it wherever `$APP_PORT` appears below:

```bash
bash -c 'source bin/config && echo $APP_PORT'
```

## Authentication

The dev server uses HS256 JWT session cookies signed with `SERVICE_SECRET`. The snippet assumes the dev value `dev-secret-change-in-prod`. If the cookie is rejected, the running server has a different secret in `.env.dev`; ask the user rather than reading that file. Forge one before navigating:

```bash
python3 -c "
import json, base64, hmac, hashlib, time
header = base64.urlsafe_b64encode(json.dumps({'alg':'HS256','typ':'JWT'}).encode()).rstrip(b'=').decode()
payload = base64.urlsafe_b64encode(json.dumps({
    'sub': 'dev-bypass',
    'email': 'al@krondor.org',
    'name': 'Al',
    'exp': int(time.time()) + 86400
}).encode()).rstrip(b'=').decode()
msg = f'{header}.{payload}'
sig = base64.urlsafe_b64encode(hmac.new(b'dev-secret-change-in-prod', msg.encode(), hashlib.sha256).digest()).rstrip(b'=').decode()
print(f'{msg}.{sig}')
"
```

Then inject the cookie and navigate:

```js
async (page) => {
  await page.context().addCookies([{
    name: "session", value: "<JWT>",
    domain: "localhost", path: "/",
    httpOnly: true, secure: false, sameSite: "Lax"
  }]);
  await page.goto("http://localhost:$APP_PORT/$ARGUMENTS");
  await page.waitForTimeout(2000);
}
```

## Seeded user

- Email: `al@krondor.org` (admin, created by `make db-seed`). The session resolves by email; the user's UUID is generated per database, so look it up with `make db-query` if a test needs it.

## Steps

1. Close any existing browser session (`browser_close`) to avoid stale state
2. Forge JWT via the Python snippet above
3. Inject cookie and navigate with `browser_run_code`
4. Take a screenshot to verify the page loaded
5. Perform the requested test: $ARGUMENTS
6. Check console for errors (`browser_console_messages level: error`)
7. Report results

## Gotchas

- **SSE endpoint**: `/_events`, NOT `/events`
- **cargo watch restarts**: `make dev` auto-restarts on file changes. After `cargo build`, wait 5-8s before testing. Verify with `lsof -i :$APP_PORT | grep LISTEN`.
- **rust-embed**: Static files are compiled into the binary. New/changed static files need `cargo build` + server restart.
- **WASM islands**: The tag picker and other islands come from `crates/app/static/wasm/`. An empty box where an island should be means a stale or missing bundle; run `make wasm`.
- **Console errors accumulate**: Close and reopen browser between test runs for clean state.
- **Screenshot timeouts**: If PNG times out, try JPEG or skip.
- **`require()` unavailable**: Playwright MCP runs in browser context — no Node.js APIs. Forge tokens via Python/Bash.
- **Sync endpoint**: CRDT sync uses `GET/PUT /files/sync/:node_id` (UUID, not path).
- **No multi-tab via `context().newPage()`**: This kills the Playwright MCP browser context. For multi-tab testing, use the `browser_tabs` tool with `action: "new"` instead. Or simulate the second tab with `page.evaluate(fetch(...))` calls.
