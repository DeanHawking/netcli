# OpenWrt NetCLI

**A small, keyboard-driven command-line interface for administering OpenWrt routers.**

OpenWrt NetCLI is an experimental network-appliance project built around a Rust CLI. Its goal is to make common router administration tasks easier to inspect, repeat, automate, and recover from—using a local serial console or SSH instead of requiring a web interface.

It is a package for routers and virtual machines that run OpenWrt 25.12, on ARM, MIPS and x86-64. OpenWrt itself stays as it is, without its web interface LuCI: [docs/home-router.md](docs/home-router.md) tells how to install it.

The project is open to contributors. Help with testing, command design, documentation, compatibility, and recovery testing is welcome.

> **Project status:** Work in progress. Do not rely on this project as the only way to recover a production router. Test configuration changes in QEMU or on spare hardware first, especially changes that can interrupt network or SSH access.

## Goals

- Provide a clear, keyboard-driven CLI for common OpenWrt administration tasks.
- Make configuration changes inspectable before they are applied.
- Make changes safe: a candidate configuration, `commit` as a whole, rollback and time-limited confirmed commits.
- Keep the package small, so that it fits into the flash of a home router.
- Keep the CLI maintainable: command grammar, help, completion, parsing, execution, and tests share a structured command registry.
- Build the packages and test them on a plain OpenWrt through CI.

## Features

### Interactive CLI

- Runs locally on a console or over SSH.
- Interactive line editing and command history through Reedline.
- `?` help and `Tab` completion driven by the command registry.
- Operational and configuration modes.
- Typed argument validation and support for unambiguous command abbreviations.
- Can read commands from a script or standard input, which is useful for repeatable testing and automation.

### Operational commands

```text
ash
configure
connect | disconnect interface <pppoeN>
exit | logout
generate pki wireguard key-pair [install interface <wgN>]
generate pki wireguard preshared-key
monitor log
monitor traffic interface <name> [filter "..." | save <file> | dump | hexdump | numeric | verbose]
nslookup <host> [<server>]
ping <host> [adaptive] [count <n>] [deadline <s>] [interface <name>] [interval <s>] [ipv4] [ipv6]
            [quiet] [size <bytes>] [source-address <ip>] [ttl <n>]
poweroff [now]
reboot [now]
release | renew dhcp | dhcpv6 interface <name>
reset conntrack [now]
reset dns forwarding all
restart dhcp server | dhcpv6 server | dns forwarding | ntp | router-advert | ssh
scp <from> <to> [identity <file>] [port <n>] [recursive]
show arp [interface <name>]
show configuration [commands]
show conntrack table ipv4 | ipv6
show date
show dhcp client leases [interface <name>]
show dhcp server leases
show dhcpv6 server leases
show firewall
show interfaces [counters | detail | json]
show interfaces bridge | ethernet | pppoe | wireguard [detail | <name>]
show interfaces bridge | ethernet <name> [vif <n>] [brief]
show interfaces ethernet <ethN> physical
show interfaces wireguard <wgN> allowed-ips | endpoints | peers | public-key | summary
show ip | ipv6 neighbors [interface <name> | state <state>]
show ip | ipv6 route
show log
show nat source rules
show nat destination rules
show system [connections | json | processes | storage]
show version
ssh [<user>@]<host> [identity <file>] [port <n>] [source-address <ip>]
top
traceroute <host> [bypass] [do-not-fragment] [first-ttl <n>] [interface <name>] [no-resolve] [port <n>]
                  [source-address <ip>] [tos <n>] [ttl <n>]
wget <URL> [to <file>]
```

### Logging in

`netcli` in the shell starts NetCLI. After `netcli --autostart` root gets it at login, on the console and over SSH. `ash` opens the shell of OpenWrt, and `exit` comes back. `ssh router <command>` runs the command in the shell, and `scp -O` copies files, as with any OpenWrt.

`netcli --no-autostart` in the shell opens the shell at login instead, also after an update, and `netcli --autostart` goes back to NetCLI. If NetCLI is missing, as after installing an OpenWrt without it, the login opens the shell by itself.

If the console of NetCLI does not work, `ssh -t root@router ash -l` gets past it. If the program does not start at all, the failsafe mode of OpenWrt opens the shell.

### Configuration mode

The configuration is one tree, edited as a private candidate.

```text
root@router:~$ configure
[edit]
root@router# set interfaces ethernet eth0 address 192.168.10.1/24
[edit]
root@router# compare
[edit]
+ interfaces {
+     ethernet eth0 {
+         address 192.168.10.1/24
+     }
+ }
[edit]
root@router# exit discard
```

- `set`, `delete` — change the candidate. Each session has its own.
- `show [path]` — the candidate; changes are marked `+`, `-` and `>`.
- `compare`, `discard` — review or drop the changes. `compare saved`, `compare <n>` and `compare <n> <m>` compare with the saved configuration and with earlier revisions; `commands` at the end shows the difference as commands.
- `copy rule 10 to rule 20`, `rename rule 10 to rule 5` — at the edit level that contains them. What refers to the old name is not changed.
- `comment <path> "text"` — a comment that is kept in the configuration; an empty text removes it.
- `edit <path>`, `up`, `top`, `exit` — move the edit level.
- `run <command>` — run an operational command.
- `commit` — apply the candidate, all of it or nothing. It lasts until the next reboot unless saved. `commit comment "text"` leaves a note in the commit log.
- `commit-confirm [minutes]` — apply it and roll back automatically unless `confirm` follows in time (default 10). Until then `commit` and `save` are refused.
- `rollback <n>` — load the configuration from before the last *n* commits into the candidate; `commit` applies it. The last 20 are kept.
- `save [file]` — write the running configuration, by default to `/etc/netcli/config.boot`, which is applied at boot. The previous version is kept as `config.boot.prev`, or as `config.boot.unreadable` if NetCLI could not read it.
- `load [file]`, `merge <file>` — replace the candidate by a file, or add the file to it.
- `import configuration` — fill the empty candidate with the settings of OpenWrt; what NetCLI does not understand is left out and listed.
- `exit discard` — leave with uncommitted changes; a plain `exit` refuses to.

`?` shows help as soon as it is typed. Inside quotes it is an ordinary character. Several lines can be pasted at once.

`show system commit` lists the commits: 0 is the running configuration, 1 the one before it. `show system commit diff <n>` tells what a commit changed, `show system commit file <n>` shows the whole configuration.

#### Filters

A command can be followed by filters, as in `show log | match dropbear | count`:

- `match <pattern>`, `no-match <pattern>` — only lines with or without the pattern, a regular expression. Quote it if it contains spaces.
- `count` — the number of lines.
- `no-more`, `more` — long output of `show` and `compare` stops after every page (space: next page, `q`: end). `no-more` prints it at once, `more` also pages other commands. Any other filter turns paging off.
- `strip-private` — hides passwords, keys, names, and the beginning of MAC and IP addresses. Look through the result before you publish it.
- `commands`, `json` — behind `show` in configuration mode, without uncommitted changes: the configuration in another form, always with full paths.

The tree currently covers:

| Path | What works |
| --- | --- |
| `interfaces ethernet` (`eth0`, or `lan1`, `wan`, `sfp` ... on home routers) | `address`, `description`, `disable`, `mtu`, `vif` |
| `interfaces bridge` | the same, `member interface`, `enable-vlan`, `stp`; per member `allowed-vlan`, `native-vlan` |
| `interfaces pppoe` | `source-interface`, `authentication`, `no-peer-dns`, `default-route-distance`, `mtu`, `ip adjust-mss` and more; `?` lists all |
| `interfaces wireguard` | `address`, `port`, `private-key`, `mtu`, `fwmark`; per `peer`: `public-key`, `preshared-key`, `allowed-ips`, `address`, `port`, `persistent-keepalive`, `disable` |
| `interfaces wireless` | WiFi networks: `ssid`, `radio`, `security` (WPA2, WPA3, OWE), `type` (access point or station), `address` or a bridge, `isolate-stations`, `disable-broadcast-ssid` |
| `system wireless` | `country-code`; per `radio`: `band`, `channel`, `channel-width`, `transmit-power`, `disable` |
| IPv6 on interfaces | static addresses, `address dhcpv6`, `ipv6 address autoconf`, `dhcpv6-options pd 0` (prefix delegation) |
| `system` | `host-name`, `name-server`, `static-host-mapping`, `time-zone` |
| `system login user root` | `authentication`: `plaintext-password`, `encrypted-password`, `public-keys` |
| `system syslog host` | one server, `port`, `protocol` |
| `system sysctl parameter` | settings of the kernel: `value` |
| `service ssh` | `port` (several), `disable-password-authentication`, `client-keepalive-interval` |
| `service ntp` | `server`; `interface` also serves the time to that network |
| `service dhcp-server` | one range per subnet, `lease`, `static-mapping`, options `default-router`, `name-server`, `domain-name` |
| `service dhcpv6-server` | DNS options and static mappings by DUID; no address ranges |
| `service router-advert` | one `prefix` per interface; `::/64` stands for all its networks |
| `service dns forwarding` | `name-server`, `cache-size` |
| `protocols static route`, `route6` | `next-hop`, `interface`, `blackhole`, `distance` |
| `nat source`, `nat destination` | `masquerade` and fixed addresses, port forwarding, `exclude` (source only) |
| `firewall zone` | a rule set for each direction, IPv4 (`name`) and IPv6 (`ipv6-name`); `default-log`, `intra-zone-filtering action` |
| `firewall ipv4`, `firewall ipv6` | rule sets (`name`) and the chains `input`, `forward`, `output` (`filter`) |
| rules in them | `accept`, `drop`, `reject`, `jump`; `state`, `protocol`, addresses, ports, MAC addresses, ICMP types, interfaces, groups, `limit`, `time`, `log` |
| `firewall group` | groups of addresses, networks, ports, interfaces and MAC addresses, with `include` |
| `firewall flowtable` | flow offloading: `interface`, `offload hardware\|software`; used by `action offload` |
| `firewall global-options` | `syn-cookies`, `receive-redirects`, `ip-src-route`, `state-policy` |

#### First steps

After the package is installed, the router works as before; [docs/home-router.md](docs/home-router.md) tells how to take over its network and firewall.

[`tests/config.boot`](tests/config.boot) is a configuration to start with: `eth0` is the WAN (DHCP, closed from outside), `eth1` the LAN (192.168.1.1, DHCP server). The firewall is short: what comes from the interface group `LAN` is accepted, and so are the answers to it; everything else is dropped, `ping` from the WAN too. Another inside network needs one more line:

```text
set firewall group interface-group LAN interface eth2
```

`delete firewall` opens the router to the WAN. [docs/recipes.md](docs/recipes.md) has the rest, ready to copy: passwords, PPPoE, port forwarding, a guest network, WireGuard, firewall zones, flow offloading and more.

#### Limits of OpenWrt

OpenWrt's firewall (fw4) cannot do everything that the tree can say. NetCLI refuses the rest, instead of leaving it out silently:

- Packets of established connections are always accepted and invalid ones dropped. `state` in a rule can only narrow it to new connections.
- With zones, the chains `input`, `forward` and `output` can drop and reject, but not accept something that a later rule there would drop: fw4 would let it past the zones.
- A rule takes `inbound-interface` or `outbound-interface`, not both. For an interface group it becomes one rule per interface, each with its own `limit`.
- In a rule, `return` and `continue` only exist as the `default-action` of a rule set.
- `log` and `limit` go into the rule set, not into the rule that jumps there.
- A rule cannot combine a period (`startdate`, `stopdate`) with hours of the day: `nft` crashes when it lists such a rule.
- IPv6 neighbour discovery and the router's own DHCPv6 client are allowed even where the default is to drop.
- Flow offloading takes a `flowtable` and a rule with `action offload` in `forward filter`. fw4 has one switch for all established TCP and UDP connections, so the flowtable must list every interface that is in a zone (for PPPoE, it or its `source-interface`), the rule can have no other conditions, and IPv4 and IPv6 are offloaded together. WireGuard is never offloaded, and without firewall zones nothing is, so the configuration to start with needs zones for it. `offload hardware` falls back to software if the hardware cannot do it. `show firewall` does not count offloaded packets.
- Not supported: domain and dynamic groups, GeoIP, `recent`, TCP flags, bridge firewall, `prerouting`.

- PPPoE has no `connect-on-demand`, `idle-timeout` or `holdoff`: see DEVELOPMENT.md.
- `rollback` needs no reboot, so it is the same as `rollback-soft`.
- `load`, `save` and `merge` only take files on the router, no URLs.
- `show interfaces` has no column for the VRF, `show conntrack table` none for the zone and the ID.
- `release dhcp` stops the client until `renew dhcp` or a reboot; a commit does not start it. `disconnect` does the same to PPPoE until `connect`.
- The DHCP server and the DNS server are one program (dnsmasq), and so are the DHCPv6 server and the router advertisements (odhcpd): `restart` always restarts both.
- WiFi has no RADIUS server (WPA Enterprise), mesh or fast roaming. A network with such options that OpenWrt has stays as it is.
- `ping` and `traceroute` have the options listed above, because OpenWrt's programs are smaller: no `do-not-fragment`, `flood`, `pattern`, `tos` or `vrf` for `ping`, no `icmp`, `tcp` or `udp` for `traceroute`, and `interval` takes whole seconds. `ping` takes either `interface` or `source-address`. In a script `ping` sends three packets unless `count` or `deadline` is given.
- `root` is the only user. OpenWrt's SSH server knows the key types `ssh-ed25519`, `sk-ssh-ed25519@openssh.com` and `ssh-rsa`, and cannot be limited to a `listen-address`: use the firewall.
- The log goes to one server, complete: there is no `facility` or `level`.
- The NTP service answers everybody in the network of its `interface`; there is no `allow-client`.

### Seeing what NetCLI does

`netcli --help` lists the arguments. `netcli --debug` shows every program that NetCLI runs, the changes it makes in UCI, their outcome and duration. It also works with `--script FILE`. Passwords and keys are hidden, but look through the output before you publish it.

### What `commit` checks

- **An error** (`Nothing was committed`): OpenWrt cannot do it, or a setting is incomplete. Nothing is changed.
- **Lines that failed**: if a `set` or another change was refused and its message may have gone unnoticed among pasted lines, `commit` lists these lines and changes nothing. Correct them, or repeat `commit` to apply the rest. A script does not get that choice: `discard` starts again.
- **A result that does not work**: after the change NetCLI looks whether the firewall was loaded and whether the SSH, DNS, DHCP and NTP services it concerns run. If not, or if anything else goes wrong, the last working configuration is put back, and your changes stay in the candidate. It cannot tell whether the internet or a tunnel works: use `commit-confirm` for that.
- **A warning**: the configuration is applied, but something in it will not work, because settings do not fit together. The warning says what to set or delete:

```text
Warning: eth1 gets an IPv6 network, but its clients get no addresses: set 'service router-advert interface eth1 prefix ::/64'
Warning: nat source rule 100 does nothing: eth0 has no IPv4 address: set 'outbound-interface name pppoe0'
```

A warning comes back with every commit until its cause is gone. Of the firewall, only protocols and ports are looked at, so no warning does not mean that a service can be reached. Before a change that could lock you out, use `commit-confirm`.

### What happens to OpenWrt's own configuration

NetCLI writes `/etc/config` with `uci` and changes only what the tree describes:

- A port set in NetCLI takes over the OpenWrt interface that uses it. The port of `lan` stays the interface `lan`, so its firewall zone and DHCP server keep working. The stock bridge around that single port is dissolved.
- A port removed from the tree is shut down (`proto none`).
- As soon as the tree has a firewall zone, one of the chains or `global-options`, OpenWrt's own zones, rules and port forwards are switched off for good (`option enabled 'off'`); `show firewall` then lists everything that applies. **Without zones and chains, all traffic is accepted, from the WAN too**; `commit` warns about it. OpenWrt's firewall stays in force only on a system whose tree never had any of these.
- While there are zones, an interface that is in none is refused; `commit` warns about it. A VLAN (`eth0.10`) is an interface of its own and needs a zone too.
- Between two zones, IPv4 follows `name` and IPv6 follows `ipv6-name`. **Without `ipv6-name`, the zone's `default-action` applies to IPv6**; `commit` warns about it.
- IPv6 stays as OpenWrt set it up until the tree has an IPv6 setting for interfaces or services. From then on only what the tree says applies.
- With zones, an interface used in `nat destination` must be the only one in its zone. The firewall must also allow the forwarded traffic, to the translated address and port.
- Default routes learned by DHCP have metric 210, static ones 1, so a static default route wins.
- DNS forwarding is always on for the local networks. Without `service dns forwarding name-server`, servers learned by DHCP are used along with `system name-server`.
- An OpenWrt bridge with several ports (`br-lan` on routers with a switch) can only be replaced as a whole: configure all its ports in one `commit`. Ports used by protocols that NetCLI does not know are refused.
- A WireGuard interface needs a firewall zone, or a place in the interface group `LAN` of the configuration to start with, like any other, and its UDP port must be opened for the peers. `allowed-ips` makes no routes: add them with `protocols static route <network> interface wg0`.
- Passwords of PPPoE and WiFi and WireGuard private keys are readable in `config.boot` and in `show configuration`.
- The address of a bridge moves between `eth0` and `br0` together with the OpenWrt interface (`lan`), so its other settings are kept.
- With `enable-vlan`, the bridge itself is in VLAN 1. The kernel device with its address is `br0.1`, which `show interfaces` displays. A member needs `native-vlan 1` to reach it without a tag; a member without VLAN options carries nothing. At most 256 VLANs per bridge.
- Password, SSH server, NTP, time zone and remote log stay as OpenWrt has them until the tree mentions them. After that, deleting `service ssh` or `service ntp` turns the service off.
- With `system login user root` but no password in the tree, no password works. The serial console does not ask for one anyway. Deleting `system login` leaves password and keys as they are.
- SSH keys added by other means are kept; `commit` reports how many there are.
- `system sysctl parameter` takes the names of `sysctl`; Tab lists them. In names of interfaces `/` stands for the dot: `net.ipv4.conf.eth0/10.rp_filter`. `commit` refuses what the kernel does not have or does not accept. Deleting a setting brings back the value from before. The lines are at the end of `/etc/sysctl.conf`, below those that others wrote. Some settings change others, as `net.ipv4.conf.all.forwarding` does for every interface: set those of the interfaces, too, if they are to differ.
- Changes made to these settings with `uci` are replaced at the next `commit` or boot.

## Repository layout

```text
.
├── netcli-rs/                        # the program
│   └── src/features/                 # what the router can do, one directory each
├── files/                            # init script, files that an update keeps
├── router/                           # the package
│   ├── build.sh                      # builds it for all architectures
│   ├── models/                       # images of OpenWrt for certain routers
│   ├── architectures.txt             # which these are
│   └── post-install, pre-deinstall   # scripts of the package
├── tests/
│   ├── config.boot                   # a configuration to start with
│   ├── try.sh                        # a plain OpenWrt with the package, to try it
│   ├── vm.py                         # what NetCLI configures, in virtual machines
│   ├── home.py                       # the package on a home router, too
│   └── image.py                      # the image for QEMU
├── docs/
│   ├── recipes.md                    # configurations to copy
│   └── home-router.md                # installing and using the package
├── .forgejo/                         # not on GitHub
│   ├── workflows/packages.yml        # builds and tests packages and images
│   ├── workflows/publish.yml         # a new tag puts the code on GitHub
│   ├── check.sh, fetch.sh            # steps of packages.yml
│   └── openwrt-version               # the version of OpenWrt
├── CHANGELOG.md
├── ARCHITECTURE.md                   # how it is built, and why
└── DEVELOPMENT.md                    # adding things, checks, releases
```

## Try it in QEMU

```sh
tests/try.sh netcli-*-x86_64.apk
```

In the archive with the packages the script is there, too: `bash try.sh`, without a file name.

This downloads a plain OpenWrt, starts it and copies the package to it. When it says so, press Enter, remove LuCI, which NetCLI replaces, and install the package:

```sh
apk del $(apk info | grep -E '^(luci|liblucihttp|rpcd-mod-luci|uhttpd)')
apk update && apk add --allow-untrusted /root/netcli.apk
netcli
```

The configuration of NetCLI is empty at first: what OpenWrt has set up goes on working, and NetCLI does not touch it. `import configuration` makes a configuration of it, see [NetCLI on a home router](docs/home-router.md#import-what-openwrt-has). `/root/config.boot` is one to start with, a LAN with a DHCP server, the WAN, NAT and a firewall:

```text
configure
load /root/config.boot
compare
commit
save
```

`netcli --autostart` opens NetCLI at every login. Every start is a new machine; Ctrl-A X ends it. `eth0` is the LAN and `eth1` the WAN. SSH is at port 2222 of your computer. It needs QEMU, `curl` and `scp`.

## Build and test the Rust CLI

Install the Rust toolchain specified in `netcli-rs/rust-toolchain.toml`, including `rustfmt`, Clippy, and the `x86_64-unknown-linux-musl` target. Then:

```sh
cd netcli-rs

cargo fmt --all -- --check
cargo clippy --locked --all-targets --features test-hooks -- -D warnings
tests/build-uci.sh target/uci
PATH="$PWD/target/uci:$PATH" cargo test --locked --features test-hooks
cargo build --release --target x86_64-unknown-linux-musl --locked
```

The Forgejo workflows, which are not on GitHub, also check shell scripts, build the packages, and install them on a plain OpenWrt in QEMU.

The checksums of what they download from OpenWrt are checked by default. Verification of the OpenWrt checksum signature is enabled when the `OPENWRT_GPG_FPR` repository variable is configured; without it, CI reports a warning and does not verify that signature.

How to add settings, commands and features is in [`DEVELOPMENT.md`](DEVELOPMENT.md).

## How the code is organized

NetCLI is one program with one task: it turns a configuration into UCI files. Routing, DNS, DHCP and the firewall stay the job of OpenWrt's own services.

The code is a core that knows no setting, and features around it: interfaces, firewall, DHCP, system. [`ARCHITECTURE.md`](ARCHITECTURE.md) explains both, has a map of all files, and follows a command from the keyboard to the running service.

The command registry is intended to be the shared source of truth for parsing, help, and completion. External programs are invoked with argument arrays rather than by constructing shell command strings from user input.

## Contributing

Contributions and issue reports are welcome. Useful areas to help with:

1. **Test coverage:** run the unit tests, report failures, and add regression tests for bugs.
2. **QEMU validation:** test first boot, SSH access, interface status, configuration changes, save/restore, confirmed commit, rollback, and reboot recovery.
3. **OpenWrt compatibility:** verify behavior against supported OpenWrt versions and different x86-64 hardware.
4. **Command coverage:** propose and implement useful operational or configuration commands.
5. **Safety:** review edge cases around failed service reloads, interrupted commits, concurrent operations, and storage errors.
6. **Documentation:** improve examples, clarify command syntax, and report unclear behavior.

When opening an issue, include:

- OpenWrt version and target/device (if applicable)
- The exact command sequence
- Expected behavior and actual behavior
- Relevant output or logs, with passwords, public IPs, keys, and other secrets removed
- Whether the problem reproduces in QEMU or on physical hardware

For code changes, please include tests for new behavior and regressions. Avoid making network changes on a router you cannot physically or otherwise recover.

## Security and recovery notes

- Use `commit-confirm` for remote changes that may cut off access, and `save` only after `confirm`.
- NetCLI is a work in progress; review the code and test it before use on important systems.
- Do not publish configuration backups containing passwords, private keys, tokens, or other secrets.
- Keep an independent backup of `/etc/config` and a recovery path outside NetCLI.

## License

This project’s original source code is licensed under the **MIT License** — see the [LICENSE](LICENSE.md) file for details. 
*(Note: The project was structured, architected, and developed under human supervision with the assistance of AI generation tools).*

### Third-Party Notes
* **Rust Dependencies:** Dependencies like `reedline` are licensed under their respective open-source terms (MIT/Apache-2.0).
