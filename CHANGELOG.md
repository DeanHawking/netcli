# Changelog

Versions follow [Semantic Versioning](https://semver.org). Until 1.0, a new minor version may change the configuration format.

## 0.12.0 - 2026-12-27

**Before the update remove LuCI**: `apk del $(apk info | grep -E '^(luci|liblucihttp|rpcd-mod-luci|uhttpd)')`. The package refuses to be installed next to it, because both write the same files.

- WiFi: `interfaces wireless` with name, encryption, clients kept from each other, in a bridge or with an address of its own; as an access point or as the client of another router. `system wireless` has the country and channel, width and power of each radio.
- `show system wireless`, `show interfaces wireless` with `info`, `stations` and `scan`.
- `import configuration` takes over the WiFi of OpenWrt. A firewall with a WiFi client in one of its zones is imported now, too.
- `router/models/` describes images of OpenWrt with NetCLI and only the packages that a model needs. The first is `qemu`, a virtual machine.

## 0.11.2 - 2026-12-27

- A restart after the first `commit` without `save`, or before its `confirm`, brings back the settings of OpenWrt. They stayed changed while the configuration of NetCLI was empty, and importing them again could lose the firewall.

## 0.11.1 - 2026-12-27

- The archive with the packages has `try.sh`, which starts a plain OpenWrt in QEMU with the package. Without `config.boot` next to it, it copies only the package.
- What an own x86 image needed is gone: package list, files for the first boot, scripts. The configuration to start with is `tests/config.boot` now.

`import configuration`, tested with thousands of random changes of OpenWrt's files:

- A bridge that another device builds on, for example a macvlan, keeps its name and stays in OpenWrt. It got another name, and the device lost its connection.
- `gateway` and `ip6addr` of an interface that is not static have no effect in OpenWrt and are not imported any more. `metric` of a static one becomes the distance of its default route.
- Two PPPoE connections on one port keep their two sections. The second one was started twice.
- WireGuard peers made by LuCI are imported: with the private key that it keeps for the QR code, with the address of a host in `allowed_ips`, and with equal names.
- A disabled network that is imported is also in its firewall zone and keeps its DHCP server.
- Several values where NetCLI has one are named. All but the first got lost without a word.
- Hosts with the same address, a second DHCP server for a network and equal routes are in the right list: some were said to stay but ended with `commit`.
- `commit` only replaces a host name of OpenWrt that says exactly the same.

## 0.11.0 - 2026-12-27

- `import configuration` in configuration mode makes a configuration of what OpenWrt or LuCI has set up: network, firewall, NAT, DHCP, DNS, system. Nothing changes until `commit`. What NetCLI does not understand is left out and listed, apart by whether it ends with the commit or goes on working.
- `configure` tells about it while the configuration is empty.
- A commit does not leave routes, DHCP hosts and names of OpenWrt twice when the configuration has the same ones. The DNS server did not start with an address given twice.
- A bridge without ports that OpenWrt has, for example of a guest WiFi, is replaced by the bridge with the same address.

## 0.10.0 - 2026-12-27

- NetCLI comes as a package for OpenWrt only. No x86 image is built any more; its code stays.
- The package is tested on the OpenWrt that openwrt.org publishes, with everything that was tested on the image before: firewall, PPPoE, IPv6, WireGuard, the recipes.
- A tag puts the code on GitHub, and does not depend on an earlier build.

## 0.9.3 - 2026-12-27

- When NetCLI's firewall replaces that of OpenWrt, `commit` names networks that are left out, for example of a guest WiFi: they lost their connection without a word.
- `docs/home-router.md` tells how to set up a guest WiFi.
- The tests of the package connect a WiFi client, with WPA3.

## 0.9.2 - 2026-12-27

- A commit that changes the host name tells that the prompt shows it after the next login.

## 0.9.1 - 2026-12-27

- `commit-confirm` in a session that was open during an update of NetCLI did not start the timer that undoes the commit, and did not say so.
- Ctrl-C and Ctrl-D at a question stop the command. `add system image` took them for an answer and went on, with Ctrl-C without copying the configuration.
- Ctrl-Z cannot stop a commit halfway any more.
- `ssh router command` and `scp` work with file names that are not UTF-8.
- `netcli --version` and other output does not crash when nobody reads it.
- Files that a commit writes have the right permissions whatever the umask is, and a failed write leaves no temporary file on a full disk.
- `| strip-private` does not crash on very long words.
- An image cannot be renamed to `OpenWrt`; it was listed under its version then.

## 0.9.0 - 2026-12-27

- `netcli --autostart` opens NetCLI when root logs in, `netcli --no-autostart` the shell. Both work on home routers, too.
- If NetCLI is missing after an update of OpenWrt, the login opens the shell; in 0.8.0 nobody could log in then.
- `netcli --help`.

## 0.8.0 - 2026-12-27

- In the image, root gets NetCLI at login instead of `ash`; the new command `ash` opens the shell. Commands over SSH and `scp` to the router work as before. The package for home routers does not change the login.
- New commands: `ssh`, `scp`, `wget`, `nslookup`, `top`, `show system connections`, `show system processes` and `show system storage`.

## 0.7.2 - 2026-12-26

- A release publishes what was built and tested on `main` and builds nothing again. The program is the same as in 0.7.0.

## 0.7.1 - 2026-12-26

- The packages for home routers come in one archive, `netcli-<version>-packages.zip`, instead of 16 files.
- Releases are also published on GitHub, with the image and the packages. The program is the same as in 0.7.0.

## 0.7.0 - 2026-12-26

- **Settings of the kernel**: `set system sysctl parameter <name> value <value>`, for example `net.netfilter.nf_conntrack_max`. Tab lists the names. `commit` refuses what the kernel does not have or does not accept, and deleting a setting brings back the value from before.

## 0.6.0 - 2026-12-26

- **The code is arranged by features**: `interfaces`, `firewall`, `dhcp`, `system` and `kvm` each have their settings, commands, translation and tests in a directory of their own, around a core that knows none of them. All are built in the same way, and so will further ones be. Commands, settings and files stay the same; only the order of several warnings after a `commit` may differ.

## 0.5.2 - 2026-12-26

- **Help texts and messages are worded anew**, shorter and with a hint what to do. Commands and settings are the same. Scripts that look for words in the output may have to be adapted: a commit that fails now ends with `Nothing was committed`.
- `| strip-private` hides with `*` and `***`, also addresses with a port behind them. The rest of a line stays readable: only the private value goes.

## 0.5.1 - 2026-12-26

- `ARCHITECTURE.md` explains to developers how NetCLI is built: layers, modules, what happens at `commit` and at boot, and why. `DEVELOPMENT.md` keeps the instructions: adding things, checks, releases.
- The project describes itself without comparing itself to other systems.

## 0.5.0 - 2026-12-26

- **NetCLI is put together from modules.** A feature brings its settings, UCI files, services, packages it needs, advice and commands in one directory, and the common part does not change for it. `DEVELOPMENT.md` tells how to add one. Nothing new for users.
- The host name that somebody has set in another way, such as LuCI, stays until `system host-name` is set. Until now the first `commit` changed it to `OpenWrt`.
- The same for DNS servers in `/etc/config/dhcp`: the first `commit` removed them, although no `name-server` was set.
- `service dhcpv6-server` finds the interface of a `subnet` that is a part of the interface's network, such as a /64 out of a /48.
- If `config.boot` cannot be read, the boot log tells why, not that `config.boot.prev` is missing. If NetCLI started with `config.boot.prev`, the next `save` keeps the other file as `config.boot.unreadable` instead of overwriting it.
- If a service does not start after a `commit`, the message always names it. It could say only "a service keeps restarting".

## 0.4.1 - 2026-12-26

- **The package for home routers is a third smaller**: the program takes about 0.95 MB instead of 1.4 MB on ARM.
- What only the image has is now one add-on, `netcli-rs/src/kvm/`. Everything else is common to both, and both pipelines run the same checks.

## 0.4.0 - 2026-12-26

- **A package for home routers that run OpenWrt 25.12**, for ARM, MIPS and x86-64: `docs/home-router.md` tells how to install it. Installing changes nothing until the first `commit`; WiFi, LuCI and OpenWrt's own firewall go on working.
- The package has no `system image` commands and no `reset system factory-default`, which only fit NetCLI's own image. `monitor traffic`, `reset conntrack` and WireGuard tell which package they need if it is missing.
- **Ethernet ports can have the names of home routers**: `lan1`, `wan`, `sfp` and others, not only `eth0`.
- The project has two parts with a CI pipeline each: `kvm/` is the x86 image, `router/` the package. Both add their files to the same release.

## 0.3.0 - 2026-12-26

- **Two images of the system side by side.** `add system image` no longer replaces the running system: it installs the new image next to it, and `reboot` starts it. If it does not work, the old one is still in the boot menu, with its own configuration. New: `show system image`, `set system image default-boot`, `rename system image`, `delete system image`.
- **`add system image ... now` no longer restarts the router**: follow it with `reboot now`.
- Routers installed with an earlier version get the second partition with their next `add system image` after this upgrade, if the disk has about 240 MB.
- `netcli --version`.

## 0.2.16 - 2026-12-26

- `commit` refuses the address of a whole network, such as `10.0.0.0/24`, or a broadcast address on an interface. Until now it was applied, but did not work. A saved configuration that has one still starts.
- `commit` refuses an MTU that the network card does not support. The kernel ignored it, and only the system log told.
- If the last configuration could not be restored after a failed commit, NetCLI says so instead of claiming that it was.
- A second `configure`, or a `show` command without `run`, in a pasted text no longer stops `commit`.
- `restart` tells if the service does not run afterwards.
- `save` to an existing file on a USB stick with FAT failed.
- `show interfaces` shows a VLAN of a disabled port as disabled.
- The code is arranged in layers, and a test keeps them apart. `DEVELOPMENT.md` has the new map and tells how to add a setting, a command or a service.

## 0.2.15 - 2026-12-26

- **A commit that does not work is undone at once**, for whatever reason: the last working configuration is in effect again, and the changes stay in the candidate. After each commit NetCLI looks whether the firewall was loaded and whether SSH, DNS, DHCP and NTP run. Until now it relied on OpenWrt's init scripts, which report success in any case.
- **`commit` changes nothing if lines before it failed**, but lists them. At the console, repeating `commit` applies the rest.

## 0.2.14 - 2026-12-26

- **Lines that were typed or pasted while a command was running got lost**, all but the first. Now they run one after the other, so several lines can be pasted at any time.
- `docs/recipes.md`: configurations to copy, from PPPoE to a guest network. The tests apply each one to the factory configuration, and try most of them with real traffic.
- The test that a client is closed from outside over IPv6 could not fail. Now it can.

## 0.2.13 - 2026-12-26

- **The factory configuration is much shorter**: the internet works as before, but the firewall is one interface group `LAN` and four short chains instead of zones. The WAN stays closed, and no longer answers `ping`. An upgrade keeps the saved configuration.
- **Options for `ping` and `traceroute`**, in any order: `ping <host> size 1472 interface eth0 count 5`. `Tab` lists them.
- `commit` also checks the chains `input` and `forward` when it tells what the firewall refuses, and how to let in a new network.

## 0.2.12 - 2026-12-26

- **`ping` runs until Ctrl-C and shows every answer at once**; `ping <host> count <n>` ends by itself. In a script it still sends three packets.

## 0.2.11 - 2026-12-25

- A DHCPv6 client on `eth0` and VLAN 6 of `eth0` used the same UCI section, so one of them did not work.
- `| strip-private` showed the end of a password that contains a quote.
- A keyword typed in full is never ambiguous, wherever it stands in a command.
- The warning about an interface in no firewall zone also comes for IPv6-only interfaces, and no longer for disabled ones. Members of an interface group that are not configured are pointed out.
- The code is split into smaller files by topic; `DEVELOPMENT.md` has a map.

## 0.2.10 - 2026-12-25

- **`show interfaces` has a new form**: names, addresses, state and descriptions of the configuration instead of OpenWrt's `lan` and `wan`. New: `counters`, `detail`, one kind or one interface, VLANs, `physical`. `show interfaces wireguard` lists the tunnels; the peers are in `show interfaces wireguard wg0 summary`.
- **`monitor traffic interface eth0`** with `filter`, `save` and other options. The image contains `tcpdump-mini` for it.
- `show arp`, `show ip neighbors`, `show ipv6 neighbors`, `show conntrack table`, `show dhcp client leases`.
- `renew` and `release` for DHCP and DHCPv6 clients, `connect` and `disconnect` for PPPoE, `restart` for the services, `reset conntrack` (with the package `conntrack`), `reset dns forwarding all`.
- `Tab` offers the configured interfaces in operational mode too.

## 0.2.9 - 2026-12-25

- **Filters** behind every command: `| match`, `| no-match`, `| count`, `| more`, `| no-more`, `| strip-private`; behind `show` in configuration mode also `| commands` and `| json`. A `|` inside a value needs no quotes unless it starts a word.
- **Long output of `show` and `compare` stops after every page**; `| no-more` prevents it. Scripts are not affected.
- `copy`, `rename`, `merge` and `comment`. Comments are kept in `config.boot`; they used to be dropped.
- **A log of the commits**: `commit comment "..."`, `show system commit` with `diff` and `file`; `compare` also with the saved configuration and with earlier revisions, and as commands. `rollback-soft` is the same as `rollback`.
- `compare` shows changes below the edit level only.
- `load` refuses to drop uncommitted changes: `discard` them first.

## 0.2.8 - 2026-12-25

- **`commit` points out settings that do not work together** and says what to set: a delegated IPv6 prefix that no client gets, router advertisements without a network, a DHCP server without a gateway or behind a closed firewall, NAT on the wrong interface, a missing default route or DNS server, WireGuard peers without a route or an open port, SSH closed from all zones, rule sets that nothing uses, and more. The commit is applied nevertheless.
- The warning about a DHCPv6 client that stays says what to delete.

## 0.2.7 - 2026-12-25

- **By default the WAN is `eth0` and the LAN is `eth1`.** It was the other way round. An upgrade keeps the configuration and so the ports; a new installation and `reset system factory-default` use the new order. With a single port, a new installation is only reachable from the console.

## 0.2.6 - 2026-12-25

- `netcli --debug` shows every program that NetCLI runs, the changes it makes in UCI, their outcome and duration. Passwords and keys are hidden.

## 0.2.5 - 2026-12-25

- `commit` warns when `address dhcpv6` or `ipv6 address autoconf` is deleted but another setting, such as `dhcpv6-options pd`, keeps the DHCPv6 client running.
- The LAN with its DHCP server and router advertisements could not move to the port that was the WAN.

## 0.2.4 - 2026-12-25

- Commands that ask a question, such as `reboot`, hung in scripts since 0.2.2. They fail again and tell to add `now`.

## 0.2.3 - 2026-12-25

- The prompt is yellow in configuration mode and stays green otherwise.
- The image is based on OpenWrt 25.12.7.
- NetCLI is built with Rust 1.101.0.
- CI installs the programs that the build container lacks.

## 0.2.2 - 2026-12-25

### Fixed

- Ctrl-C during `run ping` and other programs ended NetCLI and lost the candidate. During `commit` it could leave the configuration half applied.
- An unclosed quote changed the value silently, for example `it's` to `its`. The line is refused now.
- Two static DHCP mappings with the same address stopped the DHCP and DNS server. `commit` refuses them, for DHCPv6 too.
- `service ntp interface` with an interface that is not configured stopped the NTP service. `commit` refuses it.
- An `mtu` of a VLAN above that of its port had no effect. `commit` refuses it.
- `static-host-mapping host-name` without `inet` was ignored. `commit` refuses it.
- `ping` and `traceroute` did not accept IPv6 addresses such as `::1`.
- `router-advert interval max` below 267 needed `interval min`.
- Firewall rules accepted impossible dates and times such as `2026-02-31`.
- `show ip route` called `unreachable` routes `blackhole`.
- `add system image` left a refused download in memory.
- `netcli` ignored unknown arguments, and input that is not text ended a script without a message.

## 0.2.1 - 2026-12-25

- PPPoE used an MTU of 1484 instead of 1492, because OpenWrt also lowered the MTU of the port below it.
- PPPoE, IPv6 and WireGuard are tested in virtual machines.

## 0.2.0 - 2026-12-25

NetCLI now has one configuration tree, edited as a candidate. Configuration files and commands of 0.1.0 are not compatible.

### Configuration

- `commit`, `commit-confirm`, `confirm`, `compare`, `rollback`, `save`, `load`, `discard`, `run`, `edit` and the other commands of the configuration mode.
- Interfaces: Ethernet, VLANs, bridges (also with VLANs), PPPoE, WireGuard.
- IPv6: static, SLAAC, DHCPv6 with prefix delegation, router advertisements, static DHCPv6 leases.
- Firewall: zones, rule sets, base chains, groups, jumps, time and rate limits, logging, flow offloading.
- Source and destination NAT, static routes, DHCP server, DNS forwarding.
- Host name, time zone, password and SSH keys of `root`, SSH server, NTP, remote syslog.
- The saved configuration is applied before the network starts. OpenWrt settings that NetCLI does not know are kept.

### Operation

- `show` for interfaces, routes, leases, firewall and NAT counters, WireGuard, log, versions.
- `monitor log`, `ping`, `traceroute`, `reboot`, `poweroff`, `reset system factory-default`.
- `add system image` upgrades the router from a file or URL and keeps the configuration.

### Development

- The image is tested in virtual machines (`tests/vm.py`), and a tag makes a release.

## 0.1.0

First version: `show` commands and a few settings, written to UCI directly.
