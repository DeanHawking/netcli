#!/bin/sh
# Builds OpenWrt's `uci` for the unit tests, which run against the real program.
# Usage: tests/build-uci.sh DIR   then put DIR on PATH
set -eu
UCI=74f6277aabffc943d026f406df57c22595134c42
UBOX=c21ce7944b896140582be55c58739e8febc50341
mkdir -p "$1"
out=$(cd "$1" && pwd)
src=$(mktemp -d)
trap 'rm -rf "$src"' EXIT
fetch() {
    git init -q "$src/$1"
    git -C "$src/$1" fetch -q --depth 1 "https://github.com/openwrt/$1" "$2"
    git -C "$src/$1" checkout -q FETCH_HEAD
}
fetch uci "$UCI"
fetch libubox "$UBOX"
cd "$src/uci"
: > uci_config.h
u=../libubox
cc -w -O1 -DUCI_PREFIX='"/usr"' -I. -I.. -o "$out/uci" \
    cli.c libuci.c file.c util.c delta.c parse.c blob.c \
    $u/blob.c $u/blobmsg.c $u/avl.c $u/avl-cmp.c $u/utils.c
