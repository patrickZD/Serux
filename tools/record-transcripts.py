"""Record terminal sessions through a pseudo terminal for the Serux emulator
evaluation (T8). Run inside WSL: python3 tools/record-transcripts.py <output-dir>

Every capture is sanitized before it is written: the machine's user name and
host name are replaced by a same-length placeholder so screen layout is kept,
and the output is scanned for anything that looks like an address or a path
from the host. A hit aborts the run and no file is kept.
"""

import fcntl
import os
import pty
import re
import select
import socket
import struct
import sys
import termios
import time

ROWS, COLS = 24, 80
OUT = sys.argv[1]
WORK = "/tmp/srx-work"
os.makedirs(OUT, exist_ok=True)
os.makedirs(WORK, exist_ok=True)
os.makedirs(WORK + "/home", exist_ok=True)


def run(argv, steps, settle=0.6):
    """Run argv in a 80x24 pty. steps is a list of (delay_seconds, bytes)."""
    pid, fd = pty.fork()
    if pid == 0:
        fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", ROWS, COLS, 0, 0))
        env = {
            "TERM": "xterm-256color",
            "LANG": "C.UTF-8",
            "HOME": WORK + "/home",
            "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
            "COLUMNS": str(COLS),
            "LINES": str(ROWS),
        }
        os.chdir(WORK)
        os.execvpe(argv[0], argv, env)
    data = bytearray()

    def pump(seconds):
        end = time.time() + seconds
        while time.time() < end:
            ready, _, _ = select.select([fd], [], [], 0.05)
            if fd in ready:
                try:
                    chunk = os.read(fd, 65536)
                except OSError:
                    return False
                if not chunk:
                    return False
                data.extend(chunk)
        return True

    pump(settle)
    for delay, keys in steps:
        if not pump(delay):
            break
        if keys:
            os.write(fd, keys)
    pump(settle)
    try:
        os.kill(pid, 9)
    except ProcessLookupError:
        pass
    os.waitpid(pid, 0)
    return bytes(data)


def sanitize(raw):
    names = {os.environ.get("USER", ""), socket.gethostname(), "patrick"}
    for name in names:
        if len(name) >= 3:
            raw = raw.replace(name.encode(), b"fae-usr"[: len(name)].ljust(len(name), b"_"))
    return raw


FORBIDDEN = [
    (re.compile(rb"\b\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3}\b"), "IPv4 address"),
    (re.compile(rb"(?i)\b[0-9a-f]{2}(:[0-9a-f]{2}){5}\b"), "MAC address"),
    (re.compile(rb"/mnt/"), "host path"),
    (re.compile(rb"(?i)patrick|55460|users[\\/]"), "user or host name"),
    (re.compile(rb"(?i)\bpassw(or)?d|secret|token|api[_-]?key"), "credential word"),
]


def check(name, raw):
    for pattern, what in FORBIDDEN:
        m = pattern.search(raw)
        if m:
            sys.exit("REFUSED %s: %s found near %r" % (name, what, raw[max(0, m.start() - 20): m.end() + 20]))


def save(name, raw):
    raw = sanitize(raw)
    check(name, raw)
    with open(os.path.join(OUT, name), "wb") as f:
        f.write(raw)
    print("%-28s %6d bytes" % (name, len(raw)))


# Inputs the programs will read. Plain text, nothing personal.
with open(WORK + "/notes.txt", "w", encoding="utf-8") as f:
    f.write("serux fixture line one\nsecond line\n")
with open(WORK + "/cjk.txt", "w", encoding="utf-8") as f:
    f.write("设备名称：测试板\n温度：45℃ 状态：正常\nabc中文def\n")
with open(WORK + "/progress.py", "w", encoding="utf-8") as f:
    f.write(
        "import sys\n"
        "for i in range(0, 101, 20):\n"
        "    bar = '#' * (i // 5) + ' ' * (20 - i // 5)\n"
        "    sys.stdout.write('\\r[%s] %3d%%' % (bar, i))\n"
        "    sys.stdout.flush()\n"
        "sys.stdout.write('\\ndone\\n')\n"
    )

# 1. vim: open a file, type a word, quit without saving.
save(
    "vim_open_exit.bin",
    run(
        ["vim", "-u", "NONE", "-N", "notes.txt"],
        [(0.6, b"ihello "), (0.3, b"\x1b"), (0.3, b":q!\r")],
    ),
)

# 2. htop: one full screen, then quit.
save("htop_one_screen.bin", run(["htop"], [(1.5, b"q")], settle=1.0))

# 3. progress bar redrawn with carriage returns.
save("progress_bar_cr.bin", run(["python3", "progress.py"], []))

# 4. wide characters.
save("cjk_wide.bin", run(["cat", "cjk.txt"], []))
