#!/usr/bin/env python3
"""Prüft die Beschränkung des Dateizugriffs (src/sandbox.rs) am laufenden Helfer.

Aufruf: test/e2e-sandbox.py <programm>
Ein Ersatzprogramm für `tsp` läuft als Kind des Helfers und meldet, was es lesen und schreiben darf.
Mit SA_SANDBOX=off muss derselbe Zugriff gelingen, sonst prüft der Test nichts.
"""
import json, os, pathlib, socket, struct, subprocess, sys, tempfile, time

binary = os.path.realpath(sys.argv[1])

STUB = """#!/bin/sh
out="$SA_CONFIG_DIR/kind.txt"
[ -e "$out" ] && exit 0
{
  cat "$HOME/.ssh/id" >/dev/null 2>&1 && echo lesen-versteckt
  cat "$HOME/verweis/id" >/dev/null 2>&1 && echo lesen-verweis
  cat "$HOME/Videos/clip.ts" >/dev/null 2>&1 && echo lesen-video
  cat /etc/passwd >/dev/null 2>&1 && echo lesen-system
  ( : > "$HOME/Videos/neu" ) 2>/dev/null && echo schreiben-home
  ( : > /tmp/sa-sandbox-$$ ) 2>/dev/null && rm -f /tmp/sa-sandbox-$$ && echo schreiben-tmp
  ( : > "$SA_CONFIG_DIR/neu" ) 2>/dev/null && echo schreiben-eigen
  kill -0 "$SA_TEST_PID" 2>/dev/null && echo signal
} > "$out.neu"
mv "$out.neu" "$out"
"""


def play(port, url):
    """Öffnet eine Quelle über /ws; True, wenn der Helfer Ströme meldet."""
    s = socket.create_connection(("127.0.0.1", port), timeout=15)
    s.sendall((f"GET /ws HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
               "Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n").encode())
    f = s.makefile("rb")
    assert b"101" in f.readline()
    while f.readline().strip():
        pass
    body = json.dumps({"url": url, "analyze": True}).encode()
    head = bytes([0x81, 0x80 | 126]) + struct.pack(">H", len(body)) if len(body) > 125 else bytes([0x81, 0x80 | len(body)])
    s.sendall(head + b"\0\0\0\0" + body)  # Maske 0
    end = time.time() + 15
    while time.time() < end:
        op, n = f.read(2)
        n &= 0x7F
        if n > 125:
            n = int.from_bytes(f.read(2 if n == 126 else 8), "big")
        data = f.read(n)
        if op & 0xF == 1:
            kind = json.loads(data)["type"]
            if kind == "ready":
                time.sleep(1)
                return True
            if kind == "error":
                return False
    raise SystemExit(f"keine Antwort für {url}")


def run(sandbox):
    with tempfile.TemporaryDirectory() as tmp:
        home = pathlib.Path(tmp, "home")
        (home / "Videos").mkdir(parents=True)
        (home / ".ssh").mkdir()
        (home / ".ssh/id").write_text("geheim")
        (home / "verweis").symlink_to(home / ".ssh")
        clip = home / "Videos/clip.ts"
        subprocess.run(["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25", "-t", "3",
                        "-c:v", "libx264", "-preset", "ultrafast", str(clip)], check=True)
        (home / ".ssh/clip.ts").write_bytes(clip.read_bytes())
        tools = pathlib.Path(tmp, "tools")
        tools.mkdir()
        (tools / "tsp").write_text(STUB)
        (tools / "tsp").chmod(0o755)
        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            port = s.getsockname()[1]
        config = home / ".config/stream-analyzer"
        env = dict(os.environ, HOME=str(home), SA_CONFIG_DIR=str(config), SA_TSP=str(tools / "tsp"),
                   SA_SANDBOX=sandbox, SA_TEST_PID=str(os.getpid()))
        p = subprocess.Popen([binary, "helper", "--listen", f"127.0.0.1:{port}"], env=env,
                             stderr=subprocess.PIPE, text=True)
        try:
            for _ in range(100):
                try:
                    socket.create_connection(("127.0.0.1", port), 1).close()
                    break
                except OSError:
                    time.sleep(0.1)
            seen = {"video": play(port, str(clip)), "versteckt": play(port, str(home / ".ssh/clip.ts")),
                    "verweis": play(port, str(home / "verweis/clip.ts"))}
            child = set((config / "kind.txt").read_text().split())
        finally:
            p.terminate()
            log = p.communicate()[1]
        assert (config / "logs").is_dir(), log
        return seen, child, log


seen, child, log = run("off")
assert seen == {"video": True, "versteckt": True, "verweis": True}, (seen, log)
assert {"lesen-versteckt", "lesen-verweis", "schreiben-home", "schreiben-tmp"} <= child, child

seen, child, log = run("on")
if "kein Landlock" in log:
    raise SystemExit("Der Kernel bietet kein Landlock, Test nicht möglich")
assert seen == {"video": True, "versteckt": False, "verweis": False}, (seen, log)
assert child - {"signal"} == {"lesen-video", "lesen-system", "schreiben-eigen"}, child
print("Dateizugriff ok:", ", ".join(sorted(child)))
