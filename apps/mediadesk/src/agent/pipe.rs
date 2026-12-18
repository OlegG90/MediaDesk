//! The local pipe on which Pi's extension calls Media Desk's tools.

use serde::Deserialize;
use serde_json::{json, Value};
use std::future::Future;
use std::hash::{BuildHasher, RandomState};
use std::io;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use tokio::time::timeout;

const MOST_BYTES: u64 = 1024 * 1024;
const READ_TIMEOUT: Duration = Duration::from_secs(10);

/// One call of a tool by the model.
#[derive(Deserialize)]
pub(crate) struct Call {
    pub(crate) tool: String,
    #[serde(default)]
    pub(crate) args: Value,
}

/// A pipe open for calls. Windows lets only this user write to it, and no other computer.
pub(crate) struct Pipe {
    pub(crate) name: String,
    server: NamedPipeServer,
}

impl Pipe {
    pub(crate) fn open() -> io::Result<Self> {
        // Random keys of the standard library's hasher: the name can't be foreseen.
        let random = || RandomState::new().hash_one(std::process::id());
        let name = format!(r"\\.\pipe\mediadesk-{:016x}{:016x}", random(), random());
        let server = ServerOptions::new().first_pipe_instance(true).create(&name)?;
        Ok(Pipe { name, server })
    }

    /// Answers calls, several at once, until the task is aborted.
    pub(crate) async fn serve<F>(self, answer: impl Fn(Call) -> F + Send + Sync + 'static) -> io::Result<()>
    where
        F: Future<Output = Result<String, String>> + Send + 'static,
    {
        let answer = Arc::new(answer);
        let mut server = self.server;
        loop {
            server.connect().await?;
            let next = ServerOptions::new().create(&self.name)?;
            let connected = std::mem::replace(&mut server, next);
            let answer = answer.clone();
            tauri::async_runtime::spawn(async move {
                let _ = converse(connected, &*answer).await;
            });
        }
    }
}

/// Reads one call and writes its answer.
async fn converse<F>(pipe: NamedPipeServer, answer: &(impl Fn(Call) -> F + Send + Sync)) -> io::Result<()>
where
    F: Future<Output = Result<String, String>> + Send + 'static,
{
    let mut reader = BufReader::new(pipe.take(MOST_BYTES));
    let mut line = Vec::new();
    timeout(READ_TIMEOUT, reader.read_until(b'\n', &mut line)).await??;
    let mut pipe = reader.into_inner().into_inner();
    let answered = match serde_json::from_slice::<Call>(&line) {
        // Nothing more is sent: the read ends when the other end leaves, and
        // then no one waits for what the tool would do.
        Ok(call) => tokio::select! {
            answered = answer(call) => answered,
            _ = pipe.read_u8() => return Ok(()),
        },
        Err(e) => Err(format!("the call can't be read: {e}")),
    };
    let record = match answered {
        Ok(text) => json!({ "text": text }),
        Err(error) => json!({ "error": error }),
    };
    pipe.write_all(format!("{record}\n").as_bytes()).await?;
    // Closing first could lose what the other end hasn't read yet: it closes.
    let _ = timeout(READ_TIMEOUT, pipe.read_u8()).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use tokio::net::windows::named_pipe::ClientOptions;

    #[tokio::test]
    async fn answers_each_call_on_a_connection_of_its_own() {
        let pipe = Pipe::open().unwrap();
        let name = pipe.name.clone();
        let dropped = Arc::new(AtomicBool::new(false));
        let left = dropped.clone();
        let serving = tokio::spawn(pipe.serve(move |call| { let left = left.clone(); async move {
            match call.tool.as_str() {
                "echo" => Ok(call.args.to_string()),
                "wait" => {
                    let _left = OnDrop(left.clone());
                    std::future::pending().await
                }
                _ => Err("unknown".to_string()),
            }
        }}));
        for (sent, expected) in [
            (r#"{"tool":"echo","args":{"a":1}}"#, json!({ "text": r#"{"a":1}"# })),
            (r#"{"tool":"rm"}"#, json!({ "error": "unknown" })),
        ] {
            let mut client = ClientOptions::new().open(&name).unwrap();
            client.write_all(format!("{sent}\n").as_bytes()).await.unwrap();
            let mut answer = vec![0; 1000];
            let read = client.read(&mut answer).await.unwrap();
            assert_eq!(serde_json::from_slice::<Value>(&answer[..read]).unwrap(), expected);
            drop(client);
            tokio::task::yield_now().await;
        }
        // A call whose caller leaves is dropped.
        let mut client = ClientOptions::new().open(&name).unwrap();
        client.write_all(b"{\"tool\":\"wait\"}\n").await.unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!dropped.load(Ordering::SeqCst));
        drop(client);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(dropped.load(Ordering::SeqCst));
        serving.abort();
    }

    struct OnDrop(Arc<AtomicBool>);

    impl Drop for OnDrop {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }
}
