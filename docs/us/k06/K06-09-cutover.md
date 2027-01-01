# K06-09: Cutover

Status: to do. Depends on: K06-08 (rehearsal less than 7 days old, and nothing changed since). **Blocked on D15** (window and announcement) and on D10 (off-host interim accepted, or P§9.1 decided). Refs: K06 (cutover and acceptance), `docs/runbooks/zugzwang-cutover.md` (K06-08).

## Story
**As** a Zugzwang user,
**I want** the site moved during a short, announced window, with my repertoires, my review history and my sign-in intact,
**so that** I keep training as before and notice only the maintenance page.

## Rules
- **Announce** the window 7 days ahead and remind users the day before (D15). During the window, the maintenance page (D16) states the expected end time.
- **Follow `docs/runbooks/zugzwang-cutover.md` exactly**. Any deviation is written in the runbook's log section with the time and the reason. If something is not in the runbook, it is a reason for rollback A, not for improvising.
- **Go/no-go at T−30 min** (the runbook checklist), all required:
  - K06-11 live in production (no raw session token in the migration dump); K06-12 recommended;
  - rehearsal done in the last 7 days;
  - cluster releases Ready;
  - backup and drill of the week passed;
  - off-host copy of the compose database made (D10);
  - `ZugzwangPostgresDown`, `ZugzwangBackupMissing` and the Flux alerts quiet;
  - host `MemAvailable` above 2 GiB;
  - the probe loop running.
  One missing item means no-go: postpone and re-announce.
- **Decision point at T+20 min**: not serving correctly from the cluster means rollback A.
- **Measurement**: the laptop probe (`scripts/probe.sh`) gives the downtime: from the first non-200 on `/api/health` to the last. The maintenance page's 503s count as downtime.
- **After the switch**: compose keeps its stopped backend and its running Postgres, untouched, for **7 days** (rollback B). The cluster is the only writer. **Never restart the compose backend while nginx points at the cluster**: two writers on two databases would split the data. The runbook says so in bold, and `docker compose start backend` appears only inside the rollback sections.
- **Reboots during the 7 days**: unattended-upgrades may reboot the VPS at 04:00. The compose backend has `restart: unless-stopped`, and Docker leaves a container stopped by hand stopped after a reboot. Check this once after the first night (`docker compose ps`), because a running compose backend would be a second writer.
- **Deploys during the 7 days**: the new flow (push `main`, CI, Flux) is live from the switch on. `task deploy:vps` and `deploy:quick` must not run. They would rebuild and start the compose backend. Before the window, make both tasks fail with a message pointing to the new flow (a one-line guard, removed with them in K06-10).
- **Weekly refresh cron** (`/etc/cron.d/zugzwang-refresh`): it runs `docker compose up -d`, which would **start the compose backend**. Disable it before the window (comment it out or move the file aside, as the runbook says), and delete it in K06-10.
- **Docs the same day**: this repository's CLAUDE.md "Deployment / Production" section says production runs on k3s, that the deploy is push-to-main, that rollback is by pin, and that compose is kept stopped until the removal date. Tick P§10 in carnetdecuisine ("K06 cutover done, compose removal on <date>").

## Acceptance criteria
- **Given** the cutover, **then** the measured downtime is within the announced window, and write downtime (maintenance page on → cluster serving) is within the 10-minute target, or the gap is explained in the story's evidence.
- **Given** the migration's `db-compare.sh`, **then** every table matched, so no data written before the maintenance page went up is missing.
- **Given** a user signed in before the cutover, **then** they are still signed in after it, on a phone and on a desktop, and can drill, add a move and open the explorer. Stockfish loads.
- **Given** the 30 minutes after the switch, **then** Traefik shows no sustained 5xx on Zugzwang, and no `Zugzwang*` alert fired.
- **Given** the next push to `main` after the cutover, **then** it is live within 15 minutes with no manual command, and a Grafana annotation shows it.
- **Given** the following night, **then** the first production backup of the migrated data exists, and a `--scratch` drill on it passes.
- `/etc/cron.d/zugzwang-refresh` is disabled, `task deploy:vps` refuses to run, and the compose backend is stopped.
- The story's evidence holds: timings per step, the probe's downtime, the compare output (counts only), and any runbook deviation.

## Tasks
1. Announce (D15). Set the window in the runbook. Guard `deploy:vps` and `deploy:quick`.
2. Run the runbook: pre-checks, steps 1 to 11, evidence.
3. The same day: disable the refresh cron, update CLAUDE.md, record the cutover in P§10, and write the compose removal date (T+7 days) in the runbook.
4. T+1: check the first backup and drill, and the overnight dashboards.
5. During the 7 days: watch the dashboards daily. Decide fix-forward or rollback B (runbook rule) if anything goes wrong.

## Out of scope
- Removing compose, the volume and the old deploy (K06-10).
- TLS and security headers moving into the cluster (K07).
