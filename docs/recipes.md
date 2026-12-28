# Recipes

The configuration to start with, [`tests/config.boot`](../tests/config.boot), only makes the internet work: `eth0` is the WAN, `eth1` the LAN. Everything else is up to you. Each recipe here starts from it. On a router where you installed the package, use the names of your ports: [home-router.md](home-router.md) tells how to get this far.

Enter the lines in configuration mode, then apply them so that a mistake cannot lock you out:

```text
configure
...
commit-confirm 5
confirm
save
```

Without `confirm`, the router goes back to the old configuration after 5 minutes. If you have rules of your own, choose numbers that are free.

## Password, SSH key, name and time zone

Do this first: a new OpenWrt has no root password.

```text
set system login user root authentication plaintext-password 'my password'
set system login user root authentication public-keys me@laptop type ssh-ed25519
set system login user root authentication public-keys me@laptop key AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl
set system host-name router
set system time-zone Europe/Kyiv
```

## Another address for the LAN

The address, the DHCP server and what it tells the clients belong together. Reconnect the computer afterwards.

```text
delete interfaces ethernet eth1 address
set interfaces ethernet eth1 address 192.168.50.1/24
delete service dhcp-server
set service dhcp-server shared-network-name LAN subnet 192.168.50.0/24 range 0 start 192.168.50.100
set service dhcp-server shared-network-name LAN subnet 192.168.50.0/24 range 0 stop 192.168.50.249
set service dhcp-server shared-network-name LAN subnet 192.168.50.0/24 option default-router 192.168.50.1
set service dhcp-server shared-network-name LAN subnet 192.168.50.0/24 option name-server 192.168.50.1
```

## A fixed address for a computer

It gets the address when it asks the next time: reconnect it.

```text
set service dhcp-server shared-network-name LAN subnet 192.168.1.0/24 static-mapping nas mac 52:54:00:12:34:56
set service dhcp-server shared-network-name LAN subnet 192.168.1.0/24 static-mapping nas ip-address 192.168.1.20
```

## Several ports for the LAN

A bridge makes `eth1` and `eth2` one network. It takes over the address, IPv6 and the place in the firewall.

```text
delete interfaces ethernet eth1 address
set interfaces ethernet eth2
set interfaces bridge br0 address 192.168.1.1/24
set interfaces bridge br0 member interface eth1
set interfaces bridge br0 member interface eth2
delete interfaces ethernet eth0 dhcpv6-options pd 0 interface eth1
set interfaces ethernet eth0 dhcpv6-options pd 0 interface br0
delete service router-advert interface eth1
set service router-advert interface br0 prefix ::/64
delete firewall group interface-group LAN interface eth1
set firewall group interface-group LAN interface br0
```

## A fixed address on the WAN

With the address, gateway and DNS server from the provider. This leaves out IPv6.

```text
delete interfaces ethernet eth0 address
delete interfaces ethernet eth0 dhcpv6-options
delete service router-advert
set interfaces ethernet eth0 address 198.51.100.10/24
set protocols static route 0.0.0.0/0 next-hop 198.51.100.1
set system name-server 1.1.1.1
```

## PPPoE

```text
delete interfaces ethernet eth0 address
delete interfaces ethernet eth0 dhcpv6-options
set interfaces pppoe pppoe0 source-interface eth0
set interfaces pppoe pppoe0 authentication username me@isp
set interfaces pppoe pppoe0 authentication password 'my password'
set interfaces pppoe pppoe0 ipv6 address autoconf
set interfaces pppoe pppoe0 dhcpv6-options pd 0 length 56
set interfaces pppoe pppoe0 dhcpv6-options pd 0 interface eth1
set nat source rule 100 outbound-interface name pppoe0
```

## No IPv6

```text
delete interfaces ethernet eth0 address dhcpv6
delete interfaces ethernet eth0 dhcpv6-options
delete service router-advert
```

The IPv6 part of the firewall may stay: it lets nothing in from the WAN.

## Port forwarding

Port 8080 of the WAN leads to port 80 of a computer in the LAN. The firewall sees the translated address and port.

```text
set nat destination rule 10 inbound-interface name eth0
set nat destination rule 10 protocol tcp
set nat destination rule 10 destination port 8080
set nat destination rule 10 translation address 192.168.1.20
set nat destination rule 10 translation port 80
set firewall ipv4 forward filter rule 20 action accept
set firewall ipv4 forward filter rule 20 inbound-interface name eth0
set firewall ipv4 forward filter rule 20 protocol tcp
set firewall ipv4 forward filter rule 20 destination address 192.168.1.20
set firewall ipv4 forward filter rule 20 destination port 80
```

## Answer ping from the WAN

```text
set firewall ipv4 input filter rule 20 action accept
set firewall ipv4 input filter rule 20 protocol icmp
set firewall ipv4 input filter rule 20 icmp type-name echo-request
set firewall ipv6 input filter rule 20 action accept
set firewall ipv6 input filter rule 20 protocol ipv6-icmp
set firewall ipv6 input filter rule 20 icmpv6 type-name echo-request
```

## SSH from the WAN

Only from one network, and only with a key. Set the SSH key first, as above.

```text
set service ssh disable-password-authentication
set firewall ipv4 input filter rule 30 action accept
set firewall ipv4 input filter rule 30 protocol tcp
set firewall ipv4 input filter rule 30 source address 203.0.113.0/24
set firewall ipv4 input filter rule 30 destination port 22
```

## Another trusted network

On the port `eth2`; for a VLAN write `eth1 vif 10` and `eth1.10`. Both networks reach each other.

```text
set interfaces ethernet eth2 address 192.168.2.1/24
set firewall group interface-group LAN interface eth2
set service dhcp-server shared-network-name LAN2 subnet 192.168.2.0/24 range 0 start 192.168.2.100
set service dhcp-server shared-network-name LAN2 subnet 192.168.2.0/24 range 0 stop 192.168.2.249
set service dhcp-server shared-network-name LAN2 subnet 192.168.2.0/24 option default-router 192.168.2.1
set service dhcp-server shared-network-name LAN2 subnet 192.168.2.0/24 option name-server 192.168.2.1
```

## A guest network

VLAN 20 on `eth1` reaches the internet, but neither the LAN nor the router, except for DHCP and DNS. IPv4 only.

```text
set interfaces ethernet eth1 vif 20 address 192.168.20.1/24
set service dhcp-server shared-network-name GUEST subnet 192.168.20.0/24 range 0 start 192.168.20.100
set service dhcp-server shared-network-name GUEST subnet 192.168.20.0/24 range 0 stop 192.168.20.249
set service dhcp-server shared-network-name GUEST subnet 192.168.20.0/24 option default-router 192.168.20.1
set service dhcp-server shared-network-name GUEST subnet 192.168.20.0/24 option name-server 192.168.20.1
set firewall ipv4 input filter rule 40 action accept
set firewall ipv4 input filter rule 40 inbound-interface name eth1.20
set firewall ipv4 input filter rule 40 protocol tcp_udp
set firewall ipv4 input filter rule 40 destination port 53,67
set firewall ipv4 forward filter rule 40 action drop
set firewall ipv4 forward filter rule 40 inbound-interface name eth1.20
set firewall ipv4 forward filter rule 40 destination address 192.168.0.0/16
set firewall ipv4 forward filter rule 50 action accept
set firewall ipv4 forward filter rule 50 inbound-interface name eth1.20
```

## WireGuard

A phone connects from outside and reaches the LAN and the internet. `wg genkey` and `wg pubkey` in the shell make the keys; the ones here are examples.

```text
set interfaces wireguard wg0 address 10.9.0.1/24
set interfaces wireguard wg0 port 51820
set interfaces wireguard wg0 private-key aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa=
set interfaces wireguard wg0 peer phone public-key bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb=
set interfaces wireguard wg0 peer phone allowed-ips 10.9.0.2/32
set firewall group interface-group LAN interface wg0
set firewall ipv4 input filter rule 60 action accept
set firewall ipv4 input filter rule 60 protocol udp
set firewall ipv4 input filter rule 60 destination port 51820
```

## Firewall zones

Rules for each direction between networks, instead of the interface group. This replaces the whole firewall, your own rules too. Enter all lines before `commit`.

```text
delete firewall
set firewall ipv4 name ALLOW default-action accept
set firewall ipv6 name ALLOW default-action accept
set firewall zone LAN interface eth1
set firewall zone WAN interface eth0
set firewall zone LOCAL local-zone
set firewall zone WAN from LAN firewall name ALLOW
set firewall zone WAN from LAN firewall ipv6-name ALLOW
set firewall zone WAN from LOCAL firewall name ALLOW
set firewall zone WAN from LOCAL firewall ipv6-name ALLOW
set firewall zone LAN from LOCAL firewall name ALLOW
set firewall zone LAN from LOCAL firewall ipv6-name ALLOW
set firewall zone LOCAL from LAN firewall name ALLOW
set firewall zone LOCAL from LAN firewall ipv6-name ALLOW
```

## Flow offloading

Established connections pass the firewall by, which helps a slow processor with a fast line. It needs the firewall zones from above, and all their interfaces except WireGuard.

```text
set firewall flowtable FT interface eth0
set firewall flowtable FT interface eth1
set firewall ipv4 forward filter rule 10 action offload
set firewall ipv4 forward filter rule 10 offload-target FT
set firewall ipv6 forward filter rule 10 action offload
set firewall ipv6 forward filter rule 10 offload-target FT
```

`show firewall` does not count the packets that pass it by.

## Settings of the kernel

For what no other setting covers. The names are those of `sysctl`, and Tab completes them. This one lets the router track more connections at a time:

```text
set system sysctl parameter net.netfilter.nf_conntrack_max value 65536
```
