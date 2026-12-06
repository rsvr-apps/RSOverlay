//! WebSocket server for the notification API.
//!
//! Binds `127.0.0.1:<port>` (default 42069), accepts both plain-JSON POSTs
//! over WebSocket (XSOverlay-style — one notification per frame) and
//! JSON-as-text. Loopback-only, no auth required for local origins.
//!
//! The same port also takes XSOverlay's older UDP API: one JSON
//! notification per datagram, as the XSNotifications library sends it
//! (used by e.g. the XSOverlay VRChat log parser).
//!
//! Received notifications are pushed through a bounded channel so the UI
//! thread can drain them on its own cadence without blocking the socket.

use crate::Notification;
use anyhow::{Context, Result};
use futures_util::StreamExt;
use std::net::SocketAddr;
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tracing::{debug, info, warn};

#[derive(Clone, Debug)]
pub struct NotifyConfig {
    pub bind: SocketAddr,
}

impl Default for NotifyConfig {
    fn default() -> Self {
        Self {
            bind: "127.0.0.1:42069".parse().expect("hardcoded addr valid"),
        }
    }
}

/// Receiver side returned to the UI thread. Drain with `try_recv` from the
/// render loop — never blocks.
pub struct NotifyChannel {
    pub rx: mpsc::UnboundedReceiver<Notification>,
}

/// Spawn the notification server on the given tokio runtime handle.
///
/// Returns a receiver that yields notifications in arrival order. The task
/// exits when the runtime is dropped or the TcpListener fails to bind — the
/// error is logged and the receiver simply never produces.
pub fn spawn(rt: &tokio::runtime::Handle, cfg: NotifyConfig) -> NotifyChannel {
    let (tx, rx) = mpsc::unbounded_channel();
    #[cfg(target_os = "linux")]
    crate::desktop::start(tx.clone());
    rt.spawn(async move {
        if let Err(e) = run(cfg, tx).await {
            warn!("notification server exited: {e:#}");
        }
    });
    NotifyChannel { rx }
}

async fn run(cfg: NotifyConfig, tx: mpsc::UnboundedSender<Notification>) -> Result<()> {
    match UdpSocket::bind(cfg.bind).await {
        Ok(sock) => {
            info!("notification server listening on udp://{} (XSOverlay's older API)", cfg.bind);
            tokio::spawn(run_udp(sock, tx.clone()));
        }
        Err(e) => warn!("notification UDP port {} unavailable: {e}", cfg.bind),
    }
    let listener = TcpListener::bind(cfg.bind)
        .await
        .with_context(|| format!("binding notification server on {}", cfg.bind))?;
    info!("notification server listening on ws://{}/api/v1/send", cfg.bind);
    loop {
        let (stream, peer) = listener.accept().await?;
        let tx = tx.clone();
        tokio::spawn(async move {
            if let Err(e) = handle_connection(stream, peer, tx).await {
                debug!("peer {peer} disconnected: {e:#}");
            }
        });
    }
}

/// XSOverlay's older API: a whole notification per datagram.
async fn run_udp(sock: UdpSocket, tx: mpsc::UnboundedSender<Notification>) {
    // XSOverlay icons travel base64 inside the datagram, up to UDP's max.
    let mut buf = vec![0u8; 65536];
    loop {
        let (n, peer) = match sock.recv_from(&mut buf).await {
            Ok(r) => r,
            // Windows reports an earlier send's ICMP "port unreachable" here; keep going.
            Err(e) => {
                debug!("notification UDP: {e}");
                continue;
            }
        };
        match parse_datagram(&buf[..n]) {
            Ok(note) => {
                if tx.send(note).is_err() {
                    return;
                }
            }
            Err(e) => warn!("rejecting malformed UDP notification from {peer}: {e}"),
        }
    }
}

const UTF8_BOM: &[u8] = &[0xEF, 0xBB, 0xBF];

fn parse_datagram(bytes: &[u8]) -> serde_json::Result<Notification> {
    let bytes = bytes.strip_prefix(UTF8_BOM).unwrap_or(bytes);
    serde_json::from_slice(bytes)
}

async fn handle_connection(
    stream: TcpStream,
    peer: SocketAddr,
    tx: mpsc::UnboundedSender<Notification>,
) -> Result<()> {
    let ws = tokio_tungstenite::accept_async(stream)
        .await
        .context("websocket handshake")?;
    debug!("peer connected: {peer}");
    let (_sink, mut stream) = ws.split();
    while let Some(msg) = stream.next().await {
        let msg = msg?;
        match msg {
            Message::Text(json) => match serde_json::from_str::<Notification>(&json) {
                Ok(n) => {
                    if tx.send(n).is_err() {
                        break;
                    }
                }
                Err(e) => warn!("rejecting malformed notification from {peer}: {e}"),
            },
            Message::Binary(bytes) => match serde_json::from_slice::<Notification>(&bytes) {
                Ok(n) => {
                    if tx.send(n).is_err() {
                        break;
                    }
                }
                Err(e) => warn!("rejecting malformed binary notification from {peer}: {e}"),
            },
            Message::Ping(_) | Message::Pong(_) => {}
            Message::Close(_) => break,
            Message::Frame(_) => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_xsnotifications_datagram_is_read() {
        // As XSNotifications 0.1.x serialises it (camelCase, enum as a number).
        let d = br#"{"useBase64Icon":false,"height":175,"opacity":1,"timeout":5,"volume":0.5,"index":0,"audioPath":"default","content":"Someone joined","icon":"default","sourceApp":"XSOverlay VRChat Parser","title":"Player Joined","messageType":1}"#;
        let n = parse_datagram(d).unwrap();
        assert_eq!(n.title, "Player Joined");
        assert_eq!(n.content, "Someone joined");
        assert_eq!(n.timeout, 5.0);
        let mut bom = UTF8_BOM.to_vec();
        bom.extend_from_slice(d);
        assert!(parse_datagram(&bom).is_ok());
    }

    #[tokio::test]
    async fn a_udp_notification_arrives() {
        let rt = tokio::runtime::Handle::current();
        let port = std::net::UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let mut ch = spawn(&rt, NotifyConfig { bind: SocketAddr::from(([127, 0, 0, 1], port)) });
        let tx = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        for _ in 0..50 {
            tx.send_to(br#"{"title":"hi","content":"there"}"#, ("127.0.0.1", port)).await.unwrap();
            if let Ok(Some(n)) = tokio::time::timeout(std::time::Duration::from_millis(100), ch.rx.recv()).await {
                assert_eq!(n.title, "hi");
                return;
            }
        }
        panic!("no notification over UDP");
    }
}
