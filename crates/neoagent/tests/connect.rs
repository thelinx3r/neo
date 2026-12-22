//! The connections over HTTP, against a small server on this computer that answers from a script.
#![expect(clippy::expect_used, reason = "a test that cannot go on should say why; clippy only knows this inside #[test] functions")]
#![cfg(feature = "connect")]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use neoagent::connect::{Connection, Provider};
use neoagent::cost::Usage;
use neoagent::model::{Failure, Item, Part, Setup};
use neoagent::picture::Jpeg;
use neoagent::tools;
use serde_json::{Value as Json, json};

type Seen = Arc<Mutex<Vec<(String, String, Json)>>>;

/// Answers one request after another; what it was asked ends in the list: the first line, the
/// headers, and the body.
fn server(answers: Vec<(u16, Json)>) -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let url = format!("http://{}", listener.local_addr().expect("address"));
    let seen: Seen = Arc::default();
    let log = Arc::clone(&seen);
    std::thread::spawn(move || {
        for (status, answer) in answers {
            let Ok((mut s, _)) = listener.accept() else { return };
            let mut r = BufReader::new(s.try_clone().expect("clone"));
            let mut first = String::new();
            r.read_line(&mut first).expect("line");
            let (mut headers, mut length) = (String::new(), 0);
            loop {
                let mut line = String::new();
                r.read_line(&mut line).expect("header");
                if line.trim().is_empty() {
                    break;
                }
                let line = line.to_ascii_lowercase();
                if let Some(n) = line.strip_prefix("content-length:") {
                    length = n.trim().parse().expect("length");
                }
                headers.push_str(&line);
            }
            let mut body = vec![0; length];
            r.read_exact(&mut body).expect("body");
            log.lock().expect("log").push((first.trim().to_owned(), headers, serde_json::from_slice(&body).unwrap_or(Json::Null)));
            let answer = answer.to_string();
            write!(
                s,
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                answer.len()
            )
            .expect("answer");
        }
    });
    (url, seen)
}

fn connection(provider: Provider, url: &str) -> Connection {
    Connection { provider, key: "test-key-1234".into(), model: "a-model".into(), url: Some(url.to_owned()) }
}

fn setup() -> Setup {
    Setup { system: "You are NeoAgent.".into(), tools: tools::all() }
}

fn picture() -> Part {
    Part::Picture(Jpeg { bytes: vec![0xff, 0xd8, 0xff].into(), width: 1, height: 1 })
}

fn ask() -> Vec<Item> {
    vec![Item::Say(vec![picture(), Part::Text("Three directions".into())])]
}

fn result(call: &str) -> Vec<Item> {
    vec![Item::Result {
        call: call.into(),
        tool: "try_out".into(),
        parts: vec![Part::Text("1 m.vignette".into()), picture()],
        failed: false,
    }]
}

#[test]
fn gemini_hears_everything_back_as_it_said_it() {
    let said = json!([
        {"text": "Looking at the light", "thought": true},
        {"functionCall": {"id": "f1", "name": "try_out", "args": {"items": ["m.vignette"]}}, "thoughtSignature": "sig"}
    ]);
    let answer = |parts: &Json| {
        json!({"candidates": [{"content": {"role": "model", "parts": parts}, "finishReason": "STOP"}],
            "usageMetadata": {"promptTokenCount": 1000, "cachedContentTokenCount": 400, "candidatesTokenCount": 30, "thoughtsTokenCount": 70}})
    };
    let (url, seen) = server(vec![(200, answer(&said)), (200, answer(&json!([{"text": "Done."}])))]);
    let mut m = connection(Provider::Gemini, &url).open().expect("open");
    m.restart(&setup());
    let r = m.send(ask(), &mut |_| true).expect("first");
    assert_eq!((r.calls.len(), r.calls[0].id.as_str(), r.text.as_str()), (1, "f1", ""));
    assert_eq!(r.usage, Usage { input: 600, kept: 0, reread: 400, output: 100 });
    assert_eq!(m.send(result("f1"), &mut |_| true).expect("second").text, "Done.");
    let seen = seen.lock().expect("seen");
    assert!(seen[0].0.starts_with("POST /models/a-model:generateContent"), "{}", seen[0].0);
    assert!(seen[0].1.contains("x-goog-api-key: test-key-1234") && !seen[0].0.contains("test-key"));
    let second = &seen[1].2;
    assert_eq!(second["contents"][0], seen[0].2["contents"][0]);
    assert_eq!(second["contents"][1]["parts"], said, "with the signature");
    let r = &second["contents"][2]["parts"][0]["functionResponse"];
    assert_eq!((r["id"].as_str(), r["response"]["output"].as_str()), (Some("f1"), Some("1 m.vignette")));
    assert_eq!(r["parts"][0]["inlineData"]["mimeType"], "image/jpeg");
    assert_eq!(second["store"], false);
    assert_eq!(second["tools"][0]["functionDeclarations"][0]["parametersJsonSchema"]["type"], "object");
}

#[test]
fn gemini_makes_do_with_an_older_model() {
    let odd = json!({"error": {"code": 400, "message": "Unsupported field: functionResponse.parts", "status": "INVALID_ARGUMENT"}});
    let answer =
        json!({"candidates": [{"content": {"parts": [{"functionCall": {"name": "try_out", "args": {}}}]}, "finishReason": "STOP"}]});
    let (url, seen) = server(vec![(200, answer.clone()), (400, odd), (200, answer)]);
    let mut m = connection(Provider::Gemini, &url).open().expect("open");
    m.restart(&setup());
    let id = m.send(ask(), &mut |_| true).expect("first").calls[0].id.clone();
    m.send(result(&id), &mut |_| true).expect("second");
    let seen = seen.lock().expect("seen");
    let last = seen[2].2["contents"][2]["parts"].as_array().expect("parts").clone();
    assert_eq!(last.len(), 2, "the picture beside the result: {last:?}");
    assert!(last[0]["functionResponse"].get("parts").is_none() && last[0]["functionResponse"].get("id").is_none());
    assert!(last[1].get("inlineData").is_some());
}

#[test]
fn a_wrong_key_and_a_declined_request_are_told_apart() {
    let bad = json!({"error": {"code": 400, "message": "API key not valid. Please pass a valid API key.", "details": [{"reason": "API_KEY_INVALID"}]}});
    let blocked = json!({"promptFeedback": {"blockReason": "SAFETY"}});
    let (url, _) = server(vec![(400, bad.clone()), (400, bad), (200, blocked)]);
    let c = connection(Provider::Gemini, &url);
    assert_eq!(c.offers(&mut |_| true), Err(Failure::BadKey));
    let mut m = c.open().expect("open");
    assert_eq!(m.send(ask(), &mut |_| true), Err(Failure::BadKey));
    assert_eq!(m.send(ask(), &mut |_| true), Err(Failure::Declined));
    let nobody = connection(Provider::Other, "http://127.0.0.1:1/v1");
    assert_eq!(nobody.offers(&mut |_| true), Err(Failure::Offline));
}

#[test]
fn the_models_a_key_can_use_come_recommended_first() {
    let model = |id: &str, name: &str| json!({"name": format!("models/{id}"), "displayName": name, "supportedGenerationMethods": ["generateContent"]});
    let list = json!({"models": [model("gemini-3.8-flash", "Gemini 3.8 Flash"), model("gemini-4-image", "Gemini 4 Image"),
        {"name": "models/embed", "supportedGenerationMethods": ["embedContent"]}, model("gemini-9", "Gemini 9"), model("gemini-4-hydrogen", "Gemini 4 Hydrogen")]});
    let (url, _) = server(vec![(200, list), (200, json!({"data": [{"id": "big-model"}]}))]);
    let offers = connection(Provider::Gemini, &url).offers(&mut |_| true).expect("offers");
    assert_eq!(offers.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(), ["gemini-4-hydrogen", "gemini-3.8-flash", "gemini-9"]);
    assert_eq!(offers[0].rank, Some(0));
    assert!(offers[0].price.is_some() && offers[2].price.is_none());
    let offers = connection(Provider::Other, &url).offers(&mut |_| true).expect("offers");
    assert_eq!(offers[0].name, "big-model");
}

#[test]
fn other_services_get_pictures_after_the_results() {
    let call = json!({"role": "assistant", "content": null, "reasoning_content": "kept", "tool_calls": [
        {"id": "c1", "type": "function", "function": {"name": "try_out", "arguments": "{\"items\": [\"m.vignette\"]}"}}]});
    let usage = json!({"prompt_tokens": 10, "completion_tokens": 5, "prompt_tokens_details": {"cached_tokens": 4}});
    let answer = |m: &Json, why: &str| json!({"choices": [{"message": m, "finish_reason": why}], "usage": usage});
    let (url, seen) = server(vec![
        (200, answer(&call, "tool_calls")),
        (200, answer(&json!({"role": "assistant", "content": "Done."}), "stop")),
        (200, answer(&json!({"role": "assistant", "content": ""}), "content_filter")),
    ]);
    let mut m = connection(Provider::Other, &format!("{url}/v1/")).open().expect("open");
    m.restart(&setup());
    let r = m.send(ask(), &mut |_| true).expect("first");
    assert_eq!(r.calls[0].input["items"][0], "m.vignette");
    assert_eq!(r.usage, Usage { input: 6, kept: 0, reread: 4, output: 5 });
    assert_eq!(m.send(result("c1"), &mut |_| true).expect("second").text, "Done.");
    assert_eq!(m.send(ask(), &mut |_| true), Err(Failure::Declined));
    let seen = seen.lock().expect("seen");
    assert!(seen[0].0.starts_with("POST /v1/chat/completions") && seen[0].1.contains("authorization: bearer test-key-1234"));
    let messages = seen[1].2["messages"].as_array().expect("messages").clone();
    assert_eq!(
        messages.iter().map(|m| m["role"].as_str().unwrap_or_default()).collect::<Vec<_>>(),
        ["system", "user", "assistant", "tool", "user"]
    );
    assert_eq!(messages[2], call);
    assert!(messages[4]["content"][1]["image_url"]["url"].as_str().is_some_and(|u| u.starts_with("data:image/jpeg;base64,")));
}
