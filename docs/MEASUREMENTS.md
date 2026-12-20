# Acceptance report · 2026-12-20

## What ran
Apple M2, 8 GiB unified memory; Darwin arm64/macOS 27.3. Native release binary (Rust 1.97.1) was opened in headless Google Chrome. The server and all test listeners used loopback; Docker Engine mock used a private temporary Unix socket. The real NUC, office systems, GitHub workflow and production deployment were **not** touched.

- `cargo fmt --check`, `cargo test --locked` (9 unit + 1 HTTP entrypoint on Mac), `cargo clippy --locked --all-targets -- -D warnings`: pass.
- ARM64 Mac release **1,017,936 bytes**, including the font and web assets. Standalone x86_64 Linux-musl release **1,244,400 bytes** cross-built on the Mac; Linux unit + integration tests compiled, and Linux Clippy also passed. No Linux emulator/Docker daemon on this Mac, so there is **no claim of live Linux/NUC test**. For a real runner, the PR/manual CI builds the image, tests HTTP using a synthetic mounted procfs, and checks container health without giving it any host privileges.
- `./run.sh` (including on the Mac's PATH with Homebrew rustup but no cargo shim) returned HTTP 200 and a real dashboard.
- `python3 tests/browser.py`: 1400px / 390px Chrome; one and only one of each heading; live host metrics, local font, no third-party requests; six synthetic Docker rows with correct CPU, port and memory; max **four** simultaneous stats GETs. Sorting, search/filter, filtered CSV download, table expansion / Escape, pause/resume, DOM cardinality, narrow-screen scroll and stale rows after socket loss passed. The local-only captures live in ignored `artifacts/desktop.png` and `artifacts/mobile.png`, so live system information is not committed.

## Same-machine comparison
30 one-second samples per program **after warm-up** with one active browser tab. Docker was deliberately pointed at the same missing local socket for both. Server process only: RSS via macOS ps; CPU time delta / wall time gives % of one logical CPU. Browser memory, build tools, startup transient, and all other processes excluded. One short sample run, not a long-term energy or production estimate.

| Server | Median RSS | Maximum sampled RSS | CPU time / wall | Avg. CPU (one core) |
|---|---:|---:|---:|---:|
| Original `32e10b3`, with Mac-only temperature shim | 125.83 MiB | 155.45 MiB | 1.86 s / 30.50 s | 6.10% |
| Final Rust release | **6.23 MiB** | **6.25 MiB** | **0.08 s / 30.60 s** | **0.26%** |

The unmodified baseline fails the system panel on macOS: psutil 7.2.2 has no `sensors_temperatures` on this OS. For a meaningful comparison the benchmark temporarily supplies an empty temperature dictionary only. No baseline file changed. Streamlit 1.68.0 / Python 3.13.18, repository requirements. Both programs sampled real CPU, memory, interfaces, disks, uptime and the missing-engine case; Docker-loaded NUC cost remains to be measured. Earlier Rust build requested full IOKit disk discovery on each tick (9.25 MiB / 2.79%); final Darwin collector instead uses BSD mount statistics and does not request hardware information it never displays.

Reproduce with a separate legacy checkout and isolated venv:
```sh
cargo build --release --locked
uv venv --python 3.13 artifacts/legacy-venv
uv pip install --python artifacts/legacy-venv/bin/python -r ../kennitoring/requirements.txt
python3 tests/benchmark.py --legacy ../kennitoring --venv artifacts/legacy-venv --seconds 30
```
## Home NUC · live rollout
The original Rust rollout used the existing [GitHub Actions workflow](https://github.com/efrom-K/kennitoring/actions/runs/50618391664). Browser checks on the live NUC observed host temperature, RAM, network and storage, and all 12 running Docker containers. The previous image was retained for rollback.

With one active browser tab, take five `docker stats --no-stream` samples of the monitor container before and after the rollout. Results from that host:

| Monitor | Typical memory (median) | Typical CPU (median) |
| :-- | --: | --: |
| Streamlit/Python | 174.40 MiB | 13.10% |
| Rust | 1.57 MiB | 0.36% |

This is a short container-level check, not Mac RSS or a long-duration workload benchmark. It was taken before optional VM/K3s integrations existed; do not treat it as the cost of polling enabled external providers. The existing NUC deployment and its network were not changed while developing them.
