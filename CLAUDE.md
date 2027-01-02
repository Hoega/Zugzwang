# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Commands

All commands are available via [Taskfile](https://taskfile.dev/) (`Taskfile.yml` at repo root, run `task --list` to see all):

```bash
task start              # Start everything in parallel (db + backend + frontend)
task dev                # Start everything sequentially (db + backend + frontend)
task db                 # Start PostgreSQL only
task db:stop            # Stop PostgreSQL
task db:reset           # Destroy and recreate database
task backend:run        # Run backend (starts db first, auto-migrates on startup)
task backend:test       # Run backend unit tests
task backend:build      # Build backend
task frontend:run       # Run frontend dev server
task frontend:build     # Build frontend for production
task deploy:vps         # Deploy to production VPS (pull, rebuild, restart)
task deploy:restart     # Restart production containers without rebuilding
task deploy:quick       # Git add all, commit, and deploy (optional message: task deploy:quick -- "msg")
task image:backend      # Build the backend image like CI (APT_REFRESH, GIT_SHA label)
task image:frontend     # Build the frontend image like CI (APK_REFRESH, GIT_SHA label)
task image:scan IMAGE=zugzwang-backend:local   # SBOM (syft) + grype gate: fails on fixable High/Critical
task backend:check      # CI checks: toolchain pin, cargo fmt --check, clippy -D warnings, cargo test
task frontend:check     # CI checks: npm ci, npm run check, npm run build
task audit              # cargo audit + npm audit --omit=dev (report only in CI)
task chart:package      # Package the chart like CI (once K06-03 adds deploy/charts/zugzwang)
```

Database tests (readiness, session round trip) run only when `TEST_DATABASE_URL` is set, e.g. `TEST_DATABASE_URL=postgres://zugzwang:zugzwang@localhost:5432/zugzwang task backend:check` with `task db` running. CI sets it with a throwaway Postgres service.

Run a single backend test: `cd backend && cargo test test_name`

Type-check frontend: `cd frontend && npm run check`

Frontend requires Node >= 26, the current Active LTS (`nvm use 26`; `NODE_MAJOR` in the Taskfile, `engines` in `package.json`). The Rust toolchain is pinned in `backend/rust-toolchain.toml` (same version as the `rust:<version>-trixie` builder in `backend/Dockerfile`). Backend runs on `:3000`, frontend on `:5173` with vite proxy forwarding `/api` to the backend.

## CI

`.github/workflows/ci.yml` (story K06-02), modelled on carnetdecuisine's workflow, with the same action SHAs (bump them together):

- **Pull requests** (branches and forks): `checks` (`task backend:check`, `task frontend:check`, `task k8s:check` once the chart exists) and `audit` (report only). No secret, no publish. Never `pull_request_target`: the repository is public.
- **`main`** (push, weekly Sunday 05:15 Europe/Paris, manual run): `publish` after `checks`. Builds `ghcr.io/hoega/zugzwang-backend` and `-frontend` once (tag = full SHA, no `latest`; `APT_REFRESH`/`APK_REFRESH` = UTC date, so the weekly run pulls OS fixes), gates both with `task image:scan` before anything is pushed, pushes, signs and attests the CycloneDX SBOM with cosign keyless, verifies with this workflow's identity, then packages the chart (`scripts/chart-version.sh`, digests pinned in the packaged `values.yaml` only) and pushes it to `oci://ghcr.io/hoega/charts`. Only `publish` has `packages: write` and `id-token: write`.
- **Gate test**: run the workflow manually with `scan_only_image` (e.g. `debian:bookworm-20230612-slim`): it must fail and name the packages.
- **`scan-thirdparty`** (weekly and manual, report only): scans the Postgres image pinned in the chart (D18).
- CI deploys nothing: Flux will (K06-05). `task deploy:vps` keeps working on compose until K06-10.

## Deployment / Production

Production is live at **https://zugzwang-theory.com/** and runs on a **Hostinger VPS** at `srv1335537.hstgr.cloud`.

- **SSH**: `ssh -i ~/.ssh/vps_frouxel root@srv1335537.hstgr.cloud`
- **Nginx** reverse-proxies to the backend on `127.0.0.1:3000` and serves the static frontend build from `/var/www/zugzwang`
- **docker-compose.prod.yml**: runs PostgreSQL + backend containers; frontend is built in a throwaway container and copied to `/var/www/zugzwang`
- **Deploy flow** (`task deploy:vps`): SSH in → `git pull` → rebuild backend + frontend Docker images → copy frontend static files → restart containers
- Production DB password is set via `POSTGRES_PASSWORD` env var (see `.env.production.example`)

### Planned move to k3s (K06)

Zugzwang will move from compose to the k3s cluster that carnetdecuisine's Flux manages (platform story K06 in `~/carnetdecuisine/docs/us/k3s/`). The detailed stories, their order and the open decisions are in `docs/us/k06/`. Until the cutover story (K06-09) is done, everything in this section still applies.

### VPS maintenance and hardening

The VPS is shared with carnetdecuisine (`~/carnetdecuisine/docs/DESIGN.md` §11 has the same notes). State as of 2026-12-30:

- **OS**: Ubuntu 26.04 LTS (supported to 2031), upgraded from 25.10, which had stopped getting fixes.
- **Updates**: `unattended-upgrades` installs security fixes nightly and reboots at 04:00 when needed (`/etc/apt/apt.conf.d/52local-unattended`). Docker's apt repo must be enabled for 26.04 (`/etc/apt/sources.list.d/`) or Docker stops getting updates.
- **SSH**: `/etc/ssh/sshd_config.d/99-hardening.conf`: keys only (`PasswordAuthentication no`, `KbdInteractiveAuthentication no`), `PermitRootLogin prohibit-password` (deploys log in as root with a key), `MaxAuthTries 3`.
- **Firewall**: `ufw` is the **only** filter. The Hostinger hPanel firewall filters nothing: carnetdecuisine's K03 (2026-12-31) found `ufw` inactive and a test listener reachable from outside, then turned `ufw` on (default deny incoming and routed; allow 22, 80, 443 on IPv4 and IPv6; plus the k3s rules bound to `cni0`, `~/carnetdecuisine/docs/PLATFORM.md` §3.2 K03). Docker bypasses `ufw` for published ports, so always publish on `127.0.0.1`. Never assume an upstream firewall: anything listening on a public address is reachable.
- **fail2ban**: `sshd` jail bans IPs after repeated failures (`fail2ban-client status sshd`).
- **Containers**: the backend runs as uid 10001 (`backend/Dockerfile`, Debian trixie). `task deploy:vps` pulls postgres and builds with `--pull`.
- **nginx**: `server_tokens off` and security headers in `nginx/zugzwang.conf`. Deploys do not copy it: after a change, `diff` against `/etc/nginx/sites-available/zugzwang.conf`, copy, then `nginx -t && systemctl reload nginx`.

**Cron jobs** (on the VPS, in `/etc/cron.d/`; recreate them if the VPS is reinstalled):

| File | When | Command | Log |
|---|---|---|---|
| `/etc/cron.d/zugzwang-refresh` | Sunday 05:15 | `/root/Zugzwang/scripts/refresh-images.sh` | `/var/log/zugzwang-refresh.log` |
| `/etc/cron.d/carnetdecuisine-refresh` | Sunday 05:00 | `/root/carnetdecuisine/scripts/refresh-images.sh` | `/var/log/carnetdecuisine-refresh.log` |

Each script pulls fresh base images, rebuilds, and restarts the containers, so OS-level fixes in the images land even without a deploy. They run after 04:00 to avoid an automatic reboot. Create them with:

```sh
echo '15 5 * * 0 root /root/Zugzwang/scripts/refresh-images.sh >> /var/log/zugzwang-refresh.log 2>&1' > /etc/cron.d/zugzwang-refresh
echo '0 5 * * 0 root /root/carnetdecuisine/scripts/refresh-images.sh >> /var/log/carnetdecuisine-refresh.log 2>&1' > /etc/cron.d/carnetdecuisine-refresh
```

Check with `ls /etc/cron.d/` and `tail /var/log/zugzwang-refresh.log`. certbot renewal and apt updates run as systemd timers (`systemctl list-timers`), not cron files.

## Architecture

Monorepo with a Rust/Axum backend (`backend/`) and SvelteKit 5 frontend (`frontend/`). PostgreSQL 16 via docker-compose.

### Backend

- **Axum 0.8** REST API with `PgPool` as shared state
- **sqlx 0.8** with auto-migrations from `backend/migrations/` on startup. Keep them there: sqlx takes a Postgres advisory lock around migrations, so two pods starting together during a rolling update are safe. Do not move them to a Job.
- **Startup and shutdown**: the database connection is retried with backoff for up to 60 s (`db.rs`), then the process exits non-zero. SIGTERM or Ctrl-C stops accepting connections, drains in-flight requests, closes the pool and exits 0 (`main.rs`).
- **Health** (`routes/health.rs`, no session): `GET /healthz` (process up, never touches the database: liveness), `GET /readyz` (`SELECT 1` with a 1 s timeout, 503 on failure: readiness), `GET /api/health` (same as `/readyz` under `/api`, body `{"status":"ok"}`, for the external probe).
- **Logs**: `LOG_FORMAT=json` gives one JSON object per line without ANSI (for Loki); the default stays human-readable. Never log a session token, a password or an e-mail.
- **Route modules** (`routes/`): `health`, `auth`, `repertoires`, `moves`, `training`, `pgn`, `stats`, `bundle`, `explorer` — each exports a `router()` merged in `routes/mod.rs`
- **Handler pattern**: all handlers return `Result<Json<T>, AppError>` where `AppError` (in `error.rs`) implements `IntoResponse` with proper HTTP status codes
- **Authentication** (`auth.rs`): Argon2id password hashing, session tokens (32-byte random, base64, 30-day expiry). **Tokens are never stored in clear**: `sessions.token_hash` holds the lowercase hex SHA-256 of the cookie value (`hash_token`, migration 005), so a dump holds no usable credential. Migration 005 is one-way: running an image built before it needs `scripts/rollback-005-session-token-hash.sql` first (everyone signs in again). `AuthUser` extractor reads `session` cookie via `tower-cookies`. The cookie is `HttpOnly; SameSite=Lax; Secure; Path=/; Max-Age=2592000` (`Secure` from `COOKIE_SECURE`, default true; localhost counts as secure in Chrome and Firefox, `COOKIE_SECURE=false` in `backend/.env` only if a local browser refuses it, never in production). **Same origin only**: no CORS layer (host nginx or the HTTPRoute in production, the Vite proxy locally serve the SPA and `/api` together). If a cross-origin client is ever needed, add an explicit origin allowlist, never `Any`. All routes except `/api/auth/*` and `/api/explorer/*` require `AuthUser`. Use `verify_ownership(pool, repertoire_id, user_id)` helper before accessing any repertoire.
- **Models** (`models/`): `User`, `Repertoire`, `MoveNode`, `MoveTreeNode`, `ReviewState` — derive `sqlx::FromRow` and `Serialize`
- **Services** (`services/`):
  - `validation.rs` — **shakmaty is the single source of truth for FEN**. `validate_move(fen, uci)` parses position, validates the move, returns canonical resulting FEN + SAN. The frontend must use the backend-returned FEN for subsequent API calls.
  - `tree.rs` — recursive CTE queries for move trees (adjacency list with `parent_id`), `build_tree()` converts flat rows to nested `MoveTreeNode`
  - `sm2.rs` — SM-2 spaced repetition algorithm, quality grading from response time
  - `pgn.rs` — PGN import via `pgn-reader` Visitor pattern, PGN export via recursive tree walk

### Database Schema

6 tables: `users` → `sessions` (auth, `token_hash` only), `users` → `repertoires` → `moves` (self-referencing adjacency list via `parent_id`) → `review_state` (1:1 with user-color moves) + `review_log` (every drill attempt). Cascading deletes throughout. All repertoires are scoped to a user via `user_id`.

### Frontend

- **Mobile-first is important** — this app is frequently used on phones/tablets. All new UI must be touch-friendly (min 44px tap targets for primary actions, 36px for secondary). Use `@media (max-width: 768px)` breakpoint. Avoid hover-only interactions; ensure controls are visible/tappable without hover.
- **SvelteKit 5 with runes** (`$state`, `$derived`, `$effect`, `$props`) — do NOT use legacy `export let` or `$:` syntax
- **chessground** for board rendering (initialized in `onMount`, updated via `$effect`)
- **chess.js** only for client-side legal move hints (`toDests()` in `utils/chess.ts`) — never as FEN authority
- **Stores** (`stores/`): `api.ts` (typed fetch wrapper for all endpoints, 401 → redirect to `/login`), `auth.svelte.ts` (reactive auth state), `game.ts`, `repertoire.ts`, `drill.ts`, `lichess.ts` (Lichess explorer API with caching/debounce)
- **Utils** (`utils/`): `chess.ts` (legal move dests via chess.js), `engine.ts` (`Engine` class wrapping Stockfish WASM worker with multi-PV support), `shapes.ts` (chessground arrow rendering for engine lines), `eco.ts` (ECO opening lookup from FEN), `lineAnalysis.ts` (common lines & trap detection via Lichess Explorer — `findCommonLines`, `findTrickyLines`)
- **Data**: `data/eco.json` — ECO opening classification lookup
- **Pages**: login (`/login`), home (`/`), builder (`/repertoire/[id]`), drill (`/train/[id]`), dashboard (`/dashboard`), explorer (`/explorer`), openings browser (`/openings`, `/openings/explorer`)
- **Auth guard**: `+layout.svelte` checks `auth.check()` on mount, redirects to `/login` if unauthenticated (skipped for `/login` itself)
- **Image** (`frontend/Dockerfile`, `frontend/nginx.conf`): the static build served by Alpine's nginx on port 8080 as uid 101, read-only root filesystem friendly (temp paths under `/tmp`), `GET /healthz`. Hashed `/_app/immutable/` files are cached for 30 days; `index.html` is `no-cache`; Stockfish files keep their names, so they get one hour with revalidation. Until the k3s cutover, `task deploy:vps` copies `/usr/share/nginx/html` out of it into `/var/www/zugzwang`.
- **Stockfish**: WASM engine in `static/` (stockfish.js, stockfish.wasm, stockfish-worker.js) — worker loaded via `new Worker('/stockfish-worker.js#/stockfish.wasm')`. First load compiles WASM (~15-20s). Engine init is non-blocking with `engineReady` state flag.

### External APIs

- **Lichess Explorer** (`stores/lichess.ts`): fetches opening stats from `explorer.lichess.ovh` (masters + lichess databases). Results are cached in-memory with request debouncing and abort-on-supersede. `fetchExplorerQuiet()` is a non-aborting variant for batch analysis (used by `lineAnalysis.ts`). Backend proxies requests via `routes/explorer.rs` to avoid CORS.

### Key Invariant

The backend (shakmaty) is the canonical FEN source. When a move is added, the backend validates it, computes the resulting FEN, and returns it. The frontend must sync its board state to this backend-returned FEN, not chess.js's computed FEN.

## API Endpoints

| Path | Methods | Purpose |
|------|---------|---------|
| `/healthz`, `/readyz` | GET | Liveness and readiness probes (no session) |
| `/api/health` | GET | Readiness under `/api` for the external probe (no session) |
| `/api/auth/register` | POST | Register (username, email, password) → set session cookie |
| `/api/auth/login` | POST | Login (username, password) → set session cookie |
| `/api/auth/logout` | POST | Delete session, clear cookie |
| `/api/auth/me` | GET | Current user info (or 401) |
| `/api/repertoires` | GET, POST | List/create repertoires |
| `/api/repertoires/:id` | GET, PUT, DELETE | Single repertoire CRUD |
| `/api/repertoires/:id/moves` | GET, POST | Get move tree / add move |
| `/api/repertoires/:id/moves/:mid` | PUT, DELETE | Update annotation / delete subtree |
| `/api/training/:id/next` | GET | Next drill batch (due moves with full lines) |
| `/api/training/review` | POST | Submit drill result (triggers SM-2 update) |
| `/api/pgn/:id/import` | POST | Import PGN into repertoire |
| `/api/pgn/:id/export` | GET | Export repertoire as PGN |
| `/api/stats/overview` | GET | Global stats |
| `/api/stats/:id` | GET | Per-repertoire stats |
| `/api/stats/activity` | GET | Daily review counts (last 15 weeks) + current streak |
| `/api/stats/:id/heatmap` | GET | Accuracy by destination square |
| `/api/stats/:id/weakest` | GET | Top 10 weakest moves (lowest accuracy, min 3 attempts) |
| `/api/repertoires/:id/variants` | GET | List named variants |
| `/api/repertoires/:id/transpositions` | GET | Find transposition groups by FEN |
| `/api/repertoires/:id/gaps` | GET | Coverage gap analysis |

## SvelteKit Notes

- Use `import MoveTree from './MoveTree.svelte'` for recursive components (not deprecated `<svelte:self>`)
- All types are in `$lib/types/index.ts` — keep frontend types in sync with backend response shapes

## shakmaty 0.28 Notes

- `San::from_move()` and `Position::play()` take `Move` by value, not reference — clone if needed twice
- Use `UciMove` (not deprecated `Uci` alias)
- `Fen::from_position()` takes `&pos` reference
