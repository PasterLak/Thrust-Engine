use crate::endpoint::{Endpoint, new_token};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;
use thrust_core::{Error, Result};

const LONGEST_LINE: u64 = 1 << 20;
const LONGEST_GREETING: u64 = 256;
const GREETING_TIME: Duration = Duration::from_secs(2);
const WRITE_TIME: Duration = Duration::from_secs(5);
const WAITING: usize = 16;

pub(crate) enum Message {
    Request(Value),
    Closed,
}

#[derive(Default)]
struct Shared {
    stream: Mutex<Option<TcpStream>>,
    stop: AtomicBool,
}

impl Shared {
    fn with_stream(&self, act: impl FnOnce(&mut Option<TcpStream>)) {
        act(&mut self.stream.lock().unwrap_or_else(PoisonError::into_inner));
    }
}

pub(crate) struct Link {
    pub endpoint: PathBuf,
    port: u16,
    messages: Receiver<Message>,
    shared: Arc<Shared>,
}

fn read_line(reader: &mut BufReader<TcpStream>, limit: u64) -> Option<String> {
    let mut line = String::new();
    let read = reader.by_ref().take(limit).read_line(&mut line).ok()?;
    (read > 0 && line.ends_with('\n')).then_some(line)
}

fn same_text(a: &str, b: &str) -> bool {
    let differences = a.bytes().zip(b.bytes()).fold(0, |sum, (a, b)| sum | (a ^ b));
    a.len() == b.len() && differences == 0
}

fn send(stream: &mut TcpStream, value: &Value) -> std::io::Result<()> {
    let mut line = value.to_string();
    line.push('\n');
    stream.write_all(line.as_bytes())
}

fn greet(stream: &TcpStream, token: &str) -> Option<BufReader<TcpStream>> {
    stream.set_read_timeout(Some(GREETING_TIME)).ok()?;
    stream.set_write_timeout(Some(WRITE_TIME)).ok()?;
    stream.set_nodelay(true).ok()?;
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let line = read_line(&mut reader, LONGEST_GREETING)?;
    if !same_text(line.trim_end(), token) {
        return None;
    }
    stream.set_read_timeout(None).ok()?;
    Some(reader)
}

fn attend(mut stream: TcpStream, token: &str, shared: &Shared, messages: &SyncSender<Message>) -> Option<()> {
    let mut reader = greet(&stream, token)?;
    let answers = stream.try_clone().ok()?;
    shared.with_stream(|slot| *slot = Some(answers));
    send(&mut stream, &json!({ "ok": "ready" })).ok()?;
    while let Some(line) = read_line(&mut reader, LONGEST_LINE) {
        match serde_json::from_str(&line) {
            Ok(request) => messages.send(Message::Request(request)).ok()?,
            Err(error) => {
                let error = json!({ "code": "agent.not_json", "message": error.to_string() });
                let mut outcome = Ok(());
                shared.with_stream(|_| outcome = send(&mut stream, &json!({ "error": error })));
                outcome.ok()?;
            }
        }
    }
    Some(())
}

impl Link {
    pub fn open(project: &str, endpoint: PathBuf) -> Result<Self> {
        let listener =
            TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(Error::wrap("agent.link", "socket"))?;
        let port = listener
            .local_addr()
            .map_err(Error::wrap("agent.link", "socket"))?
            .port();
        let token = new_token();
        let (sender, messages) = sync_channel(WAITING);
        let shared = Arc::new(Shared::default());
        let (secret, state) = (token.clone(), shared.clone());
        thread::Builder::new()
            .name("thrust-agent".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    if state.stop.load(Ordering::Acquire) {
                        return;
                    }
                    attend(stream, &secret, &state, &sender);
                    let mut was_open = false;
                    state.with_stream(|slot| was_open = slot.take().is_some());
                    if was_open && sender.send(Message::Closed).is_err() {
                        return;
                    }
                }
            })
            .map_err(Error::wrap("agent.link", "thread"))?;
        let link = Self {
            endpoint,
            port,
            messages,
            shared,
        };
        Endpoint {
            project: project.into(),
            port,
            token,
            process: std::process::id(),
        }
        .write(&link.endpoint)?;
        Ok(link)
    }

    pub fn poll(&self) -> Option<Message> {
        self.messages.try_recv().ok()
    }

    pub fn wait(&self) -> Option<Message> {
        self.messages.recv().ok()
    }

    pub fn answer(&self, value: &Value) {
        self.shared.with_stream(|slot| {
            if let Some(stream) = slot
                && send(stream, value).is_err()
            {
                let _ = stream.shutdown(Shutdown::Both);
            }
        });
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.endpoint);
        self.shared.stop.store(true, Ordering::Release);
        self.shared.with_stream(|slot| {
            if let Some(stream) = slot {
                let _ = stream.shutdown(Shutdown::Both);
            }
        });
        let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port));
    }
}
