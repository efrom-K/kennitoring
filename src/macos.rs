use crate::metrics::*;
use std::collections::BTreeMap;
use sysinfo::{Networks, System};
pub struct Collector {
    system: System,
    nets: Networks,
}
impl Collector {
    pub fn new() -> Self {
        let mut system = System::new();
        system.refresh_cpu_all();
        system.refresh_memory();
        Self {
            system,
            nets: Networks::new_with_refreshed_list(),
        }
    }
    pub fn sample(&mut self) -> Snapshot {
        self.system.refresh_cpu_usage();
        self.system.refresh_memory();
        self.nets.refresh(true);
        let total = self.system.total_memory();
        let used = self.system.used_memory();
        let mut s = Snapshot {
            model: self
                .system
                .cpus()
                .first()
                .map(|c| c.brand().to_owned())
                .unwrap_or_default(),
            ram_info: format!("{:.2}GB", total as f64 / GIB),
            cpu: Some(self.system.global_cpu_usage() as f64),
            ram_percent: percent(used, total),
            used,
            total,
            uptime: Some(System::uptime()),
            ..Default::default()
        };
        for (n, v) in &self.nets {
            if visible(n) {
                s.net
                    .insert(n.clone(), (v.total_transmitted(), v.total_received()));
            }
        }
        s.disks = disk_snapshot();
        s
    }
}

/// Darwin supplies all mount statistics in one BSD call; do not enumerate the
/// IOKit storage tree every second to collect drive kinds and I/O we never show.
fn disk_snapshot() -> BTreeMap<String, f64> {
    let mut out = BTreeMap::new();
    // SAFETY: null/zero is the sizing query; kernel returns the number of records.
    let count = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    if count <= 0 {
        return out;
    }
    let capacity = (count as usize).saturating_add(8).min(8192);
    let mut buf: Vec<libc::statfs> = Vec::with_capacity(capacity);
    // SAFETY: kernel writes no more than the supplied byte length. Set the
    // length only on success and never beyond the allocation.
    let used = unsafe {
        libc::getfsstat(
            buf.as_mut_ptr(),
            (capacity * std::mem::size_of::<libc::statfs>()) as libc::c_int,
            libc::MNT_NOWAIT,
        )
    };
    if used <= 0 {
        return out;
    }
    unsafe {
        buf.set_len((used as usize).min(capacity));
    }
    for m in &buf {
        let bytes: Vec<u8> = m
            .f_mntfromname
            .iter()
            .copied()
            .take_while(|b| *b != 0)
            .map(|c| c as u8)
            .collect();
        let name = String::from_utf8_lossy(&bytes);
        if !name.starts_with("/dev/") {
            continue;
        }
        let used = m.f_blocks.saturating_sub(m.f_bfree);
        if let Some(p) = percent(used, used.saturating_add(m.f_bavail)) {
            out.entry(name.into_owned()).or_insert(p);
        }
    }
    out
}
