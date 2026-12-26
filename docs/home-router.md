# NetCLI on a home router

A package for routers that already run OpenWrt 25.12. OpenWrt itself stays as it is, with WiFi and LuCI: installing changes nothing until your first `commit`.

## Install

Look up the architecture of the router in its shell, and take the package with this name out of `netcli-0.7.1-packages.zip` from the release:

```sh
cat /etc/apk/arch
```

Copy it to the router and install it. The router needs the internet for this, because the package `ip-tiny` comes along:

```sh
scp -O netcli-0.7.1-mipsel_24kc.apk root@192.168.1.1:/tmp/
ssh root@192.168.1.1
apk update
apk add --allow-untrusted /tmp/netcli-0.7.1-mipsel_24kc.apk
netcli
```

It takes about 0.6 MB of the flash. Routers with 8 MB are too small.

`apk del netcli` removes it. The network goes on working as it was configured last.

## Take over the network

The ports have the names `lan1`, `lan2`, `wan` and the like; `ls /sys/class/net` in the shell lists them. Nothing has to be configured in NetCLI: what it does not know stays as OpenWrt or LuCI set it up. To manage the network with it, name **all** ports of the LAN in one commit:

```text
configure
set interfaces bridge br0 address 192.168.1.1/24
set interfaces bridge br0 member interface lan1
set interfaces bridge br0 member interface lan2
set interfaces ethernet wan address dhcp
commit-confirm 5
confirm
save
```

`br0` replaces OpenWrt's `br-lan` and takes its place in OpenWrt's firewall, DHCP server and WiFi. The internet may pause for a few seconds. If you cannot reach the router afterwards, wait 5 minutes: it goes back by itself.

Some older routers have no ports of their own but VLANs on `eth0`. There the members are for example `eth0.1`, after `set interfaces ethernet eth0 vif 1`, and the WAN is `set interfaces ethernet eth0 vif 2 address dhcp`. The switch behind it stays as LuCI set it up.

## Take over the firewall

OpenWrt's firewall stays in force until NetCLI gets one of its own. These lines are the firewall and NAT of NetCLI's own image: everything from the LAN is allowed, nothing from outside.

```text
set firewall group interface-group LAN interface br0
set firewall ipv4 forward filter default-action drop
set firewall ipv4 forward filter rule 10 action accept
set firewall ipv4 forward filter rule 10 inbound-interface group LAN
set firewall ipv4 input filter default-action drop
set firewall ipv4 input filter rule 10 action accept
set firewall ipv4 input filter rule 10 inbound-interface group LAN
set firewall ipv6 forward filter default-action drop
set firewall ipv6 forward filter rule 10 action accept
set firewall ipv6 forward filter rule 10 inbound-interface group LAN
set firewall ipv6 input filter default-action drop
set firewall ipv6 input filter rule 10 action accept
set firewall ipv6 input filter rule 10 inbound-interface group LAN
set nat source rule 100 outbound-interface name wan
set nat source rule 100 translation address masquerade
```

From then on OpenWrt's zones and rules are off, and LuCI must not change the firewall. With this, the [recipes](recipes.md) work here, too: read `br0` for `eth1` and `wan` for `eth0`. PPPoE set up in NetCLI needs this firewall, because OpenWrt's does not know `pppoe0`.

## What is different from the x86 image

| | |
| --- | --- |
| `add`, `delete`, `rename`, `set`, `show system image` | not there: the flash has another layout on every router. Use OpenWrt's `sysupgrade` or LuCI |
| `reset system factory-default` | not there: it would remove NetCLI. `firstboot` in the shell resets the router |
| `monitor traffic` | needs `apk add tcpdump-mini` |
| `reset conntrack` | needs `apk add conntrack` |
| WireGuard | needs `apk add wireguard-tools` and a restart |
| WiFi, the switch, LEDs | not in NetCLI: use LuCI or `uci` |

`sysupgrade` keeps `/etc/netcli` and the network, but removes added packages: install NetCLI again after it.
