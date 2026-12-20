use super::*;
use std::os::unix::fs::FileTypeExt;
use std::path::PathBuf;
const HEADS: &[&str] = &["Guest", "Kind", "State", "Node", "vCPU", "RAM", "CPU"];
const RO: &[&str] = &["virtqemud-sock-ro", "libvirt-sock-ro"];
fn socket(p: &Path) -> bool {
    fs::metadata(p).is_ok_and(|m| m.file_type().is_socket())
}
fn uri_path(p: &Path) -> Option<&str> {
    p.to_str().filter(|s| {
        p.is_absolute()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
    })
}
fn discover() -> Option<PathBuf> {
    if let Some(run) = env_path("XDG_RUNTIME_DIR") {
        for name in RO {
            let p = run.join("libvirt").join(name);
            if socket(&p) {
                return Some(p);
            }
        }
    }
    RO.iter()
        .map(|n| Path::new("/run/libvirt").join(n))
        .find(|p| socket(p))
}
pub(super) fn guest() -> Option<&'static str> {
    let v = ["sys_vendor", "product_name"]
        .iter()
        .filter_map(|f| fs::read_to_string(Path::new("/sys/class/dmi/id").join(f)).ok())
        .collect::<String>()
        .to_ascii_lowercase();
    [
        ("vmware", "VMware"),
        ("virtualbox", "VirtualBox"),
        ("microsoft corporationvirtual machine", "Hyper-V"),
        ("virtual machine", "Virtual machine"),
        ("kvm", "KVM"),
        ("qemu", "QEMU"),
        ("bhyve", "bhyve"),
        ("xen", "Xen"),
        ("parallels", "Parallels"),
    ]
    .into_iter()
    .find(|(k, _)| v.replace(['\n', '\r'], "").contains(k))
    .map(|(_, label)| label)
}
fn fmt_mem(v: Option<u64>) -> String {
    v.map_or_else(
        || "—".into(),
        |n| format!("{:.0} MiB", n as f64 / 1_048_576.),
    )
}
fn libvirt_rows(raw: &str) -> Vec<Vec<String>> {
    let mut name = None::<String>;
    let mut state = None::<u8>;
    let mut vcpu = None::<u64>;
    let mut ram = None::<u64>;
    let mut rows = vec![];
    let mut add = |name: Option<String>, state, vcpu: Option<u64>, ram: Option<u64>| {
        if let Some(name) = name {
            let status = match state {
                Some(1) => "Running",
                Some(2) => "Blocked",
                Some(3) => "Paused",
                Some(4) => "Shutting down",
                Some(5) => "Stopped",
                Some(6) => "Crashed",
                Some(7) => "Suspended",
                _ => "Unknown",
            };
            rows.push(vec![
                name,
                "QEMU".into(),
                status.into(),
                "—".into(),
                vcpu.map_or_else(|| "—".into(), |n| n.to_string()),
                fmt_mem(ram.and_then(|k| k.checked_mul(1024))),
                "—".into(),
            ]);
        }
    };
    for line in raw.lines() {
        if let Some(n) = line
            .strip_prefix("Domain: '")
            .and_then(|n| n.strip_suffix('\''))
        {
            add(name.take(), state.take(), vcpu.take(), ram.take());
            name = Some(n.chars().take(180).collect());
        } else if let Some((key, value)) = line.trim().split_once('=') {
            match key {
                "state.state" => state = value.parse().ok(),
                "vcpu.current" => vcpu = value.parse().ok(),
                "balloon.current" => ram = value.parse().ok(),
                _ => {}
            }
        }
    }
    add(name, state, vcpu, ram);
    rows.sort_by(|a, b| a[0].cmp(&b[0]));
    rows
}
pub(super) fn libvirt() -> Result<Sample> {
    let external = env::var_os("KENNITORING_LIBVIRT_TLS_ORIGIN");
    let explicit = env_path("KENNITORING_LIBVIRT_SOCKET");
    let (uri, mode) = if let Some(raw) = external {
        if explicit.is_some() {
            return Err("Configure either a local libvirt socket or remote TLS, not both");
        }
        let host = raw
            .to_str()
            .and_then(authority)
            .ok_or("Configure an HTTPS-format host origin for libvirt TLS")?;
        (format!("qemu+tls://{host}/system"), "Configured remote TLS")
    } else {
        let session = explicit.is_none() && env_path("XDG_RUNTIME_DIR").is_some();
        let Some(p) = explicit.clone().or_else(discover) else {
            return Ok(Sample::Note("No local libvirt read-only socket detected."));
        };
        if !socket(&p) {
            return Err("The configured libvirt socket is unavailable");
        }
        let path = uri_path(&p)
            .ok_or("Use an absolute libvirt socket path with no URI special characters")?;
        let auto_session = session && env_path("XDG_RUNTIME_DIR").is_some_and(|x| p.starts_with(x));
        let mode = if auto_session
            || explicit
                .is_some_and(|_| env::var("KENNITORING_LIBVIRT_SCOPE").as_deref() == Ok("session"))
        {
            "session"
        } else {
            "system"
        };
        (
            format!("qemu+unix:///{mode}?socket={path}"),
            "Local UNIX socket",
        )
    };
    let (ok, b) = command(
        Command::new("virsh")
            .env("LC_ALL", "C")
            .env("LIBVIRT_AUTOSTART", "0")
            .args([
                "--readonly",
                "--connect",
                &uri,
                "domstats",
                "--raw",
                "--state",
                "--vcpu",
                "--balloon",
            ]),
        None,
        7,
    )?;
    if !ok {
        return Err("Libvirt rejected the read-only request or the daemon is not ready");
    }
    let raw = std::str::from_utf8(&b).map_err(|_| "Invalid libvirt response")?;
    let rows = libvirt_rows(raw);
    if rows.is_empty() && !raw.trim().is_empty() {
        return Err("Unrecognized libvirt inventory format");
    }
    let n = rows.len();
    let shown = rows.into_iter().take(300).collect::<Vec<_>>();
    Ok(Sample::Data {
        summary: format!(
            "{mode} · {} of {n} guests · RAM is balloon allocation",
            shown.len()
        ),
        tables: vec![Table {
            title: "Guests",
            heads: HEADS,
            rows: shown,
        }],
    })
}
fn pve_rows(json: &Value) -> Result<Vec<Vec<String>>> {
    let items = json["data"].as_array().ok_or("Invalid Proxmox inventory")?;
    let mut rows = vec![];
    for v in items {
        let kind = match v["type"].as_str() {
            Some("qemu") => "VM",
            Some("lxc") => "LXC",
            _ => continue,
        };
        if v["template"].as_u64() == Some(1) {
            continue;
        }
        let name = if v["name"].is_string() {
            field(v, "/name")
        } else {
            v["vmid"]
                .as_u64()
                .map_or_else(|| "—".into(), |n| n.to_string())
        };
        let running = v["status"].as_str() == Some("running");
        let used = v["mem"].as_u64().filter(|_| running);
        let max = v["maxmem"].as_u64();
        let mem = match (used, max) {
            (Some(a), Some(b)) => format!("{} / {}", fmt_mem(Some(a)), fmt_mem(Some(b))),
            (_, b) => fmt_mem(b),
        };
        rows.push(vec![
            name,
            kind.into(),
            match v["status"].as_str() {
                Some("running") => "Running".into(),
                Some("stopped") => "Stopped".into(),
                _ => field(v, "/status"),
            },
            field(v, "/node"),
            v["maxcpu"]
                .as_u64()
                .map_or_else(|| "—".into(), |n| n.to_string()),
            mem,
            v["cpu"]
                .as_f64()
                .filter(|_| running)
                .map_or_else(|| "—".into(), |n| format!("{:.1}%", n * 100.)),
        ]);
    }
    rows.sort_by(|a, b| a[0].cmp(&b[0]).then_with(|| a[3].cmp(&b[3])));
    Ok(rows)
}
pub(super) fn proxmox() -> Result<Sample> {
    let Some(api) = Api::configured("KENNITORING_PVE")? else {
        return Ok(Sample::Note(
            "Optional external inventory · configure a read-only Proxmox token.",
        ));
    };
    let header = api.header("PVEAPIToken=")?;
    let v = api.get("/api2/json/cluster/resources?type=vm", &header, 6)?;
    let rows = pve_rows(&v)?;
    let n = rows.len();
    let shown = rows.into_iter().take(300).collect::<Vec<_>>();
    Ok(Sample::Data {
        summary: format!(
            "Explicit HTTPS endpoint · {} of {n} visible guests",
            shown.len()
        ),
        tables: vec![Table {
            title: "Guests",
            heads: HEADS,
            rows: shown,
        }],
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn raw_libvirt() {
        let v = libvirt_rows(
            "Domain: 'a<z>'\n  state.state=1\n  vcpu.current=2\n  balloon.current=2097152\n\nDomain: 'b'\n  state.state=5\n",
        );
        assert_eq!(v[0], ["a<z>", "QEMU", "Running", "—", "2", "2048 MiB", "—"]);
        assert_eq!(v[1][2], "Stopped");
        assert_eq!(v[1][5], "—");
    }
    #[test]
    fn pve_scope() {
        let v=pve_rows(&serde_json::json!({"data":[{"type":"lxc","name":"lab-a","node":"n1","status":"running","cpu":0.12,"maxcpu":2,"mem":1048576,"maxmem":8388608},{"type":"node","name":"hidden"},{"type":"qemu","name":"template","template":1}]})).unwrap();
        assert_eq!(
            v,
            vec![[
                "lab-a",
                "LXC",
                "Running",
                "n1",
                "2",
                "1 MiB / 8 MiB",
                "12.0%"
            ]]
        );
    }
}
