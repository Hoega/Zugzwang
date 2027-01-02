use std::env;
use std::sync::LazyLock;

pub struct Config {
    pub database_url: String,
    pub host: String,
    pub port: u16,
    pub lichess_api_token: Option<String>,
}

impl Config {
    pub fn from_env() -> Self {
        Self {
            database_url: env::var("ZUGZWANG_DATABASE_URL")
                .or_else(|_| env::var("DATABASE_URL"))
                .expect("ZUGZWANG_DATABASE_URL (or DATABASE_URL) must be set"),
            host: env::var("HOST").unwrap_or_else(|_| "0.0.0.0".to_string()),
            port: env::var("PORT")
                .ok()
                .and_then(|p| p.parse().ok())
                .unwrap_or(3000),
            lichess_api_token: env::var("LICHESS_API_TOKEN").ok(),
        }
    }
}

/// `Secure` flag on the session cookie (K06-12): `COOKIE_SECURE`, default `true`.
/// Chrome and Firefox accept Secure cookies on http://localhost, so local
/// development needs no change; `COOKIE_SECURE=false` in `backend/.env` is the
/// escape hatch for a browser that refuses them. Never false in production.
pub fn cookie_secure() -> bool {
    static SECURE: LazyLock<bool> =
        LazyLock::new(|| parse_cookie_secure(env::var("COOKIE_SECURE").ok()));
    *SECURE
}

fn parse_cookie_secure(value: Option<String>) -> bool {
    !matches!(
        value
            .as_deref()
            .map(str::trim)
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("false" | "0" | "no" | "off")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookie_secure_defaults_to_true() {
        assert!(parse_cookie_secure(None));
        assert!(parse_cookie_secure(Some("true".into())));
        assert!(parse_cookie_secure(Some("".into())));
        assert!(parse_cookie_secure(Some("garbage".into())));
        assert!(!parse_cookie_secure(Some("false".into())));
        assert!(!parse_cookie_secure(Some(" FALSE ".into())));
        assert!(!parse_cookie_secure(Some("0".into())));
    }
}
