#!/bin/bash
# try.sh — starts a plain OpenWrt in QEMU and copies the package to it,
# with a configuration to start with.
#
# Usage: tests/try.sh netcli-*-x86_64.apk
#        bash try.sh       in the archive with the packages, which has it, too
#
# The disk of OpenWrt is kept in downloads/ of the current directory.
#
# Every start is a new machine. eth0 is the LAN, eth1 the WAN with internet.
# Ctrl-A X ends it. SSH: port 2222 of this computer.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
beside=("$here"/netcli-*-x86_64.apk)
apk="${1:-${beside[0]}}"
[ -f "$apk" ] || { echo "usage: $0 netcli-VERSION-x86_64.apk" >&2; exit 1; }
command -v qemu-system-x86_64 > /dev/null || { echo "qemu-system-x86_64 is not installed" >&2; exit 1; }
version=25.12.7
name="openwrt-$version-x86-64-generic-squashfs-combined.img"
folder="downloads"
disk="$folder/$name"

mkdir -p "$folder"
if [ ! -f "$disk" ]; then
    [ -f "$disk.gz" ] || curl -fL -o "$disk.part" \
        "https://downloads.openwrt.org/releases/$version/targets/x86/64/$name.gz"
    [ -f "$disk.gz" ] || mv "$disk.part" "$disk.gz"
    gunzip -k "$disk.gz"
fi

# the configuration to start with, with the ports as a plain OpenWrt has them
files="$(mktemp -d)"
copy=
trap '[ -z "$copy" ] || kill "$copy" 2> /dev/null || true; rm -rf "$files"' EXIT
cp "$apk" "$files/netcli.apk"
if [ -f "$here/config.boot" ]; then
    sed 's/eth0/WAN_PORT/; s/eth1/eth0/; s/WAN_PORT/eth1/' "$here/config.boot" > "$files/config.boot"
else
    echo "no config.boot next to $0: only the package is copied" >&2
fi

# waits until the machine answers
(
    until scp -O -P 2222 -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null \
        -o ConnectTimeout=5 "$files"/* root@127.0.0.1:/root/; do sleep 2; done < /dev/null > /dev/null 2>&1
    printf '\r\n\r\n=== the package is there, press Enter, remove LuCI and install it: ===\r\n'
    printf "apk del \$(apk info | grep -E '^(luci|liblucihttp|rpcd-mod-luci|uhttpd)')\r\n"
    printf 'apk update && apk add --allow-untrusted /root/netcli.apk\r\n'
) &
copy=$!

# -snapshot: the disk stays as it was downloaded
qemu-system-x86_64 -accel kvm -accel tcg -m 256 -nographic -snapshot \
    -drive file="$disk",if=virtio,format=raw \
    -nic user,model=virtio,net=192.168.1.0/24,host=192.168.1.2,hostfwd=tcp:127.0.0.1:2222-192.168.1.1:22 \
    -nic user,model=virtio
