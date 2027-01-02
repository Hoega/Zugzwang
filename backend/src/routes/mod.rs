pub mod auth;
pub mod bundle;
pub mod explorer;
pub mod health;
pub mod moves;
pub mod pgn;
pub mod repertoires;
pub mod stats;
pub mod training;

use axum::Router;
use sqlx::PgPool;

use explorer::ExplorerState;

pub fn create_router(pool: PgPool, explorer_state: ExplorerState) -> Router {
    Router::new()
        .merge(health::router())
        .merge(auth::router())
        .merge(repertoires::router())
        .merge(moves::router())
        .merge(training::router())
        .merge(pgn::router())
        .merge(stats::router())
        .merge(bundle::router())
        .with_state(pool)
        .merge(explorer::router().with_state(explorer_state))
}
