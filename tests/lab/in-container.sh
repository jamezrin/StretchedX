#!/bin/bash
# Runs in the container. The tests reach this GNOME from outside, through the bus in /lab.
export XDG_RUNTIME_DIR=/tmp/run DISPLAY=:9 LIBGL_ALWAYS_SOFTWARE=1
export MUTTER_DEBUG_NUM_DUMMY_MONITORS=3
export MUTTER_DEBUG_DUMMY_MODE_SPECS=2560x1440@240:2560x1440@60:1920x1440@120:1920x1440@60:1920x1080@240:1280x960@75
mkdir -pm700 $XDG_RUNTIME_DIR
Xvfb $DISPLAY -screen 0 1280x720x24 &
export DBUS_SESSION_BUS_ADDRESS=unix:path=/lab/bus
dbus-daemon --session --address=$DBUS_SESSION_BUS_ADDRESS --nopidfile --fork
sleep 1
mutter --version
(
    until dbus-send --print-reply --dest=org.gnome.Mutter.DisplayConfig \
        /org/gnome/Mutter/DisplayConfig org.gnome.Mutter.DisplayConfig.GetCurrentState > /dev/null 2>&1; do
        sleep 0.2
    done
    echo ready
) &
exec mutter --nested --wayland
