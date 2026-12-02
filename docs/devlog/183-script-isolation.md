# Fix: regression scripts start md-viewer off the desktop's session bus

**Status:** ✅ Complete
**Branch:** `fix/script-isolation`
**Date:** 2026-12-02

## Summary

`scripts/scroll-regression.sh` and `scripts/visual-regression.sh` start md-viewer on an Xvfb display with their own
settings folders, but with the desktop's session bus. A file dialog opened during a run (a key the script sends
arriving as a chord, say) goes through the XDG desktop portal on that bus and appears on the real desktop, not on the
test display (LESSONS: the portal-dialog lesson; devlog 181 met it in a test of the save dialog).

Both scripts now start the app with `DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent/bus` and without the Wayland
variables. Unsetting the bus variable is not enough: zbus, which the file picker's portal probe uses, then connects
to `$XDG_RUNTIME_DIR/bus`, the real bus. With an address that does not exist the probe fails and a dialog would fall
back to Tk on the test display. `env`'s `-u` options come before the assignment.

## Testing

- `/proc/<pid>/environ` of the app during a scroll run: `DISPLAY=:103`,
  `DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent/bus`, the run's own `XDG_CONFIG_HOME`.
- `scroll-regression.sh` PASS (twice; a first run FAILed on two frames while another process inspected it and built
  on the same cores) and `visual-regression.sh` PASS.
