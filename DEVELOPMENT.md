# NetCLI — Developer Guide

How to change NetCLI, check it and release it. How it is built, and why, is in [`ARCHITECTURE.md`](ARCHITECTURE.md): read that first.

## Adding a feature

An area of the router is a feature: a directory in `src/features/` that describes itself with a `Feature` (`registry.rs`). It leaves out the fields that it does not need:

| Field | What it is |
| --- | --- |
| `tree` | nodes of the configuration, with help and types |
| `packages` | the UCI files it writes; an error of `translate` refuses the commit |
| `files` | other files it writes, such as `/etc/shadow`; `apply` puts one into effect that no service reads |
| `services` | init scripts, and the files that make them reload |
| `needs` | the OpenWrt package that a node requires |
| `check` | refuses what the hardware cannot do; not asked at boot |
| `rewrite` | replaces what must not be stored as typed, such as a password |
| `advice` | settings that are valid but have no effect |
| `import` | reads its UCI files into a first tree, for `import configuration` |
| `commands` | commands of operational mode |

`commit`, undoing a failed one, `commit-confirm`, booting, `show`, `compare`, `?` and Tab follow from these. To add a feature `x`:

1. Make `src/features/x/mod.rs` with `pub const FEATURE: Feature = Feature { ..., ..Feature::NONE };`. `features/sample.rs` is a small complete one to start from. Name the files as the other features do, see the table in [`ARCHITECTURE.md`](ARCHITECTURE.md).
2. Mention it twice in `src/features/mod.rs`: its `mod` line and its line in `FEATURES`.

If a router can do without it, or it needs a package of its own, make it optional:

3. Put `#[cfg(feature = "x")]` before both lines.
4. Add `x = []` to `[features]` in `Cargo.toml`. For the package, name it in `cargo build` of `router/build.sh` (`--features x`) and in `.forgejo/check.sh`.
5. If it needs an OpenWrt package, `needs` tells the user which.

Rules, which tests check where they can:

- **Features do not use each other's code**, except that of `interfaces`. What two of them need belongs to the core. They may read each other's settings in the tree.
- The core does not know the features. If one needs something that `Feature` cannot say, add a field to `Feature`, `Service` or `Package`, not an exception in the core.
- `tree` starts at the root. A container that others have, too, such as `service` or `interfaces ethernet`, is declared again with only the new children; they are merged, and the help and type of the first one count. The same setting in two features is an error.
- A UCI file belongs to one feature. Others can read it through `services`.
- Only touch sections and options that the tree sets, or that carry a mark of an earlier commit: the owner of a router may have configured the rest in another way.
- `import` leaves nothing out silently: `Options` remembers what was read, the rest goes to `keep_rest` if it stays in effect after a commit, or to `lose` if not.
- A type of value that only the feature has is a `ParamType::Custom`; its `names` offers existing names for Tab, from the system or from the configuration.

A build without a feature does not know its settings. It does not drop them: such a `config.boot` is refused as a whole, with the line, and OpenWrt starts with the UCI files as they were.

## Adding a configuration node

Add a `Schema` entry to `tree.rs` of the feature, in alphabetical order (a test checks this):

- `Kind::Node` — fixed container (`system`)
- `Kind::Tag` — named instances (`ethernet eth0`)
- `Kind::Leaf` — one value
- `Kind::Multi` — several values, order kept
- `Kind::Flag` — no value (`disable`)

Then translate it in `uci` of the feature and test it in its `tests`. For a new kind of value add a `ParamType` (`config/param.rs`) with its `matches` and `help`.

If a setting needs another one to have an effect, add a check to `advice.rs`, and put the setting in `apply/tests/rich.txt`: a test deletes each of its lines and fails if nothing changes and nothing is said.

## Adding a service

Add a `Service` to `mod.rs` of the feature: its init script and the files it reads. Reloading and the check after a commit follow from it. Set further fields only if they are needed:

| Field | When |
| --- | --- |
| `watched` | its program ends if it cannot use its configuration |
| `check` | there is a way to ask whether it accepts its files |
| `restart_for` | reloading is not enough for some changes |
| `reloaded` | something is left to do afterwards |
| `early` | it starts before NetCLI's boot hook |

If it reads a UCI file of its own, add a `Package`.

## Adding a command

Add a `Command` to `commands.rs` of the feature. Its action is `Run` with a function that returns text, or `Watch` with one that returns the program to watch until Ctrl-C. `show/` has helpers for programs, `ubus` and tables. Commands about the configuration itself belong to the core: `commands/`, with a `SessionAction` and its line in `session/run.rs`.

## Checks

CI runs these; it does not reformat code or update `Cargo.lock`, so both must be committed.

```sh
cd netcli-rs
cargo fmt --all -- --check
cargo clippy --locked --all-targets --features test-hooks -- -D warnings
tests/build-uci.sh target/uci    # needs git and cc; without uci its tests are skipped
PATH="$PWD/target/uci:$PATH" cargo test --locked --features test-hooks
cargo build --release --target x86_64-unknown-linux-musl --locked
```

Clippy and the tests also have to pass with `--no-default-features`.

CI does this with `.forgejo/check.sh`.

Build the package for x86-64 and test it on a plain OpenWrt in virtual machines. This needs QEMU and the internet:

```sh
.forgejo/fetch.sh imagebuilder x86/64    # for its `apk`, which makes the package
.forgejo/fetch.sh image x86/64           # OpenWrt as it is published
APK=$(echo tools/openwrt-imagebuilder-*/staging_dir/host/bin/apk) router/build.sh out x86_64
tests/home.py downloads/*-combined.img.gz out/netcli-*-x86_64.apk
tests/vm.py downloads/*-combined.img.gz out/netcli-*-x86_64.apk
```

Without `.forgejo/`, which is not on GitHub, take both files from `https://downloads.openwrt.org`. The packages that the machines install come from there, too, through the test program.

- `home.py` is a home router: WiFi, and ports called `wan`, `lan1` and `lan2`. It installs the package and takes over the network and the firewall: on one router with `import configuration`, after a guest WiFi was set up in OpenWrt, on another with the lines of `docs/home-router.md`, where it is removed again. A client behind the router and one in the WiFi must reach the WAN after every step.
- `vm.py` starts with `tests/config.boot`, `eth0` as the WAN and `eth1` as the LAN. The group `network` has a client behind the router, the firewall with chains and with zones, flow offloading, `commit-confirm` and a power cut; `recipes` the recipes of `docs/recipes.md` with real traffic; `provider` PPPoE, IPv6 with prefix delegation and WireGuard; `system` services, settings of the kernel and commits that fail. Name a group to run it alone.

`VM_LOGS=DIR` keeps the consoles of a failed run.

### An image for a model

The last job of `packages.yml`, `image`, compiles nothing: it puts the package that has passed the tests into an image of OpenWrt for each model. The image is the artifact `openwrt-<model>` of the run. It has NetCLI at the login, no LuCI, and starts with a configuration.

A model is a file in `router/models/`; add its name to `matrix` of the job, too:

| Line | What |
| --- | --- |
| `TARGET`, `PROFILE` | how OpenWrt calls the router, as on its page on <https://openwrt.org/toh/start> |
| `CONFIG` | the configuration to start with, with the ports of this model |
| `PACKAGES` | packages to add, and with `-` in front those to leave out |

`qemu` is a virtual machine: `eth0` the WAN, `eth1` the LAN. `tests/image.py` starts it with a client behind it.

### Two systems on x86

`features/kvm/` keeps two versions of the system side by side and resets the router. It is neither in the package nor in the image for QEMU, but CI compiles and tests its code.

## Making a release

1. Set `version` in `netcli-rs/Cargo.toml`, run `cargo check` for `Cargo.lock`, and describe the version in `CHANGELOG.md`.
2. Commit to `main`. `packages.yml` builds the packages and tests them; they are the artifact `netcli-packages` of its run, together with `try.sh`, which starts a plain OpenWrt in QEMU to try them.
3. When it is green, `git tag -a v0.2.0 -m "NetCLI 0.2.0"` and `git push origin v0.2.0`, or make a release with a new tag in Forgejo.

The tag starts `publish.yml`. It does not look at `packages.yml` and builds nothing: it checks that the tag is the version of the code, and puts the code without `.forgejo/` on GitHub, as one commit on `main` with the tag. Each step does one thing, so the red one tells what is wrong. A tag that GitHub has already is never overwritten: the run fails.

This needs in the settings of the Forgejo repository, under Actions:

- the variable `GH_MIRROR_REPO`: `owner/name` of the GitHub repository;
- the variables `GH_MIRROR_NAME` and `GH_MIRROR_EMAIL`: the author of the commits on GitHub, which everybody can see;
- the secret `GH_MIRROR_TOKEN`: a fine-grained GitHub token for this repository with `Contents: Read and write`.

## Licensing

NetCLI is MIT licensed, see `LICENSE.md`. Binary distributions must keep the notices of the Rust dependencies; firmware images also contain GPL components whose source must be made available.

### odhcpd and moved interfaces

When an interface goes to another device, for example the LAN from `eth0` to a
bridge, odhcpd of OpenWrt 25.12 keeps the index of the old device and the LAN
gets no more router advertisements. `reload` does not help, so
`features/dhcp/restart.rs` asks for a restart in this case only. Plain `uci` with `reload_config` has the same
problem.

### WiFi in a bridge

A WiFi network is not among the `ports` of its bridge: netifd adds it, because `option network` of the `wifi-iface` names an interface whose device is a bridge. netifd cannot tag its VLANs, so on a bridge with `enable-vlan` the network gets the interface of one VLAN, `br0.10`. An interface without a bridge has no `device` in `/etc/config/network`; it gets the one of the `wifi-iface`.

`wifi-device` sections come from OpenWrt, which finds the radios at the first boot. NetCLI never makes one, and only touches those that the tree mentions or uses.

### MTU of PPPoE

netifd applies `option mtu` of a PPPoE interface to the port below it as well,
which makes the connection 8 bytes smaller still. It does not if the port has a
`config device` section. So NetCLI leaves out the default of 1492 and writes
such a section when an MTU is set.

### PPPoE on demand

Left out on purpose, after tests with OpenWrt 25.12.5 (`option demand`,
`option persist`, `option holdoff`):

- With `demand`, netifd removes the default route when the idle connection
  closes, and has none before the first one opens. Traffic to the Internet then
  has no route, so nothing opens the connection again. A route on a second
  interface over `pppoe0` is lost as soon as the provider gives another address.
- With `persist` and `holdoff 7`, pppd connected again at once after the
  provider closed the connection.

### Flow offloading

fw4 takes the devices of its flowtable from `option network` of the zones, not
from `option device`, which NetCLI uses. So the zones get both while something
is offloaded. fw4 leaves out devices that do not exist yet; its hotplug script
reloads it when a network with a zone comes up.

### Ctrl-C and lost connections

`signal.rs` keeps an interactive session alive on Ctrl-C and Ctrl-\ with an
empty handler. `SIG_IGN` would not do: programs would inherit it. While the
configuration changes, these signals, Ctrl-Z, SIGHUP and SIGTERM wait until the
lock is released, and programs started with `Runner::run_shielded` are in a
process group that the terminal does not signal. So no commit stops halfway.

Ctrl-C and Ctrl-D at a question end the command: `Env::confirm` returns an
error, never the default answer.

### Commits while the router starts

The console takes commands some seconds before the init hook applies
`config.boot`, which would undo a commit made earlier. `commit` therefore
refuses until the hook has left `/var/run/netcli/booted`.

### Two images

Partition 1 holds GRUB and a kernel per image, partitions 2 and 3 a system each. `features/kvm/disk.rs` makes partition 3 when the first image is added: behind partition 2 and as large. It refuses if anything else is there.

OpenWrt needs no change for this. The kernel gets `root=PARTUUID=<disk>-03`, and fstools puts the overlay behind the squashfs of whatever partition is the root, at the next border of 64 KiB. If it finds a gzip archive there instead, it formats the overlay and unpacks the archive (`FS_TARGZ` in fstools). `add system image` writes the output of `sysupgrade -b` to this place, so the new image starts with the same configuration.

`grub.cfg` is the only list of the images. The order keeps the router bootable at any time: first the old entry goes, then its partition is overwritten, and the new entry comes last. The boot partition is ext4 without a journal, which GRUB could not replay. After a power loss the kernel may find its tables inconsistent and refuse to write, so NetCLI writes everything to the disk before and after it replaces a file there, and runs `e2fsck` before every change.

GRUB of OpenWrt has no `loadenv`, so it cannot count failed starts and go back by itself.

`sysupgrade` still works from both images: it writes partitions 1 and 2 and its own menu, and leaves partition 3 unused.

### Images and QEMU

`sysupgrade` on x86 only checks the start of an image and installs a download
that broke off, so `add system image` reads it to its end first. When testing
upgrades in QEMU without KVM use one CPU: with two, writing the image can hang.
To offer an image to the machine, run `python3 -m http.server` next to it; the
host is `10.0.2.2` from the WAN side.
