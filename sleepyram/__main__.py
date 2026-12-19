"""sleepyram              open the desktop app
sleepyram scan|plan|apply|restore|refresh|status|nap|policy|measure|show|agents
                       put AI tool servers to sleep (see `sleepyram scan --help`)
sleepyram guvnah ...   the Guvnah engine directly (auto, widget, focus, game, compare, ...)
sleepyram auto|widget|focus|game
                       shortcuts to the Guvnah engine
"""
import sys

SLEEPY = {'agents', 'scan', 'plan', 'refresh', 'apply', 'restore', 'show', 'status', 'nap', 'policy', 'measure'}
ENGINE_SHORTCUTS = {'auto', 'widget', 'focus', 'game'}


def main(argv=None):
    argv = list(sys.argv[1:] if argv is None else argv)
    if argv[:1] and argv[0] in SLEEPY:
        from pcguvnah.sleepy.cli import main as sleepy_main
        return sleepy_main(argv)
    if argv[:1] and argv[0] in ('-h', '--help', 'help'):
        print(__doc__)
        return 0
    if argv[:1] == ['guvnah']:
        argv = argv[1:]
    elif argv and argv[0] not in ENGINE_SHORTCUTS:
        print('sleepyram: unknown command %r\n\n%s' % (argv[0], __doc__), file=sys.stderr)
        return 2
    from pcguvnah.__main__ import main as engine_main
    sys.argv = ['sleepyram', *argv]
    return engine_main()


if __name__ == '__main__':
    sys.exit(main())
