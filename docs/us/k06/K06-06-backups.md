# K06-06: Backups and restore drill

Status: to do. Depends on: K06-04, K06-05. **The off-host part is blocked on P§9.1** (off-host backup target, a platform decision not taken here). Decisions: D8, D9, D10. Refs: K06 (backups rule), K08 (off-host copies and the recurring drill), P§9.1, carnet CLAUDE.md "Single points of failure" (VPS row: "off-host backups and restore drill").

## Story
**As** a Zugzwang user,
**I want** my data dumped every day and the restore proven,
**so that** a bad migration, a mistaken delete or a broken disk costs at most a day of training history, not all of it.

## What this protects against, and what it does not
| Failure | On-host dumps (this story) | Off-host copy (P§9.1) |
|---|---|---|
| Bad migration, application bug, mistaken `DELETE` | yes (RPO 24 h) | yes |
| PVC or namespace deleted | yes, and the Retain policy (D7) usually saves the live data too | yes |
| Disk failure, VPS lost, Hostinger account problem | **no**: the dumps sit on the same disk | yes |
| Ransomware or an attacker with root on the VPS | no | only if the copy cannot be deleted from the VPS (pull model or append-only bucket) |

Today, compose has **no** backup at all. This story is strictly better than today even before P§9.1. The cutover's condition is D10.

## Rules
- **CronJob** `zugzwang-backup` in the chart (behind `postgres.enabled`, so it belongs to the `zugzwang-db` release):
  - Schedule `30 3 * * *`, `timeZone: Europe/Paris` (D9). `concurrencyPolicy: Forbid`, `startingDeadlineSeconds: 3600` (a node rebooted at 04:00 still runs a late job), `successfulJobsHistoryLimit: 3`, `failedJobsHistoryLimit: 3`, `backoffLimit: 2`, `activeDeadlineSeconds: 900`.
  - Image: **the same `postgres` image and digest as the StatefulSet**, so `pg_dump` is never older than the server.
  - Command (a script in a ConfigMap, `set -eu`): `pg_dump -h zugzwang-postgres -U zugzwang -d zugzwang -Fc -Z 6` (complete, sessions included: with K06-11 they hold only hashes, so D8 is moot. If K06-11 is not done, add `--exclude-table-data=sessions` per D8) into `/backups/zugzwang-<UTC yyyymmddThhmmssZ>.dump.partial`, then `pg_restore --list` on it (catches a truncated archive), then rename it to `.dump` and write a `sha256sum` file next to it. Finally, delete dumps older than 14 days (D9), **only after** the new dump is verified, and never the last 3 whatever their age.
  - Password through `PGPASSWORD` from `secretKeyRef` (`zugzwang-db`). Restricted security context (uid 999), read-only root filesystem, `/tmp` in an `emptyDir`.
  - Resources: requests `50m` and `64Mi`, limit `256Mi`.
  - NetworkPolicy (K06-03): egress DNS and Postgres 5432 only.
- **Backup volume**: its own PVC `zugzwang-backups` (`local-path-retain`, 2 Gi), **not** the database's PVC. Deleting the database volume leaves the dumps, and the dumps can be read without starting Postgres.
- **Dumps are sensitive**: they hold e-mails and Argon2id password hashes (and live session tokens if K06-11 is not done). The files are mode 0600, owned by uid 999. Off-host copies are **encrypted on the VPS before they leave** (`age` to a recipient public key committed in this repository; the private key lives only in the operator's password manager, printed in the runbook as "where", never "what"). An unencrypted dump never leaves the VPS.
- **Restore script** `scripts/k8s/zugzwang-restore.sh` (copied to the VPS with `scp` and run with `sh`, per carnet CLAUDE.md's paste rules). Two modes:
  - `--scratch`: restore the newest (or a named) dump into a **new database** `zugzwang_restore_test` in the same Postgres, run the comparison script (K06-08, `scripts/k8s/db-compare.sh`) against the live database, print row counts per table and the `_sqlx_migrations` versions, then drop the scratch database. The live database and the app are never touched. This mode is the drill.
  - `--replace`: the real restore. It refuses to run unless the `zugzwang` HelmRelease is suspended and the backend is at 0 replicas (it checks both), takes a safety dump of the current database first, then `dropdb --force zugzwang`, `createdb -O zugzwang zugzwang`, `pg_restore --no-owner --role=zugzwang --exit-on-error`. It prints what to do next (resume, scale up, check). Used by K06-08 and in an incident.
  - Both verify the `sha256sum` before restoring and stream the dump into `k3s kubectl exec -i zugzwang-postgres-0 -c postgres -- pg_restore …`. The dump stays on the host side, with no copy into the pod.
- **Restore test in this story**: run `--scratch` on the VPS against a real CronJob dump, and `--replace` on kind (never on the VPS here; K06-08 rehearses it there with the migration dump).
- **Off-host (blocked on P§9.1)**: what Zugzwang needs from the decision is a few MB a week, client-side encryption, a restore path that does not need the cluster, and ideally copies the VPS cannot delete. Once P§9.1 is decided, K08 adds the copy (a second CronJob with egress 443 to the bucket, or a pull from the laptop) and the recurring drill. **Until then (D10 A)**: the operator runs `scripts/k8s/zugzwang-offhost-copy.sh` from the laptop weekly. It pulls the newest dump over SSH, encrypts it with `age` before it is written to disk, keeps 8 weeks, and prints the check (size, `pg_restore --list` head on a decrypted stream). A calendar reminder, not an alert.
- **Alerts** (with K06-07, rules in carnetdecuisine, D12):
  - `ZugzwangBackupMissing`: no successful Job for 26 h (`time() - kube_cronjob_status_last_successful_time{namespace="zugzwang",cronjob="zugzwang-backup"} > 26*3600`, and also when the series is absent while the CronJob exists). Severity `notify`.
  - `ZugzwangBackupFailed`: a failed Job in the last 24 h (`kube_job_status_failed`). Severity `digest`.
- **Runbook** `docs/runbooks/zugzwang-backup.md`, written for someone who is not the operator: where the dumps are (PVC path on the host), how to list them, how to run the drill (`--scratch`), how to restore for real (`--replace`) step by step, how to decrypt an off-host copy and restore it into a fresh `postgres:16` container on any machine (the "cluster is gone" case), and the two alerts' runbook sections.

## Acceptance criteria
- **Given** the CronJob on the VPS, **then** the next morning `zugzwang-backups` holds a `.dump` with its checksum, the job's log shows `pg_restore --list` passed, and no `.partial` file is left.
- **Given** a dump, **when** `zugzwang-restore.sh --scratch` runs on the VPS, **then** every table's row count and checksum match the live database (sessions included, with K06-11), and the scratch database is dropped.
- **Given** 16 days of dumps (simulated on kind with `--dry-run` dates, or by touching files), **then** the job keeps 14 days and never fewer than 3 files.
- **Given** the Postgres pod stopped during the backup window (on kind), **then** the Job fails, retries, and `ZugzwangBackupFailed` appears in the digest. `ZugzwangBackupMissing` fires after 26 h without success.
- **Given** `--replace` on kind with the backend still running, **then** the script refuses and says why. With the HelmRelease suspended and the backend at 0, it restores, and the app works after resume.
- **Given** an off-host copy made with the laptop script, **when** it is decrypted and restored into a throwaway `postgres:16` container on the laptop, **then** the comparison script matches the source dump.
- No unencrypted dump exists outside the VPS.

## Tasks
1. Chart: CronJob, script ConfigMap, backup PVC, NetworkPolicy, values (schedule, retention).
2. `scripts/k8s/zugzwang-restore.sh` (`--scratch`, `--replace`), `scripts/k8s/zugzwang-offhost-copy.sh` (laptop), an `age` recipient file `deploy/backup-recipient.txt` (public key only).
3. On kind: retention, failure and retry, `--replace` guard and restore.
4. On the VPS: first scheduled dump, `--scratch` drill, first off-host copy and its restore on the laptop.
5. **In carnetdecuisine**: the two alerts (with K06-07), the off-host requirements added to P§9.1's entry as input (not a decision), the K08 note that Zugzwang's dumps are on the `zugzwang-backups` PVC.
6. Runbook `docs/runbooks/zugzwang-backup.md`.

## Out of scope
- Choosing the off-host target (P§9.1) and automating the copy and the recurring drill (K08).
- PITR and WAL archiving (D1 B, after K08).
