"""Drive gh-pr-viewer --demo in a pseudo-terminal and save each screen as HTML.

Usage: python3 shoot.py BINARY OUT_DIR   (needs `pip install pyte`)
render.js then turns the HTML into PNGs; run.sh does both.
"""
import os, pty, select, sys, time, fcntl, termios, struct, html
import pyte
BIN, OUT = sys.argv[1], sys.argv[2]
NAMED = {"black":"#484f58","red":"#ff7b72","green":"#3fb950","brown":"#d29922","yellow":"#d29922",
 "blue":"#58a6ff","magenta":"#bc8cff","cyan":"#39c5cf","white":"#b1bac4",
 "brightblack":"#6e7681","brightred":"#ffa198","brightgreen":"#56d364","brightbrown":"#e3b341",
 "brightyellow":"#e3b341","brightblue":"#79c0ff","brightmagenta":"#d2a8ff","brightcyan":"#56d4dd","brightwhite":"#ffffff"}
import pyte.graphics as _g
ANSI16 = list(_g.FG_BG_256[:16])
IDX = {h:n for h,n in zip(ANSI16, ["black","red","green","brown","blue","magenta","cyan","white",
  "brightblack","brightred","brightgreen","brightbrown","brightblue","brightmagenta","brightcyan","brightwhite"])}
FG, BG = "#e6edf3", "#0d1117"
def col(c, default):
    if c == "default": return default
    if c in NAMED: return NAMED[c]
    c = c.lower()
    if c in IDX: return NAMED[IDX[c]]
    return "#" + c if len(c) == 6 else default

class Term:
    def __init__(self, w, h, args):
        self.w, self.h = w, h
        self.pid, self.fd = pty.fork()
        if self.pid == 0:
            os.environ.update(TERM="xterm-256color", COLORTERM="truecolor")
            os.execv(BIN, [BIN] + args)
        fcntl.ioctl(self.fd, termios.TIOCSWINSZ, struct.pack("HHHH", h, w, 0, 0))
        self.screen = pyte.Screen(w, h); self.stream = pyte.ByteStream(self.screen)
        self.pump(1.0)
    def pump(self, t=0.35):
        end = time.time() + t
        while time.time() < end:
            r,_,_ = select.select([self.fd],[],[],0.03)
            if r:
                try: self.stream.feed(os.read(self.fd, 1 << 16))
                except OSError: return
    def send(self, b, t=0.35):
        os.write(self.fd, b if isinstance(b, bytes) else b.encode()); self.pump(t)
    def snap(self, name, title):
        s = self.screen; rows = []
        for y in range(self.h):
            line = s.buffer[y]; out = []; x = 0
            while x < self.w:
                ch = line[x]
                fg, bg = col(ch.fg, FG), col(ch.bg, BG)
                if ch.reverse: fg, bg = (bg if ch.bg != "default" else BG), (fg if ch.fg != "default" else FG)
                if s.cursor.y == y and s.cursor.x == x and not s.cursor.hidden:
                    fg, bg = BG, "#e6edf3"
                st = f"color:{fg};background:{bg};"
                if ch.bold: st += "font-weight:700;"
                if ch.underscore: st += "text-decoration:underline;"
                data = ch.data or " "
                out.append(f'<span style="{st}">{html.escape(data)}</span>')
                x += 1
                if x < self.w and line[x].data == "": x += 1  # wide char placeholder
            rows.append("".join(out))
        doc = f'''<!doctype html><meta charset=utf-8><style>
body{{margin:0;background:#010409;font-family:'DejaVu Sans Mono',monospace}}
.win{{display:inline-block;margin:18px;border-radius:10px;overflow:hidden;box-shadow:0 8px 30px #000a;border:1px solid #30363d}}
.bar{{background:#161b22;color:#8b949e;font:12px sans-serif;padding:7px 12px;border-bottom:1px solid #30363d}}
.dot{{display:inline-block;width:11px;height:11px;border-radius:6px;margin-right:6px}}
pre{{margin:0;padding:8px 10px;background:{BG};font-size:14px;line-height:18px;white-space:pre}}
</style><div class=win><div class=bar><span class=dot style=background:#ff5f57></span><span class=dot style=background:#febc2e></span><span class=dot style=background:#28c840></span>&nbsp; herdr · {html.escape(title)}</div><pre>{"<br>".join(rows)}</pre></div>'''
        open(f"{OUT}/{name}.html","w").write(doc)
    def close(self):
        os.write(self.fd, b"q"); self.pump(0.3)
        try: os.waitpid(self.pid, 0)
        except ChildProcessError: pass


# Each screen: file name, window title. Keys are sent with a short pause
# for the app to redraw.
W, H = 120, 34
t = Term(W, H, ["--demo"])
# The demo checkout's branch has PR #42, so the app starts on it.
t.send("jjjj"); t.snap("conversation", "#42 · Conversation")
t.send("G"); t.snap("merge-status", "#42 · Merge status")
t.send("\x1b", 0.6); t.snap("list", "Pull requests · acme/rocket")
t.send("o"); t.send(b"\x1b[200~https://github.com/octo/cli/pull/42\x1b[201~")
t.snap("open", "o: open any pull request")
t.send("\x1b"); t.send("\r", 0.6)
t.send("4"); t.send("jjj\r")
for _ in range(32): os.write(t.fd, b"j")
t.pump(0.4); t.snap("diff", "#42 · src/retry.rs")
t.send("v"); t.send("jj"); t.send("c")
t.send("This sleeps even after the last attempt fails. Could we skip the delay on the final attempt?")
t.snap("comment", "#42 · Comment on a line range")
t.send(b"\x03")
t.send("\x1b"); t.send("1"); t.send("G")
t.send("R"); t.snap("review", "#42 · Submit a review")
t.send("\x1b")
t.close()
