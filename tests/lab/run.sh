#!/bin/bash
# Tries the GNOME backend on real versions of GNOME's display server, away from your own desktop.
#
#   tests/lab/run.sh container   Mutter 46 with three pretend monitors
#   tests/lab/run.sh vm          the current Mutter and the whole app, on a virtual graphics card
#
# Needs Docker, and for the virtual machine also QEMU, KVM and e2fsprogs 1.47.1 or newer. Everything
# it makes is in target/lab and in the Docker images stretchedx-lab-nested and stretchedx-lab-vm.
set -euo pipefail
cd "$(dirname "$0")/../.."
kind=${1:?container or vm}
work=$PWD/target/lab/$kind
rm -rf "$work/share"
mkdir -p "$work/share"

built=$(cargo test --locked --test real_gnome --no-run --message-format=json \
    | sed -n 's/.*"name":"real_gnome".*"executable":"\([^"]*\)".*/\1/p')
cp "$built" "$work/share/real_gnome"
cp target/debug/stretchedx tests/lab/in-*.sh "$work/share/"

case $kind in
container)
    docker build -q --builder default --load -t stretchedx-lab-nested -f tests/lab/Dockerfile.nested tests/lab
    name=stretchedx-lab-$$
    trap 'docker logs $name > "$work/share/log" 2>&1; docker rm -f $name > /dev/null' EXIT
    docker run -d --name "$name" --user "$(id -u)" -v "$work/share:/lab" \
        stretchedx-lab-nested /lab/in-container.sh > /dev/null
    for _ in $(seq 100); do
        docker logs "$name" 2>&1 | grep -q "^ready" && break
        sleep 0.1
    done
    docker logs "$name" 2>&1 | grep "^mutter "
    # The app itself needs a screen that can be shared, which only the virtual machine has.
    STRETCHEDX_LAB=1 DBUS_SESSION_BUS_ADDRESS=unix:path=$work/share/bus timeout 60 \
        "$work/share/real_gnome" --ignored --nocapture --test-threads=1 --skip the_app --skip plays_until
    ;;
vm)
    docker build -q --builder default --load -t stretchedx-lab-vm -f tests/lab/Dockerfile.vm tests/lab
    image=$(docker image inspect -f '{{.Id}}' stretchedx-lab-vm)
    if [ "$(cat "$work/made-from" 2> /dev/null)" != "$image" ]; then
        container=$(docker create stretchedx-lab-vm)
        trap 'docker rm $container > /dev/null' EXIT
        docker cp "$container:/boot/lab-kernel" "$work/kernel"
        docker cp "$container:/boot/lab-initrd" "$work/initrd"
        rm -f "$work/disk"
        docker export "$container" | mke2fs -q -t ext4 -d - "$work/disk" 6G
        # With this file there, systemd takes the machine for a container and cannot turn it off.
        debugfs -w -R "rm /.dockerenv" "$work/disk" 2> /dev/null
        echo "$image" > "$work/made-from"
    fi
    timeout 120 qemu-system-x86_64 -enable-kvm -cpu host -smp 4 -m 3G \
        -kernel "$work/kernel" -initrd "$work/initrd" \
        -append "root=/dev/vda rw quiet console=ttyS0" \
        -drive "file=$work/disk,if=virtio,format=raw,snapshot=on" \
        -virtfs "local,path=$work/share,mount_tag=lab,security_model=none" \
        -vga none -device virtio-gpu-pci,xres=2560,yres=1440 \
        -display none -serial "file:$work/share/console" -nic none -no-reboot
    cat "$work/share/log"
    grep -q "^result: 0$" "$work/share/log"
    ;;
*)
    echo "container or vm" >&2
    exit 2
    ;;
esac
