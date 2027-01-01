# K06-07: Telemetry

Status: to do. Depends on: K06-05, carnet OBS US 08 (stack on the VPS). The long-term probe (D11 A) depends on carnetdecuisine's OBS US 07 (the prober), **not built yet**: until it exists, this story delivers Traefik metrics, pod logs, Postgres metrics, backup alerts, and the laptop probe for the cutover. Decisions: D11, D12, D13. Refs: OBS§7 (stack: Collector DaemonSet reading every pod's logs, kube-prometheus-stack, Loki, Tempo), OBS§7.5 (Kubernetes self-monitoring, Traefik PodMonitor), OBS§9 (privacy), OBS§11 (dashboards, runbooks), K06 (acceptance: "the Zugzwang workloads appear in the observability stack").

## Story
**As** the operator,
**I want** Zugzwang's logs, request metrics, database health and backups visible in the same Grafana as carnetdecuisine, with alerts that point to runbooks,
**so that** I can watch the cutover, see a regression the day it happens, and hand an alert to someone who is not me.

## What comes for free, and what this story adds
| Signal | Source | Work |
|---|---|---|
| Container CPU, memory, restarts, OOMKills, evictions | cAdvisor and kube-state-metrics (OBS§7.5) | none: check it shows up |
| Pod logs (backend JSON, nginx access, Postgres) | Collector `file_log` reads every pod's logs into Loki, with `service_name` from `app.kubernetes.io/instance` or `name` (OBS§7.6) | set the `resource.opentelemetry.io/service.name` annotation for clean names; check the JSON is parsed |
| Kubernetes events (failed probes, scheduling) | Collector `k8s_objects` | none |
| HTTP rate, errors, latency per route | **Traefik's metrics** (PodMonitor from OBS US 08), labelled by router and service | dashboard panels and alerts filtered to Zugzwang's services |
| Postgres health | `postgres_exporter` sidecar (K06-04) | PodMonitor, alerts |
| Backups | kube-state-metrics CronJob and Job metrics | alerts (K06-06) |
| Availability from outside (DNS, TLS, host nginx) | prober (D11) and a cutover loop | prober target, laptop script |
| Deploys | Flux notification Provider → Grafana annotations (OBS§7.7) | include `zugzwang` in the Alert's sources |
| Traces, application metrics | none yet | **out of scope** (D13) |

## Rules
- **Service names** (OBS§5 naming): `zugzwang-backend`, `zugzwang-frontend`, `zugzwang-postgres`, set by the chart as the pod annotation `resource.opentelemetry.io/service.name` (the Collector's first choice, OBS§7.6). `deployment.environment.name=prod` comes from the Collector's resource processor, as for carnetdecuisine.
- **Logs**:
  - The backend logs JSON (`LOG_FORMAT=json`, K06-01). Check in Loki that the level lands in `detected_level` and the message is readable, then add a Collector `transform` rule parsing the JSON body only if Loki's automatic detection is not enough (carnetdecuisine change, keep it small).
  - The frontend's nginx access log: keep the default combined format or switch to JSON in `frontend/nginx.conf`. It holds the client IP as seen by the pod, which is Traefik's pod IP, so no personal data.
  - Postgres logs with no client address and no statement parameters (K06-04 settings). `log_min_duration_statement` logs statement text with literal values: Zugzwang's statements are parameterised (`$1`), so no user value appears. Check it once in Loki.
  - Privacy (OBS§9): no e-mail, username, session token or password in any log. The Collector's `transform/pii` still redacts e-mails as a second line. Usernames are not e-mails but are personal data: the backend does not log them today. Keep it that way, and say so in CLAUDE.md.
- **Traefik RED for Zugzwang**: Traefik names Gateway API services and routers after the namespace, route and backend. Filter `traefik_service_requests_total`, `traefik_service_request_duration_seconds_bucket` on `service=~"zugzwang-.*"` (check the exact label values on the VPS). Split `/api` (backend) from static files (frontend) by service. That gives rate, 5xx ratio and p50, p95 and p99 per component without touching the application.
- **Postgres metrics**: a `PodMonitor` for port `metrics` (9187) in the chart, behind `metrics.podMonitor.enabled` (the CRD exists on the VPS; off on plain kind unless the stack is up). Dashboard: `pg_up`, connections against `max_connections`, database size (`pg_database_size_bytes`), transactions, deadlocks, cache hit ratio, longest transaction.
- **Alerts** (D12, recommended in carnetdecuisine's `rules/zugzwang.yml`, `promtool`-tested, routed by the existing tree: `notify` → ntfy, `digest` → the 08:30 digest). Every alert has a runbook in **this** repository, `docs/runbooks/<AlertName>.md`, linked by `runbook_url`, and its summary holds no data (OBS§9.2):

  | Alert | Condition | Severity |
  |---|---|---|
  | `ZugzwangDown` | no Ready backend or frontend pod for 5 min (`kube_deployment_status_replicas_available`); once OBS US 07 exists, also the probe failing 5 min in a row (D11) | notify |
  | `ZugzwangHighErrorRate` | Traefik 5xx over 5 % of `/api` requests for 10 min, with at least 20 requests (low traffic: no alert on 1 error out of 3) | notify |
  | `ZugzwangPostgresDown` | `pg_up == 0` or the exporter absent for 5 min | notify |
  | `ZugzwangPostgresConnectionsHigh` | connections over 80 % of `max_connections` for 15 min | digest |
  | `ZugzwangDatabaseGrowing` | database size over 1 GiB, or growing over 50 % in 7 days (`local-path` does not enforce the PVC size) | digest |
  | `ZugzwangBackupMissing`, `ZugzwangBackupFailed` | K06-06 | notify, digest |

  The mixin's `KubePodCrashLooping`, `KubePodNotReady`, `KubePersistentVolumeFillingUp` (which may not work on `local-path`: check it) and the node filesystem alerts already cover the rest. Do not duplicate them.
  No SLO for Zugzwang in K06: writing CUJs and SLOs like OBS§2 and §3 is its own story, if the operator wants one.
- **Probe on the public domain**:
  - **For the cutover** (any D11 choice): `scripts/probe.sh`, run on the laptop: `curl` every 2 s on `https://zugzwang-theory.com/` and `/api/health`, logging timestamp, status and latency to a file. This is how K06-09 measures downtime against the budget.
  - **Long term (D11, recommended A), after OBS US 07**: carnetdecuisine's prober gets a Zugzwang target: unauthenticated GETs of `/` (checks the app's root element is in the HTML) and `/api/health` (checks `{"status":"ok"}`), every 60 s, `synthetic=true`, never a write. It feeds `ZugzwangDown`.
- **Deploy annotations**: carnetdecuisine's `flux-notifications.yaml` Alert for the Grafana provider includes the `zugzwang` HelmReleases (`eventSources` in namespace `zugzwang`). The Flux failure rules (`FluxReconciliationFailing`, `HelmReleaseUpgradeFailed`) already match every namespace: check they fire for `zugzwang`.
- **Dashboard** `zugzwang.json` (carnetdecuisine `deploy/observability/dashboards/`, or this repository if D12 is B): rows for availability (probe), Traefik RED per component, Postgres, backups (last success, size), pods (memory against limit, restarts), and a Loki panel with the backend's errors. Deploy annotations on every panel.
- **Kubernetes self-monitoring**: allowlist `zugzwang/image-digest` in kube-state-metrics' `metricLabelsAllowlist` next to `carnet/image-digest` (OBS§7.5).
- **Budget**: no new component. The observability stack's cost grows with Zugzwang's log volume: measure Loki ingestion for a week after the cutover, and record it in OBS§7.4.

## Acceptance criteria
- **Given** the stack running before the cutover, **then** Grafana shows the three Zugzwang pods' memory and restarts, the backend's JSON logs in Loki under `service_name="zugzwang-backend"` with levels detected, and Postgres metrics with `pg_up 1`.
- **Given** a request through `127.0.0.1:30080` with the Zugzwang host, **then** it appears in the Traefik RED panels within a minute, under the right component.
- **Given** the Postgres pod deleted, **then** the dashboard shows the gap and `ZugzwangPostgresDown` does **not** fire (recovery takes less than 5 min). **Given** Postgres scaled to 0 for 6 minutes (before the cutover, nobody is served), **then** `ZugzwangPostgresDown` reaches ntfy with a runbook link.
- **Given** a HelmRelease upgrade of `zugzwang`, **then** a Grafana annotation shows the chart version and the app SHA.
- **Given** a week of logs, **then** a search for `@` in Zugzwang's streams finds no e-mail address, and no session token appears.
- `promtool test rules` covers each new alert (firing and not firing, including the low-traffic guard on the error-rate alert).
- The cutover probe script runs and writes a parseable log. The prober target (D11 A) is checked when OBS US 07 lands, not in this story's done criteria.

## Tasks
1. Chart: `service.name` annotations, PodMonitor behind a switch.
2. **In carnetdecuisine**: `rules/zugzwang.yml` and its tests (D12), the dashboard, kube-state-metrics allowlist, the Flux notification sources, the prober target (D11), a Collector JSON parsing rule if needed, OBS§7.4 measurement.
3. `scripts/probe.sh` (laptop, cutover).
4. Runbooks in this repository: `ZugzwangDown.md`, `ZugzwangHighErrorRate.md`, `ZugzwangPostgresDown.md`, `ZugzwangPostgresConnectionsHigh.md`, `ZugzwangDatabaseGrowing.md`, with the backup ones from K06-06. Each covers what the user sees, the first checks (dashboard, query), likely causes, mitigation (rollback by pin, Postgres restart, restore), and when to wait.
5. Fault tests before the cutover: Postgres down, backend down, a forced 5xx (a route to a missing service on kind).

## Out of scope
- OTLP traces and application metrics from the backend (D13, its own story).
- Zugzwang CUJs, SLIs and SLOs (its own story, after K06-10).
- Browser RUM for Zugzwang.
