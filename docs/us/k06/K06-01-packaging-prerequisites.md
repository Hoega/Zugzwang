# K06-01: Packaging prerequisites

Status: to do. Depends on: none. Can start now (no cluster needed). Decisions: D2 (frontend serving). Folds in question 4 (toolchain ages) from [open-decisions.md](open-decisions.md), because K06-02's grype gate would otherwise block on the first scan. Refs: K06 (out of scope: "no application change beyond what packaging needs"), P§3 (image refresh), P§3.2 K02 (GIT_SHA label, digest pinning), P§5.

## Story
**As** the operator,
**I want** the backend and frontend images to behave like well-formed Kubernetes workloads,
**so that** the chart can probe, roll and stop them without dropping requests, and CI can rebuild them weekly with fresh OS packages.

## Current state
- `backend/src/main.rs`: no health endpoint, no graceful shutdown (`axum::serve(...)` without `with_graceful_shutdown`). A SIGTERM kills in-flight requests. The process panics (`expect`) if Postgres is unreachable at startup.
- Logs: `tracing_subscriber::fmt()` in human-readable format, with ANSI colours by default. In Loki they become escape codes.
- `backend/Dockerfile`: `rust:1.88-bookworm` builder, `debian:bookworm-slim` runtime, uid 10001. `apt-get update && install ca-certificates` is a cacheable layer: with the buildx registry cache (K06-02), a weekly rebuild would reuse it and never pick up Debian fixes.
- `frontend/Dockerfile`: `node:25-alpine` build, a `scratch` image holding `/build`, copied out on the VPS. It serves nothing by itself.

## Rules
- **Only packaging changes.** No change to routes, handlers, the FEN invariant or the schema. Each code change below is small, tested, and justified by the platform.
- **Health endpoints** on the backend:
  - `GET /healthz`: the process is up. It never touches the database, so a slow database does not get the pod killed. Used by the liveness and startup probes.
  - `GET /readyz`: `SELECT 1` on the pool with a 1 s timeout. Returns 503 if that fails. Used by the readiness probe, so Traefik stops sending traffic to a pod that cannot reach Postgres.
  - `GET /api/health`: same check as `/readyz`, under the routed `/api` prefix, **unauthenticated**, body `{"status":"ok"}` with no version or detail. For the external probe (K06-07, D11). Added to the public router like `/api/auth/*`, and to the CLAUDE.md API table.
- **Startup against a database that is not ready yet**: retry the pool connection with backoff for up to 60 s before exiting non-zero, instead of panicking on the first failure. Kubernetes restarts the pod anyway. The retry avoids a CrashLoopBackOff delay when the backend and Postgres start together (first install, node reboot).
- **Migrations at startup stay** (`sqlx::migrate!`). During a rolling update two pods can start together: sqlx takes a Postgres advisory lock around migrations, so this is safe. Write it in CLAUDE.md so nobody "fixes" it with a Job.
- **Graceful shutdown**: on SIGTERM, stop accepting connections, finish in-flight requests (the chart gives 30 s), close the pool, exit 0. `axum::serve(...).with_graceful_shutdown(...)` with a `tokio::signal::unix` SIGTERM handler, plus Ctrl-C for local runs.
- **Logs**: `LOG_FORMAT=json` selects `tracing_subscriber::fmt().json()` (`json` feature), one object per line, no ANSI. The default stays human-readable for `task backend:run`. Never log a session token, password or e-mail (today nothing does; keep it that way).
- **Backend Dockerfile**:
  - `ARG APT_REFRESH` right before the `apt-get` line, with `apt-get upgrade -y` added. CI passes the build date, so the weekly rebuild busts that layer and installs Debian security fixes (same idea as carnet's `APK_REFRESH`, P§3.2 K02).
  - `ARG GIT_SHA` declared last in the final stage, used only in the label `org.opencontainers.image.revision`, plus `org.opencontainers.image.source=https://github.com/Hoega/Zugzwang`. Nothing changes at run time.
  - Run as numeric uid and gid 10001 (already the case) so `runAsNonRoot` can verify it. Writes nothing outside `/tmp`, so the root filesystem can be read-only.
  - A `.dockerignore` (`target/`, `.env*`) so no local secret or build output enters the build context.
- **Frontend image (D2, recommended A)**: `frontend/Dockerfile` final stage becomes `nginxinc/nginx-unprivileged:<pinned>-alpine` serving the build, listening on 8080 as uid 101, with `frontend/nginx.conf`:
  - `try_files $uri $uri/ /index.html` (SPA fallback, same as today's host nginx).
  - `Cache-Control: public, max-age=2592000, immutable` for `/_app/immutable/`. **Not** for `stockfish.js`, `stockfish.wasm` and `stockfish-worker.js`: they keep their names across versions, so they get a short `max-age` with revalidation. Today's host nginx caches every `.js` and `.wasm` for 30 days as immutable, which would pin an old Stockfish after an upgrade.
  - `application/wasm` MIME type for `.wasm`: check it in the image's `mime.types`, otherwise Stockfish falls back to slow loading or fails.
  - `index.html` with `Cache-Control: no-cache`, so a deploy shows up on the next load.
  - `server_tokens off`. Security headers stay on host nginx until K07, which moves them to Traefik.
  - `pid`, `client_body_temp_path` and the other temp paths under `/tmp`, so the root filesystem can be read-only (the chart mounts an `emptyDir` on `/tmp`).
  - `GET /healthz` returns 200 from nginx itself (`access_log off`).
  - Same `GIT_SHA` and source labels. No `APT_REFRESH`: the image is Alpine, so `apk upgrade` runs behind an `APK_REFRESH` argument.
- **Runtime and toolchain upgrade**, before CI exists, so K06-02's gate does not fail on day one:
  - Backend builder `rust:<current stable>-trixie`, pinned through `rust-toolchain.toml` (K06-02 reads the same file). Runtime `debian:trixie-slim` (Debian 13, full security support). Build and runtime on the same Debian release, so glibc matches.
  - Frontend build stage on the current Node Active LTS (Node 26 at the time of writing; check the release schedule), with the same version in CLAUDE.md ("Frontend requires Node >= …"), in the Taskfile's `frontend:check-node`, and in the CI setup (K06-02). The final image is nginx-unprivileged, so Node never ships. This upgrade is about supported tooling and `npm` advisories, not the runtime image.
  - `cargo update` within the current semver ranges, and `npm update` within the lockfile's ranges. `cargo test` and `npm run check` must pass. No major version bump of a dependency in this story.
  - **Scan baseline**: `task image:scan` (syft and grype pinned by digest, copied from carnetdecuisine's Taskfile) runs locally on both new images. The result is written in the story's evidence: no fixable High or Critical left, or each remaining one named with the reason it cannot be fixed yet (then K06-02 cannot start until it is fixed or the operator accepts a documented exception).
- **Local parity**: `task backend:run` and `task frontend:run` are unchanged. New tasks `task image:backend` and `task image:frontend` build the images locally the way CI does (K06-02 reuses them).

## Acceptance criteria
- **Given** the backend running, **when** `curl localhost:3000/healthz`, **then** 200 with no database query. **When** Postgres is stopped, **then** `/readyz` and `/api/health` return 503 within 2 s, and `/healthz` stays 200.
- **Given** the backend started before Postgres, **when** Postgres comes up within 60 s, **then** the backend connects, migrates and serves without restarting.
- **Given** a long request in flight (e.g. a large PGN import), **when** the process gets SIGTERM, **then** the request completes, new connections are refused, and the process exits 0 within 30 s.
- **Given** `LOG_FORMAT=json`, **then** every log line is valid JSON with `level`, `target`, `fields.message` and a timestamp, and contains no ANSI escape.
- **Given** the frontend image run with `docker run --read-only --tmpfs /tmp -u 101 -p 8080:8080`, **then** `/`, `/repertoire/<uuid>` (SPA fallback) and `/stockfish.wasm` (with `Content-Type: application/wasm`) are served, and the engine initialises in a browser pointed at it through the Vite proxy or a local nginx.
- **Given** the backend image run with `--read-only --tmpfs /tmp -u 10001`, **then** it starts and serves.
- **Given** both new images, **when** `task image:scan` runs locally, **then** grype reports no fixable High or Critical vulnerability (or the evidence lists each exception accepted by the operator).
- **Given** the upgraded toolchain, **then** `cargo test`, `npm run check` and `npm run build` pass, and the app works on a phone viewport through `task start`.
- **Given** two builds a week apart with the same commit and `APT_REFRESH` changed, **then** the apt layer is rebuilt (not from cache).
- `cargo test` covers the readiness handler (pool down, pool up) and the JSON log switch. `npm run check` passes.

## Tasks
1. Backend: `/healthz`, `/readyz`, `/api/health`, connection retry, graceful shutdown, `LOG_FORMAT`. Tests.
2. `backend/Dockerfile`: `APT_REFRESH`, `apt-get upgrade`, labels, `.dockerignore`.
3. `frontend/Dockerfile` and `frontend/nginx.conf` (D2), `.dockerignore`.
4. Taskfile: `image:backend`, `image:frontend`, `image:scan`.
5. Toolchain upgrade (Rust, Node, trixie), dependency updates within ranges, local scan baseline in the evidence.
6. CLAUDE.md: Node version, API table (`/api/health`), health endpoints, migrations-at-startup note, image layout.

## Out of scope
- OTLP instrumentation (D13).
- Hashing session tokens, the `Secure` cookie flag, the CORS `Any` policy (in "Questions", not packaging).
