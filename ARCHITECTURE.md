# NetCLI — Architecture

For developers: what NetCLI consists of, how a change gets from the keyboard to the running router, and why it is built this way. How to add something, check and release it is in [`DEVELOPMENT.md`](DEVELOPMENT.md); how to use it in [`README.md`](README.md).

## In short

NetCLI has one task: **it turns one configuration tree into the UCI files of OpenWrt, and tells the services to read them.** Routing, DNS, DHCP and the firewall stay the job of OpenWrt's own programs. There is no daemon and no database.

```mermaid
flowchart LR
    user([user or script]) -->|set, delete| candidate[candidate tree]
    candidate -->|commit| running[running tree]
    running -->|save| boot[config.boot]
    boot -->|at boot| running
    running -->|translated| files["/etc/config/*"]
    files -->|reload| services[netifd, fw4, dnsmasq, odhcpd, ...]
```

Words that the code uses all the time:

| Word | Meaning |
| --- | --- |
| tree | the configuration as data: `Node` in `config/tree.rs` |
| schema | what a tree may have: `Schema` in `config/schema.rs` |
| candidate | the tree that a session edits; nobody else sees it |
| running | the tree in effect, shared by all sessions |
| package | a UCI file, `/etc/config/<package>`; UCI itself calls it so |
| feature | everything that one area of the router adds, such as the firewall: `Feature` in `registry.rs` |

## Principles

- **The tree is the source of truth.** `commit` and the boot hook bring the UCI files in line with it. Nothing is read back from UCI into the tree, except once by `import configuration`: while there is no configuration yet, it makes a candidate of what OpenWrt has. It guesses nothing: what a feature does not understand is listed for the user.
- **What the tree does not mention stays untouched.** The owner of a router may have set it in another way.
- **All or nothing.** If a commit fails for any reason, the last working configuration is in effect again.
- **Refuse, do not ignore.** A setting that OpenWrt cannot apply is an error or a warning, never silence. So a node without a translation must not be declared.
- **One declaration drives everything.** Parsing, `?`, Tab, `show` and the file format read the same declarations.
- **No shell.** Programs are started with an argument array, after the values were checked.
- **One program, one version.** Products differ only in the features that they leave out.

## Core and features

The code has two parts. The **core** knows what a configuration is: how it is edited, checked, applied, undone and saved. It does not know a single setting. The **features** know the router: each brings the settings, commands and services of one area, and all of them plug into the core in the same way.

```mermaid
flowchart TB
    app["app, console<br/>arguments, terminal"] --> list["features/mod.rs<br/>the list of features"]
    list --> firewall["firewall<br/>rules, NAT, connections"]
    list --> system["system<br/>name, clock, SSH, users"]
    list --> dhcp["dhcp<br/>DHCP, DNS, router advertisements"]
    list --> wireless["wireless<br/>networks and radios"]
    list --> kvm["kvm (optional)<br/>images of the system"]
    firewall --> interfaces["interfaces<br/>ports, bridges, PPPoE, WireGuard, routes"]
    system --> interfaces
    wireless --> interfaces
    dhcp --> interfaces
    list --> tools["tools<br/>ash, ssh, scp, ping"]
    list --> interfaces
    interfaces --> core
    tools --> core
    kvm --> core["CORE<br/>tree, language, commit and undo, session"]
```

Three rules, which tests in `main.rs` check:

- **The core does not name a feature.** It gets them through `Registry`, so it does not change when one is added.
- **Features do not use each other's code**, except that of `interfaces`: almost every setting is about an interface. What `features/interfaces/mod.rs` exports is all that they may use.
- **`#[cfg(feature = ...)]` only stands in `features/mod.rs`.** Everywhere else all products are the same code.

What a feature may do is read the settings of another in the tree, because their paths are what the user sees, too. So `firewall/advice.rs` can tell that a rule keeps clients from the DHCP server.

### What a feature brings

```mermaid
flowchart LR
    feature["FEATURE of each directory"] --> new["Registry::new"]
    new --> commands["commands: CommandRegistry<br/>for parser, Tab, help"]
    new --> parts["parts: Parts<br/>for commit and boot"]
```

Every directory has the same files, as far as it needs them, so who knows one feature finds the way in all:

| File | What |
| --- | --- |
| `mod.rs` | `FEATURE`: what it brings, on one page |
| `tree.rs` | its settings, with help and types |
| `uci.rs` or `uci/` | translates them to a UCI file |
| `import.rs` or `import/` | the way back: sections of the UCI file as settings |
| `commands.rs` | its commands, and what they run |
| `show.rs` and others | turns the output of programs into tables |
| `advice.rs` | settings that are valid but do not work together |
| `tests.rs` or `tests/` | tests of its settings with the real `uci` |

- The trees are merged: `service` of two features becomes one node with the children of both.
- Files are written and services reloaded in the order of the list. `interfaces` comes first, because the others need them.
- A build without a feature refuses a `config.boot` that has its settings, instead of dropping them.
- `interfaces wireless` has two parents: `interfaces` has the address and everything else that all interfaces have, `wireless` the name, the encryption and the radio.
- PPPoE and WireGuard are not features of their own: they are sections of the same file as all other interfaces.

The fields of `Feature` and how to add one: "Adding a feature" in [`DEVELOPMENT.md`](DEVELOPMENT.md).

### Layers of the core

**A layer only uses those below it**; a test in `main.rs` fails otherwise.

| Layer | Task |
| --- | --- |
| `session` | one user: candidate, modes, commands |
| `registry` | puts the features together |
| `commands` | the commands that every configuration needs: `set`, `commit`, `compare`, ... |
| `apply` | commit, undo, boot |
| `uci`, `show` | tools for features: edits of UCI files; output of programs |
| `cli` | the language: parsing, Tab, help |
| `config` | tree, schema, types, text formats |
| `system`, `output` | programs, files, signals |

### Map of `netcli-rs/src`

```
app.rs                   arguments: console, script, login shell, boot hook, rollback timer
login.rs                 `--autostart`: NetCLI as the login of root
console.rs               the terminal: line editing, history, Tab, `?`
registry.rs              `Feature`: what one brings; puts them together

features/                WHAT the router can do
  mod.rs                   the list
  interfaces/              /etc/config/network
    tree.rs, protocols.rs    `interfaces`; `protocols static`
    model.rs                 which interfaces a tree has; used by other features
    uci/                     assign, devices, pppoe, wireguard, ipv6, routes, addresses
    import/                  the way back: ports, bridges, networks, pppoe, wireguard, ipv6, routes
    check.rs, advice.rs      what a port cannot do; what does not work together
    commands.rs              show, renew, connect, monitor traffic, ...
    show.rs, clients.rs, routes.rs  what these print
  firewall/                /etc/config/firewall
    tree/, uci/              filter and nat; rules, matches, offload
    import/                  the way back: zones, rules, pairs of zones, nat
    show.rs, connections.rs  rules with counters; tracked connections
    reach.rs, advice.rs      who gets through; what is refused or unused
  dhcp/                    /etc/config/dhcp
    uci/                     dnsmasq; dhcp6.rs for odhcpd
    import/                  the way back: DNS, pool, hosts
    leases.rs, restart.rs    addresses given out; when odhcpd must restart
  system/                  /etc/config/system, dropbear, users
    login.rs                 password and SSH keys
    sysctl.rs                settings of the kernel
    commands.rs, status.rs   reboot, show log, ...; show system
    timezones.rs             generated from tzdata
  wireless/                /etc/config/wireless
    check.rs                 which radios there are
    uci/                     the networks; radios.rs for channel, width, country
    import.rs, show.rs       the way back; tables of clients and radios
  tools/                   programs to work with: ash, ssh, scp, ping, ...; no settings
  kvm/                     our own image on an x86 computer
    images.rs, source.rs     list, add, delete; reads an image file
    disk.rs, menu.rs         partition table; grub.cfg
  sample.rs                a small complete feature for tests

session/                 one session
  mod.rs, run.rs           takes a line, shows the result; action -> method
  configuration.rs         set, delete, show, commit, save, ...
  failed.rs                refused lines that stop `commit`
  history.rs, system.rs    compare and commit log; restart of a service
commands/                the commands of the core, only declarations
apply/                   makes a tree the running one
  mod.rs                   commit, undo, boot
  parts.rs                 what features bring for it: `File`, `Service`, `Need`, ...
  files.rs, needs.rs       the new files; missing packages
  reload.rs, health.rs     tells the services; checks that they work
  import.rs                a first tree, made of the UCI files
  original.rs              back to OpenWrt's files if nothing was saved
  archive.rs, confirm.rs   earlier configurations; commit-confirm
  tests/                   commit, undo and boot with the real `uci`
uci/                     `Package`; sections and their edits
  import.rs                `Import`, `Options`, `Notes`: tools for the way back
show/                    output of a program as it is or as a table
cli/                     the language
  command.rs, options.rs   Command, Token, Action; options of programs
  parser.rs, completion.rs line -> command; what may come next
  tokenize.rs, pipe.rs     words and quotes; filters behind `|`
config/                  the configuration as data
  schema.rs, param.rs      what may be set; types of values
  tree.rs, common.rs       what is set; settings that several features have
  interfaces.rs, address.rs  names of interfaces; IP addresses
  text.rs, commands.rs, json.rs  config.boot and `compare`; `set` commands; JSON
  file.rs                  saving without loss
system/                  what the operating system gives
  runner.rs, debug.rs      starts programs; `--debug`
  signal.rs                Ctrl-C, and signals that wait during a commit
  disk.rs, paths.rs, json.rs
output.rs                text and success of a command
```

### With and without `kvm`

The package is built without `kvm`, and so are the images that have it. The code for two systems side by side is kept, compiled and tested.

| | Everything | Package (`router/`) |
| --- | --- | --- |
| `interfaces`, `wireless`, `firewall`, `dhcp`, `system` | yes | yes |
| `features/kvm/` | yes | no: `--no-default-features` |

- Something belongs to `features/kvm/` only if it cannot work on a home router. If only a package is missing there, name it instead: `needs` of the feature for settings, `OPTIONAL` in `system/runner.rs` for programs.
- A home router has a configuration already. Without `config.boot` nothing is changed, and OpenWrt's sections `lan` and `wan` keep their names, because its firewall, DHCP server and WiFi refer to them. New sections for ports are called `port_lan1`, see `new_id` in `features/interfaces/model.rs`.
- OpenWrt names ports as the device tree does. `PORTS` in `config/interfaces.rs` lists the names that count as Ethernet.
- `ip` of BusyBox cannot do what NetCLI needs, so the package depends on `ip`, which is `ip-tiny`.
- To add an architecture, add a line to `router/architectures.txt`. `router/build.sh` also builds the standard library of Rust, optimized for size and without tables for unwinding, which saves a third of the program. MIPS is linked with OpenWrt's toolchain.

## The way of a command

`set interfaces ethernet eth0 mtu 1400`, then `commit`:

1. `console.rs` reads the line and calls `Session::process_line` (`session/mod.rs`).
2. `parser.rs` finds the `Command` declared in `commands/configuration.rs`; its action is `Set`.
3. `session/run.rs` calls `Session::set`, which checks the path with `schema::walk` and changes the candidate. Nothing on the router has changed yet.
4. `commit` calls `System::commit` (`apply/mod.rs`), see below.

What a command does is its `Action` (`cli/command.rs`):

- `Session`: the core does it, see `session/run.rs`.
- `Run`: a function of a feature. It gets a `Call` with the parameters and the running tree, and returns text. Most run a program of OpenWrt and make a table of its output (`show/`).
- `Watch`: a function that returns the program to start. The user watches it and ends it with Ctrl-C.

## Commit

`System::commit` works in this order; keep it when changing the code. Up to step 3 nothing on the router has changed.

1. **Lock.** Refuse if a `commit-confirm` waits, the router is still starting, or another session committed meanwhile.
2. **Check and prepare.** Ask `check` of the features, and refuse what lacks a package (`needs.rs`). `rewrite` replaces a typed password by its hash. `Package::edits` (`uci/mod.rs`) compares the tree with each UCI file and returns the `uci` commands; `files.rs` runs them on private copies. Files that are not UCI, such as `/etc/shadow`, are a `File` and handled alike.
3. **Archive** the new tree. Its first line says when, by whom and why (`Origin`).
4. **Arm**, for `commit-confirm`: store the old files, start the detached timer.
5. **Install** the changed files, each in one step, and record the running tree.
6. **Reload** the services that read a changed file (`reload.rs`). A `Service` can ask for a restart instead, or do something afterwards. A `File` that no service reads, such as `/etc/sysctl.conf`, puts itself into effect with `apply`.
7. **Look whether they work** (`health.rs`), because the init scripts report success even if a program ended at once. If not, steps 5 and 6 run with the old files.

What happens if something goes wrong:

| What | Result |
| --- | --- |
| the tree is wrong, or a package is missing | refused in step 2, nothing changed |
| a file cannot be written | the files replaced so far are put back |
| a reload fails or a service does not run | old files, old tree, reloaded again; the candidate is kept to be corrected |
| nobody confirms a `commit-confirm` | the timer restores the old files byte for byte |
| Ctrl-C or a lost connection | signals wait until the commit is done (`signal.rs`) |
| a power cut | the next start applies `config.boot` |

## From the tree to UCI

Each `Package` has a function `translate`. It gets the present sections and the tree, and says through `Edits` how the sections should be. **`Edits` only writes real differences**, so an unchanged file reloads nothing.

A UCI file can have sections of others, such as OpenWrt's defaults or what somebody wrote with `uci`. NetCLI tells its own by marks:

- `option netcli '1'`: the section belongs to NetCLI, and goes when its node goes.
- `netcli_hostname`, `netcli_servers`, `netcli6` and the like: only these options of a shared section do.

An option is changed only if the tree sets it or the mark says that an earlier tree did. The firewall is the exception: once the tree has one, rules of others are switched off, because `show` would not mention such holes.

Peculiarities of `uci` that the code works around: `import` writes at once, `batch` reports success although commands failed, `-P` disables `commit`, and changes staged in `/tmp/.uci` leak into any configuration directory that has a package of the same name.

## Where the state is

| Path | What | Survives a reboot |
| --- | --- | --- |
| `/etc/netcli/config.boot` | the saved tree; `.prev` is the one before | yes |
| `/etc/netcli/archive` | the running tree (the newest) and 20 earlier ones | yes |
| `/etc/netcli/original` | files from before the first commit, until `save`; a restart without `config.boot` brings them back | yes |
| `/etc/config/*` | the UCI files, a result of the tree | yes, but the boot hook brings them in line with `config.boot` |
| `/var/run/netcli/running` | the running tree | no |
| `/var/run/netcli/pending` | how to undo an unconfirmed commit | no |
| `/var/run/netcli/booted` | the boot hook has run | no |

What is in `/var/run` is lost on purpose: a restart always leads back to the saved configuration, or without one to the settings from before the first commit.

## Boot

`/etc/init.d/netcli` runs `netcli --boot` with START=18, before the firewall (19) and the network (20). It reads `config.boot`, or `config.boot.prev` if that cannot be read, and writes the UCI files. The services then start with them as usual, so nothing has to be reloaded except `system` and the log, which started earlier. Without a `config.boot`, as after installing the package, nothing is changed. If the tree cannot be applied, the UCI files stay as they are and the router starts with those.

## Processes

There is one binary, because its roles share the tree and the translation to UCI. Each role is a process of its own with one task, and ends when it is done:

| Call | Started by | Task |
| --- | --- | --- |
| `netcli` | a login | the console |
| `netcli --script FILE`, or lines on stdin | a script | runs commands, exit status 1 if one failed |
| `netcli --autostart`, `--no-autostart` | the user | what root gets at login |
| `netcli --boot` | `/etc/init.d` | applies `config.boot` before the network starts |
| `netcli --rollback-timer` | `commit-confirm` | undoes one commit unless it is confirmed |

They only share files, and a lock lets one change the configuration at a time. A new role is a new line in `app.rs`.

## Tests

| What | Where | How |
| --- | --- | --- |
| one function | `mod tests` in its file | plain unit tests |
| commit, undo, boot | `apply/tests/` | the real `uci` in a temporary directory; only the services are played |
| the settings of a feature | `tests.rs` in its directory | the same |
| what `Feature` offers | `features/sample.rs` | a small feature that only exists there |
| the structure | `main.rs`, `features/tests.rs` | layers, who uses whom, unique commands, sorted trees |
| the package | `tests/vm.py` | installed on a plain OpenWrt: routers, clients and a provider in QEMU, with real traffic and power cuts |
| the same on a home router | `tests/home.py` | WiFi and the ports of a home router |

Everything that touches the system goes through `Env` (`system/runner.rs`): the paths and a `Runner` that starts programs. Tests replace both.

## Decisions

| Decision | Why |
| --- | --- |
| Directories by feature, not by kind of code | who changes the firewall finds its settings, translation, commands and tests in one place |
| OpenWrt with its UCI files, instead of configuring daemons directly | its services, updates and hardware support keep working |
| No LuCI next to it | it writes the same files, so the tree would no longer be the truth; the package refuses to be installed with it |
| No daemon | nothing to crash or to keep in memory; files and a lock are enough |
| Applied before the network starts, not after | there is no moment with an old firewall or address |
| Features in one binary, chosen when building | a home router has little flash; there are no versions that could not fit together |
| An explicit list of features, not `inventory` or `linkme` | it has an order, works the same on every architecture, and one look tells what a build has |
| Few dependencies: `libc`, `reedline`, `regex-lite` | size; JSON and UCI output are simple enough to read ourselves |

## Where to start

| You want to | Look at |
| --- | --- |
| add a setting | `tree.rs` and `uci.rs` of the feature |
| add a feature | `features/sample.rs`, then "Adding a feature" in [`DEVELOPMENT.md`](DEVELOPMENT.md) |
| add a command | `commands.rs` of the feature |
| know why a commit was refused | the message names the path; the checks are in `check.rs` and `uci` of its feature |
| see what NetCLI runs | `netcli --debug` |
| know why something is odd on purpose | the notes at the end of [`DEVELOPMENT.md`](DEVELOPMENT.md) |
