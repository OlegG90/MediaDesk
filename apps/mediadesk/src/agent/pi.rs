//! Pi Coding Agent as a child process in RPC mode: JSON lines both ways.

use crate::child::{Family, CREATE_NO_WINDOW};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command};
use tokio::sync::oneshot;
use tokio::time::timeout;

/// The environment variable that names the pipe to the extension.
pub(crate) const PIPE: &str = "MEDIADESK_PIPE";
const ANSWER_TIMEOUT: Duration = Duration::from_secs(60);
/// How long Pi may take to end by itself.
const END_TIMEOUT: Duration = Duration::from_secs(3);
const MOST_STDERR: u64 = 64 * 1024;

/// What Pi tells on its own.
pub(crate) enum Told {
    Event(Value),
    /// Pi ended without being asked to, with the last it said about it.
    Ended(String),
}

pub(crate) struct Pi {
    /// `None` once Pi was asked to end.
    stdin: tokio::sync::Mutex<Option<ChildStdin>>,
    /// The commands not answered yet, by id.
    waiting: Mutex<HashMap<String, oneshot::Sender<Value>>>,
    next: AtomicU64,
    stopping: AtomicBool,
    family: Family,
}

impl Pi {
    /// Starts Pi with Media Desk's tools only. `told` hears it until it ends.
    pub(crate) fn start(
        pi: &Path,
        extension: &Path,
        prompt: &Path,
        pipe: &str,
        told: impl Fn(Told) + Send + Sync + 'static,
    ) -> Result<Arc<Self>, String> {
        let mut command = Command::new(pi);
        command
            .args(["--mode", "rpc", "--no-session", "--no-approve", "--no-extensions", "-e"])
            .arg(extension)
            .args(["--tools", "mediadesk_*", "--no-mcp", "--no-skills", "--no-prompt-templates", "--no-context-files"])
            .args(["--no-themes", "--system-prompt"])
            .arg(prompt)
            // Pi tells the model its folder: one with the user's name would give that away.
            .current_dir("C:\\")
            .env(PIPE, pipe)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW);
        let mut child = command.spawn().map_err(|e| format!("Pi can't be started: {e}"))?;
        let family = Family::of(child.raw_handle()).map_err(|e| format!("Pi can't be started: {e}"))?;
        let (stdout, stderr) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
        let started = Arc::new(Pi {
            stdin: tokio::sync::Mutex::new(child.stdin.take()),
            waiting: Mutex::default(),
            next: AtomicU64::new(1),
            stopping: AtomicBool::new(false),
            family,
        });
        tauri::async_runtime::spawn(started.clone().listen(child, stdout, stderr, told));
        Ok(started)
    }

    /// Reads what Pi writes until it ends.
    async fn listen(self: Arc<Self>, mut child: Child, stdout: ChildStdout, stderr: ChildStderr, told: impl Fn(Told)) {
        let last_words = tauri::async_runtime::spawn(last_words(stderr));
        let mut lines = BufReader::new(stdout);
        let mut line = Vec::new();
        // Split at `\n` alone: JSON strings may hold Unicode's line separators.
        while matches!(lines.read_until(b'\n', &mut line).await, Ok(read) if read > 0) {
            if let Ok(record) = serde_json::from_slice::<Value>(&line) {
                if record["type"] == "response" {
                    let waiting = record["id"].as_str().and_then(|id| self.waiting.lock().unwrap().remove(id));
                    if let Some(waiting) = waiting {
                        let _ = waiting.send(record);
                    }
                } else {
                    told(Told::Event(record));
                }
            }
            line.clear();
        }
        // Those who wait hear that no answer comes.
        self.waiting.lock().unwrap().clear();
        self.stdin.lock().await.take();
        let _ = timeout(END_TIMEOUT, child.wait()).await;
        self.family.end();
        if !self.stopping.load(Ordering::SeqCst) {
            told(Told::Ended(last_words.await.unwrap_or_default()));
        }
    }

    /// Sends a command and waits for Pi's answer to it; returns the answer's data.
    pub(crate) async fn ask(&self, command: &str, mut arguments: Value) -> Result<Value, String> {
        let id = self.next.fetch_add(1, Ordering::SeqCst).to_string();
        arguments["id"] = json!(id);
        arguments["type"] = json!(command);
        let (send, answer) = oneshot::channel();
        self.waiting.lock().unwrap().insert(id.clone(), send);
        let sent = timeout(ANSWER_TIMEOUT, self.send(&arguments)).await.unwrap_or(Err("Pi does not answer".into()));
        let answer = match sent {
            Ok(()) => timeout(ANSWER_TIMEOUT, answer).await.map_err(|_| "Pi does not answer".to_string()),
            Err(e) => Err(e),
        };
        self.waiting.lock().unwrap().remove(&id);
        let mut answer = answer?.map_err(|_| "Pi has ended".to_string())?;
        if answer["success"] == true {
            return Ok(answer["data"].take());
        }
        Err(answer["error"].as_str().unwrap_or("Pi refused").to_string())
    }

    async fn send(&self, record: &Value) -> Result<(), String> {
        let mut stdin = self.stdin.lock().await;
        let stdin = stdin.as_mut().ok_or("Pi has ended")?;
        stdin.write_all(format!("{record}\n").as_bytes()).await.map_err(|_| "Pi has ended".to_string())
    }

    /// Asks Pi to end, and ends it and what it started if it doesn't.
    pub(crate) async fn stop(self: Arc<Self>) {
        self.stopping.store(true, Ordering::SeqCst);
        // A full pipe may hold a writer, and the lock with it.
        if let Ok(mut stdin) = timeout(END_TIMEOUT, self.stdin.lock()).await {
            stdin.take();
            drop(stdin);
            tokio::time::sleep(END_TIMEOUT).await;
        }
        self.family.end();
    }
}

/// The end of what Pi wrote on stderr.
async fn last_words(stderr: ChildStderr) -> String {
    let mut text = Vec::new();
    let mut stderr = stderr.take(MOST_STDERR);
    let _ = stderr.read_to_end(&mut text).await;
    // A full pipe would stop Pi.
    let _ = tokio::io::copy(&mut stderr.into_inner(), &mut tokio::io::sink()).await;
    let text = String::from_utf8_lossy(&text);
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
    lines[lines.len().saturating_sub(5)..].join("\n")
}
