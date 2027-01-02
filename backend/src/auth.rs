use argon2::{password_hash::SaltString, Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use rand::rngs::OsRng;
use sqlx::PgPool;
use tower_cookies::Cookies;
use uuid::Uuid;

use crate::error::AppError;

pub fn hash_password(password: &str) -> Result<String, AppError> {
    let salt = SaltString::generate(&mut OsRng);
    let hash = Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| AppError::Internal(format!("Failed to hash password: {e}")))?;
    Ok(hash.to_string())
}

pub fn verify_password(password: &str, hash: &str) -> Result<bool, AppError> {
    let parsed = PasswordHash::new(hash)
        .map_err(|e| AppError::Internal(format!("Invalid password hash: {e}")))?;
    Ok(Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok())
}

/// Lowercase hex SHA-256 of a session token: what the database stores (K06-11). The
/// token has 256 bits of entropy, so a fast unsalted hash is enough. Same result as
/// Postgres's `encode(sha256(convert_to(token, 'UTF8')), 'hex')` (migration 005).
/// Never log the token or its hash.
pub fn hash_token(token: &str) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write;

    Sha256::digest(token.as_bytes())
        .iter()
        .fold(String::with_capacity(64), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
}

/// Creates a session and returns the raw token for the cookie. Only its hash is stored.
pub async fn create_session(pool: &PgPool, user_id: Uuid) -> Result<String, AppError> {
    use base64::Engine;
    use rand::RngCore;

    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    let token = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);

    let expires_at = chrono::Utc::now() + chrono::Duration::days(30);

    sqlx::query(
        "INSERT INTO sessions (id, user_id, token_hash, expires_at, created_at) VALUES ($1, $2, $3, $4, NOW())",
    )
    .bind(Uuid::new_v4())
    .bind(user_id)
    .bind(hash_token(&token))
    .bind(expires_at)
    .execute(pool)
    .await?;

    Ok(token)
}

pub async fn validate_session(pool: &PgPool, token: &str) -> Result<Option<Uuid>, AppError> {
    let result: Option<(Uuid,)> =
        sqlx::query_as("SELECT user_id FROM sessions WHERE token_hash = $1 AND expires_at > NOW()")
            .bind(hash_token(token))
            .fetch_optional(pool)
            .await?;

    Ok(result.map(|(uid,)| uid))
}

pub async fn delete_session(pool: &PgPool, token: &str) -> Result<(), AppError> {
    sqlx::query("DELETE FROM sessions WHERE token_hash = $1")
        .bind(hash_token(token))
        .execute(pool)
        .await?;
    Ok(())
}

pub struct AuthUser {
    pub user_id: Uuid,
}

impl FromRequestParts<PgPool> for AuthUser {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &PgPool,
    ) -> Result<Self, Self::Rejection> {
        let cookies = Cookies::from_request_parts(parts, state)
            .await
            .map_err(|_| AppError::Unauthorized)?;

        let token = cookies
            .get("session")
            .ok_or(AppError::Unauthorized)?
            .value()
            .to_string();

        let user_id = validate_session(state, &token)
            .await?
            .ok_or(AppError::Unauthorized)?;

        Ok(AuthUser { user_id })
    }
}

pub async fn verify_ownership(
    pool: &PgPool,
    repertoire_id: Uuid,
    user_id: Uuid,
) -> Result<(), AppError> {
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM repertoires WHERE id = $1 AND user_id = $2)",
    )
    .bind(repertoire_id)
    .bind(user_id)
    .fetch_one(pool)
    .await?;

    if !exists {
        return Err(AppError::NotFound("Repertoire not found".into()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_token_matches_sha256_test_vectors() {
        // FIPS 180-2 vector, and the same value Postgres gives for
        // encode(sha256(convert_to('abc', 'UTF8')), 'hex').
        assert_eq!(
            hash_token("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hash_token(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn hash_token_is_deterministic_lowercase_hex() {
        let token = "q3V0-ZkqK1b8y2nR_7mO6cW5xT4uS3pL2kJ1hG0fE9d";
        let h = hash_token(token);
        assert_eq!(h, hash_token(token));
        assert_eq!(h.len(), 64);
        assert!(h.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')));
        assert_ne!(h, hash_token("another token"));
    }

    #[tokio::test]
    async fn session_round_trip_stores_only_the_hash() {
        let Some(pool) = crate::db::test_pool().await else {
            eprintln!("TEST_DATABASE_URL not set, skipping");
            return;
        };
        let user_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO users (id, username, email, password_hash) VALUES ($1, $2, $3, 'x')",
        )
        .bind(user_id)
        .bind(format!("t-{user_id}"))
        .bind(format!("{user_id}@test.invalid"))
        .execute(&pool)
        .await
        .unwrap();

        let token = create_session(&pool, user_id).await.unwrap();
        assert_eq!(
            validate_session(&pool, &token).await.unwrap(),
            Some(user_id)
        );

        // The database holds the hash, matching Postgres's own sha256().
        let (stored, pg_hash): (String, String) = sqlx::query_as(
            "SELECT token_hash, encode(sha256(convert_to($2::text, 'UTF8')), 'hex') \
             FROM sessions WHERE user_id = $1",
        )
        .bind(user_id)
        .bind(&token)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(stored, hash_token(&token));
        assert_eq!(stored, pg_hash);
        assert_ne!(stored, token);

        // A hash taken from a dump is not a valid cookie.
        assert_eq!(validate_session(&pool, &stored).await.unwrap(), None);

        delete_session(&pool, &token).await.unwrap();
        assert_eq!(validate_session(&pool, &token).await.unwrap(), None);
        let left: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions WHERE user_id = $1")
            .bind(user_id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(left, 0);

        sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(user_id)
            .execute(&pool)
            .await
            .unwrap();
    }
}
