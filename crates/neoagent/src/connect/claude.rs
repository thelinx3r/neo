//! Claude, through Anthropic's own library.

use anthropic::types::beta::messages::{
    BetaBase64ImageSourceMediaType, BetaCacheControlEphemeral, BetaContentBlock, BetaContentBlockDelta, BetaContentBlockParam,
    BetaContentBlockStartEventContentBlock, BetaEffortLevel, BetaFallbacksParam, BetaImageBlockParam, BetaMessage, BetaMessageParam,
    BetaMessageStreamEvent, BetaOutputConfig, BetaStopReason, BetaTextBlockParam, BetaThinkingConfigAdaptive, BetaThinkingDisplayMode,
    BetaTool, BetaToolInputSchema, BetaToolResultBlockParam, BetaToolResultBlockParamContentItem, BetaToolUnion, MessageCreateParams,
};
use anthropic::types::models::ModelListParams;
use anthropic::{ApiErrorKind, Client, Error};
use tokio::runtime::Runtime;

use super::{CONNECT, Connection, MOST_OUT, http, runtime, wait};
use crate::cost::Usage;
use crate::model::{Call, Ear, Failure, Heard, Item, Model, Part, Reply, Setup};

/// Lets the answer come from another Claude when this one's safety checks decline a harmless
/// request by mistake.
const FALLBACK: &str = "server-side-fallback-2026-07-01";
/// Short titles of what the model is thinking about, as it thinks.
const TITLES: &str = "thinking-display-titles-2026-12-01";

/// How much of the newer features to ask for; less after the service refused a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Trim {
    Full,
    NoBetas,
    Bare,
}

pub struct Claude {
    rt: Runtime,
    client: Client,
    model: String,
    setup: Setup,
    history: Vec<BetaMessageParam>,
    trim: Trim,
}

impl std::fmt::Debug for Claude {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Claude({})", self.model)
    }
}

fn client(c: &Connection) -> Result<Client, Failure> {
    let mut b = Client::builder().api_key(c.key.trim()).timeout(CONNECT * 6).max_retries(2);
    if let Some(url) = &c.url {
        b = b.base_url(url.as_str());
    }
    b.build().map_err(|e| failure(&e.into()))
}

fn failure(e: &Error) -> Failure {
    let message = match e {
        Error::Api(a) => a.message(),
        Error::Event(a) => a.message(),
        _ => None,
    };
    let kind = match e {
        Error::Api(a) => Some(a.kind()),
        Error::Event(a) => Some(a.kind()),
        _ => None,
    };
    let message = message.unwrap_or_default();
    match (e, kind) {
        (Error::Timeout(_), _) => Failure::Busy,
        (Error::Connection(_), _) => Failure::Offline,
        (
            _,
            Some(
                ApiErrorKind::Overloaded
                | ApiErrorKind::InternalServerError
                | ApiErrorKind::ServiceUnavailable
                | ApiErrorKind::GatewayTimeout,
            ),
        ) => Failure::Busy,
        (_, Some(ApiErrorKind::RateLimit)) => Failure::TooMany,
        (Error::Api(a), _) => http::failure(a.status().as_u16(), message),
        (Error::Event(_), _) => http::failure(0, message),
        (Error::Decode(_), _) => Failure::Other("its answer could not be read".into()),
        _ => Failure::Other("the request could not be sent".into()),
    }
}

/// The models the key can use, newest first.
pub fn models(c: &Connection, hear: Ear<'_>) -> Result<Vec<(String, String)>, Failure> {
    let (rt, client) = (runtime()?, client(c)?);
    let page = wait(&rt, hear, async { client.models().list(ModelListParams::new().limit(100)).await })?.map_err(|e| failure(&e.into()))?;
    let all = page.data.iter().map(|m| (m.id.clone(), m.display_name.clone())).collect();
    Ok(all)
}

fn picture(p: &crate::picture::Jpeg) -> BetaImageBlockParam {
    BetaImageBlockParam::from_bytes(&p.bytes, BetaBase64ImageSourceMediaType::Jpeg)
}

fn content(items: Vec<Item>) -> Vec<BetaContentBlockParam> {
    let mut out: Vec<BetaContentBlockParam> = Vec::new();
    for item in items {
        match item {
            Item::Say(parts) => out.extend(parts.into_iter().filter_map(|p| match p {
                Part::Text(t) if t.trim().is_empty() => None,
                Part::Text(t) => Some(BetaTextBlockParam::new(t).into()),
                Part::Picture(p) => Some(picture(&p).into()),
            })),
            Item::Result { call, parts, failed, .. } => {
                let mut block = BetaToolResultBlockParam::new(call);
                for p in parts {
                    block = block.add_block(match p {
                        Part::Text(t) => BetaToolResultBlockParamContentItem::from(BetaTextBlockParam::new(t)),
                        Part::Picture(p) => BetaToolResultBlockParamContentItem::from(picture(&p)),
                    });
                }
                out.push(if failed { block.is_error(true) } else { block }.into());
            }
        }
    }
    out
}

impl Claude {
    pub fn new(c: &Connection) -> Result<Self, Failure> {
        Ok(Self::with(client(c)?, runtime()?, &c.model))
    }

    fn with(client: Client, rt: Runtime, model: &str) -> Self {
        Self { rt, client, model: model.to_owned(), setup: Setup::default(), history: Vec::new(), trim: Trim::Full }
    }

    fn params(&self) -> MessageCreateParams {
        let keep = BetaCacheControlEphemeral::new;
        // The system prompt holds the whole library, and stays the same from photo to photo.
        let system = BetaTextBlockParam::new(self.setup.system.as_str()).cache_control(keep());
        let tools = self.setup.tools.iter().map(|t| {
            let tool = BetaTool::new(t.name, BetaToolInputSchema::from_raw(t.input.clone())).description(t.about.to_owned());
            // Pictures appear sooner when long drafts arrive as they are written.
            tool.eager_input_streaming(true).into()
        });
        let mut p = MessageCreateParams::new(self.model.as_str(), self.history.iter().cloned(), MOST_OUT)
            .system(vec![system])
            .tools(tools.collect::<Vec<BetaToolUnion>>())
            // And the conversation so far, each time.
            .cache_control(keep());
        if self.trim < Trim::Bare {
            let mut thinking = BetaThinkingConfigAdaptive::new();
            if self.trim == Trim::Full {
                thinking = thinking.display(BetaThinkingDisplayMode::Titles);
                p = p.add_beta(TITLES);
                // The small models have nothing to fall back to.
                if !self.model.contains("haiku") {
                    p = p.add_beta(FALLBACK).fallbacks(BetaFallbacksParam::Default);
                }
            }
            p = p.thinking(thinking).output_config(BetaOutputConfig::new().effort(BetaEffortLevel::Medium));
        }
        p
    }

    fn stream(&self, hear: Ear<'_>) -> Result<BetaMessage, Result<Failure, Error>> {
        let give_up = |f: Failure| Err(Ok(f));
        let call = self.client.beta().messages().create_stream(self.params()).accumulate();
        let mut stream = match wait(&self.rt, hear, async { call.await }) {
            Ok(Ok(s)) => s,
            Ok(Err(e)) => return Err(Err(e.into())),
            Err(f) => return give_up(f),
        };
        let mut title = String::new();
        loop {
            match wait(&self.rt, hear, stream.try_next()) {
                Err(f) => return give_up(f),
                Ok(Err(e)) => return give_up(failure(&e.into())),
                Ok(Ok(None)) => break,
                Ok(Ok(Some(event))) => {
                    let heard = match &event {
                        BetaMessageStreamEvent::ContentBlockStart(b) => match &b.content_block {
                            BetaContentBlockStartEventContentBlock::ToolUse(t) => Some(Heard::Writing(t.name.clone())),
                            _ => None,
                        },
                        BetaMessageStreamEvent::ContentBlockDelta(d) => match &d.delta {
                            BetaContentBlockDelta::Thinking(t) => {
                                title.push_str(&t.thinking);
                                title.rfind('\n').and_then(|end| {
                                    let done: String = title.drain(..=end).collect();
                                    done.lines().rev().map(str::trim).find(|l| !l.is_empty()).map(|l| Heard::Thought(l.to_owned()))
                                })
                            }
                            _ => None,
                        },
                        _ => None,
                    };
                    if heard.is_some_and(|h| !hear(h)) {
                        return give_up(Failure::Stopped);
                    }
                }
            }
        }
        match wait(&self.rt, hear, stream.final_message()) {
            Ok(Ok(m)) => Ok(m),
            Ok(Err(e)) => give_up(failure(&e.into())),
            Err(f) => give_up(f),
        }
    }
}

/// What may be sent back of an answer: after a change of model in the middle of it, the first
/// model's thoughts and calls are void.
fn settle(m: &mut BetaMessage) {
    let switch = m.content.iter().rposition(|b| matches!(b, BetaContentBlock::Fallback(_)));
    let mut at = 0;
    m.content.retain(|b| {
        let before = switch.is_some_and(|s| at < s);
        at += 1;
        match b {
            BetaContentBlock::Text(t) => !t.text.trim().is_empty(),
            BetaContentBlock::Thinking(_) | BetaContentBlock::RedactedThinking(_) | BetaContentBlock::ToolUse(_) => !before,
            _ => true,
        }
    });
}

impl Model for Claude {
    fn restart(&mut self, setup: &Setup) {
        self.setup = setup.clone();
        self.history.clear();
    }

    fn send(&mut self, items: Vec<Item>, hear: Ear<'_>) -> Result<Reply, Failure> {
        self.history.push(BetaMessageParam::user(content(items)));
        let mut m = loop {
            match self.stream(hear) {
                Ok(m) => break m,
                Err(Ok(f)) => return Err(f),
                // Some models and accounts lack the newer features: ask for less, once each.
                Err(Err(Error::Api(a))) if a.kind() == ApiErrorKind::BadRequest && self.trim < Trim::Bare => {
                    let f = failure(&Error::Api(a));
                    if !matches!(f, Failure::Other(_)) {
                        return Err(f);
                    }
                    self.trim = if self.trim == Trim::Full { Trim::NoBetas } else { Trim::Bare };
                }
                Err(Err(e)) => return Err(failure(&e)),
            }
        };
        let u = &m.usage;
        let count = |n: i64| u64::try_from(n).unwrap_or(0);
        let usage = Usage {
            input: count(u.input_tokens),
            kept: count(u.cache_creation_input_tokens.unwrap_or(0)),
            reread: count(u.cache_read_input_tokens.unwrap_or(0)),
            output: count(u.output_tokens),
        };
        settle(&mut m);
        let cut_short = match &m.stop_reason {
            Some(BetaStopReason::Refusal) => return Err(Failure::Declined),
            Some(BetaStopReason::MaxTokens | BetaStopReason::ModelContextWindowExceeded) => true,
            _ => false,
        };
        let calls = if m.stop_reason == Some(BetaStopReason::ToolUse) {
            m.tool_uses()
                .map(|t| Call { id: t.id.clone(), tool: t.name.clone(), input: serde_json::to_value(&t.input).unwrap_or_default() })
                .collect()
        } else {
            // A call that was cut off is not to be carried out, nor kept: it would want a result.
            m.content.retain(|b| !matches!(b, BetaContentBlock::ToolUse(_)));
            Vec::new()
        };
        let text = m.text().to_string();
        if !m.content.is_empty() {
            self.history.push(m.into());
        }
        Ok(Reply { text, calls, usage, cut_short })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picture::Jpeg;
    use anthropic::transport::mock::MockHttpClient;
    use anthropic::types::beta::messages::BetaMessage;
    use anthropic::types::shared::ErrorType;
    use serde_json::{Value as Json, json};

    fn claude(mock: &MockHttpClient) -> Claude {
        let mut c = Claude::with(mock.client(), runtime().expect("runtime"), "claude-opus-5-6");
        c.restart(&Setup { system: "You are NeoAgent.".into(), tools: crate::tools::all() });
        c
    }

    fn message(content: Json, stop: &str) -> BetaMessage {
        serde_json::from_value(json!({
            "id": "msg_1", "type": "message", "role": "assistant", "model": "claude-opus-5-6", "content": content,
            "stop_reason": stop, "stop_sequence": null, "stop_details": null, "container": null, "context_management": null,
            "usage": {"input_tokens": 100, "output_tokens": 50, "cache_read_input_tokens": 9000, "cache_creation_input_tokens": 700}
        }))
        .expect("a message")
    }

    fn call(id: &str) -> Json {
        json!({"type": "tool_use", "id": id, "name": "try_out", "input": {"items": ["m.vignette"]}})
    }

    fn ask() -> Vec<Item> {
        let photo = Jpeg { bytes: vec![0xff, 0xd8].into(), width: 1, height: 1 };
        vec![Item::Say(vec![Part::Picture(photo), Part::Text("Three directions".into())])]
    }

    #[test]
    fn a_conversation_only_ever_grows() {
        let mock = MockHttpClient::new();
        let thought = json!({"type": "thinking", "thinking": "Reading the light\n", "signature": "sig"});
        mock.push_message_stream(message(json!([thought, {"type": "text", "text": ""}, call("a")]), "tool_use"));
        mock.push_message_stream(message(json!([{"type": "text", "text": "Done."}]), "end_turn"));
        let mut c = claude(&mock);
        let mut heard = Vec::new();
        let mut hear = |h: Heard| {
            heard.push(h);
            true
        };
        let r = c.send(ask(), &mut hear).expect("first");
        assert_eq!(r.calls.len(), 1);
        assert_eq!(r.calls[0].input["items"][0], "m.vignette");
        assert_eq!(r.usage, Usage { input: 100, kept: 700, reread: 9000, output: 50 });
        let picture = Part::Picture(Jpeg { bytes: vec![1].into(), width: 1, height: 1 });
        let result = Item::Result {
            call: "a".into(),
            tool: "try_out".into(),
            parts: vec![Part::Text("1 m.vignette".into()), picture],
            failed: false,
        };
        assert_eq!(c.send(vec![result], &mut hear).expect("second").text, "Done.");
        assert!(
            heard.contains(&Heard::Thought("Reading the light".into())) && heard.contains(&Heard::Writing("try_out".into())),
            "{heard:?}"
        );

        let (one, two) = (mock.requests()[0].json(), mock.requests()[1].json());
        assert_eq!(one["messages"][0], two["messages"][0], "nothing said before may change");
        assert_eq!(one["system"], two["system"]);
        assert_eq!(one["tools"], two["tools"]);
        assert_eq!(one["fallbacks"], "default");
        assert_eq!(one["thinking"], json!({"type": "adaptive", "display": "titles"}));
        assert_eq!(one["messages"][0]["content"][0]["source"]["media_type"], "image/jpeg");
        let answer = two["messages"][1]["content"].as_array().expect("answer").clone();
        assert_eq!(answer[0]["signature"], "sig", "thoughts go back as they came");
        assert_eq!(answer.len(), 2, "but not empty text: {answer:?}");
        let result = &two["messages"][2]["content"][0];
        assert_eq!((result["type"].as_str(), result["tool_use_id"].as_str()), (Some("tool_result"), Some("a")));
        assert_eq!(result["content"][1]["type"], "image");
        assert!(mock.requests()[0].header("anthropic-beta").is_some_and(|h| h.contains(FALLBACK) && h.contains(TITLES)));
    }

    #[test]
    fn what_came_before_a_change_of_model_is_void() {
        let mock = MockHttpClient::new();
        let switch = json!({"type": "fallback", "from": {"model": "claude-opus-5-6"}, "to": {"model": "claude-opus-5-5"},
            "trigger": {"type": "refusal", "category": "cyber"}});
        let thought = json!({"type": "thinking", "thinking": "", "signature": "one"});
        mock.push_message_stream(message(json!([thought, call("a"), switch, call("b")]), "tool_use"));
        mock.push_message_stream(message(json!([{"type": "text", "text": "ok"}]), "end_turn"));
        let mut c = claude(&mock);
        let r = c.send(ask(), &mut |_| true).expect("answer");
        assert_eq!(r.calls.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["b"]);
        c.send(vec![Item::Result { call: "b".into(), tool: "try_out".into(), parts: vec![], failed: false }], &mut |_| true)
            .expect("second");
        let kept = mock.last_request().json()["messages"][1]["content"].clone();
        assert_eq!(kept.as_array().map(Vec::len), Some(2), "{kept}");
        assert_eq!((kept[0]["type"].as_str(), kept[1]["id"].as_str()), (Some("fallback"), Some("b")));
    }

    #[test]
    fn it_asks_for_less_when_the_service_knows_less() {
        let mock = MockHttpClient::new();
        mock.push_api_error(400, ErrorType::InvalidRequest, "fallbacks: not supported for this model");
        mock.push_api_error(400, ErrorType::InvalidRequest, "thinking: adaptive is not supported");
        mock.push_message_stream(message(json!([call("a")]), "tool_use"));
        let mut c = claude(&mock);
        assert_eq!(c.send(ask(), &mut |_| true).expect("answer").calls.len(), 1);
        let last = mock.last_request().json();
        assert!(last.get("thinking").is_none() && last.get("fallbacks").is_none() && last.get("output_config").is_none());
        // But not when more of the same cannot help.
        let mock = MockHttpClient::new();
        mock.push_api_error(400, ErrorType::InvalidRequest, "Your credit balance is too low to access the Anthropic API.");
        assert_eq!(claude(&mock).send(ask(), &mut |_| true), Err(Failure::NoCredit));
        let mock = MockHttpClient::new();
        mock.push_api_error(401, ErrorType::Authentication, "invalid x-api-key");
        assert_eq!(claude(&mock).send(ask(), &mut |_| true), Err(Failure::BadKey));
    }

    #[test]
    fn refusals_cut_offs_and_stops() {
        let mock = MockHttpClient::new();
        mock.push_message_stream(message(json!([]), "refusal"));
        assert_eq!(claude(&mock).send(ask(), &mut |_| true), Err(Failure::Declined));
        mock.push_message_stream(message(json!([{"type": "text", "text": "So"}, call("a")]), "max_tokens"));
        let r = claude(&mock).send(ask(), &mut |_| true).expect("cut");
        assert!(r.cut_short && r.calls.is_empty());
        mock.push_message_stream(message(json!([call("a")]), "tool_use"));
        assert_eq!(claude(&mock).send(ask(), &mut |_| false), Err(Failure::Stopped));
    }
}
