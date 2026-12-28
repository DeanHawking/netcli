#!/usr/bin/env python3
"""Tests the image for QEMU as packages.yml builds it: a router and a client.

Nothing is installed or configured: the first start has to be enough.
"""
import argparse
import pathlib
import sys
import tempfile

from vm import BOOT, HOST, Failure, Machine, Web, check, free_port, greeting, link, save_logs, together, unpack


def test(disk, web):
    ssh = free_port()
    lan, client_port = link()
    router = Machine("router", disk, [f"user,net=10.0.2.0/24,hostfwd=tcp:127.0.0.1:{ssh}-10.0.2.15:22", lan])
    # the same image: what is the WAN there is in the LAN here
    client = Machine("client", disk, [client_port])
    download = f"wget -q -O /tmp/got http://{HOST}:{web.port}/data && md5sum /tmp/got | grep {web.md5}"

    def works(when):
        router.wait(f"the router reaches the WAN {when}", download, BOOT)
        client.wait(f"the client gets an address {when}", "ip route | grep 'default via 192.168.1.1'", BOOT)
        client.wait(f"the client reaches the WAN {when}", download)
        check(f"SSH is closed on the WAN {when}", greeting(ssh) == b"")

    try:
        together(router.start, lambda: client.start(network="true"))
        works("after the first start")
        ok, out = router.sh("! apk info | grep -E '^(luci|uhttpd)'")
        check("there is no LuCI", ok, out)
        ok, out = router.cli("show version\nconfigure\ncommit\nexit")
        check("the configuration is in effect", ok and "no changes" in out, out)
        router.configure("a change is committed", "set system host-name changed\nsave")
        router.sh("sync")
        router.kill()
        router.start()
        check("root gets NetCLI at login", router.prompt.endswith("$ "), router.prompt)
        works("after a power cut")
    finally:
        router.kill()
        client.kill()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=pathlib.Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="netcli-image-") as folder:
        folder = pathlib.Path(folder)
        web = Web(folder / "web")
        unpack(args.image, folder / "disk.img")
        try:
            test(folder / "disk.img", web)
        except Failure as e:
            save_logs(folder)
            sys.exit(f"FAIL  {e}")
    print("all passed")


if __name__ == "__main__":
    main()
