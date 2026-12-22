//! The connections to the services that run language models, each with the person's own key.
//!
//! Keys are sent to nobody but the service they belong to, over HTTPS, and never appear in
//! messages, logs, projects or presets. NeoSet has no server of its own in between.

mod claude;
mod gemini;
pub mod keys;
mod other;

use std::future::Future;
use std::pin::pin;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::runtime::Runtime;

use crate::cost::{self, Price};
use crate::model::{Ear, Failure, Heard, Model};

/// Room for one answer. Drafts of several looks at once are long.
const MOST_OUT: i64 = 24_000;
/// How often a waiting request asks whether to go on.
const TICK: Duration = Duration::from_millis(100);
/// How long to wait for a connection, and for a whole answer.
const CONNECT: Duration = Duration::from_secs(20);
const ANSWER: Duration = Duration::from_secs(420);

/// A service that runs language models.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    /// Anthropic's Claude.
    #[default]
    Claude,
    /// Google's Gemini.
    Gemini,
    /// Any service that speaks the widespread "chat completions" protocol.
    Other,
}

impl Provider {
    pub const ALL: [Provider; 3] = [Provider::Claude, Provider::Gemini, Provider::Other];

    /// The name it is kept under.
    pub fn id(self) -> &'static str {
        match self {
            Provider::Claude => "claude",
            Provider::Gemini => "gemini",
            Provider::Other => "other",
        }
    }

    /// Where a person makes a key.
    pub fn keys_page(self) -> Option<&'static str> {
        match self {
            Provider::Claude => Some("https://platform.claude.com/settings/keys"),
            Provider::Gemini => Some("https://aistudio.google.com/apikey"),
            Provider::Other => None,
        }
    }

    /// Whether `key` looks like one of this service's, to catch a mix-up before it is sent to the
    /// wrong one.
    pub fn fits(self, key: &str) -> bool {
        let of = Self::of(key);
        match self {
            Provider::Claude => of == Some(Provider::Claude),
            Provider::Gemini => of != Some(Provider::Claude) && !key.starts_with("sk-"),
            Provider::Other => of.is_none(),
        }
    }

    /// The service `key` was made for, where the key itself shows it.
    pub fn of(key: &str) -> Option<Self> {
        if key.starts_with("sk-ant-") {
            Some(Provider::Claude)
        } else if key.starts_with("AIza") || key.starts_with("AQ.") {
            Some(Provider::Gemini)
        } else {
            None
        }
    }
}

/// How to reach a model.
#[derive(Clone, PartialEq, Eq)]
pub struct Connection {
    pub provider: Provider,
    pub key: String,
    pub model: String,
    /// The service's address, for [`Provider::Other`]; for the others only in tests.
    pub url: Option<String>,
}

impl std::fmt::Debug for Connection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the key.
        f.debug_struct("Connection")
            .field("provider", &self.provider)
            .field("model", &self.model)
            .field("url", &self.url)
            .finish_non_exhaustive()
    }
}

/// A model a key can use.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Offer {
    pub id: String,
    pub name: String,
    /// How much NeoAgent would pick it: 0 is the best choice, `None` is any other model.
    pub rank: Option<u8>,
    pub price: Option<Price>,
}

/// Models worth recommending, best choice first.
const CLAUDE: [&str; 3] = ["claude-opus-5-6", "claude-sonnet-5-6", "claude-haiku-5-5"];
/// The first works with a free key, so it is the one that always works.
const GEMINI: [&str; 3] = ["gemini-4-hydrogen", "gemini-4-carbon", "gemini-3.8-flash"];

impl Connection {
    /// Opens a conversation with the model.
    pub fn open(&self) -> Result<Box<dyn Model>, Failure> {
        Ok(match self.provider {
            Provider::Claude => Box::new(claude::Claude::new(self)?),
            Provider::Gemini => Box::new(gemini::Gemini::new(self)?),
            Provider::Other => Box::new(other::Other::new(self)?),
        })
    }

    /// Checks the key and lists the models it can use, recommended ones first. Costs nothing.
    pub fn offers(&self, hear: Ear<'_>) -> Result<Vec<Offer>, Failure> {
        let found = match self.provider {
            Provider::Claude => claude::models(self, hear),
            Provider::Gemini => gemini::models(self, hear),
            Provider::Other => other::models(self, hear),
        }?;
        let recommended: &[&str] = match self.provider {
            Provider::Claude => &CLAUDE,
            Provider::Gemini => &GEMINI,
            Provider::Other => &[],
        };
        let mut offers: Vec<Offer> = found
            .into_iter()
            .map(|(id, name)| Offer {
                rank: recommended.iter().position(|r| *r == id).map(|i| i as u8),
                price: cost::price_of(&id),
                name: if name.is_empty() { id.clone() } else { name },
                id,
            })
            .collect();
        // Stable: the service lists its newest first.
        offers.sort_by_key(|o| o.rank.unwrap_or(u8::MAX));
        Ok(offers)
    }
}

fn runtime() -> Result<Runtime, Failure> {
    tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| Failure::Other(e.to_string()))
}

/// Waits for `f`, asking `hear` every now and then whether to go on.
fn wait<T>(rt: &Runtime, hear: Ear<'_>, f: impl Future<Output = T>) -> Result<T, Failure> {
    rt.block_on(async {
        let mut f = pin!(f);
        loop {
            match tokio::time::timeout(TICK, &mut f).await {
                Ok(v) => return Ok(v),
                Err(_) if !hear(Heard::Still) => return Err(Failure::Stopped),
                Err(_) => {}
            }
        }
    })
}

/// Plain HTTPS, for the services without a library of their own.
mod http {
    use reqwest::header::HeaderMap;
    use serde_json::Value as Json;
    use tokio::runtime::Runtime;

    use super::{ANSWER, CONNECT, wait};
    use crate::model::{Ear, Failure};

    pub fn client() -> Result<reqwest::Client, Failure> {
        reqwest::Client::builder()
            .user_agent("NeoSet")
            .connect_timeout(CONNECT)
            .timeout(ANSWER)
            // A key must not follow a redirect to somewhere else.
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| Failure::Other(e.to_string()))
    }

    /// Checks an address a person typed, and completes it.
    pub fn address(url: &str) -> Result<String, Failure> {
        let url = url.trim().trim_end_matches('/');
        let url = url.strip_suffix("/chat/completions").unwrap_or(url);
        let full = if url.contains("://") { url.to_owned() } else { format!("https://{url}") };
        let parsed = reqwest::Url::parse(&full).map_err(|_| Failure::Other("that is not a web address".into()))?;
        // Keys only travel encrypted; this computer itself is the exception.
        let here = matches!(parsed.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
        if parsed.scheme() == "https" || (parsed.scheme() == "http" && here) {
            Ok(full)
        } else {
            Err(Failure::Other("the address has to begin with https://".into()))
        }
    }

    /// Sends one request; the status and the body.
    pub fn send(
        rt: &Runtime,
        client: &reqwest::Client,
        url: &str,
        headers: &HeaderMap,
        body: Option<&Json>,
        hear: Ear<'_>,
    ) -> Result<(u16, Json), Failure> {
        let request = match body {
            Some(b) => client.post(url).header("content-type", "application/json").body(b.to_string()),
            None => client.get(url),
        };
        let request = request.headers(headers.clone());
        let done = wait(rt, hear, async {
            let r = request.send().await?;
            let status = r.status().as_u16();
            Ok::<_, reqwest::Error>((status, r.bytes().await?))
        })?;
        match done {
            Ok((status, bytes)) => Ok((status, serde_json::from_slice(&bytes).unwrap_or(Json::Null))),
            Err(e) if e.is_timeout() => Err(Failure::Busy),
            Err(_) => Err(Failure::Offline),
        }
    }

    /// What an error answer means. `message` is the service's own explanation.
    pub fn failure(status: u16, message: &str) -> Failure {
        let m = message.to_ascii_lowercase();
        let about = |words: &[&str]| words.iter().any(|w| m.contains(w));
        match status {
            _ if about(&["api key not valid", "api_key_invalid", "invalid api key", "incorrect api key", "invalid x-api-key"]) => {
                Failure::BadKey
            }
            _ if about(&[
                "credit balance",
                "insufficient credit",
                "insufficient_quota",
                "exceeded your current quota, please check your plan",
            ]) && status != 429 =>
            {
                Failure::NoCredit
            }
            401 => Failure::BadKey,
            402 => Failure::NoCredit,
            403 => Failure::NotAllowed,
            404 => Failure::NoModel,
            429 if about(&["insufficient_quota", "billing"]) && !about(&["per minute", "perminute"]) => Failure::NoCredit,
            429 => Failure::TooMany,
            408 | 500 | 502..=504 | 529 => Failure::Busy,
            _ => Failure::Other(short(message, status)),
        }
    }

    fn short(message: &str, status: u16) -> String {
        let line: String = message.lines().next().unwrap_or_default().chars().take(200).collect();
        if line.trim().is_empty() { format!("error {status}") } else { line }
    }
}

/// Text for providers whose results are only text.
fn text_of(parts: &[crate::model::Part]) -> String {
    let texts = parts.iter().filter_map(|p| match p {
        crate::model::Part::Text(t) => Some(t.as_str()),
        crate::model::Part::Picture(_) => None,
    });
    texts.collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_go_only_where_they_belong() {
        assert!(
            Provider::Claude.fits("sk-ant-api03-x") && !Provider::Gemini.fits("sk-ant-api03-x") && !Provider::Other.fits("sk-ant-api03-x")
        );
        assert!(Provider::Gemini.fits("AIzaSyX") && !Provider::Claude.fits("AIzaSyX") && !Provider::Other.fits("AIzaSyX"));
        assert!(Provider::Other.fits("sk-proj-x"));
        let c = Connection { provider: Provider::Claude, key: "sk-ant-secret".into(), model: "m".into(), url: None };
        assert!(!format!("{c:?}").contains("secret"));
        assert_eq!(http::address("api.example.com/v1/").as_deref(), Ok("https://api.example.com/v1"));
        assert_eq!(http::address("https://api.example.com/v1/chat/completions").as_deref(), Ok("https://api.example.com/v1"));
        assert!(http::address("http://api.example.com/v1").is_err());
        assert!(http::address("http://127.0.0.1:9/v1").is_ok());
    }

    #[test]
    fn errors_become_advice() {
        assert_eq!(http::failure(400, "API key not valid. Please pass a valid API key."), Failure::BadKey);
        assert_eq!(http::failure(400, "Your credit balance is too low to access the API"), Failure::NoCredit);
        assert_eq!(http::failure(429, "Quota exceeded for requests per minute"), Failure::TooMany);
        assert_eq!(http::failure(503, "overloaded"), Failure::Busy);
        assert_eq!(http::failure(418, ""), Failure::Other("error 418".into()));
    }
}
