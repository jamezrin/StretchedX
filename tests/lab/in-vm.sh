#!/bin/bash
# Runs in the virtual machine when its only user signs in, and turns it off at the end.
export XDG_SESSION_TYPE=wayland LIBGL_ALWAYS_SOFTWARE=1 STRETCHEDX_LAB=1 STRETCHEDX_APP=/lab/stretchedx
if [ "$1" = inside ]; then
    mutter --display-server --wayland > /lab/mutter.log 2>&1 &
    for _ in $(seq 100); do
        [ -S "$XDG_RUNTIME_DIR/wayland-0" ] && break
        sleep 0.1
    done
    export WAYLAND_DISPLAY=wayland-0
    /lab/real_gnome --ignored --nocapture --test-threads=1 --skip plays_until
    echo "result: $?"
    exit
fi
uname -r
mutter --version
dbus-run-session -- /lab/in-vm.sh inside
sync
systemctl poweroff
