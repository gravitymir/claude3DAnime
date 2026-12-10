"""Снять сценарий в mp4 без окна:

    python render.py scripts/demo.json [имя] [--fps 60] [--w 1280 --h 720] [--bg pcb|dark|green] [--glasses 0|1] [--jelly 0.5] [--octo] [--term]
                     [--commit b45a75c | --commit HEAD --repo путь_к_репозиторию]

Поднимает serve.py на свободном порту, открывает страницу в headless Chrome
(свой временный профиль — обычный Chrome пользователя не трогается), ждёт
recordings/<имя>.mp4 и закрывает браузер. Нужен ffmpeg в PATH."""
import argparse, os, shutil, socket, subprocess, sys, tempfile, threading, time, urllib.parse, http.server

ROOT = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, ROOT)
import serve  # noqa: E402

CHROMES = [r"C:\Program Files\Google\Chrome\Application\chrome.exe",
           r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"]
FFMPEG_DIR = r"C:\Users\gravi\ffmpeg\bin"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("script", help="сценарий .json или - (без сценария: например, лента из --q timeline=...)")
    ap.add_argument("name", nargs="?")
    ap.add_argument("--fps", type=int, default=60)
    ap.add_argument("--w", type=int, default=1280)
    ap.add_argument("--h", type=int, default=720)
    ap.add_argument("--bg", default="", help="pcb|dark|green; с платой (--q timeline=…) не нужен: pcb закрывает её")
    ap.add_argument("--timeout", type=float, default=900)
    ap.add_argument("--glasses", default="", help="0 = cool, 1 = star")
    ap.add_argument("--jelly", type=float, default=None)
    ap.add_argument("--octo", action="store_true", help="осьминожек на сцене")
    ap.add_argument("--term", action="store_true", help="терминальчик на сцене")
    ap.add_argument("--commit", default="", help="хэш коммита над осьминожком (или ref при --repo)")
    ap.add_argument("--dur", type=float, default=0, help="обрезать ролик на стольких секундах (без него — не длиннее 5 мин)")
    ap.add_argument("--q", action="append", default=[], help="ещё параметр страницы: --q timeline=timeline/out/x.json (можно несколько)")
    ap.add_argument("--gpu", action="store_true", help="рисовать на видеокарте, а не в SwiftShader (быстрее)")
    ap.add_argument("--repo", default="", help="git-репозиторий: --commit читается как ref и сокращается до 7 знаков")
    a = ap.parse_args()
    if shutil.which("ffmpeg") is None and os.path.isdir(FFMPEG_DIR):
        os.environ["PATH"] = FFMPEG_DIR + os.pathsep + os.environ["PATH"]
    name = a.name or os.path.splitext(os.path.basename(a.script))[0]
    rel = os.path.relpath(os.path.abspath(a.script), ROOT).replace("\\", "/")
    out = os.path.join(serve.OUT, name + ".mp4")
    if os.path.exists(out):
        os.remove(out)

    with socket.socket() as s:
        s.bind(("127.0.0.1", 0)); port = s.getsockname()[1]
    httpd = http.server.ThreadingHTTPServer(("127.0.0.1", port), serve.H)
    threading.Thread(target=httpd.serve_forever, daemon=True).start()

    params = {"render": name, "fps": a.fps, "w": a.w, "h": a.h}
    if a.bg: params["bg"] = a.bg
    if a.glasses: params["glasses"] = a.glasses
    if a.jelly is not None: params["jelly"] = a.jelly
    if a.octo: params["octo"] = 1
    if a.term: params["term"] = 1
    if a.commit:
        c = a.commit
        if a.repo:
            c = subprocess.run(["git", "-C", a.repo, "rev-parse", "--short=7", c], capture_output=True, text=True, check=True).stdout.strip()
        params["commit"] = c
    if a.dur: params["dur"] = a.dur
    for kv in a.q:
        k, _, v = kv.partition("="); params[k] = v
    if a.script != "-": params["scriptfile"] = rel
    q = urllib.parse.urlencode(params)
    url = f"http://127.0.0.1:{port}/index.html?{q}"
    exe = next(p for p in CHROMES if os.path.exists(p))
    prof = tempfile.mkdtemp(prefix="clawd-chrome-")
    cmd = [exe, "--headless=new", f"--user-data-dir={prof}", "--no-first-run", "--no-default-browser-check",
           *(["--use-angle=d3d11", "--enable-gpu"] if a.gpu else ["--enable-unsafe-swiftshader", "--use-angle=swiftshader"]),
           "--disable-background-timer-throttling",
           "--disable-renderer-backgrounding", f"--window-size={a.w},{a.h}", url]
    t0 = time.time()
    p = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        frames = os.path.join(serve.OUT, "_" + name)
        while time.time() - t0 < a.timeout:
            if os.path.exists(out) and not os.path.isdir(frames):
                print(out, "%.1f s" % (time.time() - t0)); return 0
            time.sleep(1)
        print("timeout"); return 1
    finally:
        p.kill(); httpd.shutdown()
        shutil.rmtree(prof, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
