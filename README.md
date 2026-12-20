# Kennitoring
A real-time, read-only host and Docker dashboard for small Linux machines. Same **KENNITORING NODE** screen and 8050 port, now a self-contained Rust binary. Also runs natively on macOS, with no Python, Streamlit or database at runtime.

## Run locally
Requires Rust 1.88+. From this directory:

```sh
./run.sh                        # or cargo run --locked --release
# open http://127.0.0.1:8050
```

By default only loopback is bound. Set `KENNITORING_BIND` to an explicit address for a trusted LAN. There is no built-in authentication: do not expose this service to the public Internet. Embedded font, CSS and browser script work offline.

## Linux / Docker host
The existing `docker compose up -d --build` deployment keeps the host network, port, proc/sys mounts and optional DMI hardware detection. The image build downloads Rust crates, build/runtime images and Debian packages. Nothing here automatically modifies your running NUC. The existing main-branch push workflow **does deploy**. Validate the candidate first.

Use `PROCFS_PATH=/host/proc` for the host's Linux procfs and `/sys` for temperature. For host disk space in this mode the reader resolves mount points relative to `/host/proc/1/root`. Mounts the service cannot inspect are skipped. DMI fields require suitable permissions; don't grant broad privileges just to show a DIMM's speed. The existing privileged Compose profile should be trusted like a host administrator.

Docker is optional. Defaults to `unix:///var/run/docker.sock`. For Docker Desktop, if installed, point `DOCKER_HOST` to its actual Unix socket. Also supports `tcp://host:port`, and Docker TLS verification via `DOCKER_TLS_VERIFY` and `DOCKER_CERT_PATH/{ca,cert,key}.pem` (curl required **only** for TCP). The service never starts/stops containers, runs commands in them or writes to the engine. A raw Docker socket still confers full daemon privileges even mounted read-only; prefer a restricted GET-only socket proxy where available. Host RAM means RAM of the monitored system (for a native Mac with Docker Desktop this differs from Docker's Linux VM).

## Dashboard
Systems refresh once a second; per-container samples refresh in the background every five seconds with at most four concurrent requests. Each tick is shared, independent of the number of open clients. Open **Settings → Live Update** to pause just that tab. A hidden tab stops polling and catches up on return. Click a container table heading to sort. CPU can exceed 100% across multiple cores; the numerical value is preserved. Unavailable sensors show a dash. If Docker drops, the last good rows are marked stale.

## Checks
```sh
cargo fmt --check
cargo test --locked
cargo build --release --locked
# Optional end-to-end: Python playwright + local Google Chrome, no Docker daemon required
python3 tests/browser.py
```

See [parity & known limits](docs/PARITY.md) and [measurements](docs/MEASUREMENTS.md). Original fall-back revision: `32e10b3`. MIT; bundled font: [SIL Open Font License](web/FONT-LICENSE.txt).
