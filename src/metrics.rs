use std::collections::BTreeMap;
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub model: String,
    pub ram_info: String,
    pub cpu: Option<f64>,
    pub ram_percent: Option<f64>,
    pub used: u64,
    pub total: u64,
    pub temp: Option<f64>,
    pub uptime: Option<u64>,
    pub disks: BTreeMap<String, f64>,
    pub net: BTreeMap<String, (u64, u64)>,
}
pub const GIB: f64 = 1_073_741_824.;
pub const MIB: f64 = 1_048_576.;
pub fn visible(n: &str) -> bool {
    !["veth", "br-", "docker", "lo", "wg"]
        .iter()
        .any(|p| n.starts_with(p))
}
pub fn percent(a: u64, b: u64) -> Option<f64> {
    (b > 0).then(|| 100. * a as f64 / b as f64)
}
#[derive(Clone, Debug, Default)]
pub struct Container {
    pub name: String,
    pub port: String,
    pub running: bool,
    pub cpu: f64,
    pub ram_pct: f64,
    pub ram_mb: f64,
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filters_and_rates() {
        for n in ["wg0", "br-ab", "veth123", "docker0", "lo0"] {
            assert!(!visible(n));
        }
        assert!(visible("en0"));
        assert!(visible("tun0"));
        assert_eq!(percent(1, 2), Some(50.));
        assert_eq!(percent(0, 0), None);
    }
}
