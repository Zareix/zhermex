use chrono::Utc;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};
use rusqlite::{OptionalExtension, params};
use sha2::{Digest, Sha256};
use zhermex_core::secrets::{SecretMetadata, validate_secret_name};
use zhermex_core::{Result, ZhermexError};

use crate::state::ProfileStore;

const SECRET_AAD_PREFIX: &str = "zhermex:secret:v1:";

fn derive_aead_key(master_key: &str) -> Result<LessSafeKey> {
    if master_key.is_empty() {
        return Err(ZhermexError::Config(
            "builtin secrets provider requires a non-empty master key (ZHERMEX_SECRETS_KEY or tools.secrets.key)".to_string(),
        ));
    }
    let digest = Sha256::digest(master_key.as_bytes());
    let unbound = UnboundKey::new(&AES_256_GCM, &digest)
        .map_err(|_| ZhermexError::Config("failed to initialize AES-256-GCM key".to_string()))?;
    Ok(LessSafeKey::new(unbound))
}

fn secret_aad(name: &str) -> Aad<Vec<u8>> {
    Aad::from(format!("{SECRET_AAD_PREFIX}{name}").into_bytes())
}

fn encrypt_secret(master_key: &str, name: &str, plaintext: &str) -> Result<([u8; 12], Vec<u8>)> {
    let key = derive_aead_key(master_key)?;
    let rng = SystemRandom::new();
    let mut nonce_bytes = [0u8; 12];
    rng.fill(&mut nonce_bytes)
        .map_err(|_| ZhermexError::Storage("failed to generate AEAD nonce".to_string()))?;
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);
    let mut in_out = plaintext.as_bytes().to_vec();
    key.seal_in_place_append_tag(nonce, secret_aad(name), &mut in_out)
        .map_err(|_| ZhermexError::Storage("failed to encrypt secret".to_string()))?;
    Ok((nonce_bytes, in_out))
}

fn decrypt_secret(
    master_key: &str,
    name: &str,
    nonce_bytes: &[u8],
    ciphertext: &[u8],
) -> Result<String> {
    let key = derive_aead_key(master_key)?;
    let nonce_arr: [u8; 12] = nonce_bytes
        .try_into()
        .map_err(|_| ZhermexError::Storage(format!("invalid nonce length for secret '{name}'")))?;
    let nonce = Nonce::assume_unique_for_key(nonce_arr);
    let mut buf = ciphertext.to_vec();
    let plain = key
        .open_in_place(nonce, secret_aad(name), &mut buf)
        .map_err(|_| {
            ZhermexError::Storage(format!(
                "failed to decrypt secret '{name}' (check ZHERMEX_SECRETS_KEY)"
            ))
        })?;
    String::from_utf8(plain.to_vec())
        .map_err(|_| ZhermexError::Storage(format!("decrypted secret '{name}' is not valid UTF-8")))
}

impl ProfileStore {
    /// Lists metadata for all stored secrets (never returns ciphertexts or values).
    pub fn list_secrets(&self) -> Result<Vec<SecretMetadata>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let mut stmt = conn
            .prepare(
                "SELECT name, description, created_at, updated_at
                 FROM secrets
                 ORDER BY name ASC",
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map([], |row| {
                Ok(SecretMetadata {
                    name: row.get(0)?,
                    description: row.get(1)?,
                    created_at: row.get(2)?,
                    updated_at: row.get(3)?,
                })
            })
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| ZhermexError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    /// Reads and decrypts a single secret by name.
    pub fn get_secret(&self, master_key: &str, name: &str) -> Result<Option<String>> {
        let name = validate_secret_name(name)?;
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let row: Option<(Vec<u8>, Vec<u8>)> = conn
            .query_row(
                "SELECT nonce, ciphertext FROM secrets WHERE name = ?1",
                params![&name],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        match row {
            Some((nonce, ciphertext)) => Ok(Some(decrypt_secret(
                master_key,
                &name,
                &nonce,
                &ciphertext,
            )?)),
            None => Ok(None),
        }
    }

    /// Encrypts and inserts or updates a secret in the profile's `state.db`.
    pub fn upsert_secret(
        &self,
        master_key: &str,
        name: &str,
        value: &str,
        description: Option<&str>,
    ) -> Result<()> {
        let name = validate_secret_name(name)?;
        if value.is_empty() {
            return Err(ZhermexError::Validation(
                "secret value must not be empty".to_string(),
            ));
        }
        let (nonce, ciphertext) = encrypt_secret(master_key, &name, value)?;
        let now = Utc::now().to_rfc3339();
        let desc = description.map(str::trim).filter(|s| !s.is_empty());
        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.execute(
            "INSERT INTO secrets (name, description, nonce, ciphertext, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)
             ON CONFLICT(name) DO UPDATE SET
               description = COALESCE(excluded.description, secrets.description),
               nonce = excluded.nonce,
               ciphertext = excluded.ciphertext,
               updated_at = excluded.updated_at",
            params![&name, desc, nonce.as_slice(), ciphertext.as_slice(), &now],
        )
        .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        Ok(())
    }

    /// Updates only the description metadata of an existing secret without touching its ciphertext.
    pub fn update_secret_description(&self, name: &str, description: Option<&str>) -> Result<bool> {
        let name = validate_secret_name(name)?;
        let now = Utc::now().to_rfc3339();
        let desc = description.map(str::trim).filter(|s| !s.is_empty());
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let rows = conn
            .execute(
                "UPDATE secrets SET description = ?1, updated_at = ?2 WHERE name = ?3",
                params![desc, &now, &name],
            )
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        Ok(rows > 0)
    }

    /// Deletes a secret by name. Returns `true` if a row was removed.
    pub fn delete_secret(&self, name: &str) -> Result<bool> {
        let name = validate_secret_name(name)?;
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let rows = conn
            .execute("DELETE FROM secrets WHERE name = ?1", params![&name])
            .map_err(|e| ZhermexError::Storage(e.to_string()))?;
        Ok(rows > 0)
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    #[test]
    fn encrypted_secret_roundtrip_aad_and_wrong_key() {
        let tmp = TempDir::new().unwrap();
        let db_path = tmp.path().join("state.db");
        let store = ProfileStore::open(&db_path).unwrap();

        let key = "test-master-key-32bytes-minimum";
        store
            .upsert_secret(
                key,
                "GITHUB_TOKEN",
                "ghp_super_secret_123",
                Some("GitHub PAT"),
            )
            .unwrap();

        let list = store.list_secrets().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "GITHUB_TOKEN");
        assert_eq!(list[0].description.as_deref(), Some("GitHub PAT"));

        // Plaintext must never appear in raw SQLite bytes.
        let raw_bytes = std::fs::read(&db_path).unwrap();
        assert!(
            !raw_bytes
                .windows("ghp_super_secret_123".len())
                .any(|w| w == b"ghp_super_secret_123")
        );

        assert_eq!(
            store.get_secret(key, "GITHUB_TOKEN").unwrap().as_deref(),
            Some("ghp_super_secret_123")
        );
        assert!(store.get_secret("wrong-key", "GITHUB_TOKEN").is_err());

        // Update keeps description when None is passed.
        store
            .upsert_secret(key, "GITHUB_TOKEN", "ghp_rotated_456", None)
            .unwrap();
        assert_eq!(
            store.get_secret(key, "GITHUB_TOKEN").unwrap().as_deref(),
            Some("ghp_rotated_456")
        );
        assert_eq!(
            store.list_secrets().unwrap()[0].description.as_deref(),
            Some("GitHub PAT")
        );

        assert!(store.delete_secret("GITHUB_TOKEN").unwrap());
        assert!(!store.delete_secret("GITHUB_TOKEN").unwrap());
        assert_eq!(store.get_secret(key, "GITHUB_TOKEN").unwrap(), None);
    }
}
