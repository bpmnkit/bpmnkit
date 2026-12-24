use argon2::password_hash::{rand_core::OsRng, PasswordHasher, SaltString};
use argon2::{Argon2, PasswordHash, PasswordVerifier};
use reebe_db::state::identity::UserRepository;
use reebe_db::DbPool;

use std::sync::OnceLock;
use tokio::sync::Semaphore;

use super::{AuthError, AuthenticatedUser};

/// How many passwords are hashed at a time. One Argon2 run takes 19 MiB, and anyone can
/// make the server start one by sending credentials.
const MAX_PARALLEL_HASHES: usize = 8;

static HASH_PERMITS: Semaphore = Semaphore::const_new(MAX_PARALLEL_HASHES);

/// Run a password hash off the async threads, at most [`MAX_PARALLEL_HASHES`] at a time.
async fn run_hash<T: Send + 'static>(
    hash: impl FnOnce() -> Result<T, AuthError> + Send + 'static,
) -> Result<T, AuthError> {
    let permit = HASH_PERMITS
        .acquire()
        .await
        .map_err(|e| AuthError::Internal(e.to_string()))?;
    tokio::task::spawn_blocking(move || {
        // Held by the hash itself: a caller that goes away does not stop it.
        let _permit = permit;
        hash()
    })
    .await
    .map_err(|e| AuthError::Internal(e.to_string()))?
}

/// The hash checked when there is no user to log in, so that an unknown name costs as
/// much time as a wrong password.
fn no_user_hash() -> Result<&'static str, AuthError> {
    static HASH: OnceLock<String> = OnceLock::new();
    if let Some(hash) = HASH.get() {
        return Ok(hash);
    }
    let hash = hash_password("")?;
    Ok(HASH.get_or_init(|| hash))
}

/// Validate an HTTP Basic auth credential string (base64-encoded `username:password`)
/// against the local user database.
pub async fn validate_basic(
    pool: &DbPool,
    credentials: &str,
) -> Result<AuthenticatedUser, AuthError> {
    use base64::Engine;

    let decoded = base64::engine::general_purpose::STANDARD
        .decode(credentials)
        .map_err(|_| AuthError::InvalidHeader)?;

    let decoded_str = std::str::from_utf8(&decoded).map_err(|_| AuthError::InvalidHeader)?;

    let (username, password) = decoded_str
        .split_once(':')
        .ok_or(AuthError::InvalidHeader)?;

    let repo = UserRepository::new(pool);
    let user = repo
        .get_by_username(username)
        .await
        .ok()
        .filter(|user| user.enabled);
    let hash = user.and_then(|user| user.password_hash);

    let password_owned = password.to_string();
    run_hash(move || match hash {
        Some(hash) => verify_password(&password_owned, &hash),
        // No such user, a disabled one, or one without a password: all answer the same.
        None => {
            let _ = verify_password(&password_owned, no_user_hash()?);
            Err(AuthError::InvalidCredentials)
        }
    })
    .await?;

    Ok(AuthenticatedUser {
        username: username.to_string(),
        groups: vec![],
    })
}

pub fn verify_password(password: &str, hash: &str) -> Result<(), AuthError> {
    let parsed_hash = PasswordHash::new(hash).map_err(|_| AuthError::InvalidCredentials)?;
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed_hash)
        .map_err(|_| AuthError::InvalidCredentials)
}

/// [`hash_password`] for async callers.
pub async fn hash_password_async(password: String) -> Result<String, AuthError> {
    run_hash(move || hash_password(&password)).await
}

/// Hash a plaintext password using Argon2id. CPU-intensive — call from a blocking thread.
pub fn hash_password(password: &str) -> Result<String, AuthError> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| AuthError::Internal(e.to_string()))
}
