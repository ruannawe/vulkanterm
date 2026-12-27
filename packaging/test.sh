#!/bin/sh
# Install, run and remove target/packages on each distribution, in parallel. Requires Docker.
set -u
logs=$(mktemp -d)
trap 'rm -rf "$logs"' EXIT
check='vulkanterm --version; vulkanterm --list-themes >/dev/null
    test -s "$prefix/share/licenses/vulkanterm/THIRD-PARTY.txt"
    ls /usr/lib*/libvulkan.so.1 /usr/lib/*/libvulkan.so.1 2>/dev/null | grep -q .
    if env -u WAYLAND_DISPLAY vulkanterm 2>/tmp/error; then exit 1; fi
    grep -q "not compatible with VulkanTerm" /tmp/error'
removed='test ! -e "$prefix/bin/vulkanterm"'

run() { # image, install, remove, prefix
    log=$logs/$(echo "$1" | tr '/:' '__')
    if docker run --rm -e prefix="${4:-/usr}" -v "$PWD/target/packages:/packages:ro" "$1" \
        sh -euc "$2; $check; $3; $removed" >"$log" 2>&1; then
        echo "ok   $1"
    else
        echo "FAIL $1"; tail -n 25 "$log"; touch "$logs/failed"
    fi
}
deb='export DEBIAN_FRONTEND=noninteractive; apt-get update -q; apt-get install -y -q --no-install-recommends /packages/*.deb'
zypper='zypper -n install --no-recommends --allow-unsigned-rpm /packages/*.rpm'
for image in debian:12 debian:13 ubuntu:24.04 ubuntu:26.04; do
    run "$image" "$deb" 'apt-get remove -y -q vulkanterm' &
done
for image in fedora:43 fedora:44; do
    run "$image" 'dnf install -y --setopt=install_weak_deps=False /packages/*.rpm' 'dnf remove -y vulkanterm' &
done
for image in opensuse/leap:16.0 opensuse/tumbleweed; do
    run "$image" "$zypper" 'zypper -n remove vulkanterm' &
done
run ghcr.io/void-linux/void-glibc:latest \
    'xbps-install -Syu xbps; xbps-install -y wayland libxkbcommon vulkan-loader libgcc tar gzip
     mkdir -p /usr/local; tar -xzf /packages/*.tar.gz -C /usr/local --strip-components=1; export PATH=/usr/local/bin:$PATH' \
    'rm /usr/local/bin/vulkanterm' /usr/local &
wait
test ! -e "$logs/failed"
