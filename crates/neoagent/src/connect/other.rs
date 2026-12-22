//! Any other service that speaks the "chat completions" protocol, which most do.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderValue};
use serde_json::{Value as Json, json};
use tokio::runtime::Runtime;

use super::{Connection, http, runtime, text_of};
use crate::cost::Usage;
use crate::model::{Call, Ear, Failure, Item, Model, Part, Reply, Setup};

pub struct Other {
    rt: Runtime,
    client: reqwest::Client,
    headers: HeaderMap,
    base: String,
    model: String,
    setup: Setup,
    history: Vec<Json>,
}

impl std::fmt::Debug for Other {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Other({} at {})", self.model, self.base)
    }
}

fn headers(key: &str) -> Result<HeaderMap, Failure> {
    let key = key.trim();
    if key.is_empty() {
        return Err(Failure::BadKey);
    }
    let mut v = HeaderValue::from_str(&format!("Bearer {key}")).map_err(|_| Failure::BadKey)?;
    v.set_sensitive(true);
    Ok(HeaderMap::from_iter([(AUTHORIZATION, v)]))
}

fn base(c: &Connection) -> Result<String, Failure> {
    http::address(c.url.as_deref().unwrap_or_default())
}

fn failure(status: u16, body: &Json) -> Failure {
    let e = &body["error"];
    let message = e["message"].as_str().or_else(|| e.as_str()).or_else(|| body["message"].as_str()).unwrap_or_default();
    http::failure(status, &format!("{message} {}", e["code"].as_str().unwrap_or_default()))
}

/// The models the key can use.
pub fn models(c: &Connection, hear: Ear<'_>) -> Result<Vec<(String, String)>, Failure> {
    let (rt, client) = (runtime()?, http::client()?);
    let (status, body) = http::send(&rt, &client, &format!("{}/models", base(c)?), &headers(&c.key)?, None, hear)?;
    if status != 200 {
        return Err(failure(status, &body));
    }
    let all = body["data"].as_array().ok_or_else(|| Failure::Other("there is no such service at this address".into()))?;
    Ok(all.iter().filter_map(|m| Some((m["id"].as_str()?.to_owned(), m["name"].as_str().unwrap_or_default().to_owned()))).collect())
}

impl Other {
    pub fn new(c: &Connection) -> Result<Self, Failure> {
        Ok(Self {
            rt: runtime()?,
            client: http::client()?,
            headers: headers(&c.key)?,
            base: base(c)?,
            model: c.model.clone(),
            setup: Setup::default(),
            history: Vec::new(),
        })
    }

    fn add(&mut self, items: Vec<Item>) {
        // Results can only be text here, so their pictures follow in a message of their own.
        let mut say: Vec<Json> = Vec::new();
        for item in items {
            let (parts, about) = match item {
                Item::Say(parts) => (parts, None),
                Item::Result { call, tool, parts, failed } => {
                    let text = text_of(&parts);
                    let text = if failed { format!("Error: {text}") } else { text };
                    self.history.push(json!({"role": "tool", "tool_call_id": call, "content": text}));
                    (parts.into_iter().filter(|p| matches!(p, Part::Picture(_))).collect(), Some(tool))
                }
            };
            if let (Some(tool), false) = (&about, parts.is_empty()) {
                say.push(json!({"type": "text", "text": format!("The picture that belongs to a result of {tool}, in the same order as the calls:")}));
            }
            say.extend(parts.into_iter().map(|p| match p {
                Part::Text(t) => json!({"type": "text", "text": t}),
                Part::Picture(p) => {
                    json!({"type": "image_url", "image_url": {"url": format!("data:image/jpeg;base64,{}", STANDARD.encode(&p.bytes))}})
                }
            }));
        }
        if !say.is_empty() {
            self.history.push(json!({"role": "user", "content": say}));
        }
    }
}

impl Model for Other {
    fn restart(&mut self, setup: &Setup) {
        self.setup = setup.clone();
        self.history = vec![json!({"role": "system", "content": setup.system})];
    }

    fn send(&mut self, items: Vec<Item>, hear: Ear<'_>) -> Result<Reply, Failure> {
        self.add(items);
        let tools: Vec<Json> = self
            .setup
            .tools
            .iter()
            .map(|t| json!({"type": "function", "function": {"name": t.name, "description": t.about, "parameters": t.input}}))
            .collect();
        let body = json!({"model": self.model, "messages": self.history, "tools": tools});
        let (status, body) =
            http::send(&self.rt, &self.client, &format!("{}/chat/completions", self.base), &self.headers, Some(&body), hear)?;
        if status != 200 {
            return Err(failure(status, &body));
        }
        let u = &body["usage"];
        let reread = u["prompt_tokens_details"]["cached_tokens"].as_u64().unwrap_or(0);
        let usage = Usage {
            input: u["prompt_tokens"].as_u64().unwrap_or(0).saturating_sub(reread),
            kept: 0,
            reread,
            output: u["completion_tokens"].as_u64().unwrap_or(0),
        };
        let first = &body["choices"][0];
        let mut message = first["message"].clone();
        if !message.is_object() {
            return Err(Failure::NoAnswer);
        }
        let why = first["finish_reason"].as_str().unwrap_or_default();
        if why == "content_filter" || message["refusal"].is_string() {
            return Err(Failure::Declined);
        }
        let cut_short = why == "length";
        let mut calls = Vec::new();
        if cut_short {
            message.as_object_mut().map(|m| m.remove("tool_calls"));
        }
        for c in message["tool_calls"].as_array().into_iter().flatten() {
            let f = &c["function"];
            // The input comes as text; whatever cannot be read goes on as nothing, and is answered
            // with what is missing.
            let input = match &f["arguments"] {
                Json::String(s) => serde_json::from_str(s).unwrap_or(Json::Null),
                x => x.clone(),
            };
            calls.push(Call {
                id: c["id"].as_str().unwrap_or_default().to_owned(),
                tool: f["name"].as_str().unwrap_or_default().to_owned(),
                input,
            });
        }
        let text = message["content"].as_str().unwrap_or_default().to_owned();
        if text.is_empty() && calls.is_empty() {
            return if cut_short { Ok(Reply { usage, cut_short, ..Reply::default() }) } else { Err(Failure::NoAnswer) };
        }
        self.history.push(message);
        Ok(Reply { text, calls, usage, cut_short })
    }
}
