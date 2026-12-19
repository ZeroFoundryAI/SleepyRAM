"""SleepyRAM: AI tool servers nap until they're needed, and the app you're using stays fast.

Two parts ship together:
  sleepyram (this package)  the product front door and command line
  pcguvnah.sleepy           the on-demand gateway that puts MCP tool servers to sleep
  pcguvnah                  the Guvnah engine: active-window priority, pressure naps, the desktop app
"""
from pcguvnah.sleepy import request_nap, set_wake_policy, status

__all__ = ['status', 'request_nap', 'set_wake_policy']
