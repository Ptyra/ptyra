//! Socket Mode connection.

use crate::slack;
use crate::slack::UNREACHABLE;
use serde_json::{json, Value};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{client_tls, Message, WebSocket};

pub enum SockMsg {
    Hello,
    Envelope(Value),
    Down(String),
}

pub enum SockCmd {
    Ack(String),
    Stop,
}

pub fn start(
    team: String,
    gen: u64,
    current: Arc<AtomicU64>,
    app_token: String,
    live: Arc<AtomicBool>,
    inbox: Sender<(String, u64, SockMsg)>,
) -> Sender<SockCmd> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || run(team, gen, current, app_token, live, inbox, rx));
    tx
}

fn run(
    team: String,
    gen: u64,
    current: Arc<AtomicU64>,
    app_token: String,
    live: Arc<AtomicBool>,
    inbox: Sender<(String, u64, SockMsg)>,
    cmds: Receiver<SockCmd>,
) {
    let mut backoff = 1u64;
    while current.load(Ordering::SeqCst) == gen && live.load(Ordering::SeqCst) {
        match open(&app_token) {
            Ok(mut socket) => {
                let opened = Instant::now();
                let _ = set_timeout(socket.get_mut(), Duration::from_millis(200));
                let ended = session(&team, gen, &current, &live, &inbox, &cmds, &mut socket);
                if ended.is_err() {
                    let _ = inbox.send((team.clone(), gen, SockMsg::Down(UNREACHABLE.into())));
                }
                if opened.elapsed() >= Duration::from_secs(10) {
                    backoff = 1;
                }
            }
            Err(why) => {
                let _ = inbox.send((team.clone(), gen, SockMsg::Down(why)));
            }
        }
        if current.load(Ordering::SeqCst) != gen || !live.load(Ordering::SeqCst) {
            break;
        }
        thread::sleep(Duration::from_secs(backoff));
        backoff = (backoff * 2).min(60);
    }
}

/// Every step has a limit, so a network that went away while the computer slept cannot hold it.
fn open(app_token: &str) -> Result<WebSocket<MaybeTlsStream<TcpStream>>, String> {
    let url = slack::open_socket(app_token).map_err(slack::refused)?;
    join(&url)
}

fn join(url: &str) -> Result<WebSocket<MaybeTlsStream<TcpStream>>, String> {
    let limit = Duration::from_secs(15);
    let tcp = dial(url, limit).ok_or(UNREACHABLE)?;
    client_tls(url, tcp)
        .map(|(socket, _)| socket)
        .map_err(|_| UNREACHABLE.to_string())
}

fn dial(url: &str, limit: Duration) -> Option<TcpStream> {
    let uri: tungstenite::http::Uri = url.parse().ok()?;
    let port = uri.port_u16().unwrap_or(443);
    let tcp = (uri.host()?, port)
        .to_socket_addrs()
        .ok()?
        .find_map(|addr| TcpStream::connect_timeout(&addr, limit).ok())?;
    tcp.set_read_timeout(Some(limit)).ok()?;
    tcp.set_write_timeout(Some(limit)).ok()?;
    Some(tcp)
}

fn session(
    team: &str,
    gen: u64,
    current: &Arc<AtomicU64>,
    live: &Arc<AtomicBool>,
    inbox: &Sender<(String, u64, SockMsg)>,
    cmds: &Receiver<SockCmd>,
    socket: &mut WebSocket<MaybeTlsStream<TcpStream>>,
) -> Result<(), ()> {
    let mut last = Instant::now();
    loop {
        if current.load(Ordering::SeqCst) != gen || !live.load(Ordering::SeqCst) {
            let _ = socket.close(None);
            return Ok(());
        }
        while let Ok(cmd) = cmds.try_recv() {
            match cmd {
                SockCmd::Ack(id) => {
                    let body = json!({"envelope_id": id}).to_string();
                    socket.send(Message::Text(body.into())).map_err(|_| ())?;
                }
                SockCmd::Stop => {
                    let _ = socket.close(None);
                    return Ok(());
                }
            }
        }
        match socket.read() {
            Ok(Message::Text(text)) => {
                last = Instant::now();
                let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
                match value["type"].as_str() {
                    Some("hello") => {
                        let _ = inbox.send((team.to_string(), gen, SockMsg::Hello));
                    }
                    Some("disconnect") => return Err(()),
                    _ if value.get("envelope_id").is_some() => {
                        let _ = inbox.send((team.to_string(), gen, SockMsg::Envelope(value)));
                    }
                    _ => {}
                }
            }
            Ok(Message::Ping(data)) => {
                last = Instant::now();
                let _ = socket.send(Message::Pong(data));
            }
            Ok(Message::Pong(_)) | Ok(Message::Frame(_)) => {
                last = Instant::now();
            }
            Ok(Message::Close(_)) => return Err(()),
            Ok(_) => {}
            Err(tungstenite::Error::Io(err))
                if err.kind() == std::io::ErrorKind::WouldBlock
                    || err.kind() == std::io::ErrorKind::TimedOut =>
            {
                if last.elapsed() >= Duration::from_secs(60) {
                    return Err(());
                }
            }
            Err(_) => return Err(()),
        }
    }
}

fn set_timeout(stream: &mut MaybeTlsStream<TcpStream>, timeout: Duration) -> std::io::Result<()> {
    match stream {
        MaybeTlsStream::Plain(tcp) => tcp.set_read_timeout(Some(timeout)),
        MaybeTlsStream::Rustls(tls) => tls.get_mut().set_read_timeout(Some(timeout)),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn an_encrypted_connection_starts() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let first = thread::spawn(move || {
            let mut byte = [0u8; 1];
            server.accept().unwrap().0.read_exact(&mut byte).unwrap();
            byte[0]
        });
        assert!(join(&format!("wss://127.0.0.1:{port}/")).is_err());
        assert_eq!(first.join().unwrap(), 0x16, "not a TLS hello");
    }

    /// Needs the network: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn slacks_own_server_is_trusted() {
        let tcp = dial("wss://wss-primary.slack.com/", Duration::from_secs(15)).unwrap();
        let Err(error) = client_tls("wss://wss-primary.slack.com/", tcp) else {
            return;
        };
        // Without a ticket Slack refuses, but only over a finished TLS connection.
        assert!(error.to_string().contains("HTTP error"), "{error}");
    }
}
