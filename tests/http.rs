use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    process::{Child, Command, Stdio},
};
struct Server {
    child: Child,
    addr: String,
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Server {
    fn start(mutate: impl FnOnce(&mut Command)) -> Self {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_kennitoring"));
        cmd.env("KENNITORING_BIND", "127.0.0.1:0")
            .env("DOCKER_HOST", "unix:///missing-kennitoring-test.sock")
            .stderr(Stdio::piped());
        mutate(&mut cmd);
        let mut child = cmd.spawn().unwrap();
        let line = BufReader::new(child.stderr.take().unwrap())
            .lines()
            .next()
            .unwrap()
            .unwrap();
        let addr = line.split_once("http://").unwrap().1.to_owned();
        Self { child, addr }
    }
    fn get(&self, method: &str, url: &str) -> String {
        let mut s = TcpStream::connect(&self.addr).unwrap();
        s.set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        write!(
            s,
            "{method} {url} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let mut b = String::new();
        s.read_to_string(&mut b).unwrap();
        b
    }
}
#[test]
fn web_entrypoint_and_no_engine() {
    let srv = Server::start(|_| {});
    let h = srv.get("GET", "/");
    for label in [
        "KENNITORING NODE",
        "SYSTEM RESOURCES",
        "NETWORK I/O",
        "STORAGE",
        "Live Update",
        "CONTAINERS (0)",
        "VIRTUALIZATION &amp; CLUSTER",
    ] {
        assert!(h.contains(label), "{label}")
    }
    assert!(srv.get("GET", "/healthz").ends_with("ok"));
    assert!(srv.get("GET", "/missing").starts_with("HTTP/1.1 404"));
    assert!(srv.get("POST", "/").starts_with("HTTP/1.1 405"));
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(
        srv.get("GET", "/fragment/containers")
            .contains("Docker unavailable")
    );
}
#[cfg(target_os = "linux")]
#[test]
fn external_procfs_real_http() {
    use std::{fs, path::PathBuf};
    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let name = format!("kennitoring-fixture-{pid}-{nanos}");
    let dir = Fixture(std::env::temp_dir().join(name));
    fs::create_dir_all(dir.0.join("net")).unwrap();
    fs::create_dir_all(dir.0.join("1/root/data")).unwrap();
    for (file, body) in [
        ("cpuinfo", "model name : CI-NUC"),
        ("stat", "cpu 100 0 0 100 0 0 0 0"),
        ("meminfo", "MemTotal: 1048576 kB\nMemAvailable: 524288 kB"),
        ("uptime", "7200.0 0.0"),
        (
            "net/dev",
            "en42: 1048576 0 0 0 0 0 0 0 2097152\nwg0: 1 0 0 0 0 0 0 0 2",
        ),
        ("1/mountinfo", "1 0 8:0 / /data rw - ext4 /dev/ci-disk rw"),
    ] {
        fs::write(dir.0.join(file), body).unwrap();
    }
    let srv = Server::start(|cmd| {
        cmd.env("PROCFS_PATH", &dir.0);
    });
    let h = srv.get("GET", "/");
    for needle in [
        "CI-NUC",
        "(0.50G / 1.00G)",
        "UPTIME 2H",
        "en42",
        "2.0M",
        "1.0M",
        "DSK ci-disk",
    ] {
        assert!(h.contains(needle), "{needle}")
    }
    assert!(!h.contains("wg0"));
    fs::write(dir.0.join("stat"), "cpu 150 0 0 150 0 0 0 0").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    assert!(
        srv.get("GET", "/fragment/system")
            .contains("|||||||||||||||</i>...............")
    );
}
