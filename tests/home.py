#!/usr/bin/env python3
"""Tests the package for home routers in QEMU virtual machines.

The image is an OpenWrt with LuCI and WiFi whose ports are called `wan`, `lan1`
and `lan2`; DEVELOPMENT.md tells how to build it.
"""
import argparse
import os
import pathlib
import re
import shutil
import sys
import tempfile

from vm import BOOT, HOST, ROOT, VERSION, Failure, Machine, Web, check, free_port, greeting, link, together, unpack

# a stock router is the client: its WAN is in the LAN of the other
CLIENT = """
uci delete network.lan
uci commit network
service network reload
"""

WIFI = """
uci batch <<'X'
set wireless.radio0.country=UA
set wireless.radio1.country=UA
set wireless.radio0.band=2g
set wireless.radio0.channel=1
set wireless.radio0.htmode=HT20
set wireless.radio0.disabled=0
set wireless.default_radio0.encryption=none
set wireless.default_radio0.disabled=0
commit wireless
X
wifi
"""


def chapter(title):
    """The commands of a chapter of the documentation."""
    text = (ROOT / "docs/home-router.md").read_text()
    text = text.split(f"\n## {title}\n")[1].split("\n## ")[0]
    return "\n".join(re.findall(r"^set .*", text, re.M))


def home(disk, web):
    ssh = free_port()
    lan, client_port = link()
    router = Machine("router", disk, [
        f"user,net=10.0.2.0/24,hostfwd=tcp:127.0.0.1:{ssh}-10.0.2.15:22",
        lan,
        link()[0],  # nobody at the other end
    ])
    client = Machine("client", disk, [client_port])
    download = f"wget -q -O /tmp/got http://{HOST}:{web.port}/data && md5sum /tmp/got"

    def works(when):
        client.wait(f"the client has a route {when}", "ip route | grep 'default via 192.168.1.1'", BOOT)
        # OpenWrt's firewall needs a moment to notice a new bridge
        client.wait(f"the client reaches the WAN {when}", f"{download} | grep {web.md5}", 20)
        router.wait(f"WiFi is in the LAN {when}", "ls /sys/class/net/br*/brif | grep phy0", BOOT)
        check(f"SSH is closed on the WAN {when}", greeting(ssh) == b"")

    try:
        together(router.start, lambda: client.start(network="true"))
        router.sh(WIFI)
        client.sh(CLIENT)
        works("before the installation")
        router.sh("md5sum /etc/config/* > /tmp/before")
        # the repositories cannot be reached here
        ok, out = router.sh(f"cd /tmp && wget -q http://{HOST}:{web.port}/netcli.apk && "
                            "apk add --no-network --allow-untrusted ./netcli.apk")
        check("the package is installed", ok, out)
        ok, out = router.sh("md5sum -c /tmp/before")
        check("this changes nothing", ok, out)
        ok, out = router.cli("show version\nshow interfaces\nshow interfaces detail\nshow ip route\nshow arp\n"
                             "show dhcp server leases\nshow log | count\nshow firewall\nshow system")
        check(f"show commands work in {VERSION}", ok and VERSION in out and "Usage" not in out, out)
        for line, why in [
            ("show system image", "Too many arguments"),
            ("reset system factory-default now", "Unknown command"),
            ("monitor traffic interface lan1", "apk add tcpdump-mini"),
            ("configure\nset interfaces wireguard wg0 address 10.9.0.1/24\ncommit\nexit discard",
             "apk add wireguard-tools"),
        ]:
            ok, out = router.cli(line)
            check(f"the answer is: {why}", not ok and why in out, out)

        ok, out = router.cli("configure\nset interfaces bridge br0 member interface lan1\ncommit\nexit discard")
        check("half of a bridge is refused", not ok and "with lan2" in out, out)
        router.configure("the network is taken over", chapter("Take over the network"))
        works("over br0")
        ok, out = router.sh("ip link show br-lan")
        check("br-lan is gone", not ok, out)
        router.configure("the firewall is taken over", chapter("Take over the firewall"))
        works("through the new firewall")
        ok, out = router.cli("configure\nsave\nexit")
        check("the configuration is saved", ok, out)

        router.sh("sync")
        router.kill()
        router.start()
        works("after a power cut")
        ok, out = router.sh("apk del --no-network netcli && ! ls /etc/rc.d | grep netcli && sync")
        check("the package is removed", ok, out)
        router.kill()
        router.start()
        works("without NetCLI")
    finally:
        router.kill()
        client.kill()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=pathlib.Path)
    parser.add_argument("package", type=pathlib.Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="netcli-home-") as folder:
        folder = pathlib.Path(folder)
        disk = folder / "disk.img"
        unpack(args.image, disk)
        web = Web(folder / "web", args.image.resolve(strict=True))
        shutil.copy(args.package, folder / "web/netcli.apk")
        try:
            home(disk, web)
        except Failure as e:
            if logs := os.environ.get("VM_LOGS"):
                for log in folder.glob("*.log"):
                    shutil.copy(log, logs)
            sys.exit(f"FAIL  {e}")
    print("all passed")


if __name__ == "__main__":
    main()
