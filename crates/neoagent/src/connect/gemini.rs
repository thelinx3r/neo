//! Gemini, over plain HTTPS: Google has no library for Rust.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use reqwest::header::{HeaderMap, HeaderValue};
use serde_json::{Value as Json, json};
use tokio::runtime::Runtime;

use super::{Connection, MOST_OUT, http, runtime, text_of};
use crate::cost::Usage;
use crate::model::{Call, Ear, Failure, Item, Model, Part, Reply, Setup};

const BASE: &str = "https://generativelanguage.googleapis.com/v1beta";

pub struct Gemini {
    rt: Runtime,
    client: reqwest::Client,
    headers: HeaderMap,
    base: String,
    model: String,
    setup: Setup,
    history: Vec<Json>,
    /// Pictures beside the results instead of inside them, and no wishes about thinking: for
    /// models that know neither.
    plain: bool,
}

impl std::fmt::Debug for Gemini {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Gemini({})", self.model)
    }
}

fn headers(key: &str) -> Result<HeaderMap, Failure> {
    let mut v = HeaderValue::from_str(key.trim()).map_err(|_| Failure::BadKey)?;
    v.set_sensitive(true);
    Ok(HeaderMap::from_iter([(reqwest::header::HeaderName::from_static("x-goog-api-key"), v)]))
}

fn failure(status: u16, body: &Json) -> Failure {
    let e = &body["error"];
    let reason = e["details"].as_array().into_iter().flatten().filter_map(|d| d["reason"].as_str()).collect::<Vec<_>>().join(" ");
    http::failure(status, &format!("{} {reason}", e["message"].as_str().unwrap_or_default()))
}

/// The models the key can use.
pub fn models(c: &Connection, hear: Ear<'_>) -> Result<Vec<(String, String)>, Failure> {
    let (rt, client) = (runtime()?, http::client()?);
    let base = c.url.as_deref().unwrap_or(BASE);
    let (status, body) = http::send(&rt, &client, &format!("{base}/models?pageSize=200"), &headers(&c.key)?, None, hear)?;
    if status != 200 {
        return Err(failure(status, &body));
    }
    let usable = |m: &&Json| {
        let id = m["name"].as_str().unwrap_or_default();
        let writes = m["supportedGenerationMethods"].as_array().is_some_and(|a| a.iter().any(|x| x == "generateContent"));
        // Those that draw, speak or steer robots are of no use here.
        let other = ["image", "tts", "audio", "live", "embedding", "robotics", "computer-use", "gemma"].iter().any(|w| id.contains(w));
        writes && !other
    };
    let all = body["models"].as_array().into_iter().flatten().filter(usable);
    Ok(all
        .filter_map(|m| {
            Some((m["name"].as_str()?.trim_start_matches("models/").to_owned(), m["displayName"].as_str().unwrap_or_default().to_owned()))
        })
        .collect())
}

impl Gemini {
    pub fn new(c: &Connection) -> Result<Self, Failure> {
        Ok(Self {
            rt: runtime()?,
            client: http::client()?,
            headers: headers(&c.key)?,
            base: c.url.clone().unwrap_or_else(|| BASE.into()),
            model: c.model.trim_start_matches("models/").to_owned(),
            setup: Setup::default(),
            history: Vec::new(),
            plain: false,
        })
    }

    fn content(&self, items: &[Item]) -> Json {
        let picture = |p: &crate::picture::Jpeg| json!({"inlineData": {"mimeType": "image/jpeg", "data": STANDARD.encode(&p.bytes)}});
        let (mut results, mut beside) = (Vec::new(), Vec::new());
        for item in items {
            match item {
                Item::Say(parts) => {
                    for p in parts {
                        beside.push(match p {
                            Part::Text(t) => json!({ "text": t }),
                            Part::Picture(p) => picture(p),
                        });
                    }
                }
                Item::Result { call, tool, parts, failed } => {
                    let key = if *failed { "error" } else { "output" };
                    let mut r = json!({"name": tool, "response": { key: text_of(parts) }});
                    if !call.starts_with(NO_ID) {
                        r["id"] = json!(call);
                    }
                    let pictures: Vec<Json> =
                        parts.iter().filter_map(|p| if let Part::Picture(p) = p { Some(picture(p)) } else { None }).collect();
                    if self.plain {
                        beside.extend(pictures);
                    } else if !pictures.is_empty() {
                        r["parts"] = json!(pictures);
                    }
                    results.push(json!({ "functionResponse": r }));
                }
            }
        }
        results.extend(beside);
        json!({"role": "user", "parts": results})
    }

    fn body(&self) -> Json {
        let tools: Vec<Json> =
            self.setup.tools.iter().map(|t| json!({"name": t.name, "description": t.about, "parametersJsonSchema": t.input})).collect();
        let mut b = json!({
            "systemInstruction": {"parts": [{"text": self.setup.system}]},
            "contents": self.history,
            "tools": [{"functionDeclarations": tools}],
            "generationConfig": {"maxOutputTokens": MOST_OUT},
            // Keep nothing of it at Google's beyond what answering takes.
            "store": false,
        });
        if !self.plain {
            b["generationConfig"]["thinkingConfig"] = json!({"thinkingLevel": "MEDIUM"});
        }
        b
    }
}

/// Marks calls that came without an id.
const NO_ID: &str = "without-id-";

impl Model for Gemini {
    fn restart(&mut self, setup: &Setup) {
        self.setup = setup.clone();
        self.history.clear();
    }

    fn send(&mut self, items: Vec<Item>, hear: Ear<'_>) -> Result<Reply, Failure> {
        let url = format!("{}/models/{}:generateContent", self.base, self.model);
        self.history.push(self.content(&items));
        let mut waited = 0;
        let body = loop {
            let (status, body) = http::send(&self.rt, &self.client, &url, &self.headers, Some(&self.body()), hear)?;
            match (status, failure(status, &body)) {
                (200, _) => break body,
                (400, Failure::Other(_)) if !self.plain => {
                    self.plain = true;
                    self.history.pop();
                    self.history.push(self.content(&items));
                }
                // Free keys run into a full service often; it mostly passes.
                (_, Failure::Busy) if waited < 2 => {
                    waited += 1;
                    super::wait(&self.rt, hear, tokio::time::sleep(std::time::Duration::from_secs(2 * waited)))?;
                }
                (_, f) => return Err(f),
            }
        };
        let u = &body["usageMetadata"];
        let count = |k: &str| u[k].as_u64().unwrap_or(0);
        let reread = count("cachedContentTokenCount");
        let usage = Usage {
            input: (count("promptTokenCount") + count("toolUsePromptTokenCount")).saturating_sub(reread),
            kept: 0,
            reread,
            output: count("candidatesTokenCount") + count("thoughtsTokenCount"),
        };
        if body["promptFeedback"]["blockReason"].is_string() {
            return Err(Failure::Declined);
        }
        let first = &body["candidates"][0];
        let why = first["finishReason"].as_str().unwrap_or("STOP");
        let parts = first["content"]["parts"].as_array().cloned().unwrap_or_default();
        if ["SAFETY", "PROHIBITED_CONTENT", "BLOCKLIST", "SPII", "RECITATION", "IMAGE_SAFETY", "IMAGE_PROHIBITED_CONTENT"].contains(&why) {
            return Err(Failure::Declined);
        }
        let cut_short =
            ["MAX_TOKENS", "MALFORMED_FUNCTION_CALL", "MALFORMED_RESPONSE", "UNEXPECTED_TOOL_CALL", "TOO_MANY_TOOL_CALLS"].contains(&why);
        let mut reply = Reply { usage, cut_short, ..Reply::default() };
        for (i, p) in parts.iter().enumerate() {
            if let Some(c) = p.get("functionCall") {
                let id = c["id"].as_str().map_or_else(|| format!("{NO_ID}{i}"), str::to_owned);
                let input = c.get("args").cloned().unwrap_or_else(|| json!({}));
                reply.calls.push(Call { id, tool: c["name"].as_str().unwrap_or_default().to_owned(), input });
            } else if p["thought"] != json!(true)
                && let Some(t) = p["text"].as_str()
            {
                reply.text.push_str(t);
            }
        }
        if !parts.is_empty() {
            // As it came, with the signatures of its thoughts: the service wants them back.
            self.history.push(json!({"role": "model", "parts": parts}));
        } else if !cut_short {
            return Err(Failure::NoAnswer);
        }
        Ok(reply)
    }
}
