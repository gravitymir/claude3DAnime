"""Отдаёт страницу анимации и принимает записанные ролики.

    python serve.py [порт]      (по умолчанию 9023)

GET  — файлы из этой папки; POST /save?name=clip.mp4 — тело запроса
пишется в recordings/clip.mp4 (имя без папок)."""
import http.server, os, shutil, subprocess, sys, urllib.parse

ROOT = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(ROOT, "recordings")


class H(http.server.SimpleHTTPRequestHandler):
    def __init__(self, *a, **k):
        super().__init__(*a, directory=ROOT, **k)

    def do_POST(self):
        u = urllib.parse.urlparse(self.path)
        q = urllib.parse.parse_qs(u.query)
        name = os.path.basename(q.get("name", ["clip"])[0]) or "clip"
        n = int(self.headers.get("Content-Length", 0))
        data = self.rfile.read(n) if n else b""
        os.makedirs(OUT, exist_ok=True)
        if u.path == "/save":                    # готовый ролик из MediaRecorder
            path = os.path.join(OUT, name)
            with open(path, "wb") as f:
                f.write(data)
            msg = path
        elif u.path == "/frame":                 # кадр покадрового рендера
            d = os.path.join(OUT, "_" + name)
            i = int(q.get("i", ["0"])[0])
            if i == 0:
                shutil.rmtree(d, ignore_errors=True)
            os.makedirs(d, exist_ok=True)
            with open(os.path.join(d, "%05d.jpg" % i), "wb") as f:
                f.write(data)
            msg = "ok"
        elif u.path == "/frames":                # пачка кадров: [4 байта длины][jpeg]...
            d = os.path.join(OUT, "_" + name)
            i = int(q.get("i", ["0"])[0])
            if i == 0:
                shutil.rmtree(d, ignore_errors=True)
            os.makedirs(d, exist_ok=True)
            p = 0
            while p + 4 <= len(data):
                L = int.from_bytes(data[p:p + 4], "big"); p += 4
                with open(os.path.join(d, "%05d.jpg" % i), "wb") as f:
                    f.write(data[p:p + L])
                p += L; i += 1
            msg = "ok %d" % i
        elif u.path == "/log":
            print("page:", data.decode("utf-8", "replace"), flush=True)
            msg = "ok"
        elif u.path == "/encode":                # кадры -> mp4 (H.264, 4:2:0 — открывается везде)
            d = os.path.join(OUT, "_" + name)
            fps = q.get("fps", ["60"])[0]
            path = os.path.join(OUT, name + ".mp4")
            r = subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-framerate", fps, "-i", os.path.join(d, "%05d.jpg"),
                                "-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "18", "-movflags", "+faststart", path],
                               capture_output=True, text=True)
            if r.returncode == 0:
                shutil.rmtree(d, ignore_errors=True)
                msg = path
            else:
                msg = "ffmpeg failed: " + r.stderr[-500:]
        else:
            self.send_error(404)
            return
        body = msg.encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/plain; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


if __name__ == "__main__":
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 9023
    print(f"http://127.0.0.1:{port}/", flush=True)
    http.server.ThreadingHTTPServer(("127.0.0.1", port), H).serve_forever()
