#!/bin/sh
# Build inside a Debian/Ubuntu build environment with dpkg-dev.
set -eu
export LC_ALL=C
version=$(target/release/vulkanterm --version | cut -d' ' -f2)
arch=$(dpkg --print-architecture)
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
sh packaging/install.sh "$stage/pkg/usr"
mkdir -p "$stage/pkg/DEBIAN" "$stage/debian" target/packages
cat > "$stage/debian/control" <<EOF_CONTROL
Source: vulkanterm
Maintainer: VulkanTerm maintainers <ruannawe@users.noreply.github.com>

Package: vulkanterm
Architecture: any
Description: Wayland terminal rendered with Vulkan
EOF_CONTROL
deps=$(cd "$stage" && dpkg-shlibdeps -O pkg/usr/bin/vulkanterm)
# The Vulkan loader is opened dynamically and won't be found by dpkg-shlibdeps.
cat > "$stage/pkg/DEBIAN/control" <<EOF_CONTROL
Package: vulkanterm
Version: $version-${PKG_RELEASE:-1}
Architecture: $arch
Maintainer: VulkanTerm maintainers <ruannawe@users.noreply.github.com>
Section: x11
Priority: optional
Homepage: https://github.com/ruannawe/vulkanterm
Depends: ${deps#shlibs:Depends=}, libvulkan1
Recommends: fonts-dejavu-core, libnotify-bin, xdg-utils
Description: Wayland terminal rendered with Vulkan
 A native terminal emulator for Linux with tabs and split panes.
 Requires a Wayland compositor and a Vulkan driver.
EOF_CONTROL
dpkg-deb --root-owner-group --build "$stage/pkg" target/packages/
