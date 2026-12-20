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

## How light is it?

One 30-second test on a MacBook Air M2, after warm-up, one open dashboard tab, no Docker daemon. These are server-process measurements, not browser usage or a production estimate.

| | Rust | Previous Python version |
| :-- | --: | --: |
| Median RSS | **6.23 MiB** | 125.83 MiB |
| Average CPU, as % of one logical core | **0.26%** | 6.10% |

The previous version needed an empty temperature response to run on macOS. See the [methodology and reproduction steps](docs/MEASUREMENTS.md) and [feature parity and limits](docs/PARITY.md).

## Home NUC: same host, before and after

With one active browser tab and 12 real Docker containers visible after rollout, five samples of `docker stats` per release gave these medians:

| NUC container | Previous Python | Rust |
| :-- | --: | --: |
| Memory used | 174.40 MiB | **1.57 MiB** |
| CPU | 13.10% | **0.36%** |

This is a short Docker measurement, not a long-term load test. It is separate from the Mac process RSS figures above.

## Virtual machines and K3s

The same dashboard detects local libvirt sockets and K3s installation markers. Read-only connectors show your QEMU guests, Proxmox VMs/LXC, and Kubernetes nodes and pods. No login or private Kubernetes configuration is discovered automatically. See [supported providers, setup and least privileges](docs/INFRASTRUCTURE.md).

## Develop

```sh
cargo fmt --check
cargo test --locked
cargo build --release --locked
```

The optional browser check uses Python Playwright and local Chrome against a mock Docker socket: `python3 tests/browser.py`.

[MIT](LICENSE). JetBrains Mono is bundled under the [SIL Open Font License](web/FONT-LICENSE.txt).
