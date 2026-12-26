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
| `commands` | commands of operational mode |

`commit`, undoing a failed one, `commit-confirm`, booting, `show`, `compare`, `?` and Tab follow from these. To add a feature `x`:

1. Make `src/features/x/mod.rs` with `pub const FEATURE: Feature = Feature { ..., ..Feature::NONE };`. `features/sample.rs` is a small complete one to start from. Name the files as the other features do, see the table in [`ARCHITECTURE.md`](ARCHITECTURE.md).
2. Mention it twice in `src/features/mod.rs`: its `mod` line and its line in `FEATURES`.

If a router can do without it, or it needs a package of its own, make it optional:

3. Put `#[cfg(feature = "x")]` before both lines.
4. Add `x = []` to `[features]` in `Cargo.toml`, and `x` to `default` if the image has it. For the package, name it in `cargo build` of `router/build.sh` (`--features x`) and in the check of `router.yml`.
5. If the image has it, add its OpenWrt packages to `kvm/packages.txt`. On home routers the user installs them, `needs` tells which.

Rules, which tests check where they can:

- **Features do not use each other's code**, except that of `interfaces`. What two of them need belongs to the core. They may read each other's settings in the tree.
- The core does not know the features. If one needs something that `Feature` cannot say, add a field to `Feature`, `Service` or `Package`, not an exception in the core.
- `tree` starts at the root. A container that others have, too, such as `service` or `interfaces ethernet`, is declared again with only the new children; they are merged, and the help and type of the first one count. The same setting in two features is an error.
- A UCI file belongs to one feature. Others can read it through `services`.
- Only touch sections and options that the tree sets, or that carry a mark of an earlier commit: the owner of a router may have configured the rest in another way.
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

Test a built image in virtual machines, about five minutes without KVM:

```sh
tests/vm.py openwrt-*-squashfs-combined.img.gz --provider provider.img.gz
```

The provider is the same image with one more package, `rp-pppoe-server`; the CI workflow shows how to build it. Without `--provider`, PPPoE, IPv6 and WireGuard are not tested. A group (`network`, `provider`, `recipes`, `system`) can be named to run it alone.

It covers the default configuration, a client behind the router, the firewall with chains and with zones, flow offloading, `commit-confirm`, a power cut, two images with a power cut while one is installed, the factory reset, the recipes of `docs/recipes.md` with real traffic, and over PPPoE: the MTU, IPv6 with prefix delegation and a WireGuard tunnel, before and after a power cut. `VM_LOGS=DIR` keeps the consoles of a failed run.

Test the package, about five minutes without KVM:

```sh
APK=<ImageBuilder>/staging_dir/host/bin/apk router/build.sh out x86_64
tests/home.py home.img.gz out/netcli-*-x86_64.apk
```

`home.img.gz` is an image of the ImageBuilder with the packages of `router/test-packages.txt` and `FILES=router/test-files`, which gives the ports the names `wan`, `lan1` and `lan2`. The test installs the package on it, takes over the network and the firewall with the lines of `docs/home-router.md`, and removes it again; a client behind the router must reach the WAN after every step.

## Making a release

1. Set `version` in `netcli-rs/Cargo.toml`, run `cargo check` for `Cargo.lock`, and describe the version in `CHANGELOG.md`.
2. Commit to `main` and wait for CI.
3. `git tag -a v0.2.0 -m "NetCLI 0.2.0"` and `git push origin v0.2.0`.

Two pipelines run, which share their steps in `.forgejo/check.sh` and `.forgejo/fetch.sh`: `kvm.yml` for the image and `router.yml` for the packages. Each checks that tag, version and changelog agree, builds, tests, and only then adds its files to the release; the first one creates it. So a release is complete when both are done. If one fails, fix the cause and run it again: it replaces its own files.

Both also publish on GitHub: the image, the archive of the packages, and the code without `.forgejo/`. The code of a version is one commit on `main` there, with the tag. It needs in the settings of the Forgejo repository, under Actions:

- the variable `GH_MIRROR_REPO`: `owner/name` of the GitHub repository;
- the secret `GH_MIRROR_TOKEN`: a fine-grained GitHub token for this repository with `Contents: Read and write`.

Without them these steps only warn. They add to what is on GitHub and never overwrite it: if the tag is there with other code, they fail.

Take the files from the release. What Forgejo offers on the page of a pipeline run is packed into a zip once more.

## Licensing

NetCLI is MIT licensed, see `LICENSE.md`. Binary distributions must keep the notices of the Rust dependencies; firmware images also contain GPL components whose source must be made available.

### odhcpd and moved interfaces

When an interface goes to another device, for example the LAN from `eth0` to a
bridge, odhcpd of OpenWrt 25.12 keeps the index of the old device and the LAN
gets no more router advertisements. `reload` does not help, so
`features/dhcp/restart.rs` asks for a restart in this case only. Plain `uci` with `reload_config` has the same
problem.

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

`signal.rs` keeps an interactive session alive on Ctrl-C with an empty
handler. `SIG_IGN` would not do: programs would inherit it. While the
configuration changes, SIGINT, SIGHUP and SIGTERM wait until the lock is
released, and programs started with `Runner::run_shielded` are in a process
group that the terminal does not signal. So no commit stops halfway.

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
