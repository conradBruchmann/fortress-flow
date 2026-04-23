//! Credential store with AES-256-GCM encryption at rest.
//!
//! Layout: `<db_dir>/<db_stem>.master.key` holds 32 random bytes (perm 0600).
//! Plaintext secrets NEVER hit disk — only the encrypted blobs in the
//! `credentials` table do. Losing the master key permanently loses every
//! profile (that's by design).

use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Key, Nonce,
};
use anyhow::{bail, Context, Result};
use async_trait::async_trait;
use ff_core::{AuthData, CredentialResolver};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::SqlitePool;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use uuid::Uuid;

const NONCE_LEN: usize = 12;

#[derive(Clone)]
pub struct CredentialStore {
    pool: SqlitePool,
    key: Arc<[u8; 32]>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CredentialSummary {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub created_at: String,
    pub updated_at: String,
}

impl CredentialStore {
    pub async fn open(pool: SqlitePool, key_path: &Path) -> Result<Arc<Self>> {
        let key = load_or_create_master_key(key_path).await?;
        Ok(Arc::new(Self {
            pool,
            key: Arc::new(key),
        }))
    }

    pub async fn list(&self) -> Result<Vec<CredentialSummary>> {
        type Row = (String, String, String, String, String);
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT id, name, kind, created_at, updated_at \
             FROM credentials ORDER BY name ASC",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .into_iter()
            .map(
                |(id, name, kind, created_at, updated_at)| CredentialSummary {
                    id,
                    name,
                    kind,
                    created_at,
                    updated_at,
                },
            )
            .collect())
    }

    /// Saves or overwrites a profile. `data` is the JSON object holding the
    /// secrets (see the migration for per-kind shapes).
    pub async fn save(&self, name: &str, kind: &str, data: &Value) -> Result<String> {
        validate_data_for_kind(kind, data)?;
        let plaintext = serde_json::to_vec(data)?;
        let ciphertext = encrypt(&self.key, &plaintext)?;
        let id = Uuid::new_v4().to_string();

        sqlx::query(
            "INSERT INTO credentials (id, name, kind, data_encrypted) VALUES (?, ?, ?, ?) \
             ON CONFLICT(name) DO UPDATE SET \
               kind = excluded.kind, \
               data_encrypted = excluded.data_encrypted, \
               updated_at = datetime('now')",
        )
        .bind(&id)
        .bind(name)
        .bind(kind)
        .bind(&ciphertext)
        .execute(&self.pool)
        .await?;

        Ok(id)
    }

    pub async fn delete(&self, name: &str) -> Result<bool> {
        let res = sqlx::query("DELETE FROM credentials WHERE name = ?")
            .bind(name)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }
}

#[async_trait]
impl CredentialResolver for CredentialStore {
    async fn resolve(&self, name: &str) -> Result<AuthData, String> {
        type Row = (String, Vec<u8>);
        let row: Option<Row> =
            sqlx::query_as("SELECT kind, data_encrypted FROM credentials WHERE name = ?")
                .bind(name)
                .fetch_optional(&self.pool)
                .await
                .map_err(|e| e.to_string())?;
        let Some((kind, ciphertext)) = row else {
            return Err(format!("credential not found: {name}"));
        };
        let plaintext = decrypt(&self.key, &ciphertext).map_err(|e| format!("decrypt: {e}"))?;
        let data: Value = serde_json::from_slice(&plaintext).map_err(|e| format!("parse: {e}"))?;
        match kind.as_str() {
            "bearer" => Ok(AuthData::Bearer {
                token: data
                    .get("token")
                    .and_then(Value::as_str)
                    .ok_or("bearer credential missing 'token'")?
                    .to_string(),
            }),
            "api_key" => Ok(AuthData::ApiKey {
                header: data
                    .get("header")
                    .and_then(Value::as_str)
                    .ok_or("api_key credential missing 'header'")?
                    .to_string(),
                value: data
                    .get("value")
                    .and_then(Value::as_str)
                    .ok_or("api_key credential missing 'value'")?
                    .to_string(),
            }),
            "basic" => Ok(AuthData::Basic {
                username: data
                    .get("username")
                    .and_then(Value::as_str)
                    .ok_or("basic credential missing 'username'")?
                    .to_string(),
                password: data
                    .get("password")
                    .and_then(Value::as_str)
                    .ok_or("basic credential missing 'password'")?
                    .to_string(),
            }),
            other => Err(format!("unknown credential kind: {other}")),
        }
    }
}

fn validate_data_for_kind(kind: &str, data: &Value) -> Result<()> {
    let obj = data
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("data must be an object"))?;
    match kind {
        "bearer" => {
            obj.get("token")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow::anyhow!("bearer requires non-empty 'token'"))?;
        }
        "api_key" => {
            obj.get("header")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow::anyhow!("api_key requires non-empty 'header'"))?;
            obj.get("value")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow::anyhow!("api_key requires non-empty 'value'"))?;
        }
        "basic" => {
            obj.get("username")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow::anyhow!("basic requires non-empty 'username'"))?;
            obj.get("password")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| anyhow::anyhow!("basic requires non-empty 'password'"))?;
        }
        other => bail!("unknown kind: {other} (allowed: bearer, api_key, basic)"),
    }
    Ok(())
}

// ─── Crypto helpers ────────────────────────────────────────────────────────

fn encrypt(key: &[u8; 32], plaintext: &[u8]) -> Result<Vec<u8>> {
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key));
    let mut nonce = [0u8; NONCE_LEN];
    rand::thread_rng().fill_bytes(&mut nonce);
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce), plaintext)
        .map_err(|e| anyhow::anyhow!("encrypt: {e}"))?;
    let mut out = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

fn decrypt(key: &[u8; 32], data: &[u8]) -> Result<Vec<u8>> {
    if data.len() < NONCE_LEN + 16 {
        bail!("ciphertext too short");
    }
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key));
    let (nonce, ct) = data.split_at(NONCE_LEN);
    cipher
        .decrypt(Nonce::from_slice(nonce), ct)
        .map_err(|e| anyhow::anyhow!("decrypt: {e}"))
}

// ─── Master-key path & loading ─────────────────────────────────────────────

/// Master-key path is a sibling of the DB: `<dir>/<stem>.master.key`. That
/// keeps things consistent even with a DB override (`FORTRESS_FLOW_DB`).
pub fn resolve_key_path(db_path: &Path) -> PathBuf {
    let parent = db_path.parent().unwrap_or(Path::new("."));
    let stem = db_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("data");
    parent.join(format!("{stem}.master.key"))
}

async fn load_or_create_master_key(path: &Path) -> Result<[u8; 32]> {
    if path.exists() {
        let bytes = tokio::fs::read(path)
            .await
            .with_context(|| format!("read {}", path.display()))?;
        if bytes.len() != 32 {
            bail!("master.key must be exactly 32 bytes, got {}", bytes.len());
        }
        let mut key = [0u8; 32];
        key.copy_from_slice(&bytes);
        tracing::info!(path = %path.display(), "loaded existing master key");
        return Ok(key);
    }

    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .with_context(|| format!("create {}", parent.display()))?;
    }
    let mut key = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut key);
    tokio::fs::write(path, &key)
        .await
        .with_context(|| format!("write {}", path.display()))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = tokio::fs::metadata(path).await?.permissions();
        perms.set_mode(0o600);
        tokio::fs::set_permissions(path, perms).await?;
    }

    tracing::warn!(path = %path.display(), "GENERATED new master encryption key — back this up if you have stored credentials");
    Ok(key)
}

// ─── HTTP helper for the API layer ─────────────────────────────────────────

pub fn redacted_summary(c: &CredentialSummary) -> Value {
    json!({
        "id": c.id,
        "name": c.name,
        "kind": c.kind,
        "created_at": c.created_at,
        "updated_at": c.updated_at,
    })
}
