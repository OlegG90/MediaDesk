//! The search of the web, a module: what the agent falls back on when the databases
//! have no answer. Tavily is asked; it answers without an account too, only less often.

use crate::CmdResult;
use media_core::modules::{self, Module};
use media_core::settings::Settings;
use media_core::store::Store;
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;

const MODULE: (&str, &str) = ("web-search", "Web search");
const URL: &str = "https://api.tavily.com/search";
const TIMEOUT: Duration = Duration::from_secs(20);
const MOST_BYTES: u64 = 2 * 1024 * 1024;
const PAGES: usize = 5;
/// How much of a page's text the model gets, in characters.
const MOST_TEXT: usize = 1500;
/// A query is a few words, not a text.
const MOST_QUERY: usize = 300;
/// The service and the name the key is kept under in Windows Credential Manager.
const KEY: (&str, &str) = ("Media Desk web search", "Tavily");

/// What the model asks for.
#[derive(Debug, Deserialize)]
pub(crate) struct Ask {
    query: String,
}

/// The search as a module, for the settings.
pub(crate) fn module(off: &[String]) -> Module {
    let (id, label) = MODULE;
    let what = "The agent searches the web with Tavily when the databases have no answer. Titles and names of files may go there";
    Module { id: id.into(), label, what, on: modules::is_on(id, off), problem: None }
}

pub(crate) fn is_on(store: &Store<Settings>) -> bool {
    store.read(|s| modules::is_on(MODULE.0, &s.disabled_modules))
}

/// Answers the model's question, or says why not. Blocks while it waits for the network.
pub(crate) fn run(store: &Store<Settings>, ask: &Ask) -> CmdResult<Value> {
    let (id, label) = MODULE;
    store.read(|s| modules::check(id, label, &s.disabled_modules))?;
    search(URL, key().as_deref(), ask)
}

fn search(url: &str, key: Option<&str>, ask: &Ask) -> CmdResult<Value> {
    let query = ask.query.trim();
    if query.is_empty() || query.chars().count() > MOST_QUERY {
        return Err(format!("the query has to be a few words, at most {MOST_QUERY} characters"));
    }
    let config = ureq::Agent::config_builder().timeout_global(Some(TIMEOUT)).http_status_as_error(false);
    let agent: ureq::Agent = config.build().into();
    let request = agent.post(url);
    let request = match key {
        Some(key) => request.header("Authorization", format!("Bearer {key}")),
        None => request.header("X-Tavily-Access-Mode", "keyless"),
    };
    let body = json!({ "query": query, "max_results": PAGES, "search_depth": "basic" });
    let sent = request.header("Content-Type", "application/json").send(body.to_string());
    let mut response = sent.map_err(|e| match e {
        ureq::Error::Timeout(_) => "the web search did not answer in time",
        _ => "the web search can't be reached",
    })?;
    match response.status().as_u16() {
        200 => {}
        401 if key.is_some() => return Err("Tavily refused the key; the user can change it in System, under Agent".into()),
        401 | 403 | 429 | 432 | 433 if key.is_none() => {
            return Err("the web search takes no more questions without a key now; the user can try later, or get a free key at https://app.tavily.com and enter it in System, under Agent".into())
        }
        429 => return Err("the web search has too much to do now; try again later".into()),
        432 | 433 => return Err("the searches of the user's Tavily account are used up".into()),
        status => return Err(format!("the web search answered with the error {status}")),
    }
    let body = response.body_mut().with_config().limit(MOST_BYTES).read_to_vec();
    let found = body.ok().and_then(|body| serde_json::from_slice::<Value>(&body).ok());
    let results = found.as_ref().and_then(|found| found["results"].as_array());
    let results = results.ok_or("the web search sent something that can't be read")?;
    Ok(json!({ "pages": results.iter().filter_map(page).take(PAGES).collect::<Vec<_>>() }))
}

/// A page that was found, for the model. One without a proper address can't be named as the source.
fn page(found: &Value) -> Option<Value> {
    let url = found["url"].as_str().filter(|url| url.starts_with("https://") || url.starts_with("http://"))?;
    let text: String = found["content"].as_str()?.chars().take(MOST_TEXT).collect();
    Some(json!({ "title": found["title"], "url": url, "text": text }))
}

fn entry() -> CmdResult<keyring::Entry> {
    keyring::Entry::new(KEY.0, KEY.1).map_err(|e| e.to_string())
}

fn key() -> Option<String> {
    entry().ok()?.get_password().ok()
}

/// Whether there is a key; the window doesn't get the key itself.
#[tauri::command(async)]
pub(crate) fn has_web_search_key() -> bool {
    key().is_some()
}

/// Keeps the key in Windows Credential Manager, or removes it when it is empty.
#[tauri::command(async)]
pub(crate) fn set_web_search_key(key: String) -> CmdResult<()> {
    let result = match key.trim() {
        "" => entry()?.delete_credential(),
        key => entry()?.set_password(key),
    };
    match result {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("the key can't be kept: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};

    /// Asks a server that answers with this; returns what it was sent too.
    fn asked(key: Option<&str>, status: &str, answer: &Value) -> (CmdResult<Value>, String) {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/search", server.local_addr().unwrap());
        let head = format!("HTTP/1.1 {status}\r\nConnection: close\r\n");
        let answer = answer.to_string();
        let serve = std::thread::spawn(move || {
            let (mut socket, _) = server.accept().unwrap();
            let mut reader = BufReader::new(socket.try_clone().unwrap());
            let (mut sent, mut length) = (String::new(), 0);
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let line = line.trim_end();
                if line.is_empty() {
                    break;
                }
                if let Some((name, value)) = line.split_once(": ") {
                    if name.eq_ignore_ascii_case("content-length") {
                        length = value.parse().unwrap();
                    }
                    sent.push_str(&format!("{}: {value}\n", name.to_lowercase()));
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            sent.push_str(&String::from_utf8(body).unwrap());
            write!(socket, "{head}Content-Length: {}\r\n\r\n{answer}", answer.len()).unwrap();
            sent
        });
        let found = search(&url, key, &Ask { query: " Dusk 2019 film plot ".into() });
        (found, serve.join().unwrap())
    }

    #[test]
    fn finds_pages_with_their_addresses_without_a_key() {
        let answer = json!({ "results": [
            { "title": "Dusk", "url": "https://example.org/dusk", "content": "ї".repeat(MOST_TEXT + 1), "score": 0.9 },
            { "title": "Bad", "url": "javascript:alert(1)", "content": "x" },
        ] });
        let (found, sent) = asked(None, "200 OK", &answer);
        let found = found.unwrap();
        assert_eq!(found["pages"].as_array().unwrap().len(), 1);
        assert_eq!(found["pages"][0]["url"], "https://example.org/dusk");
        assert_eq!(found["pages"][0]["text"].as_str().unwrap().chars().count(), MOST_TEXT);
        assert!(sent.contains("x-tavily-access-mode: keyless\n") && !sent.contains("authorization"), "{sent}");
        assert!(sent.contains(r#""query":"Dusk 2019 film plot""#), "{sent}");
    }

    #[test]
    fn a_key_is_sent_when_there_is_one() {
        let (found, sent) = asked(Some("tvly-1"), "200 OK", &json!({ "results": [] }));
        assert_eq!(found.unwrap(), json!({ "pages": [] }));
        assert!(sent.contains("authorization: Bearer tvly-1\n") && !sent.contains("keyless"), "{sent}");
    }

    #[test]
    fn says_what_to_do_about_a_refusal() {
        let says = |key, status| asked(key, status, &json!({ "detail": { "error": "no" } })).0.unwrap_err();
        assert!(says(None, "429 Too Many Requests").contains("free key"));
        assert!(says(Some("k"), "401 Unauthorized").contains("refused the key"));
        assert!(says(Some("k"), "432 Limit").contains("used up"));
        assert!(asked(None, "200 OK", &json!({})).0.is_err());
    }

    #[test]
    fn a_query_is_a_few_words() {
        for query in [" ".to_string(), "a".repeat(MOST_QUERY + 1)] {
            assert!(search("http://127.0.0.1:1", None, &Ask { query }).unwrap_err().contains("a few words"));
        }
    }

    #[test]
    fn it_is_off_when_the_user_says_so() {
        assert!(module(&[]).on);
        assert!(!module(&["web-search".into()]).on);
    }
}
