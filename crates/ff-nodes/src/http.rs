use async_trait::async_trait;
use ff_core::{templating, AuthData, CredentialResolver, Node, NodeError, RunCtx};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::{collections::HashMap, sync::Arc, time::Duration};

/// `http.request` — performs an HTTP call, optionally with a credential profile.
pub struct HttpRequestNode {
    pub credentials: Arc<dyn CredentialResolver>,
}

#[derive(Deserialize)]
struct HttpCfg {
    #[serde(default = "default_method")]
    method: String,
    url: String,
    #[serde(default)]
    headers: Option<HashMap<String, String>>,
    #[serde(default)]
    body: Option<Value>,
    #[serde(default = "default_timeout")]
    timeout_ms: u64,
    /// Optional: name of a credential profile that the server-side store
    /// decrypts and attaches to the request as an Authorization/API-key header.
    #[serde(default)]
    credential: Option<String>,
}

fn default_method() -> String {
    "GET".to_string()
}
fn default_timeout() -> u64 {
    30_000
}

#[async_trait]
impl Node for HttpRequestNode {
    fn kind(&self) -> &'static str {
        "http.request"
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "title": "HTTP Request",
            "description": "Issues an HTTP request. `url`, `headers.*`, and `body` (when a string) support MiniJinja templates over upstream data.",
            "properties": {
                "method":     { "type": "string", "enum": ["GET","POST","PUT","PATCH","DELETE","HEAD"], "default": "GET" },
                "url":        {
                    "type": "string", "format": "uri",
                    "description": "Target URL. MiniJinja supported, e.g. `https://api.example.com/users/{{ inputs.fetch.body_json.user_id }}`.",
                    "x-ff-widget": "jinja"
                },
                "headers":    {
                    "type": "object", "additionalProperties": { "type": "string" },
                    "description": "Header values support MiniJinja."
                },
                "body":       {
                    "description": "Request body. If a string, MiniJinja is rendered. If an object/array, string leaves are rendered recursively.",
                    "x-ff-widget": "jinja"
                },
                "timeout_ms": { "type": "integer", "minimum": 100, "maximum": 300000, "default": 30000 },
                "credential": {
                    "type": "string",
                    "description": "Name of an auth profile stored in the credential manager. Automatically set as a Bearer/API-key/Basic header. (Literal — not templated.)",
                    "x-ff-widget": "credential"
                }
            },
            "required": ["url"],
            "additionalProperties": false
        })
    }

    async fn execute(
        &self,
        config: &Value,
        input: Value,
        ctx: &RunCtx,
    ) -> Result<Value, NodeError> {
        let cfg: HttpCfg = serde_json::from_value(config.clone())
            .map_err(|e| NodeError::InvalidConfig(e.to_string()))?;

        let url = templating::render_string(&cfg.url, &input)
            .map_err(|e| NodeError::ExecutionFailed(format!("url: {e}")))?;
        let headers = match &cfg.headers {
            Some(h) => {
                let mut rendered = HashMap::with_capacity(h.len());
                for (k, v) in h {
                    let rv = templating::render_string(v, &input)
                        .map_err(|e| NodeError::ExecutionFailed(format!("header {k}: {e}")))?;
                    rendered.insert(k.clone(), rv);
                }
                Some(rendered)
            }
            None => None,
        };
        let body = match &cfg.body {
            Some(b) => Some(
                templating::render_value(b, &input)
                    .map_err(|e| NodeError::ExecutionFailed(format!("body: {e}")))?,
            ),
            None => None,
        };

        let method = reqwest::Method::from_bytes(cfg.method.as_bytes())
            .map_err(|e| NodeError::InvalidConfig(format!("method: {e}")))?;

        let client = reqwest::Client::builder()
            .timeout(Duration::from_millis(cfg.timeout_ms))
            .build()
            .map_err(|e| NodeError::ExecutionFailed(e.to_string()))?;

        let mut req = client.request(method, &url);
        if let Some(headers) = &headers {
            for (k, v) in headers {
                req = req.header(k, v);
            }
        }
        if let Some(body) = &body {
            req = match body {
                Value::String(s) => req.body(s.clone()),
                other => req.json(other),
            };
        }
        if let Some(cred_name) = &cfg.credential {
            match self.credentials.resolve(cred_name).await {
                Ok(auth) => {
                    ctx.log("debug", format!("auth: applied credential '{cred_name}'"));
                    req = apply_auth(req, &auth);
                }
                Err(e) => {
                    return Err(NodeError::ExecutionFailed(format!(
                        "credential '{cred_name}': {e}"
                    )));
                }
            }
        }

        ctx.log("debug", format!("HTTP {} {}", cfg.method, url));

        let fut = req.send();
        let resp = tokio::select! {
            _ = ctx.cancel.cancelled() => return Err(NodeError::Cancelled),
            r = fut => r.map_err(|e| NodeError::ExecutionFailed(e.to_string()))?,
        };

        let status = resp.status().as_u16();
        let mut header_map = Map::new();
        for (k, v) in resp.headers() {
            if let Ok(s) = v.to_str() {
                header_map.insert(k.to_string(), Value::String(s.to_string()));
            }
        }
        let ct = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_lowercase();

        let body_text = resp
            .text()
            .await
            .map_err(|e| NodeError::ExecutionFailed(e.to_string()))?;
        let body_json = if ct.contains("application/json") {
            serde_json::from_str::<Value>(&body_text).ok()
        } else {
            None
        };

        let mut out = Map::new();
        out.insert("status".into(), json!(status));
        out.insert("headers".into(), Value::Object(header_map));
        out.insert("body_text".into(), Value::String(body_text));
        if let Some(j) = body_json {
            out.insert("body_json".into(), j);
        }
        Ok(Value::Object(out))
    }
}

fn apply_auth(req: reqwest::RequestBuilder, auth: &AuthData) -> reqwest::RequestBuilder {
    match auth {
        AuthData::Bearer { token } => req.bearer_auth(token),
        AuthData::ApiKey { header, value } => req.header(header.as_str(), value.as_str()),
        AuthData::Basic { username, password } => req.basic_auth(username, Some(password)),
    }
}
