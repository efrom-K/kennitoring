use crate::metrics::*;
use serde_json::Value;
use std::{
    io::{BufRead, BufReader, Read, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};
const LIMIT: u64 = 8 * 1024 * 1024;
type Res<T> = Result<T, String>;
enum Transport {
    Socket(PathBuf),
    Tcp(String),
}
struct Engine {
    transport: Transport,
    tls: Option<PathBuf>,
}
impl Engine {
    fn from_env() -> Res<Self> {
        let host =
            std::env::var("DOCKER_HOST").unwrap_or_else(|_| "unix:///var/run/docker.sock".into());
        let transport = if let Some(p) = host.strip_prefix("unix://") {
            Transport::Socket(p.into())
        } else if let Some(h) = host.strip_prefix("tcp://") {
            if h.is_empty() || h.contains(['/', '@', '?', '#']) {
                return Err("Invalid Docker endpoint".into());
            }
            Transport::Tcp(h.to_owned())
        } else {
            return Err("Unsupported Docker transport".into());
        };
        let tls = if std::env::var_os("DOCKER_TLS_VERIFY").is_some_and(|s| !s.is_empty()) {
            Some(
                std::env::var_os("DOCKER_CERT_PATH")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| {
                        PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".docker")
                    }),
            )
        } else {
            None
        };
        Ok(Self { transport, tls })
    }
    fn json(&self, path: &str) -> Res<Value> {
        let data = match &self.transport {
            Transport::Socket(addr) => {
                let mut stream = UnixStream::connect(addr).map_err(|e| e.to_string())?;
                stream
                    .set_read_timeout(Some(Duration::from_secs(8)))
                    .map_err(|e| e.to_string())?;
                stream
                    .set_write_timeout(Some(Duration::from_secs(3)))
                    .map_err(|e| e.to_string())?;
                write!(
                    stream,
                    "GET {path} HTTP/1.1\r\nHost: docker\r\nConnection: close\r\n\r\n"
                )
                .map_err(|e| e.to_string())?;
                unpack_response(stream)?
            }
            Transport::Tcp(host) => {
                let mut cmd = Command::new("curl");
                cmd.args([
                    "-q",
                    "--silent",
                    "--show-error",
                    "--fail",
                    "--noproxy",
                    "*",
                    "--max-time",
                    "8",
                    "--max-filesize",
                    "8388608",
                    "--proto",
                    "=http,https",
                ]);
                let scheme = if let Some(dir) = &self.tls {
                    cmd.arg("--cacert")
                        .arg(dir.join("ca.pem"))
                        .arg("--cert")
                        .arg(dir.join("cert.pem"))
                        .arg("--key")
                        .arg(dir.join("key.pem"));
                    "https"
                } else {
                    "http"
                };
                let o = cmd
                    .arg(format!("{scheme}://{host}{path}"))
                    .output()
                    .map_err(|e| e.to_string())?;
                if !o.status.success() {
                    return Err("Docker unavailable".into());
                }
                o.stdout
            }
        };
        serde_json::from_slice(&data).map_err(|e| e.to_string())
    }
}
fn unpack_response(reader: impl Read) -> Res<Vec<u8>> {
    let mut r = BufReader::new(reader);
    let mut header = String::new();
    let mut size = 0;
    let mut chunked = false;
    let mut length = None;
    loop {
        let mut line = String::new();
        let n = (&mut r)
            .take(16_385)
            .read_line(&mut line)
            .map_err(|e| e.to_string())?;
        size += n;
        if size > 16_384 || n == 0 {
            return Err("Invalid engine response headers".into());
        }
        if header.is_empty() {
            if line.split_whitespace().nth(1) != Some("200") {
                return Err("Engine request failed".into());
            }
            header = line;
            continue;
        }
        if line == "\r\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("transfer-encoding") {
                chunked = v.trim().eq_ignore_ascii_case("chunked")
            }
            if k.eq_ignore_ascii_case("content-length") {
                length = Some(v.trim().parse::<u64>().map_err(|_| "Invalid length")?)
            }
        }
    }
    if length.is_some_and(|n| n > LIMIT) {
        return Err("Engine response too large".into());
    }
    let mut b = Vec::new();
    let mut src: Box<dyn Read + '_> = if chunked {
        Box::new(chunked_transfer::Decoder::new(r))
    } else if let Some(n) = length {
        Box::new(r.take(n))
    } else {
        Box::new(r)
    };
    src.by_ref()
        .take(LIMIT + 1)
        .read_to_end(&mut b)
        .map_err(|e| e.to_string())?;
    if b.len() as u64 > LIMIT || (!chunked && length.is_some_and(|n| n != b.len() as u64)) {
        return Err("Invalid response size".into());
    }
    Ok(b)
}
fn version_ok(v: &str) -> bool {
    let Some((a, b)) = v.split_once('.') else {
        return false;
    };
    !a.is_empty()
        && !b.is_empty()
        && a.len() <= 3
        && b.len() <= 3
        && a.bytes().chain(b.bytes()).all(|n| n.is_ascii_digit())
}
fn row(meta: &Value, st: &Value, total: u64) -> Option<Container> {
    let name = meta["Names"]
        .as_array()?
        .first()?
        .as_str()?
        .trim_start_matches('/')
        .to_owned();
    let stat = |p: &str| st.pointer(p).and_then(Value::as_u64).unwrap_or(0);
    let cur = stat("/cpu_stats/cpu_usage/total_usage");
    let prev = stat("/precpu_stats/cpu_usage/total_usage");
    let sys =
        stat("/cpu_stats/system_cpu_usage").saturating_sub(stat("/precpu_stats/system_cpu_usage"));
    let cpus = st
        .pointer("/cpu_stats/online_cpus")
        .and_then(Value::as_u64)
        .filter(|n| *n > 0)
        .or_else(|| {
            st.pointer("/cpu_stats/cpu_usage/percpu_usage")?
                .as_array()
                .map(|a| a.len() as u64)
        })
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(|n| n.get() as u64)
                .unwrap_or(1)
        });
    let cpu = percent(cur.saturating_sub(prev), sys).unwrap_or(0.) * cpus as f64;
    let used =
        stat("/memory_stats/usage").saturating_sub(stat("/memory_stats/stats/inactive_file"));
    let mut ports = std::collections::BTreeSet::new();
    if let Some(a) = meta["Ports"].as_array() {
        for p in a {
            if let Some(n) = p["PublicPort"].as_u64() {
                ports.insert(n.to_string());
            }
        }
    }
    Some(Container {
        name,
        port: if ports.is_empty() {
            "-".into()
        } else {
            ports.into_iter().collect::<Vec<_>>().join(", ")
        },
        running: meta["State"].as_str() == Some("running"),
        cpu,
        ram_pct: percent(used, total).unwrap_or(0.),
        ram_mb: used as f64 / MIB,
    })
}
pub fn collect(total: u64) -> Res<Vec<Container>> {
    let e = Engine::from_env()?;
    let api = if let Ok(v) = std::env::var("DOCKER_API_VERSION") {
        v
    } else {
        e.json("/version")?["ApiVersion"]
            .as_str()
            .ok_or("Missing API version")?
            .to_owned()
    };
    if !version_ok(&api) {
        return Err("Invalid API version".into());
    }
    let meta = e.json(&format!("/v{api}/containers/json"))?;
    let entries = meta.as_array().ok_or("Invalid list")?;
    let next = AtomicUsize::new(0);
    let rows = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..entries.len().min(4) {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(m) = entries.get(i) else { break };
                    let Some(id) = m["Id"].as_str().filter(|id| {
                        !id.is_empty()
                            && id.len() <= 64
                            && id.bytes().all(|c| c.is_ascii_hexdigit())
                    }) else {
                        continue;
                    };
                    if let Ok(st) = e.json(&format!("/v{api}/containers/{id}/stats?stream=false"))
                        && let Some(c) = row(m, &st, total)
                    {
                        rows.lock().unwrap().push(c);
                    }
                }
            });
        }
    });
    let mut rows = rows.into_inner().unwrap();
    rows.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(rows)
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn raw_stats() {
        let m = json!({"Names":["/abc"],"State":"running","Ports":[{"PublicPort":80},{"PublicPort":80},{"PrivatePort":1}]});
        let s = json!({"cpu_stats":{"online_cpus":2,"cpu_usage":{"total_usage":150},"system_cpu_usage":1000},"precpu_stats":{"cpu_usage":{"total_usage":100},"system_cpu_usage":800},"memory_stats":{"usage":2097152,"stats":{"inactive_file":1048576}}});
        let r = row(&m, &s, 4194304).unwrap();
        assert_eq!(
            (r.name, r.port, r.cpu, r.ram_mb, r.ram_pct),
            ("abc".into(), "80".into(), 50., 1., 25.)
        );
    }
    #[test]
    fn wire() {
        assert_eq!(
            unpack_response(
                &b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n\r\n"[..]
            )
            .unwrap(),
            b"{}"
        );
        assert!(unpack_response(&b"HTTP/1.1 404 Error\r\n\r\n"[..]).is_err());
        assert!(unpack_response(&b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\n[]"[..]).is_err());
        assert!(!version_ok("../x"));
    }
}
