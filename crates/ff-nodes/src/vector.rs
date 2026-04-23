//! `vector.upsert` and `vector.query` — local SQLite-backed vector store.
//!
//! Implementation: embeddings are stored as f32 BLOBs (little-endian).
//! Queries run as brute-force cosine similarity in Rust — plenty for
//! personal/SMB-scale RAG up to about 10⁵ vectors, and avoids the dependency
//! on `sqlite-vec` extension loading (single binary stays single).

use async_trait::async_trait;
use ff_core::{templating, Node, NodeError, RunCtx};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::SqlitePool;
use uuid::Uuid;

// ─── vector.upsert ─────────────────────────────────────────────────────────

pub struct VectorUpsertNode {
    pub pool: SqlitePool,
}

#[derive(Deserialize)]
struct UpsertCfg {
    collection: String,
    /// If empty, a UUIDv4 is generated.
    #[serde(default)]
    id: Option<String>,
    /// Optional: extra metadata stored alongside the vector as a JSON object
    /// (e.g. `{source: "doc.pdf", page: 3}`).
    #[serde(default)]
    metadata: Option<Value>,
}

#[async_trait]
impl Node for VectorUpsertNode {
    fn kind(&self) -> &'static str {
        "vector.upsert"
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "title": "Vector Upsert",
            "description": "Stores an embedding vector with source text and optional metadata in the local SQLite store. Upstream must provide `{embedding: [...], source_text: \"...\"}` (e.g. output from `llm.embed`). A matching id overwrites the existing entry.",
            "properties": {
                "collection": {
                    "type": "string",
                    "description": "Logical group (e.g. `knowledge`, `customer_docs`)."
                },
                "id": {
                    "type": "string",
                    "description": "Optional unique ID. If omitted, a UUID is generated."
                },
                "metadata": {
                    "type": "object",
                    "description": "Arbitrary JSON object with side-information available at retrieval time."
                }
            },
            "required": ["collection"],
            "additionalProperties": false
        })
    }

    async fn execute(
        &self,
        config: &Value,
        input: Value,
        _ctx: &RunCtx,
    ) -> Result<Value, NodeError> {
        let rendered = templating::render_value(config, &input)
            .map_err(|e| NodeError::ExecutionFailed(format!("config template: {e}")))?;
        let cfg: UpsertCfg = serde_json::from_value(rendered)
            .map_err(|e| NodeError::InvalidConfig(e.to_string()))?;

        let embedding = extract_embedding(&input).ok_or_else(|| {
            NodeError::InvalidConfig("upstream input has no `embedding` array".into())
        })?;
        let source_text = extract_source_text(&input).unwrap_or_default();

        let id = cfg.id.unwrap_or_else(|| Uuid::new_v4().to_string());
        let dim = embedding.len() as i64;
        let bytes = embedding_to_bytes(&embedding);
        let metadata_json = cfg.metadata.as_ref().map(|m| m.to_string());

        sqlx::query(
            "INSERT INTO vectors (id, collection, embedding, dim, source_text, metadata_json) \
             VALUES (?, ?, ?, ?, ?, ?) \
             ON CONFLICT(id) DO UPDATE SET \
                collection = excluded.collection, \
                embedding = excluded.embedding, \
                dim = excluded.dim, \
                source_text = excluded.source_text, \
                metadata_json = excluded.metadata_json",
        )
        .bind(&id)
        .bind(&cfg.collection)
        .bind(bytes)
        .bind(dim)
        .bind(&source_text)
        .bind(metadata_json)
        .execute(&self.pool)
        .await
        .map_err(|e| NodeError::ExecutionFailed(e.to_string()))?;

        Ok(json!({
            "id": id,
            "collection": cfg.collection,
            "dim": dim,
        }))
    }
}

// ─── vector.query ──────────────────────────────────────────────────────────

pub struct VectorQueryNode {
    pub pool: SqlitePool,
}

#[derive(Deserialize)]
struct QueryCfg {
    collection: String,
    #[serde(default = "default_top_k")]
    top_k: usize,
}

fn default_top_k() -> usize {
    5
}

#[async_trait]
impl Node for VectorQueryNode {
    fn kind(&self) -> &'static str {
        "vector.query"
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "title": "Vector Query",
            "description": "Finds the top-k most similar vectors in a collection (cosine similarity). Upstream must provide `{embedding: [...]}`. Output: `{results: [{id, similarity, distance, source_text, metadata}, ...], count}`.",
            "properties": {
                "collection": {
                    "type": "string",
                    "description": "Name of the collection to search."
                },
                "top_k": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 200,
                    "default": 5
                }
            },
            "required": ["collection"],
            "additionalProperties": false
        })
    }

    async fn execute(
        &self,
        config: &Value,
        input: Value,
        ctx: &RunCtx,
    ) -> Result<Value, NodeError> {
        let rendered = templating::render_value(config, &input)
            .map_err(|e| NodeError::ExecutionFailed(format!("config template: {e}")))?;
        let cfg: QueryCfg = serde_json::from_value(rendered)
            .map_err(|e| NodeError::InvalidConfig(e.to_string()))?;

        let query_vec = extract_embedding(&input)
            .ok_or_else(|| NodeError::InvalidConfig("upstream has no `embedding` array".into()))?;

        type Row = (String, Vec<u8>, i64, Option<String>, Option<String>);
        let rows: Vec<Row> = sqlx::query_as(
            "SELECT id, embedding, dim, source_text, metadata_json \
             FROM vectors WHERE collection = ?",
        )
        .bind(&cfg.collection)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| NodeError::ExecutionFailed(e.to_string()))?;

        let mut scored: Vec<(f32, String, Option<String>, Option<String>)> = rows
            .into_iter()
            .filter_map(|(id, bytes, dim, source_text, metadata_json)| {
                let v = bytes_to_embedding(&bytes)?;
                if v.len() as i64 != dim {
                    return None;
                }
                let sim = cosine_similarity(&query_vec, &v);
                Some((sim, id, source_text, metadata_json))
            })
            .collect();

        scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        scored.truncate(cfg.top_k);

        ctx.log(
            "info",
            format!(
                "vector.query: {} candidates, top {} returned from collection '{}'",
                scored.len().max(cfg.top_k),
                scored.len(),
                cfg.collection
            ),
        );

        let results: Vec<Value> = scored
            .into_iter()
            .map(|(sim, id, text, meta)| {
                json!({
                    "id": id,
                    "similarity": sim,
                    "distance": 1.0 - sim,
                    "source_text": text.unwrap_or_default(),
                    "metadata": meta.and_then(|s| serde_json::from_str::<Value>(&s).ok()),
                })
            })
            .collect();

        let count = results.len();
        Ok(json!({
            "results": results,
            "count": count,
        }))
    }
}

// ─── Helpers ───────────────────────────────────────────────────────────────

/// Recursively searches `v` for an `embedding` field. The executor wraps
/// upstream outputs as `{inputs: {pred_id: output}}`, so we also need to
/// look into `inputs.*`.
fn extract_embedding(v: &Value) -> Option<Vec<f32>> {
    if let Some(arr) = v.get("embedding").and_then(Value::as_array) {
        return arr
            .iter()
            .map(|x| x.as_f64().map(|f| f as f32))
            .collect::<Option<Vec<f32>>>();
    }
    if let Some(inputs) = v.get("inputs").and_then(Value::as_object) {
        for val in inputs.values() {
            if let Some(found) = extract_embedding(val) {
                return Some(found);
            }
        }
    }
    None
}

fn extract_source_text(v: &Value) -> Option<String> {
    if let Some(s) = v.get("source_text").and_then(Value::as_str) {
        return Some(s.to_string());
    }
    if let Some(inputs) = v.get("inputs").and_then(Value::as_object) {
        for val in inputs.values() {
            if let Some(found) = extract_source_text(val) {
                return Some(found);
            }
        }
    }
    None
}

fn embedding_to_bytes(v: &[f32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(v.len() * 4);
    for f in v {
        bytes.extend_from_slice(&f.to_le_bytes());
    }
    bytes
}

fn bytes_to_embedding(bytes: &[u8]) -> Option<Vec<f32>> {
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4);
    for chunk in bytes.chunks_exact(4) {
        let arr: [u8; 4] = chunk.try_into().ok()?;
        out.push(f32::from_le_bytes(arr));
    }
    Some(out)
}

fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let mut dot = 0.0f32;
    let mut norm_a = 0.0f32;
    let mut norm_b = 0.0f32;
    for (x, y) in a.iter().zip(b.iter()) {
        dot += x * y;
        norm_a += x * x;
        norm_b += y * y;
    }
    if norm_a == 0.0 || norm_b == 0.0 {
        return 0.0;
    }
    dot / (norm_a.sqrt() * norm_b.sqrt())
}
