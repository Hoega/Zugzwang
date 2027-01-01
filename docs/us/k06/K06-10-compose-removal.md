# K06-10: Compose removal and docs

Status: to do. Depends on: K06-09 plus 7 days without trouble (no rollback B, no open `Zugzwang*` alert). Refs: K06 (step 6: "after 7 days, remove the compose stack, the volume (after a final dump kept off host), the refresh cron, `/var/www/zugzwang`"), K07 (next: edge takeover, Docker removal).

## Story
**As** the operator,
**I want** everything the compose deployment left behind removed, and the docs describing only what runs,
**so that** nobody deploys or restores the old way by mistake, and K07 can remove Docker and host nginx's static serving.

## Rules
- **Final copies before deleting anything**:
  - a last dump of the **compose** database (frozen at the cutover), encrypted with `age` and copied off host, kept for 90 days. It is the pre-cutover state, the last link to the old system;
  - a fresh encrypted off-host copy of the **cluster** database;
  - check that both decrypt and that `pg_restore --list` reads them.
- **Remove on the VPS**, in this order, each step in the runbook with its check:
  1. `docker compose -f docker-compose.prod.yml down` (the Postgres container and the stopped backend).
  2. The volume `zugzwang_postgres-data` (check its exact name with `docker volume ls` first). **This is the irreversible step**: only after both final copies are verified.
  3. The Zugzwang images (`docker image rm` of the backend and `zugzwang-frontend` images, then `docker image prune`).
  4. `/etc/cron.d/zugzwang-refresh` (disabled in K06-09) and `/var/log/zugzwang-refresh.log` (or keep the log, rotated: operator's choice).
  5. `/var/www/zugzwang` (host nginx no longer serves it since the cutover: check that `zugzwang-k3s.conf` has no `root` pointing there).
  6. `/etc/nginx/sites-available/zugzwang.conf` (the compose version) and the maintenance config stay **until K07** as the documented fallback for an edge problem. K07 removes host nginx altogether. `nginx/zugzwang.conf` in this repository becomes the k3s proxy version, with a comment that K07 replaces it.
  7. `/root/zugzwang-migration/`: delete the migration dumps (the off-host copies remain).
  8. `/root/Zugzwang`: the VPS clone. First check nothing still reads it: cron, scripts, the `secrets.sh` source (the Lichess token was copied to `/root/k8s-secrets/` in K06-05). Then delete the clone, **including its `.env`**, and delete its GitHub deploy key or SSH credential (the clone pulled over SSH). Flux reads the repository on its own (K06-05).
- **Remove in this repository**:
  - `docker-compose.prod.yml`, `.env.production.example`, `scripts/refresh-images.sh`;
  - the Taskfile's `deploy:vps`, `deploy:restart` and `deploy:quick`, replaced by `deploy:status` (the deployed chart version and app SHA through the tunnel, using carnetdecuisine's `task vps:flux` or an equivalent pinned flux CLI) and `deploy:reconcile` (fetch now instead of waiting for the interval);
  - keep `docker-compose.yml` (local development database) and `task db*`.
- **CLAUDE.md rewrite** ("Commands", "Deployment / Production", "VPS maintenance and hardening", the cron table):
  - Deploy = push `main`: CI builds, scans and signs, then publishes the chart, and Flux rolls out within minutes. Rollback = pin on the OCIRepository (`docs/runbooks/zugzwang-rollback.md`). Break-glass = P§8.1.
  - Production layout: namespace `zugzwang`, releases `zugzwang-db` and `zugzwang`, Secrets from `secrets.sh`, backups (`docs/runbooks/zugzwang-backup.md`), dashboards and alerts.
  - The cron table loses `zugzwang-refresh` (the weekly CI rebuild replaces it). The VPS hardening notes point to carnetdecuisine's DESIGN.md §11 and PLATFORM.md for what is shared.
  - The host nginx note changes to "proxies to Traefik until K07".
  - The API table gains `/api/health` (if not done in K06-01).
- **In carnetdecuisine**: P§6 gets Zugzwang's measured memory; P§10 ticks K06; DESIGN.md §11 (the shared VPS notes) drops Zugzwang's compose and cron; the "Single points of failure" table drops anything compose-specific.
- **Free port**: `127.0.0.1:3000` is no longer used on the VPS (OBS US 08 mentioned it). Check with `ss -ltn`.

## Acceptance criteria
- **Given** the removal, **then** `docker ps -a`, `docker volume ls` and `docker images` show nothing of Zugzwang, `/etc/cron.d/` has no `zugzwang-refresh`, `/var/www/zugzwang` and `/root/Zugzwang` are gone, and nothing listens on `127.0.0.1:3000`.
- **Given** the final compose dump's off-host copy, **when** it is decrypted and restored into a throwaway `postgres:16` on the laptop, **then** `db-compare.sh` matches the counts recorded at the cutover.
- **Given** the site after the removal, **then** the probe shows no interruption, and the next nightly backup and the weekly CI rebuild both succeed.
- **Given** this repository, **then** `grep -rn "deploy:vps\|docker-compose.prod\|refresh-images"` finds nothing outside `docs/us/k06/` and git history, and CLAUDE.md describes only the k3s deploy.
- K07's dependency on K06 is met: P§10 ticked, and the carnetdecuisine docs updated.

## Tasks
1. Final copies and their checks.
2. VPS removal steps 1 to 8, with checks (runbook section "Removing compose").
3. This repository: files and tasks removed, `deploy:status` and `deploy:reconcile` added, CLAUDE.md rewritten, nginx conf updated.
4. **In carnetdecuisine**: P§6, P§10, DESIGN.md §11, the "Single points of failure" table.
5. Evidence in the story: command outputs (no secrets), the final `ss -ltn`, the memory before and after.

## Out of scope
- Removing Docker, host nginx and certbot (K07).
- Postgres major upgrade (its own story, D6). Zugzwang SLOs (K06-07 out of scope).
