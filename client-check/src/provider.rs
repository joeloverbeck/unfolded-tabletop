//! The provider as the clients under check meet it, all on 127.0.0.1: a server that answers
//! for the model, a proxy that refuses every other connection and keeps what was asked of
//! it, and a TLS front for the server.

use crate::{Stuck, now, quiet, stuck, within};
use serde_json::Value;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

/// One HTTP request that the server received.
#[derive(Clone, Debug)]
pub(crate) struct Request {
    /// When it arrived, in seconds since the epoch.
    pub at: f64,
    pub method: String,
    pub path: String,
    /// Header names in lower case, with their values.
    pub headers: Vec<(String, String)>,
    /// The body as JSON, or `Null`.
    pub body: Value,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// The server's answer to one request.
pub(crate) struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub content_type: &'static str,
    pub body: String,
}

impl Reply {
    pub fn json(status: u16, body: &Value) -> Self {
        Self {
            status,
            headers: Vec::new(),
            content_type: "application/json",
            body: body.to_string(),
        }
    }

    /// A stream of server-sent `events`, each by its name and data.
    pub fn stream<'e>(events: impl IntoIterator<Item = (&'e str, Value)>) -> Self {
        Self {
            status: 200,
            headers: Vec::new(),
            content_type: "text/event-stream",
            body: events
                .into_iter()
                .map(|(event, data)| format!("event: {event}\ndata: {data}\n\n"))
                .collect(),
        }
    }

    pub fn with(mut self, headers: &[(&str, &str)]) -> Self {
        self.headers.extend(
            headers
                .iter()
                .map(|(key, value)| ((*key).to_owned(), (*value).to_owned())),
        );
        self
    }
}

/// A listener on 127.0.0.1 that serves each connection on a thread of its own, until it is
/// dropped.
struct Listening {
    port: u16,
    closing: Arc<AtomicBool>,
}

impl Listening {
    fn start(serve: impl Fn(TcpStream) + Send + Sync + 'static) -> Result<Self, Stuck> {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(stuck("no port on 127.0.0.1"))?;
        let port = listener
            .local_addr()
            .map_err(stuck("no port on 127.0.0.1"))?
            .port();
        let closing = Arc::new(AtomicBool::new(false));
        let (serve, closed) = (Arc::new(serve), closing.clone());
        thread::spawn(move || {
            for stream in listener.incoming() {
                if closed.load(Ordering::SeqCst) {
                    return;
                }
                if let Ok(stream) = stream {
                    let serve = serve.clone();
                    thread::spawn(move || serve(stream));
                }
            }
        });
        Ok(Self { port, closing })
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.closing.store(true, Ordering::SeqCst);
        // The thread that accepts sees it with the next connection.
        let _ = TcpStream::connect(("127.0.0.1", self.port));
    }
}

/// The server that answers for the model, and keeps every request it received.
pub(crate) struct Server {
    listening: Listening,
    received: Arc<Mutex<Vec<Request>>>,
}

impl Server {
    pub fn start(
        answer: impl Fn(&Request) -> Reply + Send + Sync + 'static,
    ) -> Result<Self, Stuck> {
        let received: Arc<Mutex<Vec<Request>>> = Arc::default();
        let keeping = received.clone();
        Ok(Self {
            listening: Listening::start(move |stream| {
                let _ = serve(stream, &answer, &keeping);
            })?,
            received,
        })
    }

    pub fn port(&self) -> u16 {
        self.listening.port
    }

    pub fn request_count(&self) -> usize {
        self.received.lock().expect("no thread panics").len()
    }

    /// All requests since the count taken when the session opened.
    pub fn received_since(&self, from: usize) -> Vec<Request> {
        self.received.lock().expect("no thread panics")[from..].to_vec()
    }
}

/// Answer the requests on one connection, kept alive, until it closes.
fn serve(
    stream: TcpStream,
    answer: &impl Fn(&Request) -> Reply,
    received: &Mutex<Vec<Request>>,
) -> io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut writer = stream;
    loop {
        let mut start = String::new();
        if reader.read_line(&mut start)? == 0 {
            return Ok(());
        }
        let at = now();
        let mut headers = Vec::new();
        loop {
            let mut header = String::new();
            reader.read_line(&mut header)?;
            let header = header.trim_end();
            if header.is_empty() {
                break;
            }
            if let Some((name, value)) = header.split_once(':') {
                headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
            }
        }
        let length = headers
            .iter()
            .find(|(name, _)| name == "content-length")
            .and_then(|(_, value)| value.parse().ok())
            .unwrap_or(0);
        let mut body = vec![0; length];
        reader.read_exact(&mut body)?;
        let mut words = start.split_whitespace();
        let request = Request {
            at,
            method: words.next().unwrap_or_default().to_owned(),
            path: words.next().unwrap_or_default().to_owned(),
            headers,
            body: serde_json::from_slice(&body).unwrap_or(Value::Null),
        };
        received
            .lock()
            .expect("no thread panics")
            .push(request.clone());
        let reply = answer(&request);
        let mut head = format!(
            "HTTP/1.1 {} Stand-in\r\ncontent-type: {}\r\ncontent-length: {}\r\n",
            reply.status,
            reply.content_type,
            reply.body.len()
        );
        for (name, value) in &reply.headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        write!(writer, "{head}\r\n{}", reply.body)?;
        writer.flush()?;
    }
}

/// A proxy for the client under check. It refuses every request, so what the client tried to
/// reach anywhere but the fake provider shows here, and goes no further. One host may be
/// passed on, to the TLS front.
pub(crate) struct Guard {
    listening: Listening,
    seen: Arc<Seen>,
}

#[derive(Default)]
struct Seen {
    refused: Mutex<Vec<String>>,
    /// The host that is passed on, and to which port on 127.0.0.1.
    passed_on: Mutex<Option<(String, u16)>>,
}

impl Guard {
    pub fn start() -> Result<Self, Stuck> {
        let seen: Arc<Seen> = Arc::default();
        let seeing = seen.clone();
        Ok(Self {
            listening: Listening::start(move |stream| {
                let _ = guard(stream, &seeing);
            })?,
            seen,
        })
    }

    pub fn port(&self) -> u16 {
        self.listening.port
    }

    /// Pass the client's connections to `target`, as `host:port`, on to 127.0.0.1:`port`.
    pub fn pass_on(&self, target: &str, port: u16) {
        *self.seen.passed_on.lock().expect("no thread panics") = Some((target.to_owned(), port));
    }

    /// The hosts that the client tried to reach through the proxy and was refused, each
    /// once, in order.
    pub fn refused(&self) -> Vec<String> {
        let mut hosts: Vec<String> = Vec::new();
        for line in self.seen.refused.lock().expect("no thread panics").iter() {
            let target = line.split_whitespace().nth(1).unwrap_or(line);
            let host = target
                .trim_start_matches("http://")
                .trim_start_matches("https://")
                .split('/')
                .next()
                .unwrap_or_default()
                .to_owned();
            if !hosts.contains(&host) {
                hosts.push(host);
            }
        }
        hosts
    }
}

fn guard(stream: TcpStream, seen: &Seen) -> io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut writer = stream;
    let mut line = String::new();
    reader.read_line(&mut line)?;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header)? == 0 || header.trim().is_empty() {
            break;
        }
    }
    let line = line.trim().to_owned();
    let passed_on = seen
        .passed_on
        .lock()
        .expect("no thread panics")
        .as_ref()
        .filter(|(host, _)| {
            line.strip_prefix("CONNECT ")
                .is_some_and(|rest| rest.split_whitespace().next() == Some(host))
        })
        .map(|(_, port)| *port);
    let Some(port) = passed_on else {
        seen.refused.lock().expect("no thread panics").push(line);
        return writer.write_all(
            b"HTTP/1.1 403 Forbidden\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
        );
    };
    let mut upstream = TcpStream::connect(("127.0.0.1", port))?;
    writer.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")?;
    let mut sending = upstream.try_clone()?;
    thread::spawn(move || {
        let _ = io::copy(&mut reader, &mut sending);
        let _ = sending.shutdown(Shutdown::Write);
    });
    io::copy(&mut upstream, &mut writer)?;
    writer.shutdown(Shutdown::Write)
}

/// The server's HTTPS front: `socat` on 127.0.0.1, with a certificate for that address and
/// a host's name, signed by an authority of the check's own that only the client under
/// check trusts.
pub(crate) struct Tls {
    pub port: u16,
    /// The authority's certificate.
    pub authority: PathBuf,
    socat: Child,
}

impl Tls {
    /// Serve port `plain` over TLS as 127.0.0.1 and `host`, from keys made in `dir`.
    pub fn start(dir: &Path, plain: u16, host: &str) -> Result<Self, Stuck> {
        let openssl = |arguments: &str| -> Result<(), Stuck> {
            let out = Command::new("openssl")
                .args(arguments.split_whitespace())
                .current_dir(dir)
                .output()
                .map_err(stuck("openssl does not run"))?;
            if out.status.success() {
                Ok(())
            } else {
                Err(format!(
                    "openssl {arguments}: {}",
                    String::from_utf8_lossy(&out.stderr)
                ))
            }
        };
        openssl(
            "req -x509 -newkey rsa:2048 -nodes -keyout ca.key -out ca.pem -days 1 \
             -subj /CN=client-check-authority -addext basicConstraints=critical,CA:TRUE \
             -addext keyUsage=critical,keyCertSign",
        )?;
        openssl(
            "req -newkey rsa:2048 -nodes -keyout server.key -out server.csr -subj /CN=127.0.0.1",
        )?;
        let names = format!(
            "subjectAltName=IP:127.0.0.1,DNS:{host}\nbasicConstraints=CA:FALSE\n\
             extendedKeyUsage=serverAuth\n"
        );
        let kept = stuck("no certificate is kept");
        std::fs::write(dir.join("server.ext"), names).map_err(&kept)?;
        openssl(
            "x509 -req -in server.csr -CA ca.pem -CAkey ca.key -CAcreateserial -out server.pem \
             -days 1 -extfile server.ext",
        )?;
        let mut both = std::fs::read(dir.join("server.pem")).map_err(&kept)?;
        both.extend(std::fs::read(dir.join("server.key")).map_err(&kept)?);
        std::fs::write(dir.join("server.both"), both).map_err(&kept)?;
        let port = TcpListener::bind("127.0.0.1:0")
            .and_then(|free| free.local_addr())
            .map_err(stuck("no port on 127.0.0.1"))?
            .port();
        let socat = quiet(
            Command::new("socat")
                .arg(format!(
                    "OPENSSL-LISTEN:{port},bind=127.0.0.1,reuseaddr,fork,cert={},verify=0",
                    dir.join("server.both").display()
                ))
                .arg(format!("TCP:127.0.0.1:{plain}")),
        )
        .spawn()
        .map_err(stuck("socat does not run"))?;
        let front = Self {
            port,
            authority: dir.join("ca.pem"),
            socat,
        };
        if within(Duration::from_secs(10), || {
            TcpStream::connect(("127.0.0.1", port)).is_ok()
        }) {
            Ok(front)
        } else {
            Err("socat never listened".to_owned())
        }
    }
}

impl Drop for Tls {
    fn drop(&mut self) {
        let _ = self.socat.kill();
        let _ = self.socat.wait();
    }
}
