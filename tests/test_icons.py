from pcguvnah import icons, sleepyview


def test_every_glyph_is_12_by_12():
    for name, rows in icons.GLYPHS.items():
        assert len(rows) == 12, name
        assert all(len(r) == 12 and set(r) <= set('#+.') for r in rows), name


def test_common_servers_get_their_own_icon():
    expect = {'filesystem': 'folder', 'github': 'branch', 'playwright': 'browser', 'postgres': 'database',
              'brave-search': 'search', 'figma': 'pen', 'memory': 'note', 'sentry': 'bug',
              'context7': 'book', 'sequential-thinking': 'bulb', 'slack': 'chat', 'something-new': 'plug'}
    for server, glyph in expect.items():
        assert icons.kind(server) == glyph, server


def test_pixels_scale_and_colour_by_state():
    rows = icons.pixels('plug', 'working', 3)
    assert len(rows) == 36 and len(rows[0]) == 36
    assert icons.COLOURS['working'][0] in {c for r in rows for c in r if c}


def test_history_keeps_one_hour_of_changes():
    h = sleepyview.History()
    g = {'client': 'c', 'server': 's', 'state': 'asleep'}
    h.record([g], 1000.0)
    h.record([dict(g, state='busy')], 2000.0)
    h.record([dict(g, state='busy')], 2500.0)
    h.record([dict(g, state='asleep')], 5000.0)
    pts = h.points[sleepyview.key_of(g)]
    assert pts == [(1000.0, 0), (2000.0, 2), (5000.0, 0)]  # keeps the change just before the hour
    h.record([dict(g, state='asleep')], 6000.0)
    assert pts == [(2000.0, 2), (5000.0, 0)]


def test_headline_counts_in_words():
    chart = sleepyview.SleepChart.headline
    gws = [{'state': 'asleep'}] * 7 + [{'state': 'awake'}] * 3
    assert chart(None, gws) == ('Seven of your ten tools', ' are asleep.')
    assert chart(None, []) == ('No tools are connected yet.', '')
