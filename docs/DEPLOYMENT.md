# Deployment and trust boundary

## Native

`./run.sh` binds to `127.0.0.1:8050` by default. Change `KENNITORING_BIND` only if you intend to serve a trusted network. Kennitoring has no built-in authentication; do not expose it directly to the internet. Use a firewall and, when needed, an authenticated reverse proxy or private VPN.

## Docker Compose

```sh
docker compose up -d --build
curl -fsS http://127.0.0.1:8050/healthz
```

The included profile is intended for a dedicated trusted host. It uses host networking, binds port 8050 on all IPv4 interfaces, runs privileged, and mounts the host Docker socket. Restrict access at the host before enabling this profile. If using a local reverse proxy, set `KENNITORING_BIND=127.0.0.1:8050` explicitly in the Compose service. A read-only filesystem mount of a Docker socket does **not** make the API read-only. Kennitoring itself reads the engine; prefer a restricted GET-only proxy if you do not need a raw socket. Do not grant privileges just to show an optional temperature or RAM field.

In host mode `PROCFS_PATH=/host/proc` points the Linux collector at the host's metrics. Its disk collector resolves mount points via the mounted host root; mounts it cannot inspect are skipped. Temperature and RAM hardware fields depend on the machine and permissions. Missing sensors are shown as unavailable.

## Docker Engine connection

The default is `unix:///var/run/docker.sock`. For Docker Desktop, use the actual Unix socket via `DOCKER_HOST`. A `tcp://` endpoint requires curl; for TLS validation set `DOCKER_TLS_VERIFY` and provide `ca.pem`, `cert.pem` and `key.pem` under `DOCKER_CERT_PATH`. Never publish an unauthenticated daemon endpoint. With Docker Desktop the monitored host's RAM and the Docker VM's RAM are separate.

## Project CI

The existing self-hosted GitHub Actions workflow deploys pushes to `main` to the home server. Builds use the default isolated network without a BuildKit host-network entitlement; the runtime host network is independent. Validate changes before merging. For rollbacks use the prior verified image or revert the release commit through the same deployment process. Build and CI outputs are not committed.
