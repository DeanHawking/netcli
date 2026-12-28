#!/usr/bin/env python3
"""Tests the package in QEMU virtual machines.

It is installed on a plain OpenWrt, which gets the configuration of
config.boot: eth0 is the WAN and eth1 the LAN. The groups
of tests run at the same time, each with its own router. Without KVM they take
about ten minutes. Needs qemu-system-x86_64 and the internet.
"""
import argparse
import functools
import hashlib
import http.server
import os
import pathlib
import random
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
VERSION = re.search(r'^version = "(.+)"', (ROOT / "netcli-rs/Cargo.toml").read_text(), re.M)[1]
HOST = "10.0.2.2"  # this machine, seen from the WAN side
BOOT = 240  # seconds; a few with KVM, under a minute without
PACKAGES = "https://downloads.openwrt.org"


class Failure(Exception):
    pass


def check(what, ok, output=""):
    if not ok:
        raise Failure(f"{what}\n{output}")
    print(f"ok    {what}", flush=True)


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def link():
    """A cable: a port for either end. It survives a restart of the machines."""
    a, b = free_port(), free_port()
    end = "socket,udp=127.0.0.1:{},localaddr=127.0.0.1:{}"
    return end.format(a, b), end.format(b, a)


def greeting(port):
    """What an SSH server says at a port of this machine, or nothing."""
    try:
        with socket.create_connection(("127.0.0.1", port), 5) as s:
            s.settimeout(5)
            return s.recv(20)
    except OSError:
        return b""


def recipe(title, values={}):
    """The commands of a recipe in the documentation, with other values."""
    text = (ROOT / "docs/recipes.md").read_text()
    text = text.split(f"\n## {title}\n")[1].split("\n## ")[0]
    for old, new in values.items():
        if old not in text:
            raise Failure(f"the recipe '{title}' does not contain {old}")
        text = text.replace(old, new)
    return "\n".join(re.findall(r"^(?:set|delete) .*", text, re.M))


def together(*jobs):
    """Runs functions at the same time; fails if one of them does."""
    errors = []

    def run(job):
        try:
            job()
        except Exception as e:
            errors.append(e)

    threads = [threading.Thread(target=run, args=(job,)) for job in jobs]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    if errors:
        raise errors[0]


class Machine:
    """An OpenWrt; the serial port is logged in as root."""

    def __init__(self, name, disk, nics):
        self.name, self.nics = name, nics
        self.disk = disk.with_name(f"{name}.img")
        self.serial = disk.with_name(f"{name}.sock")
        self.log = disk.with_name(f"{name}.log")
        shutil.copy(disk, self.disk)
        self.process = None

    def mac(self, nic):
        return "52:54:00:%02x:%02x:%02x" % (*self.name.encode()[:2], nic)

    def start(self, network="ip route | grep -q default"):
        """Starts it and waits until the command `network` succeeds."""
        self.serial.unlink(missing_ok=True)
        argv = ["qemu-system-x86_64", "-accel", "kvm", "-accel", "tcg"]
        # one CPU: with two, writing an image can hang without KVM.
        # -no-reboot: a restart may hang in GRUB, so it ends QEMU instead
        argv += ["-m", "256", "-smp", "1", "-no-reboot", "-display", "none"]
        argv += ["-drive", f"file={self.disk},if=virtio,format=raw"]
        argv += ["-serial", f"unix:{self.serial},server=on,wait=off"]
        for i, nic in enumerate(self.nics):
            argv += ["-netdev", f"{nic},id=n{i}", "-device", f"virtio-net-pci,host_mtu=1500,netdev=n{i},mac={self.mac(i)}"]
        with open(self.log, "ab") as log:
            self.process = subprocess.Popen(argv, stdin=subprocess.DEVNULL, stdout=log, stderr=log)
        self.text = ""
        self.socket = socket.socket(socket.AF_UNIX)
        self.socket.settimeout(1)
        end = time.time() + 10
        while True:
            try:
                self.socket.connect(str(self.serial))
                break
            except OSError:
                if time.time() > end:
                    raise Failure(f"{self.name}: QEMU did not start") from None
                time.sleep(0.2)
        self.prompt = self.read(r"root@[^\n]*[#$] ", BOOT, nudge=b"\n")[0]
        # it is NetCLI, or the shell if this was before the end of the first boot
        self.socket.sendall(b"ash\n")
        self.read(r":~# ", BOOT)
        self.sh("dmesg -n 1", BOOT)
        started = "logread | grep -q 'procd: - init complete'"
        self.wait(f"{self.name} starts", f"{started} && {network}", BOOT)

    def kill(self):
        if self.process:
            self.process.kill()
            self.process.wait()
            self.socket.close()

    def read(self, pattern, seconds, nudge=None):
        end = time.time() + seconds
        while not (found := re.search(pattern, self.text, re.S)):
            if time.time() > end:
                raise Failure(f"{self.name}: timeout; the console ends with\n{self.text[-1500:]}")
            try:
                data = self.socket.recv(65536)
            except socket.timeout:
                if nudge:
                    self.socket.sendall(nudge)
                continue
            if not data:
                raise Failure(f"{self.name}: the machine is gone\n{self.text[-1500:]}")
            self.text += data.decode(errors="replace")
            with open(self.log, "ab") as log:
                log.write(data)
        self.text = self.text[found.end():]
        return found

    def send(self, script):
        """Runs a script, line by line so that the serial port keeps up."""
        for line in ["cat > /tmp/script <<'XEOF'", *script.strip().split("\n"), "XEOF"]:
            self.socket.sendall(line.encode() + b"\n")
            time.sleep(0.03)
        # the quotes keep the echo of this line from looking like its output
        self.socket.sendall(b"echo BE''GIN; sh /tmp/script 2>&1; echo E''ND $?\n")

    def sh(self, script, seconds=60):
        """(exit status is 0, output) of a shell script."""
        self.text = ""
        self.send(script)
        found = self.read(r"BEGIN\r?\n(.*)END (\d+)", seconds)
        # without the colours of `ip`
        return found[2] == "0", re.sub(r"\r|\x1b\[[0-9;]*m", "", found[1])

    def cli(self, lines, seconds=90):
        return self.sh(f"netcli <<'CLI'\n{lines.strip()}\nCLI", seconds)

    def configure(self, what, lines):
        ok, out = self.cli(f"configure\n{lines.strip()}\ncommit\nexit")
        check(what, ok and "reload failed" not in out, out)

    def wait(self, what, script, seconds=60):
        end = time.time() + seconds
        while True:
            ok, out = self.sh(script)
            if ok or time.time() > end:
                return check(what, ok, out)
            time.sleep(1)


SHOW = """
show arp
show configuration
show configuration commands
show conntrack table ipv4
show conntrack table ipv6
show date
show dhcp client leases
show dhcp server leases
show dhcpv6 server leases
show firewall
show interfaces
show interfaces counters
show interfaces detail
show interfaces ethernet
show interfaces ethernet eth0 brief
show interfaces ethernet eth0 physical
show interfaces json
show ip neighbors
show ip route
show ipv6 neighbors
show ipv6 route
show log
show nat source rules
show nat destination rules
show system
show system connections
show system json
show system processes
show system storage
show version
"""

# the client is the same system with one port
CLIENT = """
delete service
delete interfaces ethernet eth0 address dhcpv6
delete interfaces ethernet eth0 dhcpv6-options
delete interfaces ethernet eth1
delete firewall
set system host-name client
"""

CLIENT6 = """
set interfaces ethernet eth0 ipv6 address autoconf
"""

OPEN_SSH = """
set firewall ipv4 input filter rule 20 action accept
set firewall ipv4 input filter rule 20 protocol tcp
set firewall ipv4 input filter rule 20 destination port 22
"""

ZONES = """
delete firewall
set firewall ipv4 name ALL default-action accept
set firewall ipv6 name ALL default-action accept
set firewall ipv4 name WAN-LOCAL rule 20 action accept
set firewall ipv4 name WAN-LOCAL rule 20 protocol tcp
set firewall ipv4 name WAN-LOCAL rule 20 destination port 22
set firewall zone LAN interface eth1
set firewall zone LAN from LOCAL firewall name ALL
set firewall zone LAN from LOCAL firewall ipv6-name ALL
set firewall zone WAN interface eth0
set firewall zone WAN from LAN firewall name ALL
set firewall zone WAN from LAN firewall ipv6-name ALL
set firewall zone WAN from LOCAL firewall name ALL
set firewall zone WAN from LOCAL firewall ipv6-name ALL
set firewall zone LOCAL local-zone
set firewall zone LOCAL from LAN firewall name ALL
set firewall zone LOCAL from LAN firewall ipv6-name ALL
set firewall zone LOCAL from WAN firewall name WAN-LOCAL
"""

OFFLOAD = """
set firewall flowtable FT interface eth0
set firewall flowtable FT interface eth1
set firewall ipv4 forward filter rule 10 action offload
set firewall ipv4 forward filter rule 10 offload-target FT
set firewall ipv6 forward filter rule 10 action offload
set firewall ipv6 forward filter rule 10 offload-target FT
"""

COUNT_FORWARDED = """
nft add table inet test
nft 'add chain inet test forward { type filter hook forward priority -10; }'
nft add rule inet test forward counter
"""


def network(disk, web):
    ssh = free_port()
    lan, client_port = link()
    router = Machine("router", disk, [
        f"user,net=10.0.2.0/24,hostfwd=tcp:127.0.0.1:{ssh}-10.0.2.15:22",
        lan,
    ])
    client = Machine("client", disk, [client_port])

    def banner():
        return greeting(ssh)

    download = f"wget -q -O /tmp/got http://{HOST}:{web.port}/data && md5sum /tmp/got"
    try:
        router.start()
        ok, out = router.cli(SHOW)
        check("all show commands work", ok, out)
        check(f"show version tells {VERSION}", VERSION in out, out)
        ok, out = router.sh("logread | grep 'not applied'")
        check("the default configuration is applied", not ok, out)
        check("SSH is closed on the WAN", banner() == b"")
        router.configure("a firewall rule is committed", OPEN_SSH)
        check("SSH is open on the WAN", banner().startswith(b"SSH-2.0"))

        client.start(network="true")
        client.configure("the client is configured", CLIENT)
        client.wait("the client gets an address and a route", "ip route | grep 'default via 192.168.1.1'")
        ok, out = client.sh(download)
        check("the client reaches the WAN", ok and web.md5 in out, out)
        ok, out = router.cli("show dhcp server leases")
        check("the lease is shown", ok and client.mac(0) in out, out)

        address = re.search(r"192\.168\.1\.\d+", out)[0]
        client.configure("the client has an SSH server", "set service ssh port 22")
        router.wait("it answers", f"ssh -y root@{address} true < /dev/null")
        ok, out = router.sh(f"ssh root@{address} 'echo $((6 * 7)) > /tmp/answer; cat /tmp/answer' < /dev/null")
        check("a command over SSH runs in the shell", ok and "42" in out, out)
        ok, out = router.cli(f"scp root@{address}:/tmp/answer /tmp\nscp /tmp/answer root@{address}:/tmp/back")
        check("scp copies in both directions", ok and "42" in router.sh("cat /tmp/answer")[1]
              and "42" in client.sh("cat /tmp/back")[1], out)
        ok, out = router.sh(f"echo 'show version' | ssh root@{address}")
        check("SSH opens NetCLI", ok and f"{VERSION}" in out, out)
        ok, out = router.cli(f"wget http://{HOST}:{web.port}/data to /tmp/data\nnslookup localhost 127.0.0.1\ntop")
        check("a file is downloaded", ok and web.md5 in router.sh("md5sum /tmp/data; rm /tmp/data")[1], out)

        router.configure("a firewall with zones is committed", ZONES)
        check("SSH is open with zones", banner().startswith(b"SSH-2.0"))
        ok, out = client.sh(download)
        check("the client downloads through the zones", ok and web.md5 in out, out)
        router.configure("flow offloading is committed", OFFLOAD)
        router.sh(COUNT_FORWARDED)
        ok, out = client.sh(download)
        check("the client downloads again", ok and web.md5 in out, out)
        out = router.sh("nft list table inet test")[1]
        packets = int(re.search(r"packets (\d+)", out)[1])
        check(f"it goes past the firewall ({packets} packets did not)", 0 < packets < 1000, out)

        ok, out = router.cli("configure\nsave\nset system host-name temporary\ncommit-confirm 1\nexit")
        check("commit-confirm is accepted", ok, out)
        check("it applies", "temporary" in router.sh("uci get system.@system[0].hostname")[1])
        router.wait("it is rolled back", "[ $(uci get system.@system[0].hostname) = OpenWrt ]", 120)

        router.sh("sync")
        router.kill()
        router.start()
        check("root gets NetCLI at login", router.prompt.endswith("$ "), router.prompt)
        ok, out = router.sh("cp /etc/passwd /tmp/old; netcli --no-autostart; grep ^root /etc/passwd; "
                            "netcli --autostart; cmp /etc/passwd /tmp/old")
        check("the login can be changed", ok and ":/bin/ash" in out, out)
        ok, out = router.cli("show configuration commands")
        check("the saved configuration survives a power cut", "offload-target" in out, out)
        check("SSH is still open on the WAN", banner().startswith(b"SSH-2.0"))
        client.wait("the client still reaches the WAN", download)
    finally:
        router.kill()
        client.kill()


# The provider is the same system with a PPPoE server, set up by hand: it is
# not what is tested here.
PROVIDER = """
delete firewall
delete service
delete interfaces ethernet eth1 address
delete interfaces ethernet eth0 dhcpv6-options
set interfaces ethernet eth1 address 198.51.100.1/24
set interfaces ethernet eth1 address 2001:db8:f::1/64
set system host-name provider
"""

PROVIDER_PPP = """
cat > /etc/ppp/pppoe-server-options <<'X'
require-chap
lcp-echo-interval 5
lcp-echo-failure 3
mtu 1492
mru 1492
+ipv6
X
echo '"me@isp" * "it'"'"'s a b" *' > /etc/ppp/chap-secrets
uci batch <<'X'
set network.subscriber=interface
set network.subscriber.proto=static
set network.subscriber.device=ppp0
set network.subscriber.ip6addr=2001:db8::1/48
set dhcp.subscriber=dhcp
set dhcp.subscriber.interface=subscriber
set dhcp.subscriber.ra=server
set dhcp.subscriber.dhcpv6=server
set dhcp.subscriber.ra_default=2
commit
X
/etc/init.d/network reload
/etc/init.d/odhcpd restart
pppoe-server -k -I eth1 -C isp -L 203.0.113.1 -R 203.0.113.50 -O /etc/ppp/pppoe-server-options
"""

PROVIDER_WIREGUARD = """
wg genkey > /tmp/key
ip link add wg0 type wireguard
wg set wg0 listen-port 51820 private-key /tmp/key peer {key} allowed-ips 10.9.0.1/32,192.168.1.0/24
ip addr add 10.9.0.2/24 dev wg0
ip link set wg0 up
ip route add 192.168.1.0/24 dev wg0
wg show wg0 public-key
"""

WIREGUARD = """
wg genkey > /tmp/key
ip link add wg0 type wireguard
wg set wg0 listen-port 51820 private-key /tmp/key peer {key} allowed-ips 10.9.0.1/32,192.168.1.0/24
ip addr add 10.9.0.2/24 dev wg0
ip link set wg0 up
ip route add 192.168.1.0/24 dev wg0
wg show wg0 public-key
"""

PPPOE = """
delete interfaces ethernet eth0 address
delete interfaces ethernet eth0 dhcpv6-options
set interfaces pppoe pppoe0 source-interface eth0
set interfaces pppoe pppoe0 authentication username me@isp
set interfaces pppoe pppoe0 authentication password "it's a b"
set interfaces pppoe pppoe0 ipv6 address autoconf
set interfaces pppoe pppoe0 dhcpv6-options pd 0 length 56
set interfaces pppoe pppoe0 dhcpv6-options pd 0 interface eth1 address 1
set nat source rule 100 outbound-interface name pppoe0
"""

WIREGUARD = """
set interfaces wireguard wg0 address 10.9.0.1/24
set interfaces wireguard wg0 private-key {private}
set interfaces wireguard wg0 peer provider public-key {peer}
set interfaces wireguard wg0 peer provider address 203.0.113.1
set interfaces wireguard wg0 peer provider port 51820
set interfaces wireguard wg0 peer provider allowed-ips 10.9.0.2/32
set interfaces wireguard wg0 peer provider persistent-keepalive 5
set firewall group interface-group LAN interface wg0
"""


def provider(disk, web):
    lan, client_port = link()
    wan, provider_port = link()
    router = Machine("router", disk, [wan, lan])
    client = Machine("client", disk, [client_port])
    isp = Machine("provider", disk, ["user,net=10.0.2.0/24", provider_port])
    download = f"wget -q -O /tmp/got http://{HOST}:{web.port}/data && md5sum /tmp/got"

    def everything_works(when):
        router.wait(f"PPPoE is up {when}", "ip route | grep -q 'default via 203.0.113.1 dev pppoe0'", BOOT)
        ok, out = router.sh("cat /sys/class/net/eth0/mtu /sys/class/net/pppoe0/mtu")
        check(f"the MTU is right {when}", out.split() == ["1500", "1492"], out)
        client.wait(f"the client has an IPv4 route {when}", "ip route | grep 'default via 192.168.1.1'")
        ok, out = client.sh(download)
        check(f"it downloads over PPPoE {when}", ok and web.md5 in out, out)

        address = "ip -6 -o addr show dev eth0 scope global | grep -o '2001:db8:[0-9a-f:]*'"
        client.wait(f"the client has an IPv6 address {when}", address, BOOT)
        # 1444 bytes of data make a packet of 1492, the most that PPPoE takes
        client.wait(f"it reaches the provider over IPv6 {when}", "ping -6 -c 1 -W 3 -s 1444 2001:db8:f::1")
        own = client.sh(address)[1].split()[0]
        # from an address that the router has a route to, or no answer proves nothing
        ok, out = isp.sh(f"ip -6 route get {own} && ping -6 -c 2 -W 2 -I 2001:db8:f::1 {own}")
        check(f"the client is closed from outside {when}", not ok and "dev ppp0" in out, out)

        client.wait(f"the client reaches the other end of WireGuard {when}", "ping -c 1 -W 3 10.9.0.2")
        ok, out = isp.sh("ping -c 1 -W 3 192.168.1.1")
        check(f"the other end reaches the LAN {when}", ok, out)

    try:
        together(
            lambda: router.start(network="true"),
            lambda: client.start(network="true"),
            isp.start,
        )
        ok, out = isp.sh("apk update && apk add rp-pppoe-server", BOOT)
        check("the provider gets a PPPoE server", ok, out)
        isp.configure("the provider is configured", PROVIDER)
        ok, out = isp.sh(PROVIDER_PPP)
        check("the PPPoE server runs", ok, out)
        client.configure("the client is configured", CLIENT + CLIENT6)

        private, public = router.sh("wg genkey | tee /tmp/key; wg pubkey < /tmp/key")[1].split()
        ok, out = isp.sh(PROVIDER_WIREGUARD.format(key=public))
        check("the other end of WireGuard runs", ok, out)
        login = {"'my password'": '"it\'s a b"'}
        router.configure("PPPoE is committed", recipe("PPPoE", login))
        router.configure("WireGuard is committed", WIREGUARD.format(private=private, peer=out.split()[-1]))
        everything_works("after the commit")

        ok, out = router.cli("show interfaces\nshow interfaces wireguard wg0 summary\nshow ipv6 route")
        check("PPPoE and WireGuard are shown", ok and "pppoe0" in out and "handshake" in out, out)
        ok, out = router.cli("disconnect interface pppoe0")
        router.wait("PPPoE is disconnected", "! ip link show pppoe0")
        ok, out = router.cli("show interfaces pppoe\nconnect interface pppoe0")
        check("it is shown as down", ok and re.search(r"pppoe0 +- +u/D", out), out)
        router.wait("PPPoE is connected again", "ip route | grep -q 'default via 203.0.113.1 dev pppoe0'", BOOT)
        ok, out = router.cli("configure\nsave\nexit")
        check("the configuration is saved", ok, out)
        router.sh("sync")
        router.kill()
        router.start(network="true")
        everything_works("after a power cut")

        router.configure("an MTU is committed", "set interfaces pppoe pppoe0 mtu 1480")
        mtu = "[ $(cat /sys/class/net/pppoe0/mtu) = 1480 ] && [ $(cat /sys/class/net/eth0/mtu) = 1500 ]"
        router.wait("only PPPoE gets it", mtu, BOOT)

        router.wait("PPPoE is up with it", "ip route | grep -q 'default via 203.0.113.1 dev pppoe0'", BOOT)
        lan = "ip -6 -o addr show dev eth1 scope global | grep -o '2001:db8:[0-9a-f:]*'"
        router.wait("the LAN has its IPv6 network again", lan, BOOT)
        own = router.sh(lan)[1].split()[0]
        isp.wait("the provider has a route to it", f"ip -6 route get {own} | grep ppp0", BOOT)
        # the provider gives another address each time
        wan = re.search(r"203\.0\.113\.\d+", router.sh("ip -4 addr show pppoe0")[1])[0]
        v4, v6 = f"ping -c 2 -W 3 {wan}", f"ping -6 -c 2 -W 3 -I 2001:db8:f::1 {own}"
        for ping in (v4, v6):
            ok, out = isp.sh(ping)
            check("the router does not answer ping from the WAN", not ok and "100% packet loss" in out, out)
        router.configure("answers to ping are committed", recipe("Answer ping from the WAN"))
        for ping in (v4, v6):
            isp.wait("the router answers ping from the WAN", ping)

        phone = isp.sh("wg show wg0 public-key")[1].strip()
        keys = {"a" * 43 + "=": private, "b" * 43 + "=": phone}
        router.configure("WireGuard for a phone is committed",
                         "delete interfaces wireguard\ndelete firewall group interface-group LAN interface wg0\n" + recipe("WireGuard", keys))
        isp.sh(f"wg set wg0 peer {public} endpoint {wan}:51820 persistent-keepalive 5")
        isp.wait("the phone reaches the LAN", "ping -c 1 -W 3 -I 10.9.0.2 192.168.1.1")
    finally:
        for machine in (router, client, isp):
            machine.kill()


def recipes(disk, web):
    """The recipes of the documentation with real traffic."""
    ssh, forwarded = free_port(), free_port()
    port1, client_port = link()
    port2, second_port = link()
    wan = "user,net=10.0.2.0/24"
    wan += f",hostfwd=tcp:127.0.0.1:{ssh}-10.0.2.15:22,hostfwd=tcp:127.0.0.1:{forwarded}-10.0.2.15:8080"
    router = Machine("router", disk, [wan, port1, port2])
    client = Machine("client", disk, [client_port])
    second = Machine("second", disk, [second_port])
    download = f"wget -q -O /tmp/got http://{HOST}:{web.port}/data && md5sum /tmp/got"

    def downloads(what, machine):
        ok, out = machine.sh(download)
        check(what, ok and web.md5 in out, out)

    def pings(machine, address):
        return machine.sh(f"ping -c 2 -W 3 {address}")

    def closed(what, machine, address):
        ok, out = pings(machine, address)
        check(what, not ok and "100% packet loss" in out, out)

    try:
        together(router.start, lambda: client.start(network="true"), lambda: second.start(network="true"))
        router.configure("a fixed address and a second network are committed", "\n".join([
            recipe("A fixed address for a computer", {"52:54:00:12:34:56": client.mac(0)}),
            recipe("Another trusted network"),
        ]))
        together(
            lambda: client.configure("the client is configured", CLIENT),
            lambda: second.configure("the second client is configured", CLIENT.replace("name client", "name second")),
        )
        client.cli("renew dhcp interface eth0")  # it had another one
        client.wait("the client gets its fixed address", "ip -4 addr show eth0 | grep '192.168.1.20/24'")
        second.wait("the second one is in the other network", "ip route | grep 'default via 192.168.2.1'")
        downloads("the second network reaches the WAN", second)
        there = re.search(r"192\.168\.2\.\d+(?=/24)", second.sh("ip -4 addr show eth0")[1])[0]
        ok, out = pings(client, there)
        check("the trusted networks reach each other", ok, out)

        client.sh("/etc/init.d/uhttpd stop; dropbear -p 80")  # it speaks first, a web server does not
        check("the port is closed", greeting(forwarded) == b"")
        router.configure("port forwarding is committed", recipe("Port forwarding"))
        check("the port leads to the client", greeting(forwarded).startswith(b"SSH-2.0"))
        check("SSH of the router stays closed", greeting(ssh) == b"")
        router.configure("SSH for another network is committed", recipe("SSH from the WAN"))
        check("SSH is closed for this one", greeting(ssh) == b"")
        router.configure("SSH for this network is committed",
                         "set firewall ipv4 input filter rule 30 source address 10.0.2.0/24")
        check("SSH is open", greeting(ssh).startswith(b"SSH-2.0"))

        router.configure("a guest network is committed", recipe("A guest network"))
        client.configure("the client becomes a guest", """
delete interfaces ethernet eth0 address
set interfaces ethernet eth0 vif 20 address dhcp
""")
        client.wait("the guest gets an address", "ip route | grep 'default via 192.168.20.1'")
        downloads("the guest reaches the WAN", client)
        ok, out = client.sh("nslookup OpenWrt.lan 192.168.20.1")
        check("the guest gets answers from the DNS server", ok, out)
        closed("the guest does not reach the trusted network", client, there)
        for address in ("192.168.20.1", "192.168.1.1", "192.168.2.1"):
            closed(f"the guest does not reach the router at {address}", client, address)

        router.configure("a fixed address on the WAN is committed", recipe("A fixed address on the WAN", {
            "198.51.100.10": "10.0.2.15", "198.51.100.1\n": "10.0.2.2\n", "1.1.1.1": "10.0.2.3",
        }))
        ok, out = router.sh("ip route")
        check("the default route is the static one", ok and "default via 10.0.2.2" in out and "metric 210" not in out, out)
        downloads("the second network still reaches the WAN", second)
    finally:
        for machine in (router, client, second):
            machine.kill()


def system(disk, web):
    machine = Machine("system", disk, [
        "user,net=10.0.2.0/24",
        "user,net=192.168.1.0/24,host=192.168.1.2",
    ])
    try:
        machine.start()
        ok, out = machine.cli("configure\nset system host-name kept\ncomment system 'my router'\n"
                              "commit comment 'a name'\nsave\nexit")
        check("a host name is saved", ok, out)
        ok, out = machine.cli("show system commit")
        log = r"0 +20\d\d-\d\d-\d\d \d\d:\d\d:\d\d by root via cli\n +a name\n1 +20.* via init"
        check("the commit is logged", ok and re.search(log, out), out)
        ok, out = machine.cli("ping 127.0.0.1 | match bytes.from | count")
        check("output can be filtered", ok and re.search(r"^3$", out, re.M), out)
        # all of it arrives before the first prompt
        machine.text = ""
        machine.socket.sendall(b"netcli\nconfigure\nset system host-name pasted\ncompare\nexit discard\nexit\n")
        machine.read(r"\+[^\n]*host-name pasted", 60)
        machine.read(r":~# ", 60)
        check("pasted lines are run one by one", True)
        machine.text = ""
        machine.socket.sendall(b"netcli\nconfigure\nset system host-name other\ncommit\n"
                               b"set system host-name kept\ncommit\nexit\nexit\n")
        for _ in range(2):
            machine.read(r"Warning: the prompt shows the new host name after the next login", 60)
        machine.read(r":~# ", 60)
        check("a new host name is said to appear at the next login", True)
        address = "ip -4 addr show eth0 | grep -q 'inet '"
        ok, out = machine.cli("show dhcp client leases\nrelease dhcp interface eth0")
        check("the DHCP client has a lease", ok and "10.0.2.15/24" in out, out)
        machine.wait("it is released", f"! {address}")
        ok, out = machine.cli("renew dhcp interface eth0")
        machine.wait("a new one is taken", address)
        ok, out = machine.cli("restart dhcp server\nrestart ntp\nrestart router-advert\nrestart ssh\n"
                              "reset dns forwarding all\nreset conntrack now")
        check("services restart, connections are forgotten", ok, out)
        machine.wait("the services run", "pidof dnsmasq && pidof odhcpd && pidof ntpd && pidof dropbear")
        for what, why in [
            ("address 10.77.0.0/24", "not the address of a host"),
            ("mtu 9000", "supports an MTU of 1500 at most"),
        ]:
            ok, out = machine.cli(f"configure\nset interfaces ethernet eth1 {what}\ncommit\nexit discard")
            check(f"'{what}' is refused", not ok and why in out, out)
        fin, vlan = "net.ipv4.tcp_fin_timeout", "net.ipv4.conf.eth1/20.arp_ignore"
        parameter = "system sysctl parameter"
        values = f"sysctl -n {fin} {vlan} net.ipv4.ip_local_port_range | xargs"
        old = machine.sh(f"sysctl -n {fin}; cat /etc/sysctl.conf")[1]
        ok, out = machine.cli(f"configure\nset {parameter} {fin} value 25\n"
                              f"set {parameter} net.ipv4.ip_local_port_range value '20000 30000'\n"
                              "set interfaces ethernet eth1 vif 20 address 10.20.0.1/24\n"
                              f"set {parameter} {vlan} value 2\n" + recipe("Settings of the kernel") + "\ncommit\nsave\nexit")
        check("settings of the kernel are taken", ok, out)
        machine.wait("the recipe is in effect", "[ $(sysctl -n net.netfilter.nf_conntrack_max) = 65536 ]")
        machine.wait("they are in effect", f"[ \"$({values})\" = '25 2 20000 30000' ]")
        for name, value, why in [(fin, "2x", "does not accept '2x'"), (fin, "25 26", "does not accept '25 26'"),
                                 ("net.ipv4.nonsense", "1", "does not have this setting"),
                                 ("kernel.version", "1", "not a setting that can be changed")]:
            ok, out = machine.cli(f"configure\nset {parameter} {name} value '{value}'\ncommit\nexit discard")
            check(f"{name} = {value} is refused", not ok and why in out, out)
        machine.wait("the settings are the old ones", f"[ \"$({values})\" = '25 2 20000 30000' ]")
        machine.kill()
        machine.start()
        machine.wait("they are in effect after a power cut", f"[ \"$({values})\" = '25 2 20000 30000' ]")
        ok, out = machine.cli("configure\ndelete system sysctl\ndelete interfaces ethernet eth1 vif\ncommit\nsave\nexit")
        check("without them everything is as before",
              ok and old == machine.sh(f"sysctl -n {fin}; cat /etc/sysctl.conf")[1], out)
        bad = "/etc/nftables.d/bad.nft"
        cases = [
            # the DNS server has this port
            ("SSH cannot start", "", "dropbear does not run", "set service ssh port 53"),
            ("the firewall does not load", f"mkdir -p /etc/nftables.d; echo nonsense > {bad}",
             "the firewall does not load", "set firewall ipv4 input filter rule 77 action accept"),
        ]
        for what, prepare, why, line in cases:
            before = machine.sh("md5sum /etc/config/*; echo 'show configuration' | netcli")[1]
            machine.sh(f"{prepare or 'true'}")
            ok, out = machine.cli(f"configure\nset system host-name wrong\n{line}\ncommit\nexit discard")
            check(f"a commit fails if {what}", not ok and why in out and "Nothing was committed" in out, out)
            machine.sh(f"rm -f {bad}")
            after = machine.sh("md5sum /etc/config/*; echo 'show configuration' | netcli")[1]
            check("the configuration is the old one", before == after, after)
            machine.wait("SSH runs", "ubus call service list '{\"name\": \"dropbear\"}' | grep '\"running\": true'")
        ok, out = machine.cli("configure\nset system host-name fine\ncommit\nset system host-name kept\ncommit\nexit")
        check("the next commit works", ok, out)
        ok, out = machine.sh("(sleep 3; ping -c 3 10.0.2.2; sleep 1; killall -INT tcpdump) >/dev/null & "
                             "echo 'monitor traffic interface eth0 numeric filter icmp | match request' | netcli; wait")
        check("traffic is shown", len(re.findall("> 10.0.2.2: ICMP echo request", out)) == 3, out)
    finally:
        machine.kill()


class Web:
    """Serves the folder, data to download, and the packages of OpenWrt."""

    def __init__(self, folder):
        folder.mkdir()
        data = random.randbytes(8 << 20)
        self.md5 = hashlib.md5(data).hexdigest()
        (folder / "data").write_bytes(data)

        class Handler(http.server.SimpleHTTPRequestHandler):
            def log_message(self, *_):
                pass

            def do_GET(self):
                if self.path.startswith("/releases/"):
                    try:
                        fetch(self.path, pathlib.Path(self.translate_path(self.path)))
                    except OSError as e:
                        return self.send_error(502, str(e))
                super().do_GET()

        handler = functools.partial(Handler, directory=folder)
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
        self.port = server.server_address[1]
        threading.Thread(target=server.serve_forever, daemon=True).start()


def fetch(path, file):
    """Every file is downloaded only once; `apk` checks the signatures."""
    if file.exists():
        return
    file.parent.mkdir(parents=True, exist_ok=True)
    with urllib.request.urlopen(PACKAGES + path, timeout=60) as answer:
        data = answer.read()
    with tempfile.NamedTemporaryFile(dir=file.parent, delete=False) as new:
        new.write(data)
    os.replace(new.name, file)


def unpack(image, disk):
    with open(disk, "wb") as out:
        status = subprocess.run(["gzip", "-dc", image], stdout=out, stderr=subprocess.DEVNULL)
    # 2 is a warning: OpenWrt adds data after the end of the archive
    if status.returncode not in (0, 2):
        sys.exit(f"{image} is damaged")


# as docs/home-router.md says
WITHOUT_LUCI = "apk del $(apk info | grep -E '^(luci|liblucihttp|rpcd-mod-luci|uhttpd)')"


def prepare(image, folder, web, script):
    """A disk with a plain OpenWrt on which `script` was run."""
    disk = folder / "disk.img"
    unpack(image, disk)
    # as OpenWrt has them: eth0 is the LAN and eth1 the WAN
    machine = Machine("prepare", disk, [link()[0], "user,net=10.0.2.0/24"])
    try:
        machine.start()
        ok, out = machine.sh(f"sed -i 's|{PACKAGES}|http://{HOST}:{web.port}|' /etc/apk/repositories.d/*.list\n"
                             f"apk update && {{\n{script.strip()}\n}} && "
                             # the machines are copies, and DHCPv6 needs to tell them apart
                             "uci delete network.globals.dhcp_default_duid && uci commit network && sync", BOOT)
        check("a plain OpenWrt is prepared", ok, out)
    finally:
        machine.kill()
    os.replace(machine.disk, disk)
    return disk


def save_logs(folder):
    if logs := os.environ.get("VM_LOGS"):
        for log in folder.rglob("*.log"):
            shutil.copy(log, pathlib.Path(logs, "-".join(log.relative_to(folder).parts)))


def install(web):
    """What a user does, and the configuration that the tests start with."""
    return f"""
{WITHOUT_LUCI} &&
wget -q -P /tmp http://{HOST}:{web.port}/netcli.apk &&
apk add --allow-untrusted /tmp/netcli.apk &&
apk add wireguard-tools tcpdump-mini conntrack &&
netcli --autostart &&
wget -q -O /etc/netcli/config.boot http://{HOST}:{web.port}/config.boot
"""


def run_groups(groups, disk, web):
    """Runs the groups at the same time; returns those that failed."""
    failed = []

    def run(name, group):
        folder = disk.parent / name
        folder.mkdir()
        (folder / "disk.img").symlink_to(disk)
        try:
            group(folder / "disk.img", web)
        except Exception as e:  # a bug in a test must fail it, too
            failed.append(name)
            print(f"FAIL  {name}: {type(e).__name__}: {e}", flush=True)

    threads = [threading.Thread(target=run, args=group) for group in groups.items()]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    return failed


GROUPS = {"network": network, "recipes": recipes, "system": system, "provider": provider}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=pathlib.Path, help="squashfs-combined.img.gz of OpenWrt for x86/64")
    parser.add_argument("package", type=pathlib.Path, help="netcli-*-x86_64.apk")
    parser.add_argument("group", nargs="*", help=f"{', '.join(GROUPS)} (default: all)")
    args = parser.parse_args()
    if unknown := set(args.group) - set(GROUPS):
        parser.error(f"unknown group: {', '.join(unknown)}")
    with tempfile.TemporaryDirectory(prefix="netcli-vm-") as folder:
        folder = pathlib.Path(folder)
        web = Web(folder / "web")
        shutil.copy(args.package, folder / "web/netcli.apk")
        shutil.copy(ROOT / "tests/config.boot", folder / "web")
        try:
            disk = prepare(args.image, folder, web, install(web))
            failed = run_groups({name: GROUPS[name] for name in args.group or GROUPS}, disk, web)
        except Failure as e:
            failed = [str(e)]
        if failed:
            save_logs(folder)
            sys.exit(f"failed: {', '.join(failed)}")
    print("all passed")


if __name__ == "__main__":
    main()
