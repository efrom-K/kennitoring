# Port acceptance matrix
Baseline: `32e10b3`, running code (`app.py`, `engine.py`, `config.py`, `styles.py`) takes precedence over aspirational README text. One browser dashboard, not a native desktop app. No login, persistent DB, alert hooks, time-series charts, remote control or multi-node panel in the original implementation.

| Original | Rust | Verification |
|---|---|---|
| CPU%, model, uptime, temperature | Linux procfs deltas, thermal runtime sensor; macOS native sysinfo for CPU+uptime | Raw counter fixtures; host browser smoke. Missing sensor is **—**, never 0 °C. |
| RAM%, used/total GiB; DIMM type & speed | procfs + optional bounded dmidecode; native macOS RAM. Blank unknown DMI fields | MemAvailable/cached pages and DMI fixtures. |
| Network TX/RX totals per NIC | Linux net/dev, Darwin cumulative counters | Same active prefix exclusion as engine: veth, br-, docker, lo, wg. Not the unused config tuple. |
| Disk usage per backing device | Linux mountinfo + statvfs, ignore loops/snaps and duplicate devices; BSD getfsstat on Mac | Escaped mount/loop fixtures, host display. PROCFS_PATH preserved. |
| Docker running list, status, public ports, CPU%, host-relative RAM%, MB | Read-only Engine GETs, removal of inactive_file, sorted names, max four outstanding stat calls, cached once for every viewer | Real binary + fake HTTP Engine via Unix socket in Chrome; includes unavailable/stale and malformed response handling. |
| Independent 1s system / 5s container cadence; sidebar Live Update checkbox initially on | Matching intervals per visible viewer; global shared caches; pause & resume without full-page app reruns | Browser request counting, DOM does not grow, tables sortable. |
| Dark wide dashboard, left System/Network + right Storage, containers below; original colors, typography, 30-char htop bars | Rust-rendered semantic HTML; original palette and locally bundled JetBrains Mono; one-column small screens | 1400px / 390px Chrome captures; original historical artwork retained unchanged. |
| Docker / port 8050 / host procfs | Multi-stage Docker build; same Compose workflow, environment and deployment entry. No push or live restart required for local testing. | Build Rust locally, Linux cross-check if available; validate production on Linux before rollout. |

No Windows collector is provided: the deployed baseline is Linux/NUC; the original unconditional Linux temperature API also prevents a working native macOS/Windows system panel. Native Mac is now supported; lack of a comparable sensor is displayed honestly. No fabricated history for the unused HISTORY_LIMIT. Both tables support sortable headings, row search, local CSV export and full-screen view.
