import psutil
import docker
import datetime
import os
import platform
import subprocess
import time
import threading
import concurrent.futures
import config

class MonitorEngine:
    def __init__(self):
        if os.environ.get('PROCFS_PATH'):
            psutil.PROCFS_PATH = os.environ.get('PROCFS_PATH')
        try:
            self.docker_client = docker.from_env()
        except:
            self.docker_client = None

        self._executor = concurrent.futures.ThreadPoolExecutor(max_workers=config.CONTAINER_STATS_WORKERS)
        self._container_cache = []
        self._container_cache_time = 0.0
        self._container_refresh_lock = threading.Lock()
        self._container_refresh_running = False
        self.cpu_model = self._detect_cpu_model()
        self.ram_info = self._detect_ram_info()

    def _detect_cpu_model(self):
        # Модель CPU не меняется за время работы — читаем один раз при старте.
        # PROCFS_PATH может указывать на /host/proc (см. docker-compose.yml),
        # чтобы читать реальные данные хоста, а не контейнера.
        procfs = getattr(psutil, 'PROCFS_PATH', '/proc')
        try:
            with open(os.path.join(procfs, 'cpuinfo')) as f:
                for line in f:
                    if line.lower().startswith('model name'):
                        return line.split(':', 1)[1].strip()
        except Exception:
            pass
        return platform.processor() or platform.machine() or "Unknown CPU"

    def _detect_ram_info(self):
        # Тип/частоту planok можно узнать только из DMI-таблиц (dmidecode) —
        # в /proc и psutil этих данных нет. Требует пакет dmidecode в образе
        # и privileged: true + смонтированный /sys (уже есть в docker-compose.yml).
        ram_type, ram_speed = self._dmidecode_memory()
        total_gb = psutil.virtual_memory().total / (1024**3)

        parts = [p for p in (ram_type, ram_speed) if p]
        parts.append(f"{total_gb:.2f}GB")
        return " ".join(parts)

    def _dmidecode_memory(self):
        try:
            out = subprocess.run(
                ['dmidecode', '-t', 'memory'],
                capture_output=True, text=True, timeout=5
            ).stdout
        except Exception:
            return None, None

        ram_type = None
        ram_speed = None
        for block in out.split('\n\n'):
            if 'Memory Device' not in block or 'No Module Installed' in block:
                continue
            for line in block.splitlines():
                line = line.strip()
                if line.startswith('Type:') and not ram_type:
                    t = line.split(':', 1)[1].strip()
                    if t and t != 'Unknown':
                        ram_type = t
                elif line.startswith('Speed:') and not ram_speed:
                    s = line.split(':', 1)[1].strip()
                    if s and s != 'Unknown':
                        ram_speed = s
            if ram_type and ram_speed:
                break
        return ram_type, ram_speed

    def get_system_metrics(self):
        vm = psutil.virtual_memory()
        temps = psutil.sensors_temperatures()
        
        core_temp = 0
        if 'coretemp' in temps:
            core_temp = temps['coretemp'][0].current
        elif 'acpitz' in temps:
            core_temp = temps['acpitz'][0].current
        
        net = {}
        try:
            for nic, stats in psutil.net_io_counters(pernic=True).items():
                if not nic.startswith(('veth', 'br-', 'docker', 'lo', 'wg')):
                    net[nic] = stats
        except: pass

        return {
            # interval=0.1 дает свежее значение CPU при каждом вызове
            "cpu": psutil.cpu_percent(interval=0.1),
            "temp": core_temp,
            "ram": vm.percent,
            "ram_used": vm.used / (1024**3),
            "ram_total": vm.total / (1024**3),
            "uptime": int((datetime.datetime.now() - datetime.datetime.fromtimestamp(psutil.boot_time())).total_seconds() // 3600),
            "disks": self._get_disks(),
            "net": net
        }

    def _get_disks(self):
        # Разные mountpoint'ы могут указывать на один и тот же физический диск
        # (особенно в контейнере) — дедуплицируем по device, а не по mountpoint
        disks = {}
        for p in psutil.disk_partitions():
            if 'loop' in p.device or '/snap/' in p.mountpoint:
                continue
            if p.device in disks:
                continue
            try:
                disks[p.device] = psutil.disk_usage(p.mountpoint)
            except OSError:
                continue
        return disks

    def get_container_details(self):
        # Никогда не блокирует вызывающий поток: даже полный сбор docker stats()
        # по всем контейнерам занимает несколько секунд (см. _refresh_container_cache),
        # а это дергается из Streamlit-фрагмента на UI-потоке. Отдаём то, что есть в
        # кеше (на самом первом вызове — пустой список), и в фоне обновляем его,
        # если он устарел.
        if not self.docker_client:
            return self._container_cache

        if time.time() - self._container_cache_time >= config.CONTAINER_REFRESH_INTERVAL:
            self._maybe_start_background_refresh()

        return self._container_cache

    def _maybe_start_background_refresh(self):
        with self._container_refresh_lock:
            if self._container_refresh_running:
                return
            self._container_refresh_running = True
        threading.Thread(target=self._refresh_container_cache, daemon=True).start()

    def _refresh_container_cache(self):
        try:
            cpu_count = psutil.cpu_count() or 1
            total_ram = psutil.virtual_memory().total
            try:
                containers = self.docker_client.containers.list()
            except Exception:
                return

            # docker stats() блокируется на ~1-2с (Docker сэмплит cgroup дважды),
            # поэтому опрашиваем контейнеры параллельно, а не последовательно
            futures = [self._executor.submit(self._fetch_container_detail, c, cpu_count, total_ram) for c in containers]
            results = [f.result() for f in futures]

            self._container_cache = sorted([d for d in results if d], key=lambda x: x['name'])
            self._container_cache_time = time.time()
        finally:
            with self._container_refresh_lock:
                self._container_refresh_running = False

    def _fetch_container_detail(self, c, cpu_count, total_ram):
        try:
            s = c.stats(stream=False)

            cpu_delta = s['cpu_stats']['cpu_usage']['total_usage'] - s['precpu_stats']['cpu_usage']['total_usage']
            sys_delta = s['cpu_stats']['system_cpu_usage'] - s['precpu_stats']['system_cpu_usage']

            cpu_pct = (cpu_delta / sys_delta) * cpu_count * 100.0 if sys_delta > 0 else 0.0

            ram_usage = s['memory_stats'].get('usage', 0)
            cache = s['memory_stats'].get('stats', {}).get('inactive_file', 0)
            ram_bytes = max(ram_usage - cache, 0)
            ram_mb = ram_bytes / (1024**2)
            ram_pct = (ram_bytes / total_ram) * 100.0 if total_ram else 0.0

            p_map = c.attrs.get('NetworkSettings', {}).get('Ports', {})
            ports = sorted({p_map[p][0]['HostPort'] for p in p_map if p_map[p]})
            port_str = ", ".join(ports) if ports else "-"

            return {
                "name": c.name,
                "status": c.status,
                "cpu_percent": round(cpu_pct, 1),
                "ram_mb": round(ram_mb),
                "ram_percent": round(ram_pct, 1),
                "port": port_str
            }
        except Exception:
            return None