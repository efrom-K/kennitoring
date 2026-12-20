//! Opt-in, read-only host and infrastructure inventory. No network discovery.
mod kube;
mod vm;
use crate::view::escape;
use serde_json::Value;
use std::{
    env, fs,
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
const INTERVAL: Duration = Duration::from_secs(15);
const MAX_BODY: usize = 2 * 1024 * 1024;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Debug)]
struct Table {
    title: &'static str,
    heads: &'static [&'static str],
    rows: Vec<Vec<String>>,
}
#[derive(Debug)]
enum Sample {
    Note(&'static str),
    Data { summary: String, tables: Vec<Table> },
}
#[derive(Clone, Copy)]
enum Source {
    Libvirt,
    Proxmox,
    K3s,
}
impl Source {
    fn label(self) -> &'static str {
        match self {
            Self::Libvirt => "Libvirt / QEMU",
            Self::Proxmox => "Proxmox VE",
            Self::K3s => "K3s / Kubernetes",
        }
    }
    fn probe(self) -> Result<Sample> {
        match self {
            Self::Libvirt => vm::libvirt(),
            Self::Proxmox => vm::proxmox(),
            Self::K3s => kube::collect(),
        }
    }
}
#[derive(Default)]
struct State {
    last: Option<(Sample, Instant)>,
    started: Option<Instant>,
    error: Option<&'static str>,
    pending: bool,
}
struct Slot {
    source: Source,
    state: Arc<Mutex<State>>,
}
impl Slot {
    fn new(source: Source) -> Self {
        Self {
            source,
            state: Default::default(),
        }
    }
    fn render(&self) -> String {
        let mut state = self.state.lock().unwrap();
        if !state.pending && state.started.is_none_or(|t| t.elapsed() >= INTERVAL) {
            state.started = Some(Instant::now());
            state.pending = true;
            let source = self.source;
            let shared = self.state.clone();
            if thread::Builder::new()
                .name("infra-read".into())
                .spawn(move || {
                    let read = source.probe();
                    let mut state = shared.lock().unwrap();
                    state.pending = false;
                    match read {
                        Ok(sample) => {
                            state.error = None;
                            state.last = Some((sample, Instant::now()));
                        }
                        Err(e) => state.error = Some(e),
                    }
                })
                .is_err()
            {
                state.pending = false;
                state.error = Some("Cannot start collector");
            }
        }
        let (pill, class) = match (&state.last, state.error) {
            (Some((Sample::Data { .. }, _)), Some(_)) => ("Stale", "warn"),
            (_, Some(_)) => ("Unavailable", "warn"),
            (Some((Sample::Note(_), _)), _) => ("Not connected", ""),
            (Some((Sample::Data { .. }, _)), _) => ("Live", "live"),
            _ => ("Checking", ""),
        };
        let mut h = format!(
            "<article class='infra-source'><div class='infra-top'><h3>{}</h3><span class='pill {class}'>{pill}</span></div>",
            self.source.label()
        );
        if let Some(reason) = state.error {
            h.push_str(&format!("<p role='status'>{}</p>", escape(reason)));
        }
        if let Some((sample, at)) = &state.last {
            match sample {
                Sample::Note(note) if state.error.is_none() => {
                    h.push_str(&format!("<p>{note}</p>"))
                }
                Sample::Note(_) => {}
                Sample::Data { summary, tables } => {
                    let age = at.elapsed().as_secs();
                    h.push_str(&format!("<p>{} · sample {age}s ago</p>", escape(summary)));
                    for t in tables {
                        render_table(&mut h, t);
                    }
                }
            }
        }
        h.push_str("</article>");
        h
    }
}
fn render_table(html: &mut String, table: &Table) {
    html.push_str(&format!("<h4>{}</h4>", table.title));
    if table.rows.is_empty() {
        html.push_str("<p>No visible records</p>");
        return;
    }
    html.push_str("<div class='table-scroll'><table><thead><tr>");
    for head in table.heads {
        html.push_str(&format!("<th scope='col'>{head}</th>"));
    }
    html.push_str("</tr></thead><tbody>");
    for row in &table.rows {
        html.push_str("<tr>");
        for val in row {
            html.push_str(&format!("<td>{}</td>", escape(val)));
        }
        html.push_str("</tr>");
    }
    html.push_str("</tbody></table></div>");
}
pub struct Infrastructure {
    libvirt: Slot,
    pve: Slot,
    kube: Slot,
    guest: Option<&'static str>,
}
impl Infrastructure {
    pub fn new() -> Self {
        Self {
            libvirt: Slot::new(Source::Libvirt),
            pve: Slot::new(Source::Proxmox),
            kube: Slot::new(Source::K3s),
            guest: vm::guest(),
        }
    }
    pub fn render(&self) -> String {
        let badge = self.guest.map_or_else(
            || "No supported guest marker detected".to_string(),
            |v| format!("{v} guest detected · guest identity is not VM inventory"),
        );
        format!(
            "<h2>VIRTUALIZATION &amp; CLUSTER</h2><p>{badge}</p><div class='infra-grid'>{}{}{}</div>",
            self.libvirt.render(),
            self.pve.render(),
            self.kube.render()
        )
    }
}
fn field(v: &Value, path: &str) -> String {
    v.pointer(path)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or("—")
        .chars()
        .take(180)
        .collect()
}
fn env_path(name: &str) -> Option<std::path::PathBuf> {
    env::var_os(name).map(Into::into)
}

/// Execute a dedicated CLI with bounded output and elapsed time. The only
/// supplied stdin is the explicit HTTPS authorization header, never argv.
fn command(cmd: &mut Command, input: Option<&[u8]>, seconds: u64) -> Result<(bool, Vec<u8>)> {
    let mut child = cmd
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Required client is unavailable")?;
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("Client output unavailable");
    };
    let reader = thread::spawn(move || {
        let mut b = Vec::new();
        stdout
            .take(MAX_BODY as u64 + 1)
            .read_to_end(&mut b)
            .map(|_| b)
    });
    let sent = match input {
        Some(bytes) => child
            .stdin
            .take()
            .is_some_and(|mut pipe| pipe.write_all(bytes).is_ok()),
        None => true,
    };
    let cutoff = Instant::now() + Duration::from_secs(seconds);
    let status = loop {
        if let Ok(Some(status)) = child.try_wait() {
            break status;
        }
        if Instant::now() >= cutoff || !sent {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Read timed out or client did not accept input");
        }
        thread::sleep(Duration::from_millis(25));
    };
    let b = reader
        .join()
        .map_err(|_| "Client response unavailable")?
        .map_err(|_| "Cannot read client response")?;
    if b.len() > MAX_BODY {
        return Err("Response exceeded the size limit");
    }
    Ok((status.success(), b))
}

/// Restrict config to one explicit HTTPS origin; no path, credentials or curl URL globs.
/// Keep whatever port was configured, with IPv6 only in ordinary brackets.
fn authority(value: &str) -> Option<&str> {
    let host = value.strip_prefix("https://")?;
    let remainder = host.strip_suffix('/').unwrap_or(host);
    let (host, port) = if let Some(colon_form) = remainder.strip_prefix('[') {
        let (address, port) = colon_form.split_once(']')?;
        address.parse::<std::net::Ipv6Addr>().ok()?;
        (
            address,
            if port.is_empty() {
                None
            } else {
                Some(port.strip_prefix(':')?)
            },
        )
    } else {
        let (host, port) = remainder
            .split_once(':')
            .map_or((remainder, None), |(h, p)| (h, Some(p)));
        if host.is_empty()
            || host.len() > 253
            || host.starts_with('.')
            || !host
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-')
        {
            return None;
        }
        (host, port)
    };
    if host.is_empty()
        || port.is_some_and(|p| {
            p.is_empty()
                || !p.bytes().all(|b| b.is_ascii_digit())
                || p.parse::<u16>().ok().filter(|n| *n > 0).is_none()
        })
    {
        return None;
    }
    Some(remainder)
}

struct Api {
    origin: String,
    token: std::path::PathBuf,
    ca: Option<std::path::PathBuf>,
}
impl Api {
    fn configured(prefix: &str) -> Result<Option<Self>> {
        let Some(endpoint) = env::var_os(format!("{prefix}_URL")) else {
            return Ok(None);
        };
        let endpoint = endpoint
            .to_str()
            .and_then(authority)
            .ok_or("Configure an HTTPS origin without a path or embedded credentials")?;
        let token = env_path(&format!("{prefix}_TOKEN_FILE"))
            .ok_or("Configure a dedicated read-only token file")?;
        let ca = env_path(&format!("{prefix}_CA_FILE"));
        if !token.is_absolute() || ca.as_ref().is_some_and(|p| !p.is_absolute()) {
            return Err("Token and CA paths must be absolute");
        }
        Ok(Some(Self {
            origin: format!("https://{endpoint}"),
            token,
            ca,
        }))
    }
    fn header(&self, scheme: &str) -> Result<Vec<u8>> {
        use std::os::unix::fs::OpenOptionsExt;
        let f = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&self.token)
            .map_err(|_| "Cannot read the configured token file")?;
        if !f.metadata().is_ok_and(|m| m.is_file() && m.len() <= 8192) {
            return Err("Token must be a regular file, at most 8 KiB");
        }
        let mut raw = String::new();
        f.take(8193)
            .read_to_string(&mut raw)
            .map_err(|_| "Cannot read the configured token file")?;
        let token = raw.trim();
        if token.len() > 8192 || token.is_empty() || !token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("Token file must contain one printable token");
        }
        Ok(format!("Authorization: {scheme}{token}\n").into_bytes())
    }
    fn get(&self, path: &str, header: &[u8], seconds: u64) -> Result<Value> {
        let mut cmd = Command::new("curl");
        // Request verb is explicit: even a configured provider cannot redirect it.
        cmd.env_remove("SSLKEYLOGFILE")
            .args([
                "--disable",
                "--silent",
                "--fail",
                "--globoff",
                "--noproxy",
                "*",
                "--proto",
                "=https",
                "--request",
                "GET",
                "--connect-timeout",
                "3",
                "--max-time",
            ])
            .arg(seconds.to_string())
            .args([
                "--max-filesize",
                "2000000",
                "--header",
                "@-",
                "--header",
                "Accept: application/json",
                "--write-out",
                "\n%{http_code}",
            ]);
        if let Some(p) = &self.ca {
            if !Path::new(p).is_file() {
                return Err("The configured CA file is not available");
            }
            cmd.arg("--cacert").arg(p);
        }
        cmd.arg(format!("{}{path}", self.origin));
        let (ok, b) = command(&mut cmd, Some(header), seconds + 1)?;
        let split = b
            .iter()
            .rposition(|c| *c == b'\n')
            .ok_or("No HTTP status from API")?;
        match &b[split + 1..] {
            b"401" | b"403" => {
                Err("API denied read access · check the token and read-only permissions")
            }
            b"000" => Err("Cannot reach the HTTPS API or verify its certificate"),
            b"200" if ok => serde_json::from_slice(&b[..split]).map_err(|_| "Invalid API response"),
            _ => Err("API request failed"),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn origin_is_explicit_and_unambiguous() {
        assert_eq!(
            authority("https://host.example:6443/"),
            Some("host.example:6443")
        );
        assert_eq!(authority("https://[::1]:8006"), Some("[::1]:8006"));
        for bad in [
            "http://host",
            "https://host/path",
            "https://user@host",
            "https://host?abc",
            "https://host/#x",
            "https://x\\y",
            "https://a%2fb",
            "https://host:65536",
            "https://[a-z]",
            "https://host:",
        ] {
            assert_eq!(authority(bad), None, "accepted {bad}");
        }
    }
}
