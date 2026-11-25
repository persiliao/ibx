# ibx — convenient cross-platform build shortcuts.
#
# Requirements:
#   - rustup + cargo (standard setup) and make
#   - cross builds require cargo-zigbuild + Zig:
#       cargo install cargo-zigbuild
#       brew install zig            # macOS
#       apt-get install zig -y      # Debian/Ubuntu
#
# Windows: only the mingw build (x86_64-pc-windows-gnu) can be cross-compiled
# here. The artifacts the release workflow publishes are the MSVC ones
# (x86_64/aarch64-pc-windows-msvc), built on a Windows runner.

# Make the rustup toolchain's `cargo` win over any Homebrew/other shadow on
# PATH, so cargo-zigbuild's spawned `cargo` finds the cross-target std.
ifneq ($(shell command -v rustup 2>/dev/null),)
  RUSTUP_CARGO_DIR := $(dir $(shell rustup which cargo))
  CARGO_BIN_HOME   := $(HOME)/.cargo/bin
  export PATH      := $(RUSTUP_CARGO_DIR):$(CARGO_BIN_HOME):$(PATH)
endif

CARGO := cargo
ZBB   := zigbuild --release --target

# glibc baseline for the Linux (glibc) artifacts. 2.17 is the manylinux2014
# floor (RHEL/CentOS 7, 2014): linking against a newer baseline silently
# produces binaries that die on older distros with
# "version `GLIBC_2.xx' not found (required by ibx)".
# Keep in sync with LINUX_GLIBC in .github/workflows/release.yml.
LINUX_GLIBC ?= 2.17
export LINUX_GLIBC

# Rustup targets needed for every shortcut below.
TARGETS := aarch64-apple-darwin x86_64-apple-darwin \
           x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu \
           x86_64-unknown-linux-musl aarch64-unknown-linux-musl \
           x86_64-pc-windows-gnu

.PHONY: help build targets zigbuild-install \
        build-macos build-linux build-linux-musl build-windows \
        check-linux build-all clean

help:
	@echo "ibx build shortcuts:"
	@echo "  make build              # host release build"
	@echo "  make targets           # rustup target add (all cross targets)"
	@echo "  make zigbuild-install  # install cargo-zigbuild (+ Zig hint)"
	@echo "  make build-macos       # universal macOS (arm64+x86_64) -> dist/ibx"
	@echo "  make build-linux       # x86_64 + aarch64 Linux (glibc)"
	@echo "  make build-linux-musl  # x86_64 + aarch64 Linux (static musl)"
	@echo "  make build-windows     # x86_64 Windows (mingw; CI ships MSVC)"
	@echo "  make build-all         # all of the above"

build:
	$(CARGO) build --release

targets:
	rustup target add $(TARGETS)

zigbuild-install:
	$(CARGO) install cargo-zigbuild
	@echo "Also install Zig:"
	@echo "  macOS : brew install zig"
	@echo "  Linux : apt-get install zig -y   (or download from ziglang.org)"

build-macos:
	$(CARGO) $(ZBB) aarch64-apple-darwin
	$(CARGO) $(ZBB) x86_64-apple-darwin
	mkdir -p dist
	lipo -create -output dist/ibx \
	  target/aarch64-apple-darwin/release/ibx \
	  target/x86_64-apple-darwin/release/ibx
	lipo -info dist/ibx

build-linux:
	$(CARGO) $(ZBB) x86_64-unknown-linux-gnu.$(LINUX_GLIBC)
	$(CARGO) $(ZBB) aarch64-unknown-linux-gnu.$(LINUX_GLIBC)
	tools/check-linux.sh \
	  target/x86_64-unknown-linux-gnu/release/ibx \
	  target/aarch64-unknown-linux-gnu/release/ibx

build-linux-musl:
	$(CARGO) $(ZBB) x86_64-unknown-linux-musl
	$(CARGO) $(ZBB) aarch64-unknown-linux-musl
	tools/check-linux.sh \
	  target/x86_64-unknown-linux-musl/release/ibx \
	  target/aarch64-unknown-linux-musl/release/ibx

build-windows:
	$(CARGO) $(ZBB) x86_64-pc-windows-gnu
	@echo "dist artifact: target/x86_64-pc-windows-gnu/release/ibx.exe"

check-linux:
	tools/check-linux.sh

build-all: build-macos build-linux build-linux-musl build-windows
	@echo "All cross-platform builds finished."

clean:
	$(CARGO) clean
