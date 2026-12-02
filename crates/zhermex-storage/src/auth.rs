use argon2::Argon2;
use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use rand::RngCore;
use sha2::{Digest, Sha256};

use zhermex_core::{Result, ZhermexError};

pub fn hash_password(password: &str) -> Result<String> {
    if password.len() < 6 {
        return Err(ZhermexError::Validation(
            "password must be at least 6 characters".to_string(),
        ));
    }
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| ZhermexError::Storage(format!("password hashing failed: {e}")))
}

pub fn verify_password(password: &str, password_hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(password_hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

/// Generates a new opaque bearer/session token and its SHA-256 hex digest.
pub fn generate_token() -> (String, String) {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    let raw = format!("zmx_{}", hex::encode(bytes));
    let digest = hash_token(&raw);
    (raw, digest)
}

pub fn hash_token(raw_token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(raw_token.as_bytes());
    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_hash_and_verify() {
        let hash = hash_password("super-secret-pass").unwrap();
        assert!(verify_password("super-secret-pass", &hash));
        assert!(!verify_password("wrong-pass", &hash));
    }

    #[test]
    fn token_generation_is_unique_and_deterministic_hash() {
        let (t1, h1) = generate_token();
        let (t2, h2) = generate_token();
        assert!(t1.starts_with("zmx_"));
        assert_ne!(t1, t2);
        assert_ne!(h1, h2);
        assert_eq!(hash_token(&t1), h1);
    }
}
