mod docker;
mod infra;
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(all(test, not(target_os = "linux")), allow(dead_code))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
mod metrics;
mod view;
#[cfg(target_os = "linux")]
use linux::Collector;
#[cfg(target_os = "macos")]
use macos::Collector;
use metrics::*;
use std::{
    env,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tiny_http::{Header, Method, Response, Server};
struct System {
    collector: Collector,
    sample: Snapshot,
    at: Instant,
}
impl System {
    fn get(&mut self) -> &Snapshot {
        if self.at.elapsed() >= Duration::from_secs(1) {
            self.sample = self.collector.sample();
            self.at = Instant::now()
        }
        &self.sample
    }
}
#[derive(Default)]
struct Dock {
    rows: Vec<Container>,
    when: Option<Instant>,
    busy: bool,
    failed: bool,
    started: Option<Instant>,
}
fn container_html(d: &Arc<Mutex<Dock>>, total: u64) -> String {
    let mut cache = d.lock().unwrap();
    let due = cache
        .started
        .is_none_or(|t| t.elapsed() >= Duration::from_secs(5));
    if due && !cache.busy {
        cache.busy = true;
        cache.started = Some(Instant::now());
        let d = d.clone();
        std::thread::spawn(move || {
            let result = docker::collect(total);
            let mut c = d.lock().unwrap();
            match result {
                Ok(rows) => {
                    c.rows = rows;
                    c.failed = false
                }
                Err(_) => c.failed = true,
            }
            c.when = Some(Instant::now());
            c.busy = false;
        });
    }
    let note = if cache.when.is_none() {
        "Reading Docker…"
    } else if cache.failed && !cache.rows.is_empty() {
        "Docker unavailable · showing last sample"
    } else if cache.failed {
        "No containers found / Docker unavailable"
    } else {
        ""
    };
    view::containers(&cache.rows, note)
}
fn response(data: Vec<u8>, kind: &str, status: u16) -> Response<std::io::Cursor<Vec<u8>>> {
    let mut r = Response::from_data(data).with_status_code(status);
    for (k, v) in [
        ("Content-Type", kind),
        ("X-Content-Type-Options", "nosniff"),
        ("Referrer-Policy", "no-referrer"),
        (
            "Cache-Control",
            if kind.starts_with("text/html") {
                "no-store"
            } else {
                "no-cache"
            },
        ),
        (
            "Content-Security-Policy",
            "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; font-src 'self'; img-src 'self' data:; frame-ancestors 'none'; base-uri 'none'",
        ),
    ] {
        r.add_header(Header::from_bytes(k.as_bytes(), v.as_bytes()).unwrap())
    }
    r
}
fn main() {
    if let Err(e) = run() {
        eprintln!("Kennitoring: {e}");
        std::process::exit(1)
    }
}
fn run() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let addr = env::var("KENNITORING_BIND").unwrap_or_else(|_| "127.0.0.1:8050".into());
    let server = Server::http(&addr)?;
    let mut collector = Collector::new();
    std::thread::sleep(Duration::from_millis(250));
    let sample = collector.sample();
    let mut sys = System {
        collector,
        sample,
        at: Instant::now(),
    };
    let dock = Arc::new(Mutex::new(Dock::default()));
    let infrastructure = infra::Infrastructure::new();
    eprintln!("Kennitoring listening on http://{}", server.server_addr());
    for req in server.incoming_requests() {
        let html = "text/html; charset=utf-8";
        let get = req.method() == &Method::Get || req.method() == &Method::Head;
        let r = if !get {
            response(b"Method not allowed".to_vec(), "text/plain", 405)
        } else {
            match req.url().split('?').next().unwrap_or("") {
                "/" => {
                    let s = sys.get();
                    let h = view::page(
                        &view::system(s),
                        &container_html(&dock, s.total),
                        &infrastructure.render(),
                    );
                    response(h.into_bytes(), html, 200)
                }
                "/fragment/system" => response(view::system(sys.get()).into_bytes(), html, 200),
                "/fragment/containers" => response(
                    container_html(&dock, sys.sample.total).into_bytes(),
                    html,
                    200,
                ),
                "/fragment/infra" => response(infrastructure.render().into_bytes(), html, 200),
                "/healthz" | "/_stcore/health" => response(b"ok".to_vec(), "text/plain", 200),
                "/style.css" => response(
                    include_bytes!("../web/style.css").to_vec(),
                    "text/css; charset=utf-8",
                    200,
                ),
                "/mono.ttf" => response(
                    include_bytes!("../web/jetbrains-mono.ttf").to_vec(),
                    "font/ttf",
                    200,
                ),
                "/live.js" => response(
                    include_bytes!("../web/live.js").to_vec(),
                    "text/javascript; charset=utf-8",
                    200,
                ),
                _ => response(b"Not found".to_vec(), "text/plain", 404),
            }
        };
        let _ = req.respond(r);
    }
    Ok(())
}
