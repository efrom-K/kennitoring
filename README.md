<div align="center">

# Kennitoring

**A small Rust dashboard for a host that has better things to do.**

CPU, memory, disks, network and Docker on one screen. Designed for a home lab, a NUC or any small Linux box. Also runs natively on macOS.

![Rust 1.88+](https://img.shields.io/badge/Rust-1.88%2B-b7410e) ![Platforms](https://img.shields.io/badge/platforms-Linux%20%7C%20macOS-30363d) [![License: MIT](https://img.shields.io/badge/license-MIT-3fb950)](LICENSE)

</div>

![Kennitoring’s dark, monospace dashboard showing system resources, network, storage and Docker containers with example data](assets/dashboard.png)

*The real dashboard renderer, populated with synthetic data. No live host information is shown.*

## What it does

- **Host at a glance:** CPU load, temperature where supported, memory, uptime, disk usage and network totals.
- **Docker without the CLI:** container status, published ports, CPU and RAM; search, sort, expand and export as CSV.
- **A calm background process:** one shared host sample per second and Docker sampling every five seconds, with at most four concurrent requests. Hidden tabs stop polling. You can pause live updates per tab.
- **One binary:** local HTML, CSS and JetBrains Mono are embedded. No Python, Streamlit or database at runtime.

## Get it running

With Rust 1.88 or later:

```sh
git clone https://github.com/efrom-K/kennitoring.git
cd kennitoring
./run.sh
```

Open **http://127.0.0.1:8050**. Docker is optional. On Linux, Kennitoring looks for the local Docker socket; on macOS, set `DOCKER_HOST` to your Docker Desktop socket if you use it.

For a trusted Linux Docker host, see the [Compose and security notes](docs/DEPLOYMENT.md) before running:

```sh
docker compose up -d --build
```

## Tests and measurements

### MacBook Air M2

**Current release candidate:** 14 Rust unit/HTTP checks, Clippy, and Chrome desktop/mobile scenarios. Read-only VM and cluster connectors also passed fixture tests for HTTPS trust, credential rotation, pagination, socket rediscovery and stale samples. No live hypervisor or Kubernetes cluster was used on the Mac.

**Earlier Python → Rust benchmark:** 30 seconds after warm-up, one open dashboard tab and no Docker daemon. These are server-process measurements, not browser usage.

| | Rust | Previous Python version |
| :-- | --: | --: |
| Median RSS | **6.23 MiB** | 125.83 MiB |
| Average CPU, as % of one logical core | **0.26%** | 6.10% |

The previous version needed an empty temperature response to run on macOS. See the [methodology and reproduction steps](docs/MEASUREMENTS.md) and [feature parity and limits](docs/PARITY.md).

### Home NUC (Linux)

**Current release candidate:** built and ran natively on the NUC in a temporary loopback-only container. HTTP health, host dashboard, and all 13 Docker rows matched the live daemon (12 existing containers plus the test). Libvirt and K3s were not detected on the host; Proxmox was not configured. Their real inventories were not tested there. The working service was left unchanged during the smoke test.

**Earlier Python → Rust benchmark:** with one active browser tab and 12 real containers after rollout, five samples of `docker stats` per release gave these medians:

| NUC container | Previous Python | Rust |
| :-- | --: | --: |
| Memory used | 174.40 MiB | **1.57 MiB** |
| CPU | 13.10% | **0.36%** |

This short benchmark predates the optional VM/K3s connectors. Docker memory accounting is separate from the Mac process RSS figures above.

## Virtual machines and K3s

The same dashboard detects local libvirt sockets and K3s installation markers. Read-only connectors show your QEMU guests, Proxmox VMs/LXC, and Kubernetes nodes and pods. No login or private Kubernetes configuration is discovered automatically. See [supported providers, setup and least privileges](docs/INFRASTRUCTURE.md).

![Synthetic VM and K3s preview](assets/infrastructure.png)

*Preview generated from the isolated test fixture; no real machine, VM, node or pod names are shown.*

## Develop

```sh
cargo fmt --check
cargo test --locked
cargo build --release --locked
```

Optional browser checks use Python Playwright and local Chrome: `python3 tests/browser.py` for Docker and `python3 tests/infrastructure.py` for VM/K3s (local fixtures; OpenSSL required for the TLS fixture).

[MIT](LICENSE). JetBrains Mono is bundled under the [SIL Open Font License](web/FONT-LICENSE.txt).
