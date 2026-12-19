"""Little pixel icons for tool servers, picked by the server's name.

Each glyph is a 12x12 grid: '#' is the outline, '+' the fill, '.' empty. A glyph is drawn in
the colours of the server's state (asleep, awake or working), so the icon dims when its tool
sleeps. Names are matched by keyword; anything unknown gets the plug.
"""

GLYPHS = {
    'folder': (
        '............',
        '.####.......',
        '#++++#......',
        '#++++######.',
        '#+++++++++#.',
        '###########.',
        '#+++++++++#.',
        '#+++++++++#.',
        '#+++++++++#.',
        '#+++++++++#.',
        '###########.',
        '............'),
    'branch': (
        '.##......##.',
        '#++#....#++#',
        '#++#....#++#',
        '.##......##.',
        '.#.......#..',
        '.#......#...',
        '.#.....#....',
        '.#...##.....',
        '.#.##.......',
        '.##.........',
        '#++#........',
        '.##.........'),
    'browser': (
        '############',
        '#+#+#+#####.',
        '############',
        '#..........#',
        '#.++++++++.#',
        '#..........#',
        '#.+++++....#',
        '#..........#',
        '#.++++++++.#',
        '#..........#',
        '############',
        '............'),
    'database': (
        '..########..',
        '.#++++++++#.',
        '#++++++++++#',
        '.##########.',
        '#++++++++++#',
        '.##########.',
        '#++++++++++#',
        '.##########.',
        '#++++++++++#',
        '#++++++++++#',
        '.##########.',
        '............'),
    'search': (
        '...####.....',
        '..#++++#....',
        '.#++..++#...',
        '.#+.....#...',
        '.#+.....#...',
        '..#....##...',
        '...#####.#..',
        '.........##.',
        '.........###',
        '..........##',
        '............',
        '............'),
    'pen': (
        '.........##.',
        '........#++#',
        '.......#+++#',
        '......#+++#.',
        '.....#+++#..',
        '....#+++#...',
        '...#+++#....',
        '..#+++#.....',
        '.##++#......',
        '.#.##.......',
        '##..........',
        '............'),
    'note': (
        '.#########..',
        '#+#++++++#..',
        '#+#.####.#..',
        '#+#++++++#..',
        '#+#.####.#..',
        '#+#++++++#..',
        '#+#.###..#..',
        '#+#++++++#..',
        '#+#++++++#..',
        '#+#++++++#..',
        '.#########..',
        '............'),
    'bug': (
        '..#......#..',
        '...#....#...',
        '...######...',
        '..#++++++#..',
        '##+######+##',
        '..#++++++#..',
        '##+######+##',
        '..#++++++#..',
        '##+######+##',
        '..#++++++#..',
        '...######...',
        '..#......#..'),
    'book': (
        '............',
        '.####..####.',
        '#++++##++++#',
        '#+..+##+..+#',
        '#++++##++++#',
        '#+..+##+..+#',
        '#++++##++++#',
        '#+..+##+..+#',
        '#++++##++++#',
        '.#####.####.',
        '......#.....',
        '............'),
    'bulb': (
        '....####....',
        '...#++++#...',
        '..#++++++#..',
        '..#+++.++#..',
        '..#++.+++#..',
        '...#++++#...',
        '....#++#....',
        '....####....',
        '....#..#....',
        '....####....',
        '.....##.....',
        '............'),
    'globe': (
        '...######...',
        '..#.+..+.#..',
        '.#..+..+..#.',
        '############',
        '#...+..+...#',
        '#...+..+...#',
        '############',
        '.#..+..+..#.',
        '..#.+..+.#..',
        '...######...',
        '............',
        '............'),
    'chat': (
        '............',
        '.##########.',
        '#++++++++++#',
        '#+##+##+##+#',
        '#++++++++++#',
        '#++++++++++#',
        '.####+#####.',
        '....#+#.....',
        '....##......',
        '............',
        '............',
        '............'),
    'calendar': (
        '..#.....#...',
        '############',
        '#++++++++++#',
        '############',
        '#..........#',
        '#.++.++.++.#',
        '#..........#',
        '#.++.++....#',
        '#..........#',
        '############',
        '............',
        '............'),
    'terminal': (
        '############',
        '#++++++++++#',
        '############',
        '#..........#',
        '#.#........#',
        '#..#.......#',
        '#.#..####..#',
        '#..........#',
        '############',
        '............',
        '............',
        '............'),
    'plug': (
        '..#....#....',
        '..#....#....',
        '.########...',
        '.#++++++#...',
        '.#++++++#...',
        '.#++++++#...',
        '..#++++#....',
        '...####.....',
        '....##......',
        '....##......',
        '.....##.....',
        '......##....'),
}

KEYWORDS = (  # first match wins, so the more specific words come first
    ('browser', ('playwright', 'puppeteer', 'browser', 'chrome', 'selenium')),
    ('branch', ('git', 'gitlab', 'bitbucket')),
    ('database', ('postgres', 'sql', 'mongo', 'redis', 'supabase', 'database', 'neon', 'db')),
    ('search', ('search', 'brave', 'exa', 'tavily', 'serp', 'perplexity', 'firecrawl', 'find')),
    ('pen', ('figma', 'design', 'canva', 'sketch', 'image', 'paint', 'draw')),
    ('note', ('memory', 'notes', 'notion', 'obsidian', 'knowledge', 'note')),
    ('bug', ('sentry', 'bug', 'error', 'debug', 'datadog', 'log')),
    ('book', ('context7', 'docs', 'doc', 'wiki', 'manual', 'reference')),
    ('bulb', ('think', 'reason', 'idea', 'sequential', 'plan')),
    ('chat', ('slack', 'discord', 'mail', 'telegram', 'chat', 'teams', 'message')),
    ('calendar', ('calendar', 'schedule', 'cron', 'time')),
    ('terminal', ('shell', 'exec', 'docker', 'kube', 'terminal', 'ssh', 'cmd', 'command')),
    ('globe', ('fetch', 'http', 'web', 'url', 'api', 'net')),
    ('folder', ('file', 'folder', 'disk', 'drive', 'fs')),
)

# outline, fill
COLOURS = {
    'asleep': ('#9d93d6', '#2b3266'),
    'awake': ('#ffab47', '#5c3a22'),
    'working': ('#ff6a27', '#ffab47'),
}


def kind(name):
    n = str(name or '').lower()
    for glyph, words in KEYWORDS:
        if any(w in n for w in words):
            return glyph
    return 'plug'


def pixels(glyph, state, scale=3):
    """The glyph as rows of colours (None for transparent), scaled up."""
    line, fill = COLOURS.get(state, COLOURS['asleep'])
    rows = []
    for row in GLYPHS[glyph]:
        cells = [line if ch == '#' else fill if ch == '+' else None for ch in row]
        wide = [c for c in cells for _ in range(scale)]
        rows.extend([wide] * scale)
    return rows


def photo(glyph, state, scale=3):
    """A Tk PhotoImage of the glyph. Needs a Tk root."""
    import tkinter as tk
    rows = pixels(glyph, state, scale)
    img = tk.PhotoImage(width=len(rows[0]), height=len(rows))
    for y, row in enumerate(rows):
        for x, c in enumerate(row):
            if c:
                img.put(c, (x, y))
    return img
