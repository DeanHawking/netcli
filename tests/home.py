#!/usr/bin/env python3
"""Tests the package on a home router in QEMU virtual machines.

A plain OpenWrt gets WiFi and ports that are called `wan`, `lan1` and `lan2`.
Then everything is done as docs/home-router.md says, with `import configuration`
on one router and by hand on another. Needs qemu-system-x86_64
and the internet.
"""
import argparse
import pathlib
import re
import shutil
import sys
import tempfile

from vm import BOOT, HOST, ROOT, VERSION, WITHOUT_LUCI, Failure, Machine, Web, check, free_port, greeting, link, prepare, run_groups, save_logs, together

# WiFi without hardware, and the ports of a home router
HOME = """
apk add ip-full kmod-mac80211-hwsim wpad-basic-mbedtls &&
cat > /etc/init.d/port_names <<'X'
#!/bin/sh /etc/rc.common
START=11
boot() {
	for port in eth0:lan1 eth1:wan eth2:lan2; do
		ip link set ${port%:*} down
		ip link set ${port%:*} name ${port#*:}
	done
}
X
chmod +x /etc/init.d/port_names &&
/etc/init.d/port_names enable &&
uci batch <<'X' &&
delete network.@device[0].ports
add_list network.@device[0].ports=lan1
add_list network.@device[0].ports=lan2
set network.wan.device=wan
set network.wan6.device=wan
commit network
X
uci show network
"""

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
set wireless.default_radio0.ssid=Home
set wireless.default_radio0.encryption=sae-mixed
set wireless.default_radio0.key='a long password'
set wireless.default_radio0.disabled=0
commit wireless
X
wifi
"""

# A guest network, and more that NetCLI has to understand
GUEST = """
uci batch <<'X' &&
set network.guest_dev=device
set network.guest_dev.name=br-guest
set network.guest_dev.type=bridge
set network.guest_dev.bridge_empty=1
set network.guest=interface
set network.guest.device=br-guest
set network.guest.proto=static
set network.guest.ipaddr=192.168.60.1
set network.guest.netmask=255.255.255.0
set dhcp.guest=dhcp
set dhcp.guest.interface=guest
set dhcp.odd=cname
set dhcp.odd.cname=www.lan
set dhcp.odd.target=router.lan
set dhcp.router=domain
set dhcp.router.name=router.lan
set dhcp.router.ip=192.168.1.1
set firewall.guest=zone
set firewall.guest.name=guest
set firewall.guest.network=guest
set firewall.guest.input=REJECT
set firewall.guest.output=ACCEPT
set firewall.guest.forward=REJECT
set firewall.guest_wan=forwarding
set firewall.guest_wan.src=guest
set firewall.guest_wan.dest=wan
set firewall.guest_dns=rule
set firewall.guest_dns.src=guest
set firewall.guest_dns.dest_port='53 67'
set firewall.guest_dns.target=ACCEPT
set firewall.marked=rule
set firewall.marked.name=Marked
set firewall.marked.src=wan
set firewall.marked.mark=0x1
set firewall.marked.target=DROP
set wireless.visitors=wifi-iface
set wireless.visitors.device=radio0
set wireless.visitors.mode=ap
set wireless.visitors.network=guest
set wireless.visitors.ssid=Visitors
set wireless.visitors.encryption=sae-mixed
set wireless.visitors.key='a long password'
commit
X
service network reload; service firewall restart; service dnsmasq restart; wifi
"""

# The second radio is a phone, with a network of its own
PHONE = """
in="ip netns exec phone"
if ! ip netns list | grep -q phone; then
    ip netns add phone
    iw phy phy1 set netns name phone
    $in iw phy phy1 interface add sta0 type managed
fi
kill $(cat /tmp/wpa.pid 2>/dev/null) 2>/dev/null && sleep 1
cat > /tmp/wpa.conf <<X
network={{
    ssid="{ssid}"
    key_mgmt=SAE
    sae_password="a long password"
    ieee80211w=2
}}
X
cat > /tmp/lease.sh <<'X'
#!/bin/sh
[ "$1" = bound ] || exit 0
ip addr flush dev $interface
ip addr add $ip/24 dev $interface
ip route replace default via $router
X
chmod +x /tmp/lease.sh
$in ip addr flush dev sta0
$in wpa_supplicant -B -P /tmp/wpa.pid -i sta0 -c /tmp/wpa.conf -D nl80211
"""

# The greeting of the router's SSH server, if the phone gets it
SSH = "ip netns exec phone sh -c 'sleep 3 | nc {ip} 22 & sleep 4; kill $! 2>/dev/null'"


def chapter(title):
    """The commands of a chapter of the documentation."""
    text = (ROOT / "docs/home-router.md").read_text()
    text = text.split(f"\n## {title}\n")[1].split("\n## ")[0]
    return "\n".join(re.findall(r"^set .*", text, re.M))


def script(title, n=0):
    """A shell script of a chapter."""
    text = (ROOT / "docs/home-router.md").read_text()
    return text.split(f"\n## {title}\n")[1].split("```sh\n")[n + 1].split("```")[0]


class Home:
    """A router, a client on its cable and a phone in its WiFi."""

    def __init__(self, disk, web):
        self.web, self.ssh = web, free_port()
        lan, client_port = link()
        nobody = link()[0]
        self.router = Machine("router", disk, [
            lan,
            f"user,net=10.0.2.0/24,hostfwd=tcp:127.0.0.1:{self.ssh}-10.0.2.15:22",
            nobody,
        ])
        self.client = Machine("client", disk, [nobody, client_port])
        self.download = f"wget -q -O /tmp/got http://{HOST}:{web.port}/data && md5sum /tmp/got"

    def __enter__(self):
        try:
            together(self.router.start, lambda: self.client.start(network="true"))
            self.router.sh(WIFI)
            self.client.sh(CLIENT)
        except BaseException:
            self.__exit__()
            raise
        return self

    def __exit__(self, *_):
        self.router.kill()
        self.client.kill()

    def phone(self, ssid, net, when):
        inside = "ip netns exec phone"
        router = self.router
        router.wait(f"the WiFi {ssid} is there {when}", f"iw dev | grep 'ssid {ssid}'", BOOT)
        router.sh(PHONE.format(ssid=ssid))
        router.wait(f"a phone connects to it {when}", f"{inside} iw dev sta0 link | grep 'SSID: {ssid}'")
        lease = f"{inside} udhcpc -i sta0 -n -q -t 5 -T 1 -s /tmp/lease.sh; {inside} ip addr show sta0 | grep 'inet {net}'"
        router.wait(f"it gets an address {when}", lease)
        router.wait(f"it reaches the WAN {when}", f"{inside} sh -c '{self.download}' | grep {self.web.md5}")

    def works(self, when):
        self.client.wait(f"the client has a route {when}", "ip route | grep 'default via 192.168.1.1'", BOOT)
        # OpenWrt's firewall needs a moment to notice a new bridge
        self.client.wait(f"the client reaches the WAN {when}", f"{self.download} | grep {self.web.md5}", 20)
        self.phone("Home", "192.168.1", when)
        ok, out = self.router.sh(SSH.format(ip="192.168.1.1"))
        check(f"it reaches the router {when}", "SSH-" in out, out)
        check(f"SSH is closed on the WAN {when}", greeting(self.ssh) == b"")

    def install(self):
        add = "apk add --allow-untrusted /tmp/netcli.apk"
        ok, out = self.router.sh(f"cd /tmp && wget -q http://{HOST}:{self.web.port}/netcli.apk && "
                                 f"apk update && {add}", BOOT)
        check("the package is refused next to LuCI", not ok and "luci-base" in out, out)
        ok, out = self.router.sh(script("Install", 1), BOOT)
        check("LuCI is removed", ok, out)
        self.router.sh("md5sum /etc/config/* > /tmp/before")
        ok, out = self.router.sh(add, BOOT)
        check("the package is installed", ok, out)
        ok, out = self.router.sh("md5sum -c /tmp/before")
        check("this changes nothing", ok, out)

    def power_cut(self):
        self.router.sh("sync")
        self.router.kill()
        self.router.start()


def imported(disk, web):
    """The settings of OpenWrt become a configuration of NetCLI."""
    with Home(disk, web) as home:
        router, works, phone = home.router, home.works, home.phone
        home.install()
        ok, out = router.sh(GUEST, BOOT)
        check("OpenWrt has a guest WiFi", ok, out)
        phone("Visitors", "192.168.60", "with OpenWrt")
        ok, out = router.cli("configure\nimport configuration\nexit discard")
        check("what is not imported is told", ok and "firewall.marked: " in out and "dhcp.odd" in out, out)
        router.sh("cd /etc/config; md5sum network dhcp firewall system > /etc/before")
        ok, out = router.cli("configure\nimport configuration\ncommit")
        check("the settings of OpenWrt are committed", ok, out)
        home.power_cut()
        ok, out = router.sh("cd /etc/config && md5sum -c /etc/before && echo 'show configuration' | netcli")
        check("without 'save' a power cut brings back OpenWrt's", ok and "interfaces" not in out, out)
        phone("Visitors", "192.168.60", "with OpenWrt again")
        ok, out = router.cli("configure\nimport configuration\ncommit\nsave")
        check("the settings of OpenWrt are imported", ok and "refuse" not in out, out)
        ok, out = router.sh("! ip link show br-lan && ! ip link show br-guest")
        check("bridges are replaced", ok, out)

        def all_work(when):
            works(when)
            phone("Visitors", "192.168.60", when)
            ok, out = router.sh(SSH.format(ip="192.168.60.1"))
            check(f"guests do not reach the router {when}", "SSH-" not in out, out)
            ok, out = router.sh("nslookup www.lan 127.0.0.1")
            check(f"names of OpenWrt are known {when}", ok and "192.168.1.1" in out, out)

        all_work("as imported")
        home.power_cut()
        all_work("as imported, after a power cut")


def by_hand(disk, web):
    """The chapters of the documentation, one after the other."""
    with Home(disk, web) as home:
        router, works, phone = home.router, home.works, home.phone
        works("before the installation")
        home.install()
        login = "/etc/netcli/login"
        ok, out = router.sh(f"{script('Get NetCLI at login')}\ngrep '^root:.*:{login}$' /etc/passwd && "
                            f"sysupgrade -l | grep {login}")
        check("NetCLI is set up for the login, and an update keeps it", ok, out)
        ok, out = router.sh(f"echo 'show version' | {login}; {login} -c 'echo $((6 * 7))'")
        check("it runs NetCLI and commands", ok and VERSION in out and "42" in out, out)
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
        router.configure("the WiFi is taken over", chapter("WiFi"))
        ok, out = router.sh("uci -q get wireless.default_radio0.ifname")
        check("in its present section", ok and "wlan0" in out, out)
        works("through the WiFi of NetCLI")
        router.configure("the firewall is taken over", chapter("Take over the firewall"))
        works("through the new firewall")
        router.configure("a network for guests is committed", chapter("Guest WiFi"))
        phone("Guest", "192.168.50", "as a guest")
        # the router answers itself on every address, so ask for a client
        lan = home.client.sh("ip -4 addr show wan | grep -o '192.168.1[.0-9]*' | head -1")[1].strip()
        ok, out = router.sh(f"ping -c 1 -W 3 {lan} && ! ip netns exec phone ping -c 2 -W 3 {lan}")
        check("a guest does not reach the LAN", ok, out)
        ok, out = router.sh(SSH.format(ip="192.168.1.1"))
        check("nor the router", "SSH-" not in out, out)
        ok, out = router.cli("show system wireless\nshow interfaces wireless\nshow interfaces wireless info\n"
                             "show interfaces wireless wlan1 stations")
        check("show commands know the WiFi", ok and "Guest" in out and "02:00:00:00:01:00" in out, out)
        router.configure("the radio gets settings", "set system wireless radio radio0 channel-width 40")
        phone("Guest", "192.168.50", "on a channel that the radio has chosen")
        ok, out = router.cli("configure\nsave\nexit")
        check("the configuration is saved", ok, out)

        home.power_cut()
        check("root gets NetCLI at login", router.prompt.endswith("$ "), router.prompt)
        works("after a power cut")
        phone("Guest", "192.168.50", "as a guest after a power cut")
        ok, out = router.sh("apk del --no-network netcli && ! ls /etc/rc.d | grep netcli && sync")
        check("the package is removed", ok, out)
        router.kill()
        router.start()
        check("root gets the shell without NetCLI", router.prompt.endswith("# "), router.prompt)
        ok, out = router.sh(f"{login} -c 'echo $((6 * 7))'")
        check("commands run without NetCLI", ok and out.strip() == "42", out)
        works("without NetCLI")


GROUPS = {"imported": imported, "by hand": by_hand}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=pathlib.Path)
    parser.add_argument("package", type=pathlib.Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="netcli-home-") as folder:
        folder = pathlib.Path(folder)
        web = Web(folder / "web")
        shutil.copy(args.package, folder / "web/netcli.apk")
        try:
            failed = run_groups(GROUPS, prepare(args.image, folder, web, HOME), web)
        except Failure as e:
            failed = [str(e)]
        if failed:
            save_logs(folder)
            sys.exit(f"failed: {', '.join(failed)}")
    print("all passed")


if __name__ == "__main__":
    main()
