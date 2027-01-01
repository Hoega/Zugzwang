# K06-08: Migration rehearsal and cutover runbook

Status: to do. Depends on: K06-05, K06-06, K06-07, and K06-11 live in production (so no dump made here holds a usable session token). Decisions: D6, D15, D16, D17. Refs: K06 (cutover rule and acceptance), K05 (the carnetdecuisine cutover pattern), carnet CLAUDE.md "Commands for the operator to paste".

## Story
**As** the operator,
**I want** the data move and both rollback paths rehearsed on the real VPS, timed, with a runbook someone else could follow,
**so that** the real cutover holds no surprise and stays within an announced window.

## Downtime budget
| | Value | Why |
|---|---|---|
| Announced window | 30 min | a round number users can plan around, about three times the expected duration |
| Target write downtime (maintenance page on → cluster serving) | ≤ 10 min | a dump and restore of a database of a few MB takes seconds. Most of the time goes to checks |
| Decision point | T+20 min | if the cluster is not serving correctly by then, **rollback A**, no debugging in the window |
| Rollback A duration | ≤ 5 min | K06 acceptance criterion |
| Data loss allowed | none | everything written before the maintenance page went up is in the dump |

The rehearsal measures each step. If the measured total goes over 10 minutes, the plan changes before the cutover, not during it.

## Rules
- **Facts first** (inputs for D6 and D15): on the VPS, read-only:
  - the compose Postgres version (`SELECT version()`);
  - database size (`pg_database_size`) and row counts per table;
  - active users: unexpired `sessions`, distinct `user_id` in `review_log` over 30 days;
  - requests per hour over 4 weeks from host nginx's access log;
  - the largest request body seen on `/api/pgn/*/import` and `/api/bundle/import`;
  - host nginx's `client_max_body_size`.
  Record them in this story's evidence, with no personal data (counts only).
- **Scripts** in this repository, copied to the VPS with `scp` and run with `sh` (no heredocs, one-line commands):
  - `scripts/k8s/db-compare.sh <source> <target>`, where a source is `compose` or `cluster[:<db>]`. For every table in `public` (discovered, not hard-coded), it prints the row count and `md5(string_agg(t::text, '|' ORDER BY t::text))` with `SET TimeZone='UTC'`, plus `_sqlx_migrations` (version, checksum). It exits non-zero on any difference. Every table, `sessions` included: the migration dump keeps sessions so users stay signed in (with K06-11 they are hashes, so the dump is not a credential store).
  - `scripts/k8s/migrate-dump.sh`: `docker compose -f /root/Zugzwang/docker-compose.prod.yml exec -T db pg_dump -U zugzwang -d zugzwang -Fc` to `/root/zugzwang-migration/<UTC ts>.dump` (directory 0700, file 0600), then `pg_restore --list` to check it, then a checksum.
  - The restore uses `scripts/k8s/zugzwang-restore.sh --replace` (K06-06) with the migration dump.
  - `scripts/k8s/reverse-migrate.sh`, for rollback B: it first takes a safety dump of the compose database (its frozen pre-cutover state, kept with the migration dumps). Then it dumps the cluster database with the cluster's `pg_dump` (same major, D6), restores it into the compose database (`docker compose exec -T db` `dropdb --force`, `createdb`, `pg_restore`), and runs `db-compare.sh cluster compose`.
- **Host nginx configurations**, all three in this repository's `nginx/` and all three already in `/etc/nginx/sites-available/` before the window, switched with a symlink and `nginx -t && systemctl reload nginx`:
  - `zugzwang.conf`: today's file, compose (kept as the rollback target).
  - `zugzwang-maintenance.conf` (D16): the same TLS server block, with `location / { return 503; }` plus a small static maintenance page (`error_page 503 /maintenance.html`, served from a directory that holds only that file) and `Retry-After: 600`.
  - `zugzwang-k3s.conf`: the same TLS server block and security headers, `location / { proxy_pass http://127.0.0.1:30080; }` with `Host`, `X-Real-IP`, `X-Forwarded-For` and `X-Forwarded-Proto`, `client_max_body_size` as measured above, and no `root` or static location: Traefik serves everything. Proxy timeouts at least as long as today's for PGN imports.
  - A `scripts/nginx-switch.sh <compose|maintenance|k3s>` that swaps the symlink, runs `nginx -t`, reloads, and prints which one is live. This avoids typing paths in a hurry.
- **Cutover sequence** (this is what the runbook `docs/runbooks/zugzwang-cutover.md` holds, rehearsed here step by step, each step with its expected output and time):
  0. **Pre-checks** (T−30 min): cluster releases Ready, last night's backup present and its `--scratch` drill passed this week, dashboards open, `scripts/probe.sh` running on the laptop, compose healthy, a fresh off-host copy of the compose database made (D10), rollback scripts on the VPS, a written go/no-go checklist.
  1. T+0: `nginx-switch.sh maintenance`. Writes stop at the edge.
  2. `docker compose -f docker-compose.prod.yml stop backend`. Compose Postgres keeps running, untouched from here on.
  3. `migrate-dump.sh`.
  4. Hold the cluster backend at 0 (D17 A): `flux suspend helmrelease zugzwang -n zugzwang`, `k3s kubectl -n zugzwang scale deploy/zugzwang-backend --replicas=0`.
  5. `zugzwang-restore.sh --replace <migration dump>` (it takes its own safety dump of the empty-stack database first).
  6. `db-compare.sh compose cluster`: **every** table equal, or stop and roll back A.
  7. `flux resume helmrelease zugzwang -n zugzwang`, so Flux restores the replica count. Wait for Ready.
  8. Check through the NodePort with the Zugzwang host: `/api/health`, sign in with the operator's account, list repertoires, open one, get a drill batch. Known records, picked before the window (the operator's own repertoire names and move counts), match what compose showed.
  9. `nginx-switch.sh k3s`. Users are back.
  10. External checks on a phone and the laptop: sign in is kept (same session cookie), a drill, a move added in the builder, the explorer, Stockfish analysis.
  11. Watch for 30 min: Traefik RED (no 5xx burst), backend logs, Postgres. Then announce the end.
- **Rollback A** (during the window, nothing written to the cluster by users yet): `nginx-switch.sh maintenance`, then `docker compose start backend`, then `nginx-switch.sh compose`. Compose's database was never modified, so it is exactly as before step 1. ≤ 5 min.
- **Rollback B** (after step 9, within the 7-day keep period, users may have written to the cluster): maintenance page, cluster backend at 0 (step 4), `reverse-migrate.sh`, compare, `docker compose start backend`, `nginx-switch.sh compose`. It loses nothing. It takes as long as a migration (~10 min), so announce it as a short maintenance. The decision rule is in the runbook: rollback B for an issue that cannot be fixed forward within a day, otherwise fix forward (pin the chart or patch).
- **Rehearsal on the VPS**, with users still on compose and **no** switch of the public site:
  - Steps 3 to 8 for real: dump compose **without stopping its backend** (a consistent `pg_dump` snapshot; writes during the rehearsal do not matter, because the cluster copy is thrown away), then the restore, compare, and checks through the NodePort.
  - Steps 1, 2 and 9 rehearsed on the switching mechanism only: `nginx-switch.sh` against a **test server block** on a throwaway hostname (`server_name zugzwang-rehearsal.invalid`, reached with `curl --resolve`), so the live site is never in maintenance.
  - Rollback B rehearsed into a **scratch compose project** (`docker compose -p zugzwang-rehearsal`, `postgres:16` on another volume, no published port), never into the production compose database.
  - Each step timed. The total of steps 1 to 9, with the switches estimated from the test server block, must fit the budget.
- **Rehearsal of D17 B** (optional, if the operator wants the GitOps-only path): the same with `backend.replicas: 0` pushed through git, timed, so the runbook can state both durations.
- **Users**: the rehearsal's restore overwrites the cluster database (empty or from an earlier rehearsal). It never touches compose's database or its users' sessions.
- **The rehearsal is valid for 7 days**. After that, or after any change to the chart, scripts or nginx files, run it again before K06-09.

## Acceptance criteria
- **Given** the rehearsal, **then** `db-compare.sh compose cluster` reports every table equal, migrations included, and a few known records (the operator's repertoires, their move counts, the latest review date) match.
- **Given** the cluster restored from the rehearsal dump, **when** the operator signs in through the NodePort with a session cookie copied from the live site, **then** they are signed in (session hashes migrated). Signing in with a password also works.
- **Given** the timed rehearsal, **then** steps 1 to 9 fit in 10 minutes, and the measured durations are written in the runbook.
- **Given** rollback A rehearsed on the test server block, **then** the switch back to `compose` serves within 5 minutes with no failed `nginx -t`.
- **Given** rollback B rehearsed into the scratch compose project, **then** `db-compare.sh cluster compose-rehearsal` reports equal.
- **Given** the runbook, **when** read by someone other than the operator (or read aloud step by step without the author filling gaps), **then** every step names the command, where to run it, its expected output, and what to do if it differs.
- No dump is left outside `/root/zugzwang-migration/` (0700) or outside the encrypted off-host copy.

## Tasks
1. Collect the facts (read-only queries and log analysis on the VPS). Feed D6 and D15.
2. Scripts: `db-compare.sh`, `migrate-dump.sh`, `reverse-migrate.sh`, `nginx-switch.sh`. nginx files: `zugzwang-maintenance.conf` with its page, `zugzwang-k3s.conf`.
3. Install the nginx files on the VPS (copy, `nginx -t`, not enabled). Set up the test server block for the rehearsal.
4. Rehearsal: dump, restore, compare, NodePort checks, switch test, rollback A and B rehearsals, timings.
5. `docs/runbooks/zugzwang-cutover.md`: the full sequence, go/no-go checklist, rollback A and B, decision rules, the 7-day keep period, contacts (the operator) and the "if the operator is unreachable" note (leave compose serving: do nothing).
6. Remove the rehearsal leftovers: the scratch compose project and its volume, the test server block, rehearsal dumps older than the latest.

## Out of scope
- The real switch (K06-09).
- Moving TLS to the cluster (K07).
