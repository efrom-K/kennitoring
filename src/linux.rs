use crate::metrics::*;
use std::os::unix::ffi::OsStrExt;
use std::{
    collections::BTreeMap,
    ffi::CString,
    fs,
    path::{Path, PathBuf},
};
fn read(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap_or_default()
}
pub fn ticks(text: &str) -> Option<(u64, u64)> {
    let mut v = text
        .lines()
        .find(|l| l.starts_with("cpu "))?
        .split_whitespace()
        .skip(1);
    let n: Vec<u64> = v
        .by_ref()
        .take(8)
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    if n.len() < 4 {
        return None;
    }
    let sum = n.iter().sum();
    let idle = n[3] + n.get(4).copied().unwrap_or(0);
    Some((sum, idle))
}
pub fn utilization(a: (u64, u64), b: (u64, u64)) -> Option<f64> {
    let t = b.0.checked_sub(a.0)?;
    percent(t.checked_sub(b.1.checked_sub(a.1)?)?, t)
}
pub fn memory(text: &str) -> (u64, u64, Option<f64>) {
    let m: BTreeMap<_, _> = text
        .lines()
        .filter_map(|line| {
            let (k, v) = line.split_once(':')?;
            Some((
                k,
                v.split_whitespace()
                    .next()?
                    .parse::<u64>()
                    .ok()?
                    .saturating_mul(1024),
            ))
        })
        .collect();
    let get = |k: &str| m.get(k).copied().unwrap_or(0);
    let total = get("MemTotal");
    let used =
        total.saturating_sub(get("MemFree") + get("Buffers") + get("Cached") + get("SReclaimable"));
    let available = m
        .get("MemAvailable")
        .copied()
        .unwrap_or(total.saturating_sub(used));
    let used = total.saturating_sub(available);
    (used, total, percent(used, total))
}
pub fn network(text: &str) -> BTreeMap<String, (u64, u64)> {
    text.lines()
        .filter_map(|l| {
            let (n, data) = l.rsplit_once(':')?;
            let n = n.trim();
            if !visible(n) {
                return None;
            }
            let v: Vec<_> = data.split_whitespace().collect();
            Some((
                n.to_owned(),
                (v.get(8)?.parse().ok()?, v.first()?.parse().ok()?),
            ))
        })
        .collect()
}
pub fn ram_type(s: &str) -> String {
    let mut ty = None;
    let mut speed = None;
    for b in s
        .split("\n\n")
        .filter(|b| b.contains("Memory Device") && !b.contains("No Module Installed"))
    {
        for l in b.lines() {
            let Some((k, v)) = l.trim().split_once(": ") else {
                continue;
            };
            if v == "Unknown" || v.is_empty() {
                continue;
            }
            match k {
                "Type" => {
                    ty.get_or_insert(v);
                }
                "Speed" => {
                    speed.get_or_insert(v);
                }
                _ => {}
            }
        }
    }
    [ty, speed]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
}
fn unescape(s: &str) -> String {
    s.replace("\\040", " ")
        .replace("\\011", "\t")
        .replace("\\012", "\n")
        .replace("\\134", "\\")
}
pub fn mounts(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let (a, b) = line.split_once(" - ")?;
            let mount = unescape(a.split_whitespace().nth(4)?);
            let dev = unescape(b.split_whitespace().nth(1)?);
            if !dev.starts_with("/dev/") || dev.contains("loop") || mount.contains("/snap/") {
                return None;
            }
            Some((dev, mount))
        })
        .collect()
}
fn disk_usage(p: &Path) -> Option<f64> {
    let p = CString::new(p.as_os_str().as_bytes()).ok()?;
    let mut out = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: p is NUL terminated and statvfs initializes out on success.
    let s = unsafe {
        if libc::statvfs(p.as_ptr(), out.as_mut_ptr()) != 0 {
            return None;
        };
        out.assume_init()
    };
    let used = s.f_blocks.saturating_sub(s.f_bfree) as u64;
    percent(used, used + s.f_bavail as u64)
}
fn temp_sensor(sys: &Path) -> Option<PathBuf> {
    let hw = sys.join("class/hwmon");
    for want in ["coretemp", "k10temp", "cpu_thermal", "acpitz"] {
        if let Ok(entries) = fs::read_dir(&hw) {
            for e in entries.flatten() {
                let p = e.path();
                if read(p.join("name")).trim() == want && p.join("temp1_input").is_file() {
                    return Some(p.join("temp1_input"));
                }
            }
        }
    }
    let tr = sys.join("class/thermal");
    for e in fs::read_dir(tr).ok()?.flatten() {
        let p = e.path();
        let ty = read(p.join("type")).trim().to_lowercase();
        if ["acpitz", "cpu-thermal", "cpu_thermal", "x86_pkg_temp"].contains(&ty.as_str()) {
            return Some(p.join("temp"));
        }
    }
    None
}
pub struct Collector {
    proc: PathBuf,
    model: String,
    dmi: String,
    last: Option<(u64, u64)>,
    sensor: Option<PathBuf>,
}
impl Collector {
    pub fn new() -> Self {
        let proc = std::env::var_os("PROCFS_PATH")
            .map(PathBuf::from)
            .unwrap_or_else(|| "/proc".into());
        let cpu = read(proc.join("cpuinfo"));
        let model = cpu
            .lines()
            .filter_map(|l| l.split_once(':'))
            .find(|(k, _)| matches!(k.trim(), "model name" | "Hardware" | "Model"))
            .map(|(_, v)| v.trim().to_owned())
            .unwrap_or_else(|| std::env::consts::ARCH.to_owned());
        let dmi = std::process::Command::new("timeout")
            .args(["5", "dmidecode", "-t", "memory"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| ram_type(&String::from_utf8_lossy(&o.stdout)))
            .unwrap_or_default();
        let last = ticks(&read(proc.join("stat")));
        let sensor = temp_sensor(Path::new("/sys"));
        Self {
            proc,
            model,
            dmi,
            last,
            sensor,
        }
    }
    pub fn sample(&mut self) -> Snapshot {
        let p = &self.proc;
        let now = ticks(&read(p.join("stat")));
        let cpu = self.last.zip(now).and_then(|(a, b)| utilization(a, b));
        self.last = now;
        let (used, total, ram_percent) = memory(&read(p.join("meminfo")));
        let mut disks = BTreeMap::new();
        let external = p != Path::new("/proc");
        let tab = read(p.join(if external {
            "1/mountinfo"
        } else {
            "self/mountinfo"
        }));
        for (dev, mount) in mounts(&tab) {
            if disks.contains_key(&dev) {
                continue;
            }
            let path = if external {
                p.join("1/root").join(mount.trim_start_matches('/'))
            } else {
                mount.into()
            };
            if let Some(n) = disk_usage(&path) {
                disks.insert(dev, n);
            }
        }
        Snapshot {
            model: self.model.clone(),
            ram_info: format!("{} {:.2}GB", self.dmi, total as f64 / GIB)
                .trim()
                .to_owned(),
            used,
            total,
            ram_percent,
            cpu,
            temp: self
                .sensor
                .as_ref()
                .and_then(|p| read(p).trim().parse::<f64>().ok())
                .map(|t| t / 1000.),
            uptime: read(p.join("uptime"))
                .split_whitespace()
                .next()
                .and_then(|s| s.split('.').next()?.parse().ok()),
            net: network(&read(p.join("net/dev"))),
            disks,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cpu_not_double_guest() {
        assert_eq!(ticks("cpu  10 2 3 55 5 1 1 0 7 0"), Some((77, 60)));
        assert_eq!(utilization((10, 5), (30, 15)), Some(50.));
        assert_eq!(utilization((11, 5), (10, 4)), None)
    }
    #[test]
    fn memory_fixture() {
        let (u, t, p) = memory(
            "MemTotal: 1000 kB\nMemFree: 100 kB\nMemAvailable: 400 kB\nBuffers: 50 kB\nCached: 150 kB\nSReclaimable: 10 kB",
        );
        assert_eq!((u, t, p), (600 * 1024, 1000 * 1024, Some(60.)))
    }
    #[test]
    fn nic_mount_dmi() {
        assert_eq!(
            network("eth0: 123 0 0 0 0 0 0 0 456 0\nlo: 1 2").get("eth0"),
            Some(&(456, 123))
        );
        assert_eq!(
            mounts(
                "1 2 8:1 / /My\\040Disk rw - ext4 /dev/sda1 rw\n3 2 7:0 / /snap/pkg rw - squashfs /dev/loop0 ro"
            ),
            [("/dev/sda1".into(), "/My Disk".into())]
        );
        assert_eq!(
            ram_type("Memory Device\n  Type: DDR4\n  Speed: 2666 MT/s"),
            "DDR4 2666 MT/s"
        );
    }
}
