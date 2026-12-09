//! WebSocket server for the notification API.
//!
//! Binds `127.0.0.1:<port>` (default 42069), accepts both plain-JSON POSTs
//! over WebSocket (XSOverlay-style — one notification per frame) and
//! JSON-as-text. No auth for this PC's own apps. With a network token
//! (Settings › Notifications › "Accept from other devices") it binds every
//! interface instead, other devices must send the token, and the server is
//! advertised over mDNS (see [`crate::mdns`]).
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
    /// Accept other devices on the network, which must send this token
    /// (`?token=` in the URL or `Authorization: Bearer`). `None`: this PC
    /// only.
    pub network_token: Option<String>,
}

impl Default for NotifyConfig {
    fn default() -> Self {
        Self {
            bind: "127.0.0.1:42069".parse().expect("hardcoded addr valid"),
            network_token: None,
        }
    }
}

impl NotifyConfig {
    /// Where the WebSocket listens: every interface with a network token,
    /// else the configured (loopback) address.
    fn tcp_bind(&self) -> SocketAddr {
        match self.network_token {
            Some(_) => SocketAddr::from(([0, 0, 0, 0], self.bind.port())),
            None => self.bind,
        }
    }

    /// The UDP API has no way to carry a token: it stays on this PC.
    fn udp_bind(&self) -> SocketAddr {
        match self.network_token {
            Some(_) => SocketAddr::from(([127, 0, 0, 1], self.bind.port())),
            None => self.bind,
        }
    }
}

/// May `peer` send notifications? This PC always; another device only
/// with the network token, in the query (`token=`) or as a bearer token.
pub fn authorized(peer: std::net::IpAddr, network_token: Option<&str>, query: Option<&str>, authorization: Option<&str>) -> bool {
    if peer.is_loopback() {
        return true;
    }
    let Some(want) = network_token.filter(|t| !t.is_empty()) else { return false };
    let from_query = query.into_iter().flat_map(|q| q.split('&')).filter_map(|kv| kv.strip_prefix("token="));
    let from_header = authorization.and_then(|h| h.strip_prefix("Bearer ")).map(str::trim);
    from_query.chain(from_header).any(|t| same(t.as_bytes(), want.as_bytes()))
}

/// Comparison that takes the same time wherever the first difference is.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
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
    match UdpSocket::bind(cfg.udp_bind()).await {
        Ok(sock) => {
            info!("notification server listening on udp://{} (XSOverlay's older API)", cfg.udp_bind());
            tokio::spawn(run_udp(sock, tx.clone()));
        }
        Err(e) => warn!("notification UDP port {} unavailable: {e}", cfg.udp_bind()),
    }
    let listener = TcpListener::bind(cfg.tcp_bind())
        .await
        .with_context(|| format!("binding notification server on {}", cfg.tcp_bind()))?;
    info!("notification server listening on ws://{}/api/v1/send", cfg.tcp_bind());
    // Kept for as long as the server runs: dropping it withdraws the advert.
    let _advert = match cfg.network_token {
        Some(_) => match crate::mdns::advertise(cfg.bind.port()) {
            Ok(a) => Some(a),
            Err(e) => {
                warn!("mDNS: not advertised: {e:#}");
                None
            }
        },
        None => None,
    };
    let token: Option<std::sync::Arc<str>> = cfg.network_token.as_deref().map(Into::into);
    loop {
        let (stream, peer) = listener.accept().await?;
        let tx = tx.clone();
        let token = token.clone();
        tokio::spawn(async move {
            if let Err(e) = handle_connection(stream, peer, tx, token).await {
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
    token: Option<std::sync::Arc<str>>,
) -> Result<()> {
    use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
    // The handshake API fixes this signature (tungstenite's Callback).
    #[allow(clippy::result_large_err)]
    let check = |req: &Request, resp: Response| -> std::result::Result<Response, ErrorResponse> {
        let auth = req.headers().get("authorization").and_then(|v| v.to_str().ok());
        if authorized(peer.ip(), token.as_deref(), req.uri().query(), auth) {
            Ok(resp)
        } else {
            warn!("notification from {peer} refused: missing or wrong token");
            let mut e = ErrorResponse::new(Some("missing or wrong token".into()));
            *e.status_mut() = tokio_tungstenite::tungstenite::http::StatusCode::UNAUTHORIZED;
            Err(e)
        }
    };
    let ws = tokio_tungstenite::accept_hdr_async(stream, check)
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
        let mut ch = spawn(&rt, NotifyConfig { bind: SocketAddr::from(([127, 0, 0, 1], port)), network_token: None });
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

    #[test]
    fn this_pc_is_always_let_in_other_devices_need_the_token() {
        use std::net::IpAddr;
        let lan: IpAddr = "192.168.1.20".parse().unwrap();
        let me: IpAddr = "127.0.0.1".parse().unwrap();
        assert!(authorized(me, None, None, None));
        assert!(authorized("::1".parse().unwrap(), Some("abc"), None, None));
        // Network access off: other devices never get in.
        assert!(!authorized(lan, None, Some("token=abc"), None));
        assert!(!authorized(lan, Some(""), Some("token="), None));
        // On: the token in the query or as a bearer token.
        assert!(authorized(lan, Some("abc"), Some("x=1&token=abc"), None));
        assert!(authorized(lan, Some("abc"), None, Some("Bearer abc")));
        assert!(!authorized(lan, Some("abc"), Some("token=abd"), None));
        assert!(!authorized(lan, Some("abc"), Some("token=abcd"), Some("Bearer ab")));
        assert!(!authorized(lan, Some("abc"), None, None));
    }

    #[test]
    fn with_a_token_tcp_opens_to_the_network_and_udp_stays_local() {
        let local = NotifyConfig::default();
        assert_eq!((local.tcp_bind().to_string(), local.udp_bind().to_string()), ("127.0.0.1:42069".into(), "127.0.0.1:42069".into()));
        let lan = NotifyConfig { network_token: Some("t".into()), ..Default::default() };
        assert_eq!((lan.tcp_bind().to_string(), lan.udp_bind().to_string()), ("0.0.0.0:42069".into(), "127.0.0.1:42069".into()));
    }
}
