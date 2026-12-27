#!/bin/sh
# Build the archive for other glibc distributions.
set -eu
version=$(target/release/vulkanterm --version | cut -d' ' -f2)
name=vulkanterm-$version-${PKG_RELEASE:-1}-linux-x86_64
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
sh packaging/install.sh "$stage/$name"
mkdir -p target/packages
tar -C "$stage" --owner=0 --group=0 --numeric-owner -czf "target/packages/$name.tar.gz" "$name"
