#!/bin/sh
# Build the RPM for Fedora and openSUSE. Requires rpmbuild.
set -eu
version=$(target/release/vulkanterm --version | cut -d' ' -f2)
top=$(mktemp -d)
trap 'rm -rf "$top"' EXIT
rpmbuild -bb --define "_topdir $top" --define "app_source $PWD" \
    --define "app_version $version" --define "app_release ${PKG_RELEASE:-1}" packaging/vulkanterm.spec
mkdir -p target/packages
cp "$top"/RPMS/x86_64/*.rpm target/packages/
