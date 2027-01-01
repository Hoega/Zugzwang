# K06-04: Postgres in the cluster

Status: to do. Depends on: K06-03. **Blocked on D1** (StatefulSet or CloudNativePG). Decisions: D1, D6, D7, D18. Refs: K06 (Postgres rule), P§3 (storage), P§5, P§6, OBS§7.4.

This story is written for **D1 option A, a plain StatefulSet** (the recommendation). If the operator picks CloudNativePG, the rules on storage, version, sizing, metrics and the kill test still apply, and the StatefulSet section is replaced by an operator install (HelmRelease in carnetdecuisine's `deploy/infrastructure`, its namespace and NetworkPolicies, its PodMonitor) and a `Cluster` object in the chart.

**Cluster for testing**: carnetdecuisine's kind cluster is in use by the K05 work. Start the cluster part of this story once K05 releases it, or use `task k3s:dryrun` in `~/carnetdecuisine` after agreeing on it with whoever runs K05. Chart writing and `task k8s:check` need no cluster and can start earlier.

## Story
**As** a Zugzwang user,
**I want** my repertoires, review history and account stored in a database that survives restarts, upgrades and node reboots,
**so that** moving to the cluster never costs me my training history.

## Rules
- **StatefulSet** `zugzwang-postgres`, in the chart behind `postgres.enabled`, released as `zugzwang-db` (D3):
  - `replicas: 1`, `serviceName: zugzwang-postgres` (headless) plus a ClusterIP Service `zugzwang-postgres` on 5432 for the backend.
  - `podManagementPolicy: OrderedReady`, `updateStrategy: RollingUpdate`. With one replica, an update means a restart: a few seconds of `/readyz` failing, then the backend's pool reconnects.
  - **Image (D6, D18)**: `postgres:16.<minor>-trixie@sha256:…` (the Debian 13 variant, like the backend after K06-01), the same major as compose. Use the same or a newer minor than compose runs (`SELECT version()` on the VPS, a K06-08 task). Pinned by tag and digest in `values.yaml` (in git, not written by CI), `IfNotPresent`. Bumped by hand (D18).
- **Storage (D7)**: `volumeClaimTemplates` with `storageClassName: local-path-retain` (carnetdecuisine infrastructure), `ReadWriteOnce`, request `2Gi`. `local-path` does not enforce the size, so the real guard is the disk alert plus a database-size alert (K06-07). `PGDATA=/var/lib/postgresql/data/pgdata` (a subdirectory, the image's documented convention).
- **Pod Security `restricted` with the official image**: `runAsUser: 999`, `runAsGroup: 999`, `fsGroup: 999` (`fsGroupChangePolicy: OnRootMismatch`), `runAsNonRoot`, no capabilities, `RuntimeDefault` seccomp, `readOnlyRootFilesystem: true` with `emptyDir` on `/var/run/postgresql` (socket) and `/tmp`, and an `emptyDir` with `medium: Memory`, `sizeLimit: 64Mi`, on `/dev/shm` (it counts against the memory limit). Started as non-root, the entrypoint skips `gosu` and still initialises an empty `PGDATA` through `POSTGRES_USER=zugzwang`, `POSTGRES_DB=zugzwang` and `POSTGRES_PASSWORD` (Secret `zugzwang-db`). Check this on kind: it is the one place where the official image is not built for `restricted`.
- **Configuration** (ConfigMap mounted as `postgresql.conf` includes, or `-c` arguments), sized to the memory limit:
  - `shared_buffers=64MB`, `effective_cache_size=192MB`, `work_mem=4MB`, `maintenance_work_mem=32MB`.
  - `max_connections=20`: the backend pool is 5 (`db.rs`), doubled during a rolling update, plus the backup Job, the exporter and an operator `psql`.
  - `huge_pages=off` (the container cannot use them, and `try` logs noise).
  - `log_min_duration_statement=500ms`, `log_checkpoints=on`, `log_connections=off`, `log_line_prefix` without client addresses. Logs go to stderr, then through the Collector to Loki.
  - `password_encryption=scram-sha-256` (the image's default for `host` rules). Socket connections inside the pod are `trust` (the image's `pg_hba.conf`), which the exporter sidecar uses.
- **Resources**: requests `cpu: 100m`, `memory: 192Mi`; limit `memory: 384Mi`. Postgres gets the highest CPU request of the namespace, so it wins under contention (OBS§7.4: sites over observability). Re-measure after the data is in (K06-08) and record it for P§6. The budget for all of Zugzwang is ~350 MB.
- **Shutdown**: Kubernetes sends SIGTERM, which Postgres treats as a **smart** shutdown: it waits for every client to disconnect, and the backend's pool keeps connections open. So the pod is killed at the end of the grace period and crash recovery runs at the next start. Use `lifecycle.stopSignal: SIGINT` (fast shutdown, what the image's `STOPSIGNAL` asks for) if k3s v1.37 has the `ContainerStopSignals` feature enabled (check). Otherwise use a `preStop` exec `pg_ctl -D "$PGDATA" -m fast -w stop`. `terminationGracePeriodSeconds: 60`.
- **Probes**: startup and readiness `pg_isready -U zugzwang -d zugzwang -h /var/run/postgresql` (startup up to 5 minutes, so crash recovery after a hard kill has time), liveness the same command with a long period (30 s, 6 failures) so a heavy checkpoint does not get the pod killed.
- **Metrics**: a `postgres_exporter` sidecar (`quay.io/prometheuscommunity/postgres-exporter`, pinned by tag and digest) connecting through the shared socket (`DATA_SOURCE_NAME=postgresql://zugzwang@/zugzwang?host=/var/run/postgresql`, so no extra secret), port `metrics` 9187, restricted, requests `10m` and `16Mi`, limit `48Mi`. The scrape object (PodMonitor) and alerts come in K06-07.
- **PriorityClass**: the same as the apps' (higher than `observability`, OBS§7.4). Under memory pressure the stack is evicted first, never Postgres.
- **What deleting things does, written in the runbook**:
  - the pod: it comes back on the same PVC;
  - the StatefulSet or the release: the PVC stays (volumeClaimTemplate);
  - the PVC or the namespace: the PV stays `Released` with its directory (Retain, D7), and the runbook explains how to rebind it.
  - Only an explicit `kubectl delete pv` plus removing the directory loses data.
- **No backup in this story** (K06-06), and no data yet (K06-08).

## Acceptance criteria
- **Given** the release on kind with the restricted namespace, **then** Postgres initialises an empty `zugzwang` database as uid 999 with a read-only root filesystem, and the backend migrates it on first start.
- **Given** data written through the app, **when** the Postgres pod is deleted, **then** it comes back on the same PVC with the data, and the backend's `/readyz` recovers on its own, with no backend restart.
- **Given** a Postgres pod stopped with the configured shutdown, **then** the next start logs no crash recovery (`database system was shut down`, not `was interrupted`).
- **Given** the PVC deleted on kind (test cluster only), **then** the PV is `Released` and its directory is still on the node; the runbook's rebind steps bring the database back with its data.
- **Given** an app-only chart change released to `zugzwang`, **then** the Postgres pod is not restarted (D3).
- **Given** `kubectl exec` into the exporter, **then** `curl localhost:9187/metrics` shows `pg_up 1`.
- Memory at idle with data loaded is within the request, and the measured numbers are in the story's evidence and P§6.

## Tasks
1. Chart: StatefulSet, Services, ConfigMap, exporter sidecar, values and schema (image pinned with digest, storage class, resources), NetworkPolicy (K06-03's table).
2. **In carnetdecuisine**: the `local-path-retain` StorageClass in `deploy/infrastructure` (D7).
3. On kind: restricted start, pod kill, clean shutdown, PVC delete and rebind, app-only upgrade without a Postgres restart.
4. Check `ContainerStopSignals` on k3s v1.37.4 (feature gate state) and pick the shutdown mechanism.
5. Runbook `docs/runbooks/zugzwang-postgres.md`: connect (`k3s kubectl -n zugzwang exec -it zugzwang-postgres-0 -c postgres -- psql -U zugzwang`), restart, what deleting each object does, rebinding a Released PV, minor image bump, where the data lives on the host (`/var/lib/rancher/k3s/storage/pvc-…`).

## Out of scope
- Backups and restores (K06-06). Data migration (K06-08).
- Major version upgrade (after K06-10, D6). Replication, PITR, connection pooling (PgBouncer): not needed with 5 connections.
