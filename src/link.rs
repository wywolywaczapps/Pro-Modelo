//! Outbound connection to the user's MCP Worker (see the mcp folder). Nothing listens on this computer.
use std::{net::{TcpStream, ToSocketAddrs}, sync::{mpsc::*, Arc, Mutex}, time::{Duration, Instant}};
use tungstenite::{client::IntoClientRequest, http::HeaderValue, Error, Message};

pub struct Ask { pub id: String, pub tool: String, pub args: serde_json::Value, /// Which AI is asking, as it calls itself.
    pub from: String, pub at: Instant, /// A file that came with it.
    pub blob: Vec<u8> }
/// Where Real connects unless the user runs a Worker of their own.
pub const HOST: &str = "real-mcp.dev";
/// The everyday name of an AI, from the name its connector gives. It is only a claim, so the private link is what keeps others out.
pub fn who(s: &str) -> String {
    let l = s.to_lowercase();
    for (k, n) in [("chatgpt", "ChatGPT"), ("openai", "ChatGPT"), ("claude", "Claude"), ("anthropic", "Claude"), ("gemini", "Gemini"), ("google", "Gemini")] { if l.contains(k) { return n.into(); } }
    let s: String = s.chars().filter(|c| c.is_alphanumeric() || " .-_".contains(*c)).take(32).collect();
    if s.trim().is_empty() { "An AI".into() } else { s.trim().into() }
}
#[derive(Clone, PartialEq, Debug)]
pub enum State { Connecting, On, Failed(String) }
pub struct Link { asks: Receiver<Ask>, out: Sender<String>, state: Arc<Mutex<State>> }

/// 160 random bits. Whoever has it can reach the open project.
pub fn new_key() -> String { let mut b = [0u8; 20]; getrandom::fill(&mut b).expect("system randomness"); b.iter().map(|x| format!("{x:02x}")).collect() }

/// WebSocket address of the Worker. Unencrypted only for testing on this computer.
pub fn base(host: &str) -> Result<String, String> {
    let h = host.trim();
    let h = h.split_once("://").map_or(h, |x| x.1).split(['/', '?', '#']).next().unwrap_or("").to_lowercase();
    if h.is_empty() || !h.chars().all(|c| c.is_ascii_alphanumeric() || ".-:".contains(c)) { return Err("Enter the Worker's address".into()); }
    let name = h.split(':').next().unwrap();
    let local = name == "localhost" || name == "127.0.0.1";
    if !local && !name.contains('.') { return Err("Enter the full address, ending in workers.dev".into()); }
    Ok(format!("{}://{h}", if local { "ws" } else { "wss" }))
}

impl Link {
    pub fn start(host: &str, key: &str, ctx: egui::Context) -> Link {
        let ((atx, asks), (out, orx)) = (channel(), channel::<String>());
        let state = Arc::new(Mutex::new(State::Connecting));
        let (st, host, key) = (state.clone(), host.to_string(), key.to_string());
        std::thread::spawn(move || {
            let mut wait = 1;
            loop {
                let t = Instant::now();
                let e = match session(&host, &key, &atx, &orx, &st, &ctx) { Ok(()) => return, Err(e) => e };
                if t.elapsed() > Duration::from_secs(30) { wait = 1; }
                *st.lock().unwrap() = State::Failed(e);
                ctx.request_repaint();
                // Keep watching for the app letting go while waiting to retry.
                for _ in 0..wait * 5 { std::thread::sleep(Duration::from_millis(200)); loop { match orx.try_recv() { Ok(_) => {} Err(TryRecvError::Empty) => break, Err(_) => return } } }
                wait = (wait * 2).min(30);
            }
        });
        Link { asks, out, state }
    }
    pub fn next(&self) -> Option<Ask> { self.asks.try_recv().ok() }
    pub fn reply(&self, s: String) { let _ = self.out.send(s); }
    pub fn state(&self) -> State { self.state.lock().unwrap().clone() }
}

/// One connection, from opening to loss. `Ok` means the app closed it.
fn session(host: &str, key: &str, asks: &Sender<Ask>, out: &Receiver<String>, st: &Mutex<State>, ctx: &egui::Context) -> Result<(), String> {
    let lost = |_| "Lost the connection. Trying again".to_string();
    let base = base(host)?;
    let mut rq = format!("{base}/app").into_client_request().map_err(|_| "That address isn't valid")?;
    rq.headers_mut().insert("Authorization", HeaderValue::from_str(&format!("Bearer {key}")).map_err(|_| "The link key is damaged. Make a new link")?);
    let name = rq.uri().host().unwrap_or("").to_string();
    let port = rq.uri().port_u16().unwrap_or(if base.starts_with("wss") { 443 } else { 80 });
    let addrs = (name.as_str(), port).to_socket_addrs().map_err(|_| "Couldn't find that address")?;
    let tcp = addrs.into_iter().find_map(|a| TcpStream::connect_timeout(&a, Duration::from_secs(6)).ok()).ok_or("Couldn't reach the Worker")?;
    let _ = tcp.set_nodelay(true);
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(10)));
    // Another library may have set this already, which is just as good.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let (mut ws, _) = tungstenite::client_tls(rq, tcp).map_err(|e| match e { tungstenite::HandshakeError::Failure(Error::Http(r)) if r.status() == 404 => "The Worker didn't accept this key. Is it Real's Worker?".to_string(), tungstenite::HandshakeError::Failure(Error::Http(r)) => format!("The Worker answered with an error ({})", r.status().as_u16()), _ => "Couldn't connect securely to the Worker".into() })?;
    // Set on the very socket that is read: on Windows a clone keeps a time limit of its own, and replies would wait
    // for the next request to come in.
    let sock = match ws.get_ref() { tungstenite::stream::MaybeTlsStream::Plain(s) => s, tungstenite::stream::MaybeTlsStream::Rustls(s) => s.get_ref(), _ => return Err("This connection isn't supported".into()) };
    sock.set_read_timeout(Some(Duration::from_millis(60))).map_err(|e| e.to_string())?;
    *st.lock().unwrap() = State::On;
    ctx.request_repaint();
    // Files arrive in pieces ahead of the request they belong to.
    let mut parts: (String, Vec<u8>) = Default::default();
    let (mut heard, mut pinged) = (Instant::now(), Instant::now());
    loop {
        match ws.read() {
            Ok(Message::Text(t)) => {
                heard = Instant::now();
                if let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&t) {
                    let s = |k: &str| v[k].as_str().map(String::from);
                    if let (Some(id), Some(p)) = (s("id"), v["part"].as_str()) {
                        use base64::Engine;
                        if parts.0 != id { parts = (id, vec![]); }
                        if let Ok(b) = base64::engine::general_purpose::STANDARD.decode(p) { if parts.1.len() + b.len() <= 60_000_000 { parts.1.extend(b); } }
                    } else if let (Some(id), Some(tool)) = (s("id"), s("tool")) {
                        let blob = if parts.0 == id { std::mem::take(&mut parts).1 } else { vec![] }; if asks.send(Ask { id, tool, from: who(v["from"].as_str().unwrap_or("")), args: v["args"].take(), at: Instant::now(), blob }).is_err() { return Ok(()); } ctx.request_repaint(); }
                }
            }
            Ok(Message::Close(_)) => return Err("The Worker closed the connection. Trying again".into()),
            Ok(_) => heard = Instant::now(),
            Err(Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(e) => return Err(lost(e)),
        }
        loop { match out.try_recv() { Ok(s) => ws.send(Message::text(s)).map_err(lost)?, Err(TryRecvError::Empty) => break, Err(_) => { let _ = ws.close(None); let _ = ws.flush(); return Ok(()); } } }
        if pinged.elapsed() > Duration::from_secs(25) { pinged = Instant::now(); ws.send(Message::text("ping")).map_err(lost)?; }
        if heard.elapsed() > Duration::from_secs(70) { return Err("The Worker stopped answering. Trying again".into()); }
    }
}
#[cfg(test)]
mod t {
    #[test]
    fn addresses() {
        use super::base;
        assert_eq!(base(" https://Real-MCP.me.workers.dev/mcp/x ").unwrap(), "wss://real-mcp.me.workers.dev");
        assert_eq!(base("localhost:8787").unwrap(), "ws://localhost:8787");
        assert_eq!(base("http://evil.example").unwrap(), "wss://evil.example");
        for bad in ["", "workers", "a b.dev", "x@y.dev"] { assert!(base(bad).is_err(), "{bad}"); }
        for (a, b) in [("openai-mcp", "ChatGPT"), ("Anthropic/ClaudeAI", "Claude"), ("gemini-cli", "Gemini"), ("my\n<bot>", "mybot"), ("", "An AI")] { assert_eq!(super::who(a), b); }
        let k = super::new_key();
        assert!(k.len() == 40 && k != super::new_key());
    }
}
