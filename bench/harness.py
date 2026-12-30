"""Shared measuring code. Every app, whatever its framework, goes through run_app()."""
import json, os, pathlib, re, shutil, signal, statistics, subprocess, tempfile, time

ROOT = pathlib.Path(__file__).resolve().parent.parent
COMP = ROOT / ".cache/compositor/usr"
PROBE = ROOT / "target/release/wlprobe"
MARKER = "00c853"  # every benchmark UI shows a solid block of this colour in its first real frame
WIN = (100, 100)  # window position on the virtual output
CLK = os.sysconf("SC_CLK_TCK")

SWAY_CONF = """
xwayland disable
output HEADLESS-1 mode --custom 1000x800@{hz}Hz position 0 0
default_border none
default_floating_border none
focus_follows_mouse no
for_window [app_id=".*"] floating enable, resize set 800 600, move position {x} {y}
for_window [title=".*"] floating enable, resize set 800 600, move position {x} {y}
seat seat0 hide_cursor when-typing enable
"""


class Compositor:
    """A private headless sway, so runs neither disturb nor depend on the desktop."""

    def __init__(self, hz=240):
        self.dir = pathlib.Path(tempfile.mkdtemp(prefix="palmor-bench-"))
        self.dir.chmod(0o700)
        conf = self.dir / "sway.conf"
        conf.write_text(SWAY_CONF.format(hz=hz, x=WIN[0], y=WIN[1]))
        self.env = {k: v for k, v in os.environ.items() if k not in ("DISPLAY", "WAYLAND_DISPLAY")}
        self.env.update(XDG_RUNTIME_DIR=str(self.dir))
        sway_env = dict(self.env, LD_LIBRARY_PATH=str(COMP / "lib"), WLR_BACKENDS="headless",
                        WLR_LIBINPUT_NO_DEVICES="1", WLR_RENDERER="gles2")
        self.log = open(self.dir / "sway.log", "w")
        self.sway = subprocess.Popen([COMP / "bin/sway", "-c", conf], env=sway_env,
                                     stdout=self.log, stderr=self.log)
        for _ in range(100):
            socks = [p for p in self.dir.glob("wayland-*") if not p.name.endswith(".lock")]
            if socks:
                break
            time.sleep(0.05)
        else:
            raise RuntimeError("sway did not start: " + (self.dir / "sway.log").read_text())
        self.env.update(WAYLAND_DISPLAY=socks[0].name, XDG_SESSION_TYPE="wayland",
                        XDG_CURRENT_DESKTOP="sway", GDK_BACKEND="wayland", QT_QPA_PLATFORM="wayland")
        self.probe = subprocess.Popen([PROBE], env=self.env, stdin=subprocess.PIPE,
                                      stdout=subprocess.PIPE, text=True)
        assert self.probe.stdout.readline().strip() == "ready"

    def send(self, line):
        self.probe.stdin.write(line + "\n")
        self.probe.stdin.flush()

    def read(self):
        return self.probe.stdout.readline().strip()

    def ask(self, line):
        self.send(line)
        return self.read()

    def shot(self, path):
        pathlib.Path(path).parent.mkdir(parents=True, exist_ok=True)
        self.ask(f"shot {path}")

    def close(self):
        self.probe.kill()
        self.sway.terminate()
        self.sway.wait(5)
        shutil.rmtree(self.dir, ignore_errors=True)

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()


def tree(pid):
    """pid and all of its descendants"""
    kids = {}
    for p in pathlib.Path("/proc").iterdir():
        if p.name.isdigit():
            try:
                ppid = int((p / "stat").read_text().rsplit(")", 1)[1].split()[1])
            except (OSError, IndexError):
                continue
            kids.setdefault(ppid, []).append(int(p.name))
    out, todo = [], [pid]
    while todo:
        cur = todo.pop()
        out.append(cur)
        todo += kids.get(cur, [])
    return out


def memory(pids):
    """Summed PSS (kB), split into anonymous and file-backed, plus VRAM from DRM fdinfo"""
    total = dict(pss=0, anon=0, file=0, vram=0)
    clients = {}
    for pid in pids:
        try:
            text = pathlib.Path(f"/proc/{pid}/smaps_rollup").read_text()
        except OSError:
            continue
        for key, name in (("pss", "Pss"), ("anon", "Pss_Anon"), ("file", "Pss_File")):
            m = re.search(rf"^{name}:\s+(\d+)", text, re.M)
            total[key] += int(m[1]) if m else 0
        try:
            fds = list(pathlib.Path(f"/proc/{pid}/fdinfo").iterdir())
        except OSError:
            continue
        for fd in fds:
            try:
                info = fd.read_text()
            except OSError:
                continue
            cid = re.search(r"drm-client-id:\s*(\d+)", info)
            mem = re.search(r"drm-(?:memory|total)-vram:\s*(\d+)", info)
            if cid and mem:
                clients[cid[1]] = max(clients.get(cid[1], 0), int(mem[1]))
    total["vram"] = sum(clients.values())
    return total


def cpu_seconds(pids):
    ticks = 0
    for pid in pids:
        try:
            f = pathlib.Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
            ticks += int(f[11]) + int(f[12])
        except OSError:
            pass
    return ticks / CLK


def stop(proc):
    if proc.poll() is None:
        os.killpg(proc.pid, signal.SIGTERM)
        try:
            proc.wait(3)
        except subprocess.TimeoutExpired:
            os.killpg(proc.pid, signal.SIGKILL)
            proc.wait()


def intervals_ms(reply):
    times = [int(t) for t in reply.removeprefix("frames=").split(",") if t]
    return [(b - a) / 1e6 for a, b in zip(times, times[1:])]


def run_app(comp, cmd, *, idle=0.0, click=None, clicks=0, scroll=0, animate=0, shot=None,
            env=None, cwd=None, timeout=20000, below=0, min_px=200, marker=MARKER):
    """Launch once and measure. Returns a dict of raw numbers; `error` is set on failure.

    `below`: a click is answered by the first change under this row of the window, so that the
    pressed look of the button itself does not count.
    """
    out = {}
    assert comp.ask(f"wait_color {marker} {min_px} {timeout}") == "armed"
    start = time.monotonic_ns()
    proc = subprocess.Popen(cmd, env={**comp.env, **(env or {})}, cwd=cwd, start_new_session=True,
                            stdout=subprocess.DEVNULL, stderr=subprocess.PIPE if shot else subprocess.DEVNULL)
    try:
        reply = comp.read()
        if reply == "timeout":
            out["error"] = "no first frame"
            return out
        stamps = dict(kv.split("=") for kv in reply.split())
        out["first_frame_ms"] = (int(stamps["t"]) - start) / 1e6
        if idle:
            half = idle / 2
            time.sleep(half)
            pids = tree(proc.pid)
            before = cpu_seconds(pids)
            time.sleep(half)
            pids = tree(proc.pid)
            out["idle_cpu_pct"] = 100 * (cpu_seconds(pids) - before) / half
            out["memory_kb"] = memory(pids)
            out["processes"] = len(pids)
        if clicks:
            time.sleep(0.3)
            comp.ask(f"move {WIN[0] + click[0]} {WIN[1] + click[1]}")
            time.sleep(0.2)
            lat = []
            for _ in range(clicks):
                r = comp.ask(f"click_wait {WIN[0] + click[0]} {WIN[1] + click[1]} 1000"
                             + (f" {WIN[1] + below}" if below else ""))
                lat.append(int(r.split("=")[1]) / 1e6 if r != "timeout" else None)
                time.sleep(0.03)
            out["click_ms"] = lat
        if scroll:
            comp.ask(f"move {WIN[0] + 400} {WIN[1] + 300}")
            time.sleep(0.2)
            pids = tree(proc.pid)
            before = cpu_seconds(pids)
            out["scroll_interval_ms"] = intervals_ms(comp.ask(f"record {scroll} 15 8"))
            out["scroll_cpu_pct"] = 100 * (cpu_seconds(tree(proc.pid)) - before) / (scroll / 1000)
        if animate:
            pids = tree(proc.pid)
            before = cpu_seconds(pids)
            out["anim_interval_ms"] = intervals_ms(comp.ask(f"record {animate}"))
            out["anim_cpu_pct"] = 100 * (cpu_seconds(tree(proc.pid)) - before) / (animate / 1000)
        if shot:
            comp.shot(shot)
        return out
    finally:
        stop(proc)


def others_busy(seconds=2.0):
    """Percent of the whole CPU that is in use now, when nothing of ours is running"""
    def read():
        f = [int(x) for x in pathlib.Path("/proc/stat").read_text().split("\n")[0].split()[1:9]]
        return sum(f), f[3] + f[4]
    total, idle = read()
    time.sleep(seconds)
    total2, idle2 = read()
    return 100 * (1 - (idle2 - idle) / (total2 - total))


def wait_quiet(limit=8.0):
    """Wait until other programs leave the CPU alone, for the measurements of time"""
    told = False
    while (busy := others_busy()) > limit:
        if not told:
            print(f"  waiting: other programs use {busy:.0f}% of the CPU", flush=True)
            told = True
        time.sleep(5)
    return busy


def pct(values, q):
    values = sorted(v for v in values if v is not None)
    if not values:
        return None
    return values[min(len(values) - 1, round(q / 100 * (len(values) - 1)))]


def summary(values):
    values = [v for v in values if v is not None]
    if not values:
        return None
    return dict(n=len(values), median=statistics.median(values), min=min(values), max=max(values),
                p95=pct(values, 95), stdev=statistics.pstdev(values))


def machine():
    def sh(cmd):
        return subprocess.run(cmd, shell=True, capture_output=True, text=True).stdout.strip()
    return dict(
        cpu=sh("grep -m1 'model name' /proc/cpuinfo | cut -d: -f2"),
        gpu=sh("lspci | grep -Ei 'vga|3d' | head -1 | cut -d: -f3"),
        kernel=sh("uname -r"), os=sh(". /etc/os-release; echo $PRETTY_NAME"),
        governor=sh("cat /sys/devices/system/cpu/cpu0/cpufreq/scaling_governor"),
        mesa=sh("pacman -Q mesa | cut -d' ' -f2"), rustc=sh("rustc -V"),
        ram_kb=int(re.search(r"MemTotal:\s+(\d+)", pathlib.Path("/proc/meminfo").read_text())[1]),
        date=time.strftime("%Y-%m-%d %H:%M"),
    )


def write_json(path, data):
    path = pathlib.Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(data, indent=1, ensure_ascii=False) + "\n")
