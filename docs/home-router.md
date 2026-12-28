# NetCLI on a home router

A package for routers that already run OpenWrt 25.12. OpenWrt itself stays as it is: installing changes nothing until your first `commit`. Only its web interface LuCI has to go, because it writes the same files: what one sets, the other would undo.

## Install

Look up the architecture of the router in its shell, and take the package with this name. How to build it is in [DEVELOPMENT.md](../DEVELOPMENT.md); CI does it for every architecture.

```sh
cat /etc/apk/arch
```

Remove LuCI. Your settings stay, and the network goes on working:

```sh
apk del $(apk info | grep -E '^(luci|liblucihttp|rpcd-mod-luci|uhttpd)')
```

With LuCI on the router, `apk add` refuses NetCLI: `breaks: netcli [!luci-base]`.

Copy the package to the router and install it. The router needs the internet for this, because the package `ip-tiny` comes along:

```sh
scp -O netcli-0.12.0-mipsel_24kc.apk root@192.168.1.1:/tmp/
ssh root@192.168.1.1
apk update
apk add --allow-untrusted /tmp/netcli-0.12.0-mipsel_24kc.apk
netcli
```

It takes about 0.6 MB of the flash. Routers with 8 MB are too small.

`apk del netcli` removes it. The network goes on working as it was configured last. `apk add luci` then brings LuCI back.

## Get NetCLI at login

The package leaves the login as it is: `ash`, and `netcli` starts NetCLI. To get NetCLI at once:

```sh
netcli --autostart
```

Try it in a second window before you close this one. `ash` opens the shell from NetCLI; `ssh router <command>` and `scp -O` work as before. `netcli --no-autostart` in the shell goes back.

`sysupgrade` with an image of OpenWrt and `apk del` remove the package. The login then opens the shell, and NetCLI again once it is installed.

## Import what OpenWrt has

What NetCLI does not know stays as OpenWrt set it up. To manage the router with NetCLI, let it make a configuration of the present settings:

```text
configure
import configuration
show
commit-confirm 5
confirm
save
```

`import configuration` only fills the candidate. It reads ports, bridges, VLANs, addresses, PPPoE, WireGuard, static routes, IPv6, WiFi, zones and rules of the firewall, NAT, port forwards, DHCP, DNS, the host name, time and SSH. What it does not understand it leaves out and tells you, in two lists:

- **ends with 'commit'**: it works now and will not afterwards. Set it in NetCLI before you commit, or do without.
- **stays as it is in OpenWrt**: it goes on working, but NetCLI does not manage it.

You decide: correct the candidate with `set` and `delete`, then `commit-confirm`, or drop it with `discard`. If you cannot reach the router after `commit-confirm`, wait 5 minutes: it goes back by itself.

Until the first `save`, a restart brings back the settings that OpenWrt had before the first `commit`.

`br-lan` becomes `br0`; the network keeps its name `lan`. WiFi networks are called `wlan0`, `wlan1` and so on. The firewall is imported as a whole or not at all: if one of its zones has a network that NetCLI cannot have, for example of an LTE modem, OpenWrt's firewall stays in force.

The command is for the start: once there is a configuration, it refuses. Password and SSH keys of root stay as they are and are not shown.

The next chapters do the same by hand.

## Take over the network

The ports have the names `lan1`, `lan2`, `wan` and the like; `ls /sys/class/net` in the shell lists them. Name **all** ports of the LAN in one commit:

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

`br0` replaces OpenWrt's `br-lan` and takes its place in OpenWrt's firewall, DHCP server and WiFi. The internet may pause for a few seconds, and WiFi clients connect again by themselves. If you cannot reach the router afterwards, wait 5 minutes: it goes back by itself.

Some older routers have no ports of their own but VLANs on `eth0`. There the members are for example `eth0.1`, after `set interfaces ethernet eth0 vif 1`, and the WAN is `set interfaces ethernet eth0 vif 2 address dhcp`. The switch behind it stays as it is.

## Take over the firewall

OpenWrt's firewall stays in force until NetCLI gets one of its own. These lines are the firewall and NAT of [`tests/config.boot`](../tests/config.boot): everything from the LAN is allowed, nothing from outside.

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

From then on OpenWrt's zones and rules are off. With this, the [recipes](recipes.md) work here, too: read `br0` for `eth1` and `wan` for `eth0`. PPPoE set up in NetCLI needs this firewall, because OpenWrt's does not know `pppoe0`.

## WiFi

`show system wireless` lists the radios of the router with their band. `radio0` usually is the 2.4 GHz one. Each can have several networks, `wlan0`, `wlan1` and so on. This one is in the LAN:

```text
set interfaces wireless wlan0 radio radio0
set interfaces wireless wlan0 ssid Home
set interfaces wireless wlan0 security passphrase 'a long password'
set interfaces bridge br0 member interface wlan0
set system wireless country-code UA
```

- For the 5 GHz band add `wlan1` with `radio1` and the same name and passphrase: the clients choose the better one.
- The country decides which channels and how much power are allowed. Take the one you are in.
- Encryption is WPA2 and WPA3 together. `security mode wpa2` helps clients that are too old for it.
- A network that OpenWrt has with the same name on the same radio is taken over, with the options that NetCLI does not know. Its other networks stay.
- Channel, width and power belong to the radio: `set system wireless radio radio0 channel 6`. By default the radio looks for the best channel.

`show interfaces wireless info` shows the networks, `show interfaces wireless wlan0 stations` their clients and `show interfaces wireless wlan0 scan` the networks of the neighbours. A network with the channel `off` is not on the air: `show log | match hostapd` tells why, for example a channel that the band or the country does not have. Some channels of the 5 GHz band take a few minutes, because the radio has to listen for radar first.

## Guest WiFi

A network that is in no bridge has its own address. Guests reach the internet, but neither the LAN nor the router, except for DHCP and DNS:

```text
set interfaces wireless wlan1 radio radio0
set interfaces wireless wlan1 ssid Guest
set interfaces wireless wlan1 security passphrase 'a long password'
set interfaces wireless wlan1 isolate-stations
set interfaces wireless wlan1 address 192.168.50.1/24
set service dhcp-server shared-network-name GUEST subnet 192.168.50.0/24 range 0 start 192.168.50.100
set service dhcp-server shared-network-name GUEST subnet 192.168.50.0/24 range 0 stop 192.168.50.249
set service dhcp-server shared-network-name GUEST subnet 192.168.50.0/24 option default-router 192.168.50.1
set service dhcp-server shared-network-name GUEST subnet 192.168.50.0/24 option name-server 192.168.50.1
set firewall ipv4 input filter rule 40 action accept
set firewall ipv4 input filter rule 40 inbound-interface name wlan1
set firewall ipv4 input filter rule 40 protocol tcp_udp
set firewall ipv4 input filter rule 40 destination port 53,67
set firewall ipv4 forward filter rule 40 action drop
set firewall ipv4 forward filter rule 40 inbound-interface name wlan1
set firewall ipv4 forward filter rule 40 destination address 192.168.0.0/16
set firewall ipv4 forward filter rule 50 action accept
set firewall ipv4 forward filter rule 50 inbound-interface name wlan1
```

To have it on both radios, make a bridge `br1` with the address, name it instead of `wlan1` in the firewall, and add both networks as members.

NetCLI's firewall switches OpenWrt's zones off, also that of a guest WiFi made before: `commit` warns that its network is not in the configuration. `import configuration` takes such a network over.

## Internet over WiFi

The router can join the WiFi of another one, for example of a phone, instead of a cable at the WAN:

```text
set interfaces wireless wlan2 type station
set interfaces wireless wlan2 radio radio1
set interfaces wireless wlan2 ssid Phone
set interfaces wireless wlan2 security passphrase 'its password'
set interfaces wireless wlan2 address dhcp
set nat source rule 110 outbound-interface name wlan2
set nat source rule 110 translation address masquerade
```

The networks of the same radio follow it to its channel. A station cannot be a member of a bridge.

## What NetCLI does not do here

| | |
| --- | --- |
| updating OpenWrt | use OpenWrt's `sysupgrade` |
| factory reset | `firstboot` in the shell resets the router and removes NetCLI |
| `monitor traffic` | needs `apk add tcpdump-mini` |
| `reset conntrack` | needs `apk add conntrack` |
| WireGuard | needs `apk add wireguard-tools` and a restart |
| WiFi with a RADIUS server, mesh, roaming | not in NetCLI: use `uci` |
| the switch, LEDs | not in NetCLI: use `uci` |

`sysupgrade` keeps `/etc/netcli` and the network, but only the packages that are in the image. One of OpenWrt brings LuCI back and removes NetCLI: remove LuCI and install NetCLI again after it.
