use super::*;
use std::os::unix::fs::FileTypeExt;
const PAGES: usize = 4;
const PAGE: usize = 75;
fn local_hint() -> Option<&'static str> {
    if fs::metadata("/run/k3s/containerd/containerd.sock").is_ok_and(|m| m.file_type().is_socket())
    {
        Some(
            "Local K3s containerd socket detected · configure a read-only API identity for inventory.",
        )
    } else if [
        "/usr/local/bin/k3s",
        "/usr/bin/k3s",
        "/etc/systemd/system/k3s.service",
        "/etc/systemd/system/k3s-agent.service",
    ]
    .iter()
    .any(|p| Path::new(p).is_file())
    {
        Some("K3s installation detected · API health not verified without a read-only connector.")
    } else {
        None
    }
}
fn namespace(n: &str) -> bool {
    n == "*"
        || (!n.is_empty()
            && n.len() <= 63
            && n.as_bytes()[0].is_ascii_alphanumeric()
            && n.as_bytes()[n.len() - 1].is_ascii_alphanumeric()
            && n.bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-'))
}
fn encode(s: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char)
        } else {
            write!(out, "%{b:02X}").unwrap();
        }
    }
    out
}
fn status(v: &Value) -> String {
    let ready = v
        .pointer("/status/conditions")
        .and_then(Value::as_array)
        .and_then(|a| a.iter().find(|o| o["type"] == "Ready"))
        .and_then(|o| o["status"].as_str());
    match ready {
        Some("True") => "Ready",
        Some("False") => "Not ready",
        _ => "Unknown",
    }
    .into()
}
fn memory_qty(v: &Value) -> String {
    let q = field(v, "/status/allocatable/memory");
    const UNITS: [(&str, f64); 4] = [
        ("Ki", 1. / 1024.),
        ("Mi", 1.),
        ("Gi", 1024.),
        ("Ti", 1024. * 1024.),
    ];
    for (unit, multiplier) in UNITS {
        if let Some(n) = q.strip_suffix(unit).and_then(|n| n.parse::<u64>().ok()) {
            let mib = n as f64 * multiplier;
            return if mib >= 1024.0 {
                format!("{:.1} GiB", mib / 1024.)
            } else {
                format!("{mib:.0} MiB")
            };
        }
    }
    q
}
fn node_row(v: &Value) -> Vec<String> {
    vec![
        field(v, "/metadata/name"),
        status(v),
        field(v, "/status/nodeInfo/kubeletVersion"),
        field(v, "/status/allocatable/cpu"),
        memory_qty(v),
    ]
}
fn pod_row(v: &Value) -> Vec<String> {
    let terminating = v
        .pointer("/metadata/deletionTimestamp")
        .and_then(Value::as_str)
        .is_some();
    let states = v
        .pointer("/status/containerStatuses")
        .and_then(Value::as_array);
    let containers = v.pointer("/spec/containers").and_then(Value::as_array);
    let ready = states.map_or(0, |a| {
        a.iter()
            .filter(|c| c["ready"].as_bool() == Some(true))
            .count()
    });
    let total = containers.map_or_else(|| states.map_or(0, Vec::len), Vec::len);
    let restarts = states.map_or(0, |a| {
        a.iter()
            .filter_map(|c| c["restartCount"].as_u64())
            .fold(0, u64::saturating_add)
    });
    let state = if terminating {
        "Terminating".into()
    } else {
        field(v, "/status/phase")
    };
    vec![
        field(v, "/metadata/namespace"),
        field(v, "/metadata/name"),
        state,
        format!("{ready}/{total}"),
        restarts.to_string(),
        field(v, "/spec/nodeName"),
    ]
}
fn read(
    api: &Api,
    header: &[u8],
    path: &str,
    row: fn(&Value) -> Vec<String>,
    deadline: Instant,
) -> Result<(Vec<Vec<String>>, bool)> {
    let mut rows = vec![];
    let mut cont = String::new();
    for _ in 0..PAGES {
        let left = deadline.saturating_duration_since(Instant::now()).as_secs();
        if left == 0 {
            return Err("Cluster snapshot exceeded its time budget");
        }
        let mut target = format!("{path}?limit={PAGE}");
        if !cont.is_empty() {
            target.push_str("&continue=");
            target.push_str(&encode(&cont));
        }
        let data = api.get(&target, header, left.min(5))?;
        let items = data["items"].as_array().ok_or("Invalid Kubernetes list")?;
        let allowed = (PAGES * PAGE).saturating_sub(rows.len());
        rows.extend(items.iter().take(allowed).map(row));
        let next = data
            .pointer("/metadata/continue")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if items.len() > allowed {
            return Ok((rows, true));
        }
        if next.is_empty() {
            return Ok((rows, false));
        }
        if next.len() > 4096 || next == cont {
            return Err("Invalid Kubernetes continuation");
        }
        cont = next.into();
    }
    Ok((rows, true))
}
pub(super) fn collect() -> Result<Sample> {
    let Some(api) = Api::configured("KENNITORING_K3S")? else {
        return Ok(Sample::Note(local_hint().unwrap_or(
            "No local K3s marker. Connect a cluster with dedicated list-only credentials.",
        )));
    };
    let ns = env::var("KENNITORING_K3S_NAMESPACE").unwrap_or_else(|_| "default".into());
    if !namespace(&ns) {
        return Err("K3s namespace must be a Kubernetes namespace name or explicit *");
    }
    let pods = if ns == "*" {
        "/api/v1/pods".into()
    } else {
        format!("/api/v1/namespaces/{ns}/pods")
    };
    let header = api.header("Bearer ")?;
    let deadline = Instant::now() + Duration::from_secs(12);
    let (mut nodes, ncap) = read(&api, &header, "/api/v1/nodes", node_row, deadline)?;
    let (mut pods, pcap) = read(&api, &header, &pods, pod_row, deadline)?;
    nodes.sort_by(|a, b| a[0].cmp(&b[0]));
    pods.sort_by(|a, b| a[..2].cmp(&b[..2]));
    let ready = nodes.iter().filter(|r| r[1] == "Ready").count();
    let scope = if ns == "*" { "all namespaces" } else { &ns };
    let cap = if ncap || pcap {
        " · partial (read cap reached)"
    } else {
        ""
    };
    Ok(Sample::Data {
        summary: format!(
            "{ready}/{} nodes ready · {} {} · {scope}{cap}",
            nodes.len(),
            pods.len(),
            if pods.len() == 1 { "pod" } else { "pods" }
        ),
        tables: vec![
            Table {
                title: "Nodes",
                heads: &[
                    "Node",
                    "State",
                    "Kubelet",
                    "CPU allocatable",
                    "Memory allocatable",
                ],
                rows: nodes,
            },
            Table {
                title: "Pods",
                heads: &["Namespace", "Pod", "Phase", "Ready", "Restarts", "Node"],
                rows: pods,
            },
        ],
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn kube_stats() {
        assert_eq!(
            node_row(
                &json!({"metadata":{"name":"fake"},"status":{"conditions":[{"type":"Ready","status":"True"}],"allocatable":{"cpu":"2","memory":"4194304Ki"}}})
            ),
            ["fake", "Ready", "—", "2", "4.0 GiB"]
        );
        assert_eq!(
            pod_row(
                &json!({"metadata":{"namespace":"demo","name":"backend","deletionTimestamp":"x"},"spec":{"containers":[{},{}],"nodeName":"fake"},"status":{"phase":"Running","containerStatuses":[{"ready":true,"restartCount":2}]}})
            ),
            ["demo", "backend", "Terminating", "1/2", "2", "fake"]
        );
        assert_eq!(encode("a/b+%="), "a%2Fb%2B%25%3D");
        assert!(!namespace("default/pods"));
        assert!(namespace("a-team-1"));
    }
}
