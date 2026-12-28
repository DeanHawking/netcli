#!/bin/bash
# build.sh — builds the NetCLI package for home routers.
#
# Usage: APK=path/to/apk router/build.sh OUTDIR [architecture...]
#
# APK is the package tool of OpenWrt's ImageBuilder (staging_dir/host/bin/apk).
# Without an architecture it builds all of architectures.txt. It needs Rust's
# sources (`rustup component add rust-src`), and for MIPS the toolchains of
# OpenWrt, unpacked below TOOLCHAINS.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
[ $# -ge 1 ] || { echo "usage: APK=path/to/apk $0 OUTDIR [architecture...]" >&2; exit 1; }
: "${APK:?the apk of the ImageBuilder}"
mkdir -p "$1"
OUT="$(cd "$1" && pwd)"
shift
version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/netcli-rs/Cargo.toml")"
target_dir="${CARGO_TARGET_DIR:-$ROOT/netcli-rs/target}"

# The standard library is built, too: smaller than the finished one, and for
# MIPS Rust has none. A program that aborts needs no tables for unwinding.
compile() {
    local target="$1" linker variable
    case "$target" in
    mips*)
        linker="$(find "${TOOLCHAINS:?the toolchains of OpenWrt}" -name "${target%%-*}-openwrt-linux-musl-gcc" -print -quit)"
        [ -n "$linker" ] || { echo "no toolchain for $target below $TOOLCHAINS" >&2; exit 1; }
        ;;
    x86_64*) linker=cc ;;
    *) linker=rust-lld ;;
    esac
    variable="CARGO_TARGET_$(tr a-z- A-Z_ <<< "$target")_LINKER"
    cd "$ROOT/netcli-rs"
    env "$variable=$linker" STAGING_DIR="${TOOLCHAINS:-}" \
        RUSTC_BOOTSTRAP=1 RUSTFLAGS="-C force-unwind-tables=no" \
        cargo build --release --locked --no-default-features --target "$target" \
        -Z build-std=std,panic_abort -Z build-std-features=optimize_for_size
    cd - > /dev/null
}

# LuCI writes the same files: what one sets the other would undo.
package() {
    local arch="$1" target="$2" root
    root="$(mktemp -d)"
    cp -r "$ROOT/files/." "$root/"
    install -D -m 755 "$target_dir/$target/release/netcli" "$root/usr/bin/netcli"
    find "$root" -type d -exec chmod 755 {} +
    "$APK" mkpkg \
        --files "$root" \
        --info "name:netcli" \
        --info "version:$version-r1" \
        --info "arch:$arch" \
        --info "description:One configuration tree and a command line for OpenWrt" \
        --info "license:MIT" \
        --info "depends:firewall4 ip netifd ubus uci !luci-base" \
        --script "post-install:$ROOT/router/post-install" \
        --script "pre-deinstall:$ROOT/router/pre-deinstall" \
        --output "$OUT/netcli-$version-$arch.apk"
    rm -rf "$root"
}

built=" "
while read -r arch target; do
    [ $# -eq 0 ] || [[ " $* " == *" $arch "* ]] || continue
    if [[ "$built" != *" $target "* ]]; then
        compile "$target"
        built+="$target "
    fi
    package "$arch" "$target"
done < <(grep -v '^#' "$ROOT/router/architectures.txt")
[ "$built" != " " ] || { echo "unknown architecture: $*" >&2; exit 1; }
ls -l "$OUT"
