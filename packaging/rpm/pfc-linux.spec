Name:           pfc-linux
Version:        2.0.1
Release:        1%{?dist}
Summary:        Profiles for Claude: run separate Claude accounts in Claude Code, Claude Desktop and VS Code
License:        GPL-3.0-or-later
URL:            https://github.com/prisp09/pfc-linux
Source0:        %{url}/archive/refs/tags/v%{version}.tar.gz#/%{name}-%{version}.tar.gz
ExclusiveArch:  x86_64 aarch64
BuildRequires:  cargo
BuildRequires:  rust >= 1.85
BuildRequires:  make
BuildRequires:  desktop-file-utils
# The window loads these when it opens (they aren't linked, so rpm can't find them itself).
# Library names work on both Fedora and openSUSE.
Requires:       libEGL.so.1()(64bit)
Requires:       libGL.so.1()(64bit)
Requires:       libwayland-client.so.0()(64bit)
Requires:       libwayland-egl.so.1()(64bit)
Requires:       libX11.so.6()(64bit)
Requires:       libX11-xcb.so.1()(64bit)
Requires:       libXcursor.so.1()(64bit)
Requires:       libXi.so.6()(64bit)
Requires:       libXrender.so.1()(64bit)
Requires:       libxkbcommon.so.0()(64bit)
Requires:       libxkbcommon-x11.so.0()(64bit)
Recommends:     xdg-utils
Recommends:     libnotify
Recommends:     xdg-desktop-portal

# the release build is already stripped
%global debug_package %{nil}

%description
A small desktop app for keeping several Claude accounts (for example personal and
work) signed in at once. Each profile gets its own Claude Code settings folder,
its own Claude Desktop window, its own VS Code window or account switch, plus
optional terminal commands such as claude-work and app-menu entries.
Not affiliated with Anthropic.

%prep
%autosetup -n %{name}-%{version}

%build
cargo build --release --locked

%install
%make_install PREFIX=%{_prefix}

%check
desktop-file-validate %{buildroot}%{_datadir}/applications/%{name}.desktop
desktop-file-validate %{buildroot}%{_datadir}/applications/%{name}-url.desktop
%{buildroot}%{_bindir}/%{name} --version

%files
%license LICENSE
%{_bindir}/%{name}
%{_datadir}/applications/%{name}.desktop
%{_datadir}/applications/%{name}-url.desktop
%{_datadir}/icons/hicolor/*/apps/%{name}.png
%{_datadir}/icons/hicolor/scalable/apps/%{name}.svg
%{_docdir}/%{name}/

%changelog
* Mon Dec 07 2026 Priyanshu Patel <97778509+prisp09@users.noreply.github.com> - 2.0.1-1
- Licensed under GPL-3.0-or-later

* Mon Dec 07 2026 Priyanshu Patel <97778509+prisp09@users.noreply.github.com> - 2.0.0-1
- Rewritten in Rust with an egui window; same profiles file, so profiles carry over

* Fri Nov 20 2026 Priyanshu Patel <97778509+prisp09@users.noreply.github.com> - 1.2.2-1
- Design review polish: grouped buttons, styled controls, cleaner wrapping

* Fri Nov 20 2026 Priyanshu Patel <97778509+prisp09@users.noreply.github.com> - 1.2.1-1
- Responsive layout: nothing is cut off at any window size; resizable sidebar

* Fri Nov 20 2026 Priyanshu Patel <97778509+prisp09@users.noreply.github.com> - 1.2.0-1
- Works across distributions; fish and nushell support; VS Code build detection

* Fri Nov 20 2026 Priyanshu Patel <97778509+prisp09@users.noreply.github.com> - 1.1.0-1
- VS Code support; works across distributions (Arch, Fedora, openSUSE, Debian, Ubuntu)
