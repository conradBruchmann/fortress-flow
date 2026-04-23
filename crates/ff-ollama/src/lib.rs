// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

//! ff-ollama — Ollama HTTP client.
//!
//! Minimal surface: `list_models`, `chat_json`, `chat_stream`.

use async_trait::async_trait;
use futures_util::{Stream, StreamExt};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use thiserror::Error;

/// Abstraction over "a thing that can run a JSON-mode chat call". Production
/// uses [`OllamaClient`]; tests use a mock that returns canned responses so
/// the planner's validator + retry loop can be exercised without hitting
/// a live model.
#[async_trait]
pub trait LlmClient: Send + Sync {
    async fn chat_json(&self, req: &ChatRequest) -> Result<String, OllamaError>;
}

#[async_trait]
impl LlmClient for OllamaClient {
    async fn chat_json(&self, req: &ChatRequest) -> Result<String, OllamaError> {
        // Inherent method wins over trait method on a concrete type —
        // this call targets the non-trait implementation below.
        OllamaClient::chat_json(self, req).await
    }
}

const DEFAULT_BASE_URL: &str = "http://127.0.0.1:11434";
// Generous — large models can take minutes on complex prompts.
const DEFAULT_REQUEST_TIMEOUT_SECS: u64 = 600;

/// Returns the Ollama base URL. Resolution order: `$FF_OLLAMA_URL` if set,
/// else the compiled default `http://127.0.0.1:11434`.
fn resolved_base_url() -> String {
    std::env::var("FF_OLLAMA_URL").unwrap_or_else(|_| DEFAULT_BASE_URL.to_string())
}

/// Returns the Ollama HTTP timeout. Resolution order: `$FF_OLLAMA_TIMEOUT_SECS`
/// (parsed as u64) if valid, else `DEFAULT_REQUEST_TIMEOUT_SECS`.
fn resolved_request_timeout() -> Duration {
    let secs = std::env::var("FF_OLLAMA_TIMEOUT_SECS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(DEFAULT_REQUEST_TIMEOUT_SECS);
    Duration::from_secs(secs)
}

#[derive(Debug, Clone)]
pub struct OllamaClient {
    base_url: String,
    http: reqwest::Client,
}

impl Default for OllamaClient {
    /// Reads `$FF_OLLAMA_URL` and `$FF_OLLAMA_TIMEOUT_SECS` from the
    /// environment at construction time; falls back to the compiled
    /// defaults when either is unset or invalid.
    fn default() -> Self {
        Self::new(&resolved_base_url())
    }
}

impl OllamaClient {
    pub fn new(base_url: &str) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            http: reqwest::Client::builder()
                .no_proxy()
                .timeout(resolved_request_timeout())
                .build()
                .expect("reqwest client"),
        }
    }

    pub async fn list_models(&self) -> Result<Vec<ModelInfo>, OllamaError> {
        #[derive(Deserialize)]
        struct Resp {
            models: Vec<ModelInfo>,
        }
        let url = format!("{}/api/tags", self.base_url);
        let resp: Resp = self
            .http
            .get(&url)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(resp.models)
    }

    pub async fn chat_json(&self, req: &ChatRequest) -> Result<String, OllamaError> {
        self.chat_nonstreaming(req, true).await
    }

    pub async fn chat_text(&self, req: &ChatRequest) -> Result<String, OllamaError> {
        self.chat_nonstreaming(req, false).await
    }

    /// Embeddings via Ollama's `/api/embeddings`.
    pub async fn embed(&self, model: &str, text: &str) -> Result<Vec<f32>, OllamaError> {
        #[derive(Serialize)]
        struct Req<'a> {
            model: &'a str,
            prompt: &'a str,
        }
        #[derive(Deserialize)]
        struct Resp {
            embedding: Vec<f32>,
        }
        let url = format!("{}/api/embeddings", self.base_url);
        let resp: Resp = self
            .http
            .post(&url)
            .json(&Req {
                model,
                prompt: text,
            })
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(resp.embedding)
    }

    async fn chat_nonstreaming(
        &self,
        req: &ChatRequest,
        json_mode: bool,
    ) -> Result<String, OllamaError> {
        let mut body = serde_json::to_value(req)?;
        body["stream"] = serde_json::Value::Bool(false);
        if json_mode {
            body["format"] = serde_json::Value::String("json".to_string());
        }

        let url = format!("{}/api/chat", self.base_url);
        let raw: serde_json::Value = self
            .http
            .post(&url)
            .json(&body)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;

        let content = raw
            .get("message")
            .and_then(|m| m.get("content"))
            .and_then(|c| c.as_str())
            .ok_or(OllamaError::UnexpectedResponse)?;
        Ok(content.to_string())
    }

    pub async fn chat_stream(
        &self,
        req: &ChatRequest,
    ) -> Result<impl Stream<Item = Result<ChatStreamChunk, OllamaError>>, OllamaError> {
        let mut body = serde_json::to_value(req)?;
        body["stream"] = serde_json::Value::Bool(true);

        let url = format!("{}/api/chat", self.base_url);
        let resp = self
            .http
            .post(&url)
            .json(&body)
            .send()
            .await?
            .error_for_status()?;

        let byte_stream = resp.bytes_stream();
        let chunks = byte_stream.flat_map(|res| {
            let items: Vec<Result<ChatStreamChunk, OllamaError>> = match res {
                Err(e) => vec![Err(OllamaError::Http(e))],
                Ok(bytes) => bytes
                    .split(|b| *b == b'\n')
                    .filter(|line| !line.is_empty())
                    .map(|line| {
                        serde_json::from_slice::<ChatStreamChunk>(line).map_err(OllamaError::Json)
                    })
                    .collect(),
            };
            futures_util::stream::iter(items)
        });

        Ok(chunks)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ModelInfo {
    pub name: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub modified_at: Option<String>,
    #[serde(default)]
    pub details: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ChatStreamChunk {
    #[serde(default)]
    pub message: Option<ChatMessage>,
    #[serde(default)]
    pub done: bool,
}

#[derive(Debug, Error)]
pub enum OllamaError {
    #[error("http error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("unexpected response shape from ollama")]
    UnexpectedResponse,
}
