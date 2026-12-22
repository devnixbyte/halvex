# Halvex for DankMaterialShell

A bar widget for [Halvex](../../../README.md): shows whether a recording is running (with a live timer)
and starts, pauses and stops it.

* **Left click** opens the menu: start/stop, pause, record a region, screenshot, recordings, open the app.
* **Middle click** starts or stops a recording at once.
* **Right click** pauses or resumes while recording; otherwise starts a region recording.

It needs Halvex 0.1.0 or newer (the app writes `$XDG_RUNTIME_DIR/halvex/status.json`, which the widget reads)
and DMS 2.0 or newer. Install:

    ln -sfn "$PWD" ~/.config/DankMaterialShell/plugins/halvex
    dms ipc call plugins reload halvex

Then add **Halvex** in DMS settings > Dank Bar > Widgets.
