"""Лента событий разработки платы - материал для мультика.

Сводит в один JSON:
  - историю git проекта (коммиты, какие из них меняли плату);
  - журналы сеансов Claude Code (~/.claude/projects/*/*.jsonl): ваши запросы, сообщения
    между сеансами, правки файлов, разводку и проверки, ошибки, коммиты и пуши, показанные
    вам файлы, пересказы при сжатии переписки.

В ленту попадает только то, что касается проекта: ход сеанса (от запроса до следующего
запроса) берётся, если в нём трогали путь с --match; события инструментов - только если в
их команде есть --match.

Почта вырезается. Остальное (ваши реплики дословно, пути) остаётся: лента лежит в out/,
который не попадает в git. Для публичного ролика подписи отбирать руками.

    python timeline/build_timeline.py --repo C:/Users/gravi/Documents/rust/drain_watcher
    python timeline/build_timeline.py --repo ... --glb          # ещё и плата в 3D на каждую версию
"""
import argparse, glob, json, os, re, subprocess, sys, tempfile, shutil
from datetime import datetime, timezone

HERE = os.path.dirname(os.path.abspath(__file__))
for _s in (sys.stdout, sys.stderr):                 # консоль Windows - не UTF-8
    try:
        _s.reconfigure(encoding="utf-8", errors="replace")
    except AttributeError:
        pass
EMAIL = re.compile(r"[\w.+-]+@[\w-]+\.[\w.-]+")


def clean(s, n=None):
    s = EMAIL.sub("<почта>", s or "").strip()
    return s if n is None or len(s) <= n else s[: n - 1] + "…"


def git(repo, *a):
    return subprocess.run(["git", "-C", repo, *a], capture_output=True, text=True,
                          encoding="utf-8", errors="replace").stdout


# ---------------------------------------------------------------- git
def git_commits(repo, pcb):
    out = git(repo, "log", "--reverse", "--format=%x1e%H%x1f%aI%x1f%an%x1f%s%x1f%b", "--name-only")
    commits = []
    for rec in out.split("\x1e")[1:]:
        head, _, files = rec.partition("\n")
        parts = head.split("\x1f")
        h, date, author, subj = parts[:4]
        # тело коммита идёт в последнем поле до конца заголовка, имена файлов - после пустой строки
        tail = (parts[4] if len(parts) > 4 else "") + "\n" + files
        names = tail.split("\n\n")[-1].splitlines() if "\n\n" in tail else files.splitlines()
        names = [l.strip() for l in names if l.strip()]
        commits.append({"hash": h, "short": h[:7], "t": iso(date), "author": author,
                        "subject": subj, "files": len(names),
                        "board_changed": pcb in names,
                        "areas": sorted({n.split("/")[0] if "/" in n else "." for n in names})})
    return commits


def iso(s):
    d = datetime.fromisoformat(s.replace("Z", "+00:00"))
    return d.astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%f")[:-3] + "Z"


# ---------------------------------------------------------------- журналы
PEER = re.compile(r'<cross-session-message[^>]*from-name="([^"]*)"[^>]*>(.*?)</cross-session-message>', re.S)
ROUTE = re.compile(r"complete: цепей (\d+), дорожек (\d+), via (\d+), ([\d.]+) с")
DRC = re.compile(r"Found (\d+) DRC violations")
UNC = re.compile(r"Found (\d+) unconnected (?:pads|items)")
SILK = re.compile(r"надписей: (\d+) \| текст-текст: (\d+) \| поверх пада: (\d+)")
BREAK = re.compile(r"несвязных цепей: (\d+)")
HASH = re.compile(r"^\[?(?:\w+ )?([0-9a-f]{7,})\]? ", re.M)


def question(text):
    """Вопрос в конце ответа Клода (последнее предложение с «?» в последних 400 знаках) или пусто."""
    tail = re.sub(r"```.*?```", " ", text or "", flags=re.S)[-400:]
    qs = re.findall(r"[^.!?\n]*\?", tail)
    return clean(qs[-1].strip(" *-"), 300) if qs else ""


def text_of(content):
    if isinstance(content, str):
        return content
    out = []
    for x in content or []:
        if isinstance(x, dict) and x.get("type") == "text":
            out.append(x.get("text", ""))
    return "\n".join(out)


def result_text(content):
    if isinstance(content, str):
        return content
    out = []
    for x in content or []:
        if isinstance(x, dict) and x.get("type") == "text":
            out.append(x.get("text", ""))
    return "\n".join(out)


def scan_session(path, match):
    """События одного журнала. Ход сеанса копится и сбрасывается в ленту, только если
    в нём трогали проект."""
    sess = {"id": None, "title": None, "first": None, "last": None, "cost_usd": None, "file": path}
    events, turn, turn_hit = [], [], False
    pending = {}                                   # tool_use_id -> (t, name, input)
    said = ""                                      # последний текст Клода в этом сеансе: был ли там вопрос

    def flush():
        nonlocal turn, turn_hit
        if turn_hit:
            events.extend(turn)
        else:
            events.extend(e for e in turn if e.get("tool_hit"))
        turn, turn_hit = [], False

    with open(path, encoding="utf-8", errors="replace") as f:
        for line in f:
            try:
                d = json.loads(line)
            except ValueError:
                continue
            ty = d.get("type")
            sid = d.get("sessionId")
            if sid and not sess["id"]:
                sess["id"] = sid
            if ty == "custom-title":
                sess["title"] = d.get("customTitle")
                continue
            if ty == "cost-state":
                sess["cost_usd"] = round(d.get("totalCostUSD", 0), 2)
                continue
            t = d.get("timestamp")
            if t:
                sess["first"] = sess["first"] or t
                sess["last"] = t
            if ty == "file-history-delta":
                p = d.get("trackingPath") or ""
                if match in p:
                    turn_hit = True
                    turn.append({"t": t, "kind": "edit", "file": p.split(match, 1)[1].lstrip("\\/").replace("\\", "/")})
                continue
            if d.get("isSidechain"):
                continue
            msg = d.get("message") or {}
            if ty == "user":
                c = msg.get("content")
                if d.get("isCompactSummary"):
                    turn.append({"t": t, "kind": "chapter", "text": clean(text_of(c), 6000)})
                    continue
                if isinstance(c, list) and any(isinstance(x, dict) and x.get("type") == "tool_result" for x in c):
                    for x in c:
                        if not (isinstance(x, dict) and x.get("type") == "tool_result"):
                            continue
                        tu = pending.pop(x.get("tool_use_id"), None)
                        if tu:
                            turn.extend(tool_events(t, tu, result_text(x.get("content")), match))
                    continue
                txt = text_of(c)
                peers = PEER.findall(txt)
                if peers:
                    flush()
                    for name, body in peers:
                        turn.append({"t": t, "kind": "peer", "from": name, "text": clean(body, 1500)})
                    continue
                origin = (d.get("origin") or {}).get("kind")
                body = txt.strip()
                if origin == "human" or (body and not body.startswith("<")):
                    body = re.sub(r"<system-reminder>.*?</system-reminder>", "", body, flags=re.S).strip()
                    if body:
                        flush()
                        ev = {"t": t, "kind": "request", "text": clean(body, 1500)}
                        q = question(said)
                        if q:
                            ev["asked"] = q                # развилка: Клод спросил, человек ответил
                        turn.append(ev)
                        said = ""
                continue
            if ty == "assistant":
                for x in msg.get("content") or []:
                    if isinstance(x, dict) and x.get("type") == "text" and x.get("text", "").strip():
                        said = x["text"]
                    if isinstance(x, dict) and x.get("type") == "tool_use":
                        inp = x.get("input") or {}
                        pending[x.get("id")] = (t, x.get("name"), inp)
                        if match in json.dumps(inp, ensure_ascii=False):
                            turn_hit = True
    flush()
    for e in events:
        e.pop("tool_hit", None)
    return sess, events


def tool_events(t_res, tu, res, match):
    t, name, inp = tu
    raw = json.dumps(inp, ensure_ascii=False)
    hit = match in raw
    out = []
    if name == "SendUserFile":
        out.append({"t": t, "kind": "show", "files": [os.path.basename(p) for p in inp.get("files", [])],
                    "text": clean(inp.get("caption", ""), 300), "tool_hit": False})
        return out
    if name == "AskUserQuestion":                  # вопрос с кнопками: ответ человека — тоже развилка
        qs = inp.get("questions") or [{}]
        picked = re.findall(r'"=\s*"(.*?)"(?:\s*(?:,|\.|$|\n|user notes))', res, flags=re.S)
        out.append({"t": t_res, "kind": "request", "asked": clean(qs[0].get("question", ""), 300),
                    "text": clean("; ".join(picked) if picked else res, 1500), "tool_hit": False})
        return out
    if name == "SendMessage":
        out.append({"t": t, "kind": "send", "to": inp.get("to", ""), "text": clean(inp.get("message", ""), 1500),
                    "tool_hit": False})
        return out
    if name not in ("Bash", "PowerShell") or not hit:
        return out
    cmd = inp.get("command", "")
    # «плата» - сам проект; «тест» - копии платы во временных папках (стресс-тесты kroute)
    # (по самой плате в команде: рендер в Temp настоящей платы - всё равно «плата»)
    tmp = re.compile(r"scratchpad|[\\/]Temp[\\/]|side-session-notes")
    pcbs = re.findall(r"[^\s\"']+\.kicad_pcb", cmd)
    in_repo = re.search(r"(?:\bcd|-C)\s+[\"']?[^\s\"';&]*" + re.escape(match) + r"(?![\w.-])", cmd)
    if pcbs:
        scope = "test" if all(tmp.search(p) for p in pcbs) else "board"
    else:                                   # check.sh в репозитории, вывод в файл во Temp - всё равно плата
        scope = "board" if in_repo or not tmp.search(cmd) else "test"
    # строки исходников (echo/print с той же фразой) - не события: так выглядит чтение check.sh
    res = "\n".join(l for l in res.splitlines() if not re.search(r"\becho\b|print\(|\"%|%[sd]", l))
    ev = lambda **k: out.append({"t": t_res, "tool_hit": True, "scope": scope, **k})
    for m in ROUTE.finditer(res):
        ev(kind="route", nets=int(m[1]), tracks=int(m[2]), vias=int(m[3]), seconds=float(m[4]))
    drc = [int(m[1]) for m in DRC.finditer(res)]
    unc = [int(m[1]) for m in UNC.finditer(res)]
    if drc or unc:
        ev(kind="check", drc=max(drc) if drc else None, unconnected=max(unc) if unc else None)
    for m in SILK.finditer(res):
        if int(m[2]) or int(m[3]):
            ev(kind="problem", what="шелкография", text="текст на тексте %s, поверх пада %s" % (m[2], m[3]))
    for m in BREAK.finditer(res):
        if int(m[1]):
            ev(kind="problem", what="разрыв", text="несвязных цепей: %s" % m[1])
    if "РАЗВОДКА НЕ УДАЛАСЬ" in res:
        ev(kind="problem", what="разводка", text="разводка не удалась")
    if drc and max(drc) > 0:
        rule = re.search(r"\[(\w+)\]: ([^\n]+)", res)
        ev(kind="problem", what="DRC", text="нарушений DRC: %d%s" % (max(drc), (" - " + rule[2]) if rule else ""))
    if "Traceback (most recent call last)" in res:
        last = [l for l in res.splitlines() if re.match(r"\w*(Error|Exception)\b", l.strip())]
        ev(kind="problem", what="ошибка", text=clean(last[-1] if last else "Traceback", 300))
    # коммит и пуш - только в репозитории проекта (не kroute и не другие репозитории)
    if in_repo and re.search(r"\bgit\b[^|;&]*\bcommit\b", cmd):
        h = re.search(r"\b([0-9a-f]{7})\b[^\n]*\n?", res)
        ev(kind="commit_cmd", hash=h[1] if h else None)
    if in_repo and re.search(r"\bgit\b[^|;&]*\bpush\b", cmd) and "rejected" not in res:
        ev(kind="push")
    if "export.sh" in cmd and "гербера:" in res:
        ev(kind="export")
    if re.search(r"(kicad-cli\S*\s+pcb\s+render|kroute(\.exe)?\s+render)", cmd):
        ev(kind="render")
    return out


# ---------------------------------------------------------------- плата в 3D
def board_glbs(repo, pcb, commits, outdir, kroute, style):
    os.makedirs(outdir, exist_ok=True)
    proj = os.path.dirname(pcb)
    for c in commits:
        if not c["board_changed"]:
            continue
        dst = os.path.join(outdir, c["short"] + ".glb")
        c["glb"] = os.path.relpath(dst, HERE).replace("\\", "/")
        if os.path.exists(dst):
            continue
        tmp = tempfile.mkdtemp(prefix="tl_")
        try:
            # плата и всё рядом с ней в этой версии (правила, проект, библиотека)
            arch = subprocess.run(["git", "-C", repo, "archive", c["hash"], proj], capture_output=True).stdout
            subprocess.run(["tar", "-x", "-C", tmp], input=arch, check=True)
            src = os.path.join(tmp, pcb)
            r = subprocess.run([kroute, "glb", src, "-o", dst, "--style", style], capture_output=True,
                               text=True, encoding="utf-8", errors="replace")
            ok = r.returncode == 0 and os.path.exists(dst)
            print("  плата %s %s: %s" % (c["short"], c["t"][:10], "ok" if ok else "не собралась"))
            if not ok:
                c["glb"] = None
                c["glb_error"] = clean((r.stderr or r.stdout).strip().splitlines()[-1] if (r.stderr or r.stdout).strip() else "?", 300)
        finally:
            shutil.rmtree(tmp, ignore_errors=True)


def newest_kroute():
    c = glob.glob(os.path.expanduser("~/Documents/rust/autorouter/target*/release/kroute.exe"))
    return max(c, key=os.path.getmtime) if c else "kroute"


# ---------------------------------------------------------------- сборка
def load_usage(path, events):
    """замеры лимитов из журнала строки состояния, в пределах истории: [мс, 5H %, WEEK %, сброс 5H, сброс WEEK] (проценты - израсходовано)"""
    ts = [e["t"] for e in events if e.get("t")]
    if not ts or not os.path.exists(path):
        return []
    t0 = datetime.fromisoformat(min(ts).replace("Z", "+00:00")).timestamp() - 7 * 86400
    t1 = datetime.fromisoformat(max(ts).replace("Z", "+00:00")).timestamp() + 3600
    out = []
    for line in open(path, encoding="utf-8"):
        try:
            r = json.loads(line)
        except ValueError:
            continue
        if t0 <= r.get("t", 0) <= t1:
            out.append([r["t"] * 1000, r.get("h5"), r.get("wk"), r.get("h5_reset"), r.get("wk_reset")])
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--repo", required=True, help="репозиторий проекта")
    ap.add_argument("--pcb", default="hardware/drain_watcher.kicad_pcb", help="плата, путь внутри репозитория")
    ap.add_argument("--match", default=None, help="что ищем в путях (по умолчанию - имя папки репозитория)")
    ap.add_argument("--projects", default=os.path.expanduser("~/.claude/projects"))
    ap.add_argument("--out", default=None)
    ap.add_argument("--usage", default=os.path.expanduser("~/.claude/usage-log.jsonl"),
                    help="журнал настоящих лимитов 5H/WEEK от строки состояния (~/.claude/usage_statusline.py)")
    ap.add_argument("--glb", action="store_true", help="собрать плату в 3D на каждую версию (kroute glb)")
    ap.add_argument("--kroute", default=None)
    ap.add_argument("--style", default="galv", help="стиль kroute: galv (папка boards/), иначе boards-<стиль>/")
    a = ap.parse_args()
    repo = os.path.abspath(a.repo)
    name = os.path.basename(repo.rstrip("\\/"))
    match = a.match or name
    out = a.out or os.path.join(HERE, "out", name + ".json")
    os.makedirs(os.path.dirname(out), exist_ok=True)

    commits = git_commits(repo, a.pcb)
    print("git: коммитов %d, плата менялась в %d" % (len(commits), sum(c["board_changed"] for c in commits)))

    sessions, events = {}, []
    files = sorted(glob.glob(os.path.join(a.projects, "*", "*.jsonl")))
    for p in files:
        with open(p, encoding="utf-8", errors="replace") as f:      # быстрый отсев
            if not any(match in l for l in f):
                continue
        s, ev = scan_session(p, match)
        if not ev:
            continue
        sid = s["id"] or os.path.basename(p)[:-6]
        rel = os.path.relpath(p, a.projects)
        old = sessions.get(sid)
        if old:                                    # тот же сеанс в двух папках проектов
            if (s["last"] or "") > (old["last"] or ""):
                old["title"] = s["title"] or old["title"]      # название - из более позднего файла
            old["first"] = min(x for x in (old["first"], s["first"]) if x)
            old["last"] = max(x for x in (old["last"], s["last"]) if x)
            old["files"].append(rel)
            old["cost_usd"] = round((old["cost_usd"] or 0) + (s["cost_usd"] or 0), 2)
        else:
            sessions[sid] = {k: s[k] for k in ("title", "first", "last", "cost_usd")}
            sessions[sid]["files"] = [rel]
        for e in ev:
            e["session"] = sid
        events.extend(ev)
        print("сеанс %s «%s»: событий %d" % (sid[:8], s["title"] or "?", len(ev)))

    # коммиты из git - главные вехи; кто коммитил - сеанс, чья команда git commit ближе всего
    cmds = [e for e in events if e["kind"] == "commit_cmd"]
    for c in commits:
        who = [e for e in cmds if e.get("hash") and c["hash"].startswith(e["hash"])]
        if not who:
            near = [e for e in cmds if abs(ts(e["t"]) - ts(c["t"])) < 180]
            who = sorted(near, key=lambda e: abs(ts(e["t"]) - ts(c["t"])))[:1]
        events.append({"t": c["t"], "kind": "commit", "scope": "board", "hash": c["short"], "text": c["subject"],
                       "board_changed": c["board_changed"], "session": who[0]["session"] if who else None})
    events = [e for e in events if e["kind"] != "commit_cmd"]
    events.sort(key=lambda e: (e["t"] or "", e["kind"] != "request"))
    # тот же вывод прочитан ещё раз (cat/tail файла с итогом) - одно событие
    last, uniq = {}, []
    for e in events:
        k = (e["session"], e["kind"], e.get("what"), e.get("text"), e.get("drc"), e.get("unconnected"),
             e.get("tracks"))
        if e["kind"] in ("problem", "check", "route") and k in last and ts(e["t"]) - last[k] < 300:
            continue
        last[k] = ts(e["t"])
        uniq.append(e)
    events = uniq

    if a.glb:
        board_glbs(repo, a.pcb, commits, os.path.join(os.path.dirname(out), "boards" if a.style == "galv" else "boards-" + a.style, name),
                   a.kroute or newest_kroute(), a.style)

    # версия платы на момент события - чтобы сцена знала, какую плату показывать
    bc = [c for c in commits if c["board_changed"]]
    for e in events:
        prev = [c for c in bc if c["t"] <= (e["t"] or "")]
        e["board"] = prev[-1]["short"] if prev else None

    kinds = {}
    for e in events:
        kinds[e["kind"]] = kinds.get(e["kind"], 0) + 1
    doc = {"usage": load_usage(a.usage, events), "project": name, "generated": datetime.now(timezone.utc).isoformat(timespec="seconds"),
           "match": match, "pcb": a.pcb, "sessions": sessions, "commits": commits,
           "counts": kinds, "events": events}
    json.dump(doc, open(out, "w", encoding="utf-8"), ensure_ascii=False, indent=1)
    print("событий %d: %s" % (len(events), ", ".join("%s %d" % kv for kv in sorted(kinds.items()))))
    print("->", out)


def ts(s):
    return datetime.fromisoformat(s.replace("Z", "+00:00")).timestamp()


if __name__ == "__main__":
    main()
