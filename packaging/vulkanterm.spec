# Repackages the binary built by CI. Run packaging/rpm.sh from the workspace root.
%global debug_package %{nil}
%global __os_install_post %{nil}
Name:           vulkanterm
Version:        %{app_version}
Release:        %{app_release}
Summary:        Wayland terminal rendered with Vulkan
License:        MIT OR Apache-2.0
URL:            https://github.com/ruannawe/vulkanterm
# The Vulkan loader is opened dynamically, so rpmbuild cannot detect it.
Requires:       libvulkan.so.1()(64bit)
Recommends:     xdg-utils
Recommends:     /usr/bin/notify-send

%description
A native terminal emulator for Linux with tabs and split panes.
Requires a Wayland compositor and a Vulkan driver.

%install
cd %{app_source}
sh packaging/install.sh %{buildroot}/usr

%files
/usr/bin/vulkanterm
/usr/share/applications/vulkanterm.desktop
/usr/share/icons/hicolor/scalable/apps/vulkanterm.svg
/usr/share/licenses/vulkanterm
