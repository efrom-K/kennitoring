use crate::metrics::*;
use std::fmt::Write;
pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn bar(label: &str, v: Option<f64>, extra: &str) -> String {
    let (bars, pct) = if let Some(v) = v.filter(|v| v.is_finite()) {
        let n = (v.clamp(0., 100.) * 0.30) as usize;
        (
            format!("<i>{}</i>{}", "|".repeat(n), ".".repeat(30 - n)),
            format!("{v:.0}%"),
        )
    } else {
        (".".repeat(30), "—".into())
    };
    format!(
        "<div class='meter'><b>{}</b> <code aria-hidden='true'>[ {bars} ]</code> <strong>{pct}</strong> <small>{}</small></div>",
        escape(label),
        escape(extra)
    )
}
fn tools(id: &str, title: &str) -> String {
    format!(
        "<div class='tools' data-for='{id}'><input type='search' aria-label='Search {title}' placeholder='Search…'><button type='button' data-action='csv'>CSV</button><button type='button' data-action='expand'>Expand</button></div>"
    )
}
pub fn system(s: &Snapshot) -> String {
    let uptime = s
        .uptime
        .map(|t| format!("{}H", t / 3600))
        .unwrap_or_else(|| "—".into());
    let temp = s
        .temp
        .map(|t| format!("{t:.0}°C"))
        .unwrap_or_else(|| "—".into());
    let mut h = format!(
        "<div class='left'><section><h2>SYSTEM RESOURCES</h2><p>CPU: {} · UPTIME {uptime} · TEMP {temp}</p><p>RAM: {}</p>{}{}</section><section id='network'><h2>NETWORK I/O</h2>",
        escape(&s.model),
        escape(&s.ram_info),
        bar("CPU", s.cpu, ""),
        bar(
            "MEM",
            s.ram_percent,
            &format!(
                "({:.2}G / {:.2}G)",
                s.used as f64 / GIB,
                s.total as f64 / GIB
            )
        )
    );
    if s.net.is_empty() {
        h.push_str("<p>No active network interfaces</p>")
    } else {
        h.push_str(&tools("network-table", "interfaces"));
        h.push_str("<div class='table-scroll'><table id='network-table'><thead><tr>");
        for field in ["NIC", "TX", "RX"] {
            write!(
                h,
                "<th scope='col'><button type='button' class='sort'>{field}</button></th>"
            )
            .unwrap();
        }
        h.push_str("</tr></thead><tbody>");
        for (n, (tx, rx)) in &s.net {
            write!(
                h,
                "<tr><td>{}</td><td data-key='{tx}'>{:.1}M</td><td data-key='{rx}'>{:.1}M</td></tr>",
                escape(n),
                *tx as f64 / MIB,
                *rx as f64 / MIB
            )
            .unwrap();
        }
        h.push_str("</tbody></table></div>")
    }
    h.push_str("</section></div><section class='storage'><h2>STORAGE</h2>");
    if s.disks.is_empty() {
        h.push_str("<p>No disks detected</p>")
    } else {
        for (d, v) in &s.disks {
            h.push_str(&bar(
                &format!("DSK {}", d.rsplit('/').next().unwrap_or(d)),
                Some(*v),
                "",
            ));
        }
    }
    h.push_str("</section>");
    h
}
pub fn containers(rows: &[Container], state: &str) -> String {
    let mut h = format!("<h2>CONTAINERS ({})</h2>", rows.len());
    if !state.is_empty() {
        write!(h, "<p class='status'>{}</p>", escape(state)).unwrap()
    }
    if rows.is_empty() {
        if state.is_empty() {
            h.push_str("<p>No containers found / Docker unavailable</p>")
        }
        return h;
    }
    h.push_str(&tools("docker-table", "containers"));
    h.push_str("<div class='table-scroll'><table id='docker-table'><thead><tr>");
    for field in ["Status", "Container", "Port", "CPU", "RAM %", "RAM (MB)"] {
        write!(
            h,
            "<th scope='col'><button type='button' class='sort'>{field}</button></th>"
        )
        .unwrap()
    }
    h.push_str("</tr></thead><tbody>");
    for r in rows {
        let (status, dot) = if r.running {
            ("running", "🟢")
        } else {
            ("not running", "⚫")
        };
        write!(h,"<tr><td data-key='{status}' aria-label='{status}'>{dot}</td><td>{}</td><td>{}</td>{}{}<td data-key='{:.2}'>{:.0} MB</td></tr>",escape(&r.name),escape(&r.port),progress(r.cpu),progress(r.ram_pct),r.ram_mb,r.ram_mb).unwrap();
    }
    h.push_str("</tbody></table></div>");
    h
}
fn progress(v: f64) -> String {
    format!(
        "<td data-key='{v:.3}'><div class='progress'><progress value='{:.2}' max='100' aria-label='Utilization'></progress><span>{v:.1}%</span></div></td>",
        v.clamp(0., 100.)
    )
}
pub fn page(system: &str, containers: &str, infra: &str) -> String {
    format!(
        r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta name="color-scheme" content="dark"><title>Kennitoring</title><link rel="icon" href="data:,"><link rel="stylesheet" href="/style.css"><script defer src="/live.js"></script></head><body><main><header><h1>KENNITORING NODE</h1><details id="settings"><summary>Settings</summary><div><label><input id="live" type="checkbox" checked> Live Update</label></div></details></header><div id="system" class="grid">{system}</div><section id="containers">{containers}</section><section id="infra">{infra}</section><p id="connection" role="status"></p></main></body></html>"#
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scale_and_injection() {
        let h = bar("<x>", Some(50.), "&");
        assert!(h.contains("|||||||||||||||</i>..............."));
        assert!(h.contains("&lt;x&gt;"));
        assert!(h.contains("&amp;"));
        assert!(bar("CPU", None, "").contains('—'));
    }
    #[test]
    fn empty() {
        assert!(system(&Snapshot::default()).contains("No disks detected"));
        assert!(containers(&[], "").contains("No containers found"));
    }
    #[test]
    fn table() {
        let h = containers(
            &[Container {
                name: "<script>".into(),
                cpu: 211.,
                ..Default::default()
            }],
            "",
        );
        assert!(h.contains("211.0%"));
        assert!(!h.contains("<script>"));
        assert!(h.contains("value='100.00'"));
    }
}
