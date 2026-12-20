// souffleur-native-host — Chrome/Chromium native messaging host for le souffleur.
//
// The browser extension cannot start processes; this host is the one thing it
// may ask to start the local server. Protocol (Chrome native messaging):
// one request on stdin, one response on stdout, each framed as a 4-byte
// little-endian length followed by that many bytes of JSON. The browser
// spawns the host, writes one message, reads the reply, and closes it.
//
// Request:  { "cmd": "ensure-server", "port": 8000 }   (port optional, default 8000)
//           { "cmd": "ping" }
// Response: { "ok": true, "started": true|false, "port": 8000 }
//           { "ok": false, "error": "..." }
//
// "ensure-server" probes http://127.0.0.1:<port>/tts/providers; if nothing
// answers it spawns `souffleur-server` (detached, setsid) and waits until the
// probe succeeds or the deadline passes. If the port is held by something
// that is not le souffleur the spawned server exits on its own and the host
// reports the timeout instead of claiming success.
//
// Registration (done by `souffleur install`): a manifest named
// com.souffleur.host.json is written to the browser's NativeMessagingHosts
// directory with this binary's absolute path and the extension's pinned ID.

use std::env;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const DEFAULT_PORT: u16 = 8000;
const MAX_MESSAGE: u32 = 1 << 20; // 1 MiB — native messaging hard-caps at 4 GiB; we only ever send a tiny JSON reply
const PROBE_TIMEOUT: Duration = Duration::from_millis(500);
const WAIT_TIMEOUT: Duration = Duration::from_secs(20);
const WAIT_STEP: Duration = Duration::from_millis(150);

fn read_message(input: &mut impl Read) -> std::io::Result<Vec<u8>> {
    let mut len_buf = [0u8; 4];
    input.read_exact(&mut len_buf)?;
    let len = u32::from_le_bytes(len_buf);
    if len > MAX_MESSAGE {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "native message too large",
        ));
    }
    let mut buf = vec![0u8; len as usize];
    input.read_exact(&mut buf)?;
    Ok(buf)
}

fn write_message(output: &mut impl Write, body: &serde_json::Value) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(body)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    output.write_all(&(bytes.len() as u32).to_le_bytes())?;
    output.write_all(&bytes)
}

/// Minimal HTTP/1.0 GET of /tts/providers. True when the server answers with a
/// 2xx/3xx status line. Anything else (refused, garbage, 4xx/5xx) means "not us".
fn server_up(port: u16) -> bool {
    let addr = format!("127.0.0.1:{port}");
    let Ok(mut stream) = TcpStream::connect_timeout(
        &addr.parse().expect("static port address"),
        PROBE_TIMEOUT,
    ) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(PROBE_TIMEOUT));
    let _ = stream.set_write_timeout(Some(PROBE_TIMEOUT));
    let req = format!(
        "GET /tts/providers HTTP/1.0\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
    );
    if stream.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut buf = [0u8; 256];
    let Ok(n) = stream.read(&mut buf) else {
        return false;
    };
    let head = String::from_utf8_lossy(&buf[..n]);
    head.split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .map(|code| (200..400).contains(&code))
        .unwrap_or(false)
}

fn server_binary() -> PathBuf {
    if let Ok(p) = env::var("SOUFFLEUR_SERVER_BIN") {
        return PathBuf::from(p);
    }
    // The installer copies souffleur-native-host next to souffleur-server in ~/.local/bin.
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join("souffleur-server");
            if sibling.is_file() {
                return sibling;
            }
        }
    }
    // Fall back to PATH lookup.
    PathBuf::from("souffleur-server")
}

fn cache_dir() -> PathBuf {
    env::var("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| home_dir().join(".cache"))
        .join("le-souffleur")
}

fn home_dir() -> PathBuf {
    PathBuf::from(env::var("HOME").unwrap_or_else(|_| "/tmp".into()))
}

fn spawn_server(port: u16) -> std::io::Result<u32> {
    let bin = server_binary();
    let log_dir = cache_dir();
    let _ = fs::create_dir_all(&log_dir);
    let log_path = log_dir.join("server.log");
    let stdout = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .unwrap_or_else(|_| std::fs::File::open("/dev/null").expect("/dev/null"));
    let stderr = stdout.try_clone()?;
    let mut cmd = Command::new(&bin);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr))
        .env("SOUFFLEUR_PORT", port.to_string());
    // Detach from the browser's process group so the server outlives this
    // short-lived host process (and the browser).
    #[cfg(unix)]
    unsafe {
        use std::os::unix::process::CommandExt;
        cmd.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = cmd.spawn()?;
    Ok(child.id())
}

fn wait_for_server(port: u16) -> bool {
    let deadline = Instant::now() + WAIT_TIMEOUT;
    while Instant::now() < deadline {
        if server_up(port) {
            return true;
        }
        std::thread::sleep(WAIT_STEP);
    }
    false
}

fn handle(msg: &serde_json::Value) -> serde_json::Value {
    let cmd = msg.get("cmd").and_then(|c| c.as_str()).unwrap_or("");
    match cmd {
        "ping" => serde_json::json!({ "ok": true, "pong": true, "version": env!("CARGO_PKG_VERSION") }),
        "ensure-server" => {
            let port = msg
                .get("port")
                .and_then(|p| p.as_u64())
                .map(|p| p.clamp(1, 65535) as u16)
                .unwrap_or(DEFAULT_PORT);
            if server_up(port) {
                return serde_json::json!({ "ok": true, "started": false, "port": port });
            }
            match spawn_server(port) {
                Ok(pid) => {
                    if wait_for_server(port) {
                        serde_json::json!({ "ok": true, "started": true, "port": port, "pid": pid })
                    } else {
                        serde_json::json!({
                            "ok": false,
                            "started": true,
                            "port": port,
                            "error": "server did not start in time; see ~/.cache/le-souffleur/server.log"
                        })
                    }
                }
                Err(e) => serde_json::json!({
                    "ok": false,
                    "started": false,
                    "error": format!("could not spawn {}: {e}", server_binary().display())
                }),
            }
        }
        _ => serde_json::json!({ "ok": false, "error": format!("unknown command {cmd:?}") }),
    }
}

fn main() {
    let mut input = std::io::stdin().lock();
    let reply = match read_message(&mut input) {
        Ok(bytes) => match serde_json::from_slice::<serde_json::Value>(&bytes) {
            Ok(msg) => handle(&msg),
            Err(e) => serde_json::json!({ "ok": false, "error": format!("invalid JSON: {e}") }),
        },
        Err(e) => serde_json::json!({ "ok": false, "error": format!("read failed: {e}") }),
    };
    let mut out = std::io::stdout().lock();
    let _ = write_message(&mut out, &reply);
    let _ = out.flush();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn message_frame_roundtrip() {
        let body = serde_json::json!({ "cmd": "ping" });
        let mut buf = Vec::new();
        write_message(&mut buf, &body).unwrap();
        let len = u32::from_le_bytes(buf[..4].try_into().unwrap()) as usize;
        assert_eq!(len, buf.len() - 4);
        let mut slice: &[u8] = &buf[4..];
        let mut out = vec![0u8; len];
        slice.read_exact(&mut out).unwrap();
        let parsed: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(parsed, body);
    }

    #[test]
    fn read_message_rejects_oversized_frame() {
        let mut buf = Vec::new();
        buf.extend_from_slice(&u32::MAX.to_le_bytes());
        let err = read_message(&mut &buf[..]).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    }

    /// Spin up a throwaway HTTP server returning `status`; return its port.
    fn fake_http(status: u16) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            if let Ok((stream, _)) = listener.accept() {
                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                // Read the request line + headers (until blank line).
                loop {
                    line.clear();
                    match reader.read_line(&mut line) {
                        Ok(0) => break,
                        Ok(_) if line.trim().is_empty() => break,
                        Ok(_) => {}
                        Err(_) => break,
                    }
                }
                let mut stream = reader.into_inner();
                let body = format!("HTTP/1.1 {status} OK\r\nContent-Length: 0\r\n\r\n");
                let _ = stream.write_all(body.as_bytes());
            }
        });
        port
    }

    #[test]
    fn probe_reports_up_on_2xx() {
        assert!(server_up(fake_http(200)));
    }

    #[test]
    fn probe_reports_down_on_5xx() {
        assert!(!server_up(fake_http(500)));
    }

    #[test]
    fn probe_reports_down_when_port_closed() {
        // Bind then drop to get a port that is almost certainly closed.
        let port = {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        assert!(!server_up(port));
    }

    #[test]
    fn unknown_command_is_an_error_reply() {
        let reply = handle(&serde_json::json!({ "cmd": "rm-rf" }));
        assert_eq!(reply["ok"], false);
    }

    #[test]
    fn ping_replies_without_spawning() {
        let reply = handle(&serde_json::json!({ "cmd": "ping" }));
        assert_eq!(reply["ok"], true);
        assert_eq!(reply["pong"], true);
    }
}
