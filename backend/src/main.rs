mod auth;
mod config;
mod db;
mod error;
mod logging;
mod models;
mod routes;
mod services;

use std::future::Future;

use axum::Router;
use routes::explorer::ExplorerState;
use tower_cookies::CookieManagerLayer;

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();
    logging::init();

    let config = config::Config::from_env();
    let pool = db::create_pool(&config.database_url).await;
    db::run_migrations(&pool).await;

    let explorer_state = ExplorerState {
        client: reqwest::Client::new(),
        lichess_token: config.lichess_api_token,
    };

    // No CORS layer: the SPA and the API share one origin (host nginx or the
    // HTTPRoute in production, the Vite proxy locally). If a cross-origin client is
    // ever needed, add an explicit origin allowlist, never `Any` (K06-12).
    let app = routes::create_router(pool.clone(), explorer_state).layer(CookieManagerLayer::new());

    let addr = format!("{}:{}", config.host, config.port);
    tracing::info!("Starting server on {addr}");
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();
    serve(listener, app, shutdown_signal()).await;

    pool.close().await;
    tracing::info!("Stopped");
}

/// Serves until `shutdown` resolves, then stops accepting connections and waits for
/// in-flight requests to finish (the chart's grace period bounds that wait).
async fn serve(
    listener: tokio::net::TcpListener,
    app: Router,
    shutdown: impl Future<Output = ()> + Send + 'static,
) {
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown)
        .await
        .expect("server error");
}

/// SIGTERM (Kubernetes, docker stop) or Ctrl-C (local runs).
async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl-C handler");
    };
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    tracing::info!("Shutdown signal received, draining in-flight requests");
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::routing::get;
    use std::time::Duration;

    #[tokio::test]
    async fn graceful_shutdown_finishes_in_flight_requests() {
        let app = Router::new().route(
            "/slow",
            get(|| async {
                tokio::time::sleep(Duration::from_millis(800)).await;
                "done"
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let server = tokio::spawn(serve(listener, app, async {
            rx.await.ok();
        }));

        let client = reqwest::Client::new();
        let in_flight = tokio::spawn(client.get(format!("http://{addr}/slow")).send());
        tokio::time::sleep(Duration::from_millis(200)).await;
        tx.send(()).unwrap();

        let resp = in_flight.await.unwrap().unwrap();
        assert_eq!(resp.status(), 200);
        assert_eq!(resp.text().await.unwrap(), "done");
        tokio::time::timeout(Duration::from_secs(5), server)
            .await
            .expect("server did not stop")
            .unwrap();
        // The listener is closed: new connections are refused.
        assert!(reqwest::get(format!("http://{addr}/slow")).await.is_err());
    }
}
