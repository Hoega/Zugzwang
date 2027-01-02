use std::time::Duration;

use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use tokio::time::Instant;

/// How long startup waits for Postgres before giving up (K06-01): the backend and
/// the database often start together (first install, node reboot).
const CONNECT_DEADLINE: Duration = Duration::from_secs(60);
const MAX_BACKOFF: Duration = Duration::from_secs(5);

/// Connects to Postgres, retrying with backoff for up to 60 s. Exits the process
/// (non-zero) if the database is still unreachable after that.
pub async fn create_pool(database_url: &str) -> PgPool {
    match connect_with_retry(database_url, CONNECT_DEADLINE).await {
        Ok(pool) => pool,
        Err(e) => {
            tracing::error!(
                "database unreachable after {}s: {e}",
                CONNECT_DEADLINE.as_secs()
            );
            std::process::exit(1);
        }
    }
}

async fn connect_with_retry(database_url: &str, deadline: Duration) -> Result<PgPool, sqlx::Error> {
    let start = Instant::now();
    let mut backoff = Duration::from_millis(500);
    loop {
        let attempt = PgPoolOptions::new()
            .max_connections(5)
            .acquire_timeout(Duration::from_secs(5))
            .connect(database_url)
            .await;
        match attempt {
            Ok(pool) => return Ok(pool),
            Err(e) if start.elapsed() + backoff < deadline => {
                tracing::warn!(
                    "database not reachable yet ({e}), retrying in {}ms",
                    backoff.as_millis()
                );
                tokio::time::sleep(backoff).await;
                backoff = (backoff * 2).min(MAX_BACKOFF);
            }
            Err(e) => return Err(e),
        }
    }
}

/// sqlx takes a Postgres advisory lock around migrations, so two pods starting
/// together during a rolling update is safe.
pub async fn run_migrations(pool: &PgPool) {
    sqlx::migrate!("./migrations")
        .run(pool)
        .await
        .expect("Failed to run migrations");
}

/// Pool for tests that need a real database: `TEST_DATABASE_URL`, migrated. `None`
/// (test skipped) when the variable is not set, so `cargo test` needs no database.
#[cfg(test)]
pub async fn test_pool() -> Option<PgPool> {
    let url = std::env::var("TEST_DATABASE_URL").ok()?;
    let pool = PgPoolOptions::new()
        .max_connections(2)
        .connect(&url)
        .await
        .expect("TEST_DATABASE_URL is set but unreachable");
    run_migrations(&pool).await;
    Some(pool)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn gives_up_after_the_deadline() {
        let start = std::time::Instant::now();
        let res = connect_with_retry(
            "postgres://nobody:nothing@127.0.0.1:1/none",
            Duration::from_secs(2),
        )
        .await;
        assert!(res.is_err());
        assert!(start.elapsed() < Duration::from_secs(10));
    }
}
