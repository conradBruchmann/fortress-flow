use async_trait::async_trait;
use ff_core::{Node, NodeError, RunCtx};
use serde::Deserialize;
use serde_json::{json, Value};

/// `trigger.webhook` — triggered by the server as soon as a POST to
/// `/hook/{workflow_id}/{token}` arrives. The server builds input of the
/// form `{method, path, headers, body, fired_at}` and hands it to the
/// executor; the node itself just passes it through.
pub struct WebhookTriggerNode;

#[derive(Deserialize)]
struct WebhookCfg {
    #[allow(dead_code)]
    token: String,
    #[serde(default)]
    #[allow(dead_code)]
    description: Option<String>,
}

#[async_trait]
impl Node for WebhookTriggerNode {
    fn kind(&self) -> &'static str {
        "trigger.webhook"
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "title": "Webhook Trigger",
            "description": "Triggers the workflow via HTTP POST to /hook/{workflow_id}/{token}. Optional: HMAC signature verification of the payload (GitHub, Stripe-Light, Slack-light, Twilio, etc.). Body (JSON or text) and headers are exposed to downstream nodes as input.",
            "properties": {
                "token": {
                    "type": "string",
                    "minLength": 16,
                    "description": "Secret token part of the URL. Recommended: 32+ random characters. Compared in constant time."
                },
                "description": {
                    "type": "string",
                    "description": "Optional: short description of what this webhook is for."
                },
                "verify_signature": {
                    "type": "object",
                    "description": "Optional: HMAC verification of the request payload. GitHub example: {secret, header: 'X-Hub-Signature-256', algorithm: 'sha256', prefix: 'sha256='}. Slack-light example: {secret, header: 'X-Slack-Signature', algorithm: 'sha256', prefix: 'v0='}. On signature mismatch the server responds with 401.",
                    "properties": {
                        "secret": {
                            "type": "string",
                            "minLength": 16,
                            "description": "Shared secret the provider uses to compute the HMAC."
                        },
                        "header": {
                            "type": "string",
                            "description": "Name of the HTTP header carrying the signature (e.g. 'X-Hub-Signature-256')."
                        },
                        "algorithm": {
                            "type": "string",
                            "enum": ["sha256", "sha1"],
                            "default": "sha256",
                            "description": "Hash algorithm."
                        },
                        "prefix": {
                            "type": "string",
                            "default": "",
                            "description": "Optional prefix on the header value, stripped before comparison (e.g. 'sha256=' for GitHub)."
                        }
                    },
                    "required": ["secret", "header"],
                    "additionalProperties": false
                }
            },
            "required": ["token"],
            "additionalProperties": false
        })
    }

    async fn execute(
        &self,
        config: &Value,
        input: Value,
        _ctx: &RunCtx,
    ) -> Result<Value, NodeError> {
        // Only validate the config — token check happens at the route handler.
        let _cfg: WebhookCfg = serde_json::from_value(config.clone())
            .map_err(|e| NodeError::InvalidConfig(e.to_string()))?;
        Ok(input)
    }
}
