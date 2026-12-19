"""The SleepyRAM server board: one drawn row per connected tool server.

Sleeping servers look asleep (the nightcap mark, dimmed text, drifting z's); awake ones
show their memory as a bar. `demo_status` replays a made-up session for screenshots and
videos, with generic server names, and is always labelled as demo data.
"""
import math
import os
import time
import tkinter as tk

ART = os.path.join(os.path.dirname(__file__), 'art')
BG, PANEL, FG, SOFT = '#0e141b', '#121c26', '#f1f6f9', '#aec0cf'
MINT, BLUE, GOLD, ORANGE, DIM = '#72edbc', '#7cbcff', '#ffc16b', '#ff7a2f', '#6f8296'
STATE = {  # word, colour
    'asleep': ('ASLEEP', '#b7a8ff'),
    'awake': ('AWAKE', MINT),
    'connected': ('CONNECTED', BLUE),
    'busy': ('WORKING', GOLD),
}
ROW = 58


def state_of(g):
    state = g.get('state', 'asleep')
    if state == 'awake' and g.get('mode') == 'connected':
        return 'connected'
    return state if state in STATE else 'asleep'


def idle_text(seconds):
    if not isinstance(seconds, (int, float)):
        return '—'
    s = int(seconds)
    if s < 60:
        return '%ds' % s
    if s < 3600:
        return '%dm' % (s // 60)
    return '%dh %02dm' % (s // 3600, s % 3600 // 60)


def mib(n):
    return '%.0f MiB' % (n / 2**20) if n else '0 MiB'


HOUR = 3600
LEVEL = {'asleep': 0, 'awake': 1, 'connected': 1, 'busy': 2}
NIGHT, GRID, MOON, LAV, DIMTXT, EMBER, LAMP = '#141b38', '#262f57', '#ece6f7', '#9d93d6', '#aab0cc', '#ff6a27', '#ffab47'
WORDS = ('no', 'one', 'two', 'three', 'four', 'five', 'six', 'seven', 'eight', 'nine', 'ten', 'eleven', 'twelve',
         'thirteen', 'fourteen', 'fifteen', 'sixteen', 'seventeen', 'eighteen', 'nineteen', 'twenty')


def words(n):
    return WORDS[n] if 0 <= n < len(WORDS) else str(n)


def fonts():
    """Zero Moon when it is installed or shipped beside the app, otherwise Segoe UI."""
    import tkinter.font as tkfont
    have = set(tkfont.families())
    display = 'Zero Moon Display' if 'Zero Moon Display' in have else 'Segoe UI'
    body = 'Zero Moon Body' if 'Zero Moon Body' in have else 'Segoe UI'
    return display, body


def load_private_fonts():
    """Make fonts in pcguvnah/fonts usable by this process only (Windows). Never installs anything."""
    folder = os.path.join(os.path.dirname(__file__), 'fonts')
    if os.name != 'nt' or not os.path.isdir(folder):
        return
    try:
        import ctypes
        for f in os.listdir(folder):
            if f.lower().endswith('.ttf'):
                ctypes.windll.gdi32.AddFontResourceExW(os.path.join(folder, f), 0x10, 0)  # FR_PRIVATE
    except Exception:
        pass


def key_of(g):
    return '%s|%s|%s' % (g.get('client', ''), g.get('server', ''), g.get('scope', ''))


class History:
    """When each server rose and fell over the last hour: change points [(time, level)]."""

    def __init__(self, path=None):
        self.path, self.points, self.first, self.saved = path, {}, {}, 0
        if path:
            try:
                import json
                with open(path, encoding='utf-8') as f:
                    data = json.load(f)
                now = time.time()
                for k, rec in data.items():
                    pts = [(float(t), int(l)) for t, l in rec.get('points', []) if now - HOUR * 2 < float(t) <= now]
                    if pts:
                        self.points[k] = pts
                        self.first[k] = max(float(rec.get('first', pts[0][0])), now - HOUR * 2)
            except (OSError, ValueError, TypeError, AttributeError):
                pass

    def record(self, gateways, now):
        for g in gateways:
            k = key_of(g)
            level = LEVEL[state_of(g)]
            pts = self.points.setdefault(k, [])
            if k not in self.first:
                self.first[k] = now
                last = g.get('last_call_at')
                if isinstance(last, (int, float)) and now - HOUR < last < now and level == 0:
                    # it was used, then napped before we started watching
                    self.first[k] = last
                    pts.append((last, 2))
                    pts.append((min(now, last + 20), 1))
            if not pts or pts[-1][1] != level:
                pts.append((now, level))
        cut = now - HOUR
        for k, pts in self.points.items():
            while len(pts) > 1 and pts[1][0] <= cut:
                pts.pop(0)
        if self.path and now - self.saved > 60:
            self.save(now)

    def save(self, now=None):
        if not self.path:
            return
        self.saved = now or time.time()
        try:
            import json
            tmp = self.path + '.tmp'
            with open(tmp, 'w', encoding='utf-8') as f:
                json.dump({k: {'first': self.first.get(k), 'points': v} for k, v in self.points.items()}, f)
            os.replace(tmp, self.path)
        except OSError:
            pass

    def woke(self, now):
        """How many servers were up at any moment in the last hour."""
        return sum(1 for pts in self.points.values() if any(l > 0 and t > now - HOUR for t, l in pts)
                   or (pts and pts[0][0] <= now - HOUR and pts[0][1] > 0))


class SleepChart(tk.Frame):
    """The SleepyRAM page: a headline, then one line per tool across the last hour."""

    def __init__(self, parent, on_nap=None, history=None):
        super().__init__(parent, bg=NIGHT)
        self.display, self.body = fonts()
        self.canvas = tk.Canvas(self, bg=NIGHT, highlightthickness=0, bd=0)
        self.canvas.pack(fill='both', expand=True)
        self.canvas.bind('<Configure>', lambda e: self.draw())
        self.canvas.bind_all('<MouseWheel>', self.wheel, add='+')
        self.history = history or History()
        self.icons = {}
        self.data, self.now = None, time.time()
        ring = tk.Frame(self.canvas, bg=LAV, padx=2, pady=2)
        self.nap = tk.Button(ring, text='Nap all now', command=on_nap or (lambda: None), bg=NIGHT, fg=MOON,
                             activebackground=GRID, activeforeground=MOON, relief='flat', bd=0, cursor='hand2',
                             font=(self.body, 12, 'bold'), padx=18, pady=8,
                             highlightthickness=2, highlightbackground=NIGHT, highlightcolor=LAMP)
        self.nap.pack()
        self.nap.bind('<Enter>', lambda e: self.nap.config(bg=GRID))
        self.nap.bind('<Leave>', lambda e: self.nap.config(bg=NIGHT))
        self.ring = ring
        self.note = ''
        self.phase = 0.0
        self.after(90, self.animate)

    def icon(self, name, st):
        from . import icons
        look = {'busy': 'working', 'asleep': 'asleep'}.get(st, 'awake')
        k = (icons.kind(name), look)
        if k not in self.icons:
            self.icons[k] = icons.photo(k[0], look, 3)
        return self.icons[k]

    def wheel(self, event):
        if self.winfo_ismapped():
            self.canvas.yview_scroll(int(-event.delta / 120), 'units')

    def show(self, data, now=None):
        self.now = now or time.time()
        self.data = data
        if isinstance(data, dict):
            self.history.record(data.get('gateways', []), self.now)
        self.draw()

    def say(self, note):
        self.note = note
        self.draw()

    def headline(self, gws):
        n = len(gws)
        asleep = sum(1 for g in gws if state_of(g) == 'asleep')
        if not n:
            return 'No tools are connected yet.', ''
        if asleep == n:
            return ('All %s of your tools' % words(n) if n > 1 else 'Your one tool'), (' are asleep.' if n > 1 else ' is asleep.')
        if asleep == 0:
            return ('All %s of your tools' % words(n) if n > 1 else 'Your one tool'), (' are up.' if n > 1 else ' is up.')
        return '%s of your %s tools' % (words(asleep).capitalize(), words(n)), (' is asleep.' if asleep == 1 else ' are asleep.')

    def aside(self, data):
        gws = data.get('gateways', [])
        if not gws:
            return 'Run  sleepyram apply  to put your tool servers to bed. They show up here as soon as an agent starts them.'
        up = [g for g in gws if state_of(g) != 'asleep']
        held = mib(data.get('rss_bytes_awake') or sum(int(g.get('rss_bytes') or 0) for g in up))
        if not up:
            first = 'Nothing is holding memory right now.'
        elif len(up) == 1:
            first = 'The one that is up holds %s.' % held
        else:
            first = 'The %s that are up hold %s.' % (words(len(up)), held)
        policy = str(data.get('policy', 'normal'))
        if policy != 'normal':
            second = 'A game or render has the front, so anything that wakes starts at %s priority.' % policy.replace('_', '-')
        else:
            second = 'Anything that wakes starts at normal priority.'
        return first + ' ' + second

    def right(self, g, st):
        if st == 'busy':
            return 'working', mib(g.get('rss_bytes')), LAMP
        if st == 'connected':
            return 'connected', mib(g.get('rss_bytes')), LAMP
        if st == 'awake':
            return 'idle %s' % idle_text(g.get('idle_seconds')), mib(g.get('rss_bytes')), LAMP
        last = g.get('last_call_at')
        if not isinstance(last, (int, float)):  # fall back to the last time we saw it working
            worked = [t for t, l in self.history.points.get(key_of(g), []) if l == 2]
            last = worked[-1] if worked else None
        ago = self.now - last if isinstance(last, (int, float)) else None
        return 'asleep', ('used %s ago' % idle_text(ago) if ago is not None and 0 <= ago < 86400 else 'holding nothing'), LAV

    def draw(self):
        c = self.canvas
        c.delete('all')
        w = max(c.winfo_width(), 760)
        pad = 34 if w >= 1000 else 22
        data = self.data if isinstance(self.data, dict) else {'gateways': [], 'policy': 'normal'}
        if self.data is not None and not isinstance(self.data, dict):
            bold, rest = 'Server status is unavailable.', ''
        else:
            bold, rest = self.headline(data.get('gateways', []))
        big = 30 if w >= 1100 else (26 if w >= 1000 else 22)
        # the nap button, top right
        c.create_window(w - pad, 14, window=self.ring, anchor='ne')
        self.ring.update_idletasks()
        button_left = w - pad - self.ring.winfo_reqwidth()
        # headline: the count in bold, the rest regular, wrapped by hand into the left column
        import tkinter.font as tkfont
        fb, fr = tkfont.Font(family=self.display, size=big, weight='bold'), tkfont.Font(family=self.display, size=big)
        limit = button_left - 28 - pad
        x, y, line_h = pad, 12, fr.metrics('linespace') + 2
        for text, f in ((bold, fb), (rest, fr)):
            for word in text.replace(' ', ' \0').split('\0'):
                if not word:
                    continue
                ww = f.measure(word)
                if x + ww > pad + limit and x > pad:
                    x, y = pad, y + line_h
                    word = word.lstrip()
                    ww = f.measure(word)
                c.create_text(x, y, text=word, anchor='nw', fill=MOON, font=f)
                x += ww
        head_bottom = y + line_h
        # the aside, under the button
        wide = w >= 1000
        ax = int(w * .60) if wide else pad
        aw = w - pad - ax - 18
        aside_top = (head_bottom + 6 if head_bottom > 70 else 72) if wide else max(head_bottom, 62) + 10
        t = c.create_text(ax + 18, aside_top, text=self.aside(data), anchor='nw', width=aw, fill=DIMTXT,
                          font=(self.body, 12 if w >= 1000 else 11))
        bx = c.bbox(t)
        c.create_rectangle(ax, aside_top, ax + 3, bx[3], fill=LAV, outline='')
        top = max(head_bottom, bx[3]) + 18
        if self.note:
            c.create_text(pad, top, text=self.note, anchor='nw', fill=LAMP, font=(self.body, 11))
            top += 26
        # the chart
        name_w = 250 if w >= 1000 else 200
        now_w = 170 if w >= 1000 else 140
        x0, x1 = pad + name_w, w - pad - now_w
        rowh = 50
        # a fixed A-Z order, so a line stays where you last saw it as tools wake and sleep
        rows = sorted(data.get('gateways', []), key=lambda g: (str(g.get('server', '')).lower(), str(g.get('client', ''))))
        c.create_line(pad, top, w - pad, top, fill=GRID)
        span0 = self.now - HOUR

        def xt(t):
            return x0 + (x1 - x0) * max(0.0, min(1.0, (t - span0) / HOUR))

        for i, g in enumerate(rows):
            ry = top + i * rowh
            st = state_of(g)
            lv = {0: ry + 37, 1: ry + 25, 2: ry + 13}
            img = self.icon(g.get('server'), st)
            c.create_image(pad + 18, ry + rowh / 2, image=img)
            if st == 'asleep':
                c.create_text(pad + 40, ry + 9, text='z', fill=LAV, tags='zz', font=(self.body, 10, 'bold'))
            c.create_text(pad + 48, ry + 18, text=str(g.get('server', '?')), anchor='w',
                          fill=MOON if st != 'asleep' else '#d3cdea', font=(self.body, 12, 'bold'))
            c.create_text(pad + 48, ry + 34, text=str(g.get('client', '?')), anchor='w', fill=DIMTXT,
                          font=(self.body, 9))
            pts = list(self.history.points.get(key_of(g), []))
            first = self.history.first.get(key_of(g), self.now)
            if first > span0:  # not watched yet: a faint dotted line
                c.create_line(x0, lv[0], xt(first), lv[0], fill='#3a4275', width=2, dash=(2, 5))
            if not pts:
                pts = [(self.now, LEVEL[st])]
            pts = [(max(t, span0), l) for t, l in pts]
            pts.append((self.now, pts[-1][1]))
            for (t, l), (t2, l2) in zip(pts, pts[1:]):
                if t2 > t:
                    colour = LAV if l == 0 else (EMBER if l == 2 else LAMP)
                    c.create_line(xt(t), lv[l], xt(t2), lv[l], fill=colour, width=3 if l == 0 else 4, capstyle='butt')
                if l2 != l:
                    c.create_line(xt(t2), lv[l], xt(t2), lv[l2], fill='#5b5f96', width=2)
            word, detail, colour = self.right(g, st)
            c.create_text(w - pad, ry + 18, text=word, anchor='e', fill=colour, font=(self.body, 12, 'bold'))
            c.create_text(w - pad, ry + 34, text=detail, anchor='e', fill=DIMTXT, font=(self.body, 9))
            c.create_line(pad, ry + rowh, w - pad, ry + rowh, fill=GRID)
        bottom = top + len(rows) * rowh
        if rows:
            for t, label, anchor in ((span0, 'an hour ago', 'w'), (span0 + HOUR / 2, '30 min ago', 'center'), (self.now, 'now', 'e')):
                c.create_text(xt(t), bottom + 16, text=label, anchor=anchor, fill=DIMTXT, font=(self.body, 10))
            ky = bottom + 44
            kx = pad
            for colour, text in ((LAMP, 'up and working'), (LAV, 'asleep, holding nothing')):
                c.create_line(kx, ky, kx + 26, ky, fill=colour, width=4 if colour == LAMP else 3)
                item = c.create_text(kx + 36, ky, text=text, anchor='w', fill=DIMTXT, font=(self.body, 11))
                kx = c.bbox(item)[2] + 30
            sentence = 'Lines rise when an agent calls a tool and sink when it naps.'
            item = c.create_text(kx, ky, text=sentence, anchor='w', fill=DIMTXT, font=(self.body, 11))
            if c.bbox(item)[2] > w - pad:  # no room on the key line: give it its own
                ky += 26
                c.coords(item, pad, ky)
            bottom = ky + 20
        c.configure(scrollregion=(0, 0, w, bottom + 20))

    def animate(self):
        """Drift the z's above sleeping tools."""
        self.phase += 0.09
        for k, item in enumerate(self.canvas.find_withtag('zz')):
            t = (self.phase + k * .37) % 1.0
            self.canvas.move(item, 0, -0.6 if t < .5 else 0.6)
            self.canvas.itemconfigure(item, fill=LAV if t < .8 else '#5b5480')
        self.after(90, self.animate)


DEMO = [  # generic servers people commonly connect; never anyone's real setup
    ('filesystem', 'claude-code', 46), ('github', 'claude-code', 88), ('playwright', 'cursor', 210),
    ('postgres', 'codex', 64), ('brave-search', 'vs-code', 52), ('figma', 'claude-code', 120),
    ('memory', 'windsurf', 31), ('sentry', 'cursor', 74), ('context7', 'gemini-cli', 58),
    ('sequential-thinking', 'claude-code', 27),
]


def demo_status(t=None):
    """A believable, looping status: most servers asleep, one woken by a call, one browser connected."""
    if t is None:
        fixed = os.environ.get('SLEEPYRAM_DEMO_AT')
        t = float(fixed) if fixed else time.time()
    cycle = t % 24
    gws = []
    for i, (name, client, mb) in enumerate(DEMO):
        state, idle, rss, mode = 'asleep', None, 0, 'on-demand'
        if name == 'playwright':
            state, idle, rss, mode = 'awake', 18 + cycle, mb * 2**20, 'connected'
        elif name == 'github':
            if 4 <= cycle < 9:
                state, idle, rss = 'busy', 0, int(mb * 2**20 * min(1, (cycle - 4) / 1.5 + .2))
            elif 9 <= cycle < 20:
                state, idle, rss = 'awake', cycle - 9, mb * 2**20
        elif name == 'filesystem':
            state, idle, rss = 'awake', 140 + cycle, mb * 2**20
        gws.append({'server': name, 'client': client, 'state': state, 'mode': mode,
                    'idle_seconds': idle, 'rss_bytes': int(rss), 'priority': 'normal',
                    'in_flight': 1 if state == 'busy' else 0})
    policy = os.environ.get('SLEEPYRAM_DEMO_POLICY', 'normal')  # e.g. below_normal while a game runs
    for g in gws:
        if policy != 'normal' and g['state'] in ('busy', 'awake') and g['mode'] != 'connected':
            g['priority'] = policy
    awake = [g for g in gws if g['state'] != 'asleep']
    return {'gateways': gws, 'awake': len(awake), 'asleep': len(gws) - len(awake),
            'rss_bytes_awake': sum(g['rss_bytes'] for g in awake), 'policy': policy, 'demo': True,
            'asleep_estimate_bytes': sum(mb * 2**20 for n, c, mb in DEMO) - sum(g['rss_bytes'] for g in awake)}


def demo_on():
    return os.environ.get('SLEEPYRAM_DEMO') == '1'


# What each demo server did over the last hour: (minute, level) change points, minute 0 = an hour ago.
DEMO_HOUR = {
    'github': [(0, 0), (12, 2), (15, 1), (25, 0)],
    'playwright': [(0, 0), (8, 1)],
    'filesystem': [(0, 0), (30, 2), (33, 1), (43, 0), (55, 2), (56, 1)],
    'brave-search': [(0, 0), (5, 2), (7, 1), (17, 0)],
    'memory': [(0, 1), (3, 0), (44, 2), (46, 1), (56, 0)],
    'context7': [(0, 0), (20, 2), (22, 1), (32, 0)],
}


def demo_history(now=None):
    """A History filled with a made-up hour for the demo servers, ending on their live demo state."""
    now = now or time.time()
    h = History()
    for name, client, mb in DEMO:
        k = key_of({'client': client, 'server': name, 'scope': ''})
        pts = [(now - HOUR + m * 60, l) for m, l in DEMO_HOUR.get(name, [(0, 0)]) if m * 60 < HOUR - 90]
        h.points[k] = pts
        h.first[k] = now - HOUR - 1
    return h
