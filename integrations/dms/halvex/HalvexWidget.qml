import QtQuick
import Quickshell
import Quickshell.Io
import qs.Common
import qs.DCommon.Widgets
import qs.Modules.Plugins
import qs.Widgets

// A bar widget for Halvex. It shows whether a recording is running, with a live timer, and
// offers the app's commands. State comes from the app's status file, so nothing here guesses:
// $XDG_RUNTIME_DIR/halvex/status.json is written by Halvex on every change and removed on exit.
PluginComponent {
    id: root

    // "off" (app not running), "idle", "preparing", "countdown", "recording", "paused", "finishing"
    property string phase: "off"
    property real elapsedMs: 0
    property real atMs: 0
    property real nowMs: Date.now()

    readonly property bool recording: phase === "recording"
    readonly property bool paused: phase === "paused"
    readonly property bool active: recording || paused || phase === "finishing"
    readonly property bool busy: phase === "preparing" || phase === "countdown"

    readonly property real shownMs: recording ? elapsedMs + Math.max(0, nowMs - atMs) : elapsedMs
    readonly property string timeText: {
        const total = Math.floor(shownMs / 1000);
        const h = Math.floor(total / 3600);
        const m = Math.floor((total % 3600) / 60);
        const s = total % 60;
        const two = n => (n < 10 ? "0" : "") + n;
        return (h > 0 ? h + ":" + two(m) : two(m)) + ":" + two(s);
    }
    readonly property color accent: recording ? Theme.error : (paused || busy ? Theme.warning : Theme.surfaceText)
    readonly property string iconName: paused ? "pause_circle" : (recording ? "fiber_manual_record" : (busy ? "hourglass_top" : "screen_record"))

    // The command runs through `sh` so a ~/.local/bin install is found even when the shell's PATH lacks it.
    function run(command) {
        Quickshell.execDetached(["sh", "-c", 'if command -v halvex >/dev/null 2>&1; then exec halvex "$1"; else exec "$HOME/.local/bin/halvex" "$1"; fi', "sh", command]);
    }

    function apply(text) {
        const raw = text.trim();
        if (raw === "") {
            phase = "off";
            elapsedMs = 0;
            return;
        }
        try {
            const state = JSON.parse(raw);
            phase = state.phase || "idle";
            elapsedMs = state.elapsed_ms || 0;
            atMs = state.at_ms || Date.now();
        } catch (e) {
            phase = "off";
        }
    }

    pillClickAction: null
    pillMiddleClickAction: () => run("toggle")
    pillRightClickAction: () => run(active ? "pause" : "region")

    popoutWidth: 280
    popoutHeight: 0

    // Reads the status file; prints nothing when the app is not running (no file, or a stale one from a crash).
    Process {
        id: reader
        command: ["sh", "-c", 'f="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}/halvex/status.json"; [ -r "$f" ] || exit 0; pid=$(sed -n \'s/.*"pid":\\([0-9][0-9]*\\).*/\\1/p\' "$f"); [ -n "$pid" ] && [ -d "/proc/$pid" ] && cat "$f"']
        stdout: StdioCollector {
            onStreamFinished: root.apply(text)
        }
    }

    Timer {
        interval: 1000
        running: true
        repeat: true
        triggeredOnStart: true
        onTriggered: {
            root.nowMs = Date.now();
            if (!reader.running)
                reader.running = true;
        }
    }

    horizontalBarPill: Component {
        Row {
            spacing: Theme.spacingXS

            DIcon {
                name: root.iconName
                size: Theme.iconSizeSmall
                color: root.accent
                anchors.verticalCenter: parent.verticalCenter
                opacity: root.recording && blink.on ? 0.35 : 1
                Behavior on opacity { NumberAnimation { duration: 250 } }
            }

            StyledText {
                visible: root.active
                text: root.timeText
                color: root.accent
                font.pixelSize: Theme.fontSizeMedium
                isMonospace: true
                anchors.verticalCenter: parent.verticalCenter
            }

            Timer {
                id: blink
                property bool on: false
                interval: 700
                running: root.recording
                repeat: true
                onTriggered: on = !on
                onRunningChanged: if (!running) on = false
            }
        }
    }

    verticalBarPill: Component {
        Column {
            spacing: Theme.spacingXS

            DIcon {
                name: root.iconName
                size: Theme.iconSizeSmall
                color: root.accent
                anchors.horizontalCenter: parent.horizontalCenter
            }

            StyledText {
                visible: root.active
                text: root.timeText.length > 5 ? root.timeText.slice(0, -3) : root.timeText.slice(0, 2)
                color: root.accent
                font.pixelSize: Theme.fontSizeSmall
                isMonospace: true
                anchors.horizontalCenter: parent.horizontalCenter
            }
        }
    }

    popoutContent: Component {
        PopoutComponent {
            id: popout
            headerText: "Halvex"
            detailsText: root.phase === "off" ? "Not running" : (root.active ? (root.paused ? "Paused " : "Recording ") + root.timeText : (root.busy ? "Getting ready" : "Ready"))

            Column {
                width: parent.width
                spacing: Theme.spacingS

                function go(command) {
                    root.run(command);
                    root.closePopout();
                }

                DButton {
                    width: parent.width
                    text: root.active ? "Stop recording" : "Start recording"
                    iconName: root.active ? "stop" : "fiber_manual_record"
                    backgroundColor: root.active ? Theme.error : Theme.primary
                    textColor: root.active ? Theme.onError : Theme.onPrimary
                    enabled: root.phase !== "finishing"
                    onClicked: parent.go("toggle")
                }

                DButton {
                    width: parent.width
                    visible: root.active
                    text: root.paused ? "Resume" : "Pause"
                    iconName: root.paused ? "play_arrow" : "pause"
                    onClicked: parent.go("pause")
                }

                DButton {
                    width: parent.width
                    visible: !root.active
                    text: "Record a region"
                    iconName: "screenshot_region"
                    onClicked: parent.go("region")
                }

                DButton {
                    width: parent.width
                    text: "Take a screenshot"
                    iconName: "photo_camera"
                    onClicked: parent.go("screenshot")
                }

                Row {
                    width: parent.width
                    spacing: Theme.spacingS

                    DButton {
                        width: (parent.width - Theme.spacingS) / 2
                        text: "Recordings"
                        iconName: "video_library"
                        onClicked: parent.parent.go("library")
                    }

                    DButton {
                        width: (parent.width - Theme.spacingS) / 2
                        text: "Open app"
                        iconName: "open_in_new"
                        onClicked: parent.parent.go("open")
                    }
                }
            }
        }
    }
}
