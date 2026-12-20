# VM and cluster connectors

| Source | What is automatic? | What is displayed? |
| :-- | :-- | :-- |
| Linux guest markers | Known read-only DMI fields, on monitor startup | A VMware, Hyper-V, Xen, KVM or similar **guest marker**, not credentials, inventory or host health. |
| Local libvirt/QEMU | Read-only socket discovery at `/run/libvirt/{virtqemud,libvirt}-sock-ro` or `$XDG_RUNTIME_DIR/libvirt/`; `virsh` must be installed separately | Active and inactive guest domains, state, vCPU count and current balloon allocation when supplied. |
| Remote libvirt/QEMU | Off. Explicit trusted TLS address and existing client TLS setup | Same inventory over `qemu+tls` and an explicitly read-only connection. |
| Proxmox VE | Off. Explicit HTTPS origin, scoped API token and verified TLS | Visible QEMU VMs and LXC guests: host node, state, vCPU, memory and reported CPU %. |
| K3s / Kubernetes | Detects a local K3s containerd socket or known Linux installation files, **without** assuming that the API or cluster is healthy. Inventory needs explicit HTTPS and a dedicated token | Node Ready condition, kubelet version, allocatable resources; pods in the chosen namespace with phase, Ready counts, restarts and node. |

The browser polls the optional cards about every 15 s while Live Update is on and the tab is visible. The server coalesces requests across tabs and limits every provider independently. When a provider stops responding, the last good sample is marked **Stale**. Empty inventories and unavailable providers are distinct. Rows are bounded at 300 per table; Kubernetes lists are paged at 75 items, up to 4 pages per resource and a total time budget. A capped snapshot says **partial**. VMware/Hyper-V/Xen guest markers do **not** implement those products' external APIs. Runtime metrics still come from the original host sources, not every guest.

## Local and remote libvirt

Install your distro's non-daemon virsh client if needed and grant only access to the existing read-only socket. Kennitoring supplies `--readonly --connect qemu+unix://…` and calls `domstats` only. It never uses the default libvirt URI or falls back to a read-write socket. You can set `KENNITORING_LIBVIRT_SOCKET=/absolute/path/to/readonly.sock` and, for a user daemon, `KENNITORING_LIBVIRT_SCOPE=session`. For native Mac use an existing supported socket/client; the monitor will not install libvirt.

For remote TLS set `KENNITORING_LIBVIRT_TLS_ORIGIN=https://libvirt.example:16514`. This is just an origin literal: the transport is libvirt's `qemu+tls`, not HTTP. Configure the client certificate/CA and server monitor-only access through normal libvirt settings. Do not mix the local socket and remote TLS options.

Docker's default image has no libvirt client and does not mount any socket automatically. Build with `docker build --target libvirt -t kennitoring-libvirt .` for the optional client. Explicitly mount **only** the existing labeled read-only socket; never mount an entire libvirt control directory. If Docker binds a specific socket inode and the daemon replaces it, Docker may require remount/recreate; native path detection can rediscover without restarting Kennitoring.

See [virsh --readonly](https://www.libvirt.org/manpages/virsh.html), [libvirt URI syntax](https://www.libvirt.org/uri.html) and [monitor socket authentication](https://libvirt.org/auth.html).

## Proxmox VE

Set `KENNITORING_PVE_URL=https://proxmox.example:8006`, `KENNITORING_PVE_TOKEN_FILE=/absolute/path/to/token`, and optionally `KENNITORING_PVE_CA_FILE=/absolute/path/to/ca.pem` for a privately issued certificate. The token file must contain only `USER@REALM!TOKENID=SECRET` on a line. Choose a separate user and privilege-separated token with only `VM.Audit` for the guests/pool being monitored; do not grant root/operator rights. Confirm the permission of [GET /cluster/resources](https://pve.proxmox.com/pve-docs/api-viewer/index.html#/cluster/resources) for your version. See [Proxmox user management and API tokens](https://pve.proxmox.com/pve-docs/pveum.1.html).

## K3s

Set `KENNITORING_K3S_URL=https://k3s.example:6443`, `KENNITORING_K3S_TOKEN_FILE=/absolute/path/to/token`, optionally `KENNITORING_K3S_CA_FILE=/absolute/path/to/ca.pem` and `KENNITORING_K3S_NAMESPACE=your-namespace` (defaults to `default`). Use projected or short-lived dedicated service-account credentials. Do **not** mount the K3s admin kubeconfig, the bootstrap/server/agent join tokens, or the Kubernetes Secret store into Kennitoring. It never attempts to read those files.

For a real setup, have the cluster operator bind the credentials explicitly. Example: the dedicated service account is in `monitoring` (an existing namespace), and only pods in `default` are in scope. This is a sample manifest, never applied by the app:

```yaml
apiVersion: v1
kind: ServiceAccount
metadata:
  name: kennitoring
  namespace: monitoring
automountServiceAccountToken: false
---
apiVersion: rbac.authorization.k8s.io/v1
kind: ClusterRole
metadata: { name: kennitoring-nodes }
rules:
  - apiGroups: [""]
    resources: ["nodes"]
    verbs: ["list"]
---
apiVersion: rbac.authorization.k8s.io/v1
kind: ClusterRoleBinding
metadata: { name: kennitoring-nodes }
roleRef: { apiGroup: rbac.authorization.k8s.io, kind: ClusterRole, name: kennitoring-nodes }
subjects:
  - { kind: ServiceAccount, name: kennitoring, namespace: monitoring }
---
apiVersion: rbac.authorization.k8s.io/v1
kind: Role
metadata: { name: kennitoring-pods, namespace: default }
rules:
  - apiGroups: [""]
    resources: ["pods"]
    verbs: ["list"]
---
apiVersion: rbac.authorization.k8s.io/v1
kind: RoleBinding
metadata: { name: kennitoring-pods, namespace: default }
roleRef: { apiGroup: rbac.authorization.k8s.io, kind: Role, name: kennitoring-pods }
subjects:
  - { kind: ServiceAccount, name: kennitoring, namespace: monitoring }
```

For deliberately cluster-wide pod inventory, set the scope to `'*'` and replace the namespace-only role and binding with a separate ClusterRole and ClusterRoleBinding containing **only list pods**. Node/pod listing permission does not require Secrets, logs, pod exec, deployments, writes, port-forward or node administration. Use a protected token file or an explicitly mounted projected token, and verify rotation with your deployment. Kennitoring reopens the configured token file for each new snapshot and never places the token in process arguments, logs or browser markup. Pod and node names are still infrastructure data: keep the dashboard private.

See [K3s cluster access](https://docs.k3s.io/cluster-access), [RBAC](https://kubernetes.io/docs/reference/access-authn-authz/rbac/), [service accounts](https://kubernetes.io/docs/concepts/security/service-accounts/) and [Kubernetes list pagination](https://kubernetes.io/docs/reference/using-api/api-concepts/).

The HTTPS connectors require curl, verify certificates (system CA or explicit file), do not follow redirects and do not send credentials to a proxy. No endpoint is contacted until configured; mount only explicit connector files and pass only the chosen environment settings into a container. Test with `python3 tests/infrastructure.py` after building release: local TLS mock plus a libvirt CLI fixture, not a live Kubernetes cluster, Proxmox node or libvirt hypervisor.

## Verification

The M2 Chrome test used local TLS fixtures for Kubernetes and Proxmox and an isolated UNIX-socket fixture for virsh: authenticated reads, TLS rejection, pagination, token rotation, socket appearance without restart, stale rows after a 403 and mobile layout passed. Separately, a disposable NUC Docker candidate ran on loopback with capabilities dropped. Its system dashboard and health endpoint responded, and all 13 running Docker containers (including the candidate itself) matched the daemon. The NUC had no detected libvirt or K3s service and no configured Proxmox endpoint, so it validated the unconnected states rather than a live cluster or hypervisor.
