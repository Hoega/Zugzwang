//! Health endpoints for probes (K06-01). None of them needs a session.
//!
//! - `GET /healthz`: the process is up. Never touches the database, so a slow
//!   database does not get the pod killed (liveness and startup probes).
//! - `GET /readyz`: `SELECT 1` with a 1 s timeout, 503 if it fails (readiness).
//! - `GET /api/health`: same check as `/readyz`, under the routed `/api` prefix,
//!   for the external probe. Body `{"status":"ok"}`, no version or detail.

use std::time::Duration;

use axum::{extract::State, http::StatusCode, routing::get, Json, Router};
use serde_json::{json, Value};
use sqlx::PgPool;

const DB_CHECK_TIMEOUT: Duration = Duration::from_secs(1);

pub fn router() -> Router<PgPool> {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(ready))
        .route("/api/health", get(ready))
}

async fn healthz() -> Json<Value> {
    Json(json!({ "status": "ok" }))
}

async fn ready(State(pool): State<PgPool>) -> (StatusCode, Json<Value>) {
    if db_ok(&pool).await {
        (StatusCode::OK, Json(json!({ "status": "ok" })))
    } else {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "status": "unavailable" })),
        )
    }
}

async fn db_ok(pool: &PgPool) -> bool {
    let check = sqlx::query("SELECT 1").execute(pool);
    match tokio::time::timeout(DB_CHECK_TIMEOUT, check).await {
        Ok(Ok(_)) => true,
        Ok(Err(e)) => {
            tracing::warn!("readiness check failed: {e}");
            false
        }
        Err(_) => {
            tracing::warn!("readiness check timed out");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use sqlx::postgres::PgPoolOptions;
    use tower::ServiceExt;

    async fn status(app: Router, path: &str) -> StatusCode {
        app.oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap()
            .status()
    }

    fn down_pool() -> PgPool {
        // Nothing listens on port 1: every acquire fails fast.
        PgPoolOptions::new()
            .acquire_timeout(Duration::from_secs(5))
            .connect_lazy("postgres://nobody:nothing@127.0.0.1:1/none")
            .unwrap()
    }

    #[tokio::test]
    async fn pool_down_readiness_503_liveness_200() {
        let app = router().with_state(down_pool());
        let start = std::time::Instant::now();
        assert_eq!(
            status(app.clone(), "/readyz").await,
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert_eq!(
            status(app.clone(), "/api/health").await,
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert!(start.elapsed() < Duration::from_secs(3));
        assert_eq!(status(app, "/healthz").await, StatusCode::OK);
    }

    #[tokio::test]
    async fn pool_up_readiness_200() {
        let Some(pool) = crate::db::test_pool().await else {
            eprintln!("TEST_DATABASE_URL not set, skipping");
            return;
        };
        let app = router().with_state(pool);
        assert_eq!(status(app.clone(), "/readyz").await, StatusCode::OK);
        assert_eq!(status(app, "/api/health").await, StatusCode::OK);
    }
}
