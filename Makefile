# PFC - build and system-wide install (used by the .deb, .rpm and Arch packages).
#   make && sudo make install          # builds with cargo, installs to /usr/local
#   make install DESTDIR=pkg PREFIX=/usr
# For a per-user install without root, use ./install.sh instead.

NAME     := pfc-linux
PREFIX   ?= /usr/local
DESTDIR  ?=
CARGO    ?= cargo
CARGO_FLAGS ?= --locked
# A binary that was already built (e.g. from a release download) can be installed with BIN=path
BIN      ?= target/release/$(NAME)
VERSION  := $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)

BINDIR   := $(PREFIX)/bin
APPDIR   := $(PREFIX)/share/applications
ICONDIR  := $(PREFIX)/share/icons/hicolor
ICON_SIZES := 16 24 32 48 64 128 256 512
DOCDIR   := $(PREFIX)/share/doc/$(NAME)

.PHONY: all build install uninstall check dist version clean

all: build

build:
	$(CARGO) build --release $(CARGO_FLAGS)

version:
	@echo $(VERSION)

install:
	@test -x "$(BIN)" || { echo "$(BIN) isn't built yet. Run 'make' first (as your normal user)."; exit 1; }
	install -Dm755 "$(BIN)"                         $(DESTDIR)$(BINDIR)/$(NAME)
	for n in $(ICON_SIZES); do install -Dm644 data/icons/png/$$n.png $(DESTDIR)$(ICONDIR)/$${n}x$$n/apps/$(NAME).png; done
	install -Dm644 data/icons/pfc-linux.svg  $(DESTDIR)$(ICONDIR)/scalable/apps/$(NAME).svg
	install -d $(DESTDIR)$(APPDIR)
	sed 's|^Exec=pfc-linux|Exec=$(BINDIR)/$(NAME)|' data/$(NAME).desktop     > $(DESTDIR)$(APPDIR)/$(NAME).desktop
	sed 's|^Exec=pfc-linux|Exec=$(BINDIR)/$(NAME)|' data/$(NAME)-url.desktop > $(DESTDIR)$(APPDIR)/$(NAME)-url.desktop
	chmod 644 $(DESTDIR)$(APPDIR)/$(NAME).desktop $(DESTDIR)$(APPDIR)/$(NAME)-url.desktop
	install -Dm644 README.md $(DESTDIR)$(DOCDIR)/README.md
	@if [ -z "$(DESTDIR)" ]; then \
		command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q $(APPDIR) || true; \
		command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t $(ICONDIR) || true; \
	fi

uninstall:
	rm -f  $(DESTDIR)$(BINDIR)/$(NAME)
	rm -rf $(DESTDIR)$(DOCDIR)
	rm -f  $(DESTDIR)$(APPDIR)/$(NAME).desktop $(DESTDIR)$(APPDIR)/$(NAME)-url.desktop
	for n in $(ICON_SIZES); do rm -f $(DESTDIR)$(ICONDIR)/$${n}x$$n/apps/$(NAME).png; done
	rm -f  $(DESTDIR)$(ICONDIR)/scalable/apps/$(NAME).svg

# What CI checks (the smoke test runs in a throwaway home folder)
check:
	$(CARGO) fmt --check
	$(CARGO) clippy --all-targets $(CARGO_FLAGS) -- -D warnings
	$(CARGO) test $(CARGO_FLAGS)
	-desktop-file-validate data/$(NAME).desktop data/$(NAME)-url.desktop

# Source tarball, same layout as GitHub's release archives
dist:
	mkdir -p dist
	git archive --format=tar.gz --prefix=$(NAME)-$(VERSION)/ -o dist/$(NAME)-$(VERSION).tar.gz HEAD
	@echo dist/$(NAME)-$(VERSION).tar.gz

clean:
	rm -rf dist build target
