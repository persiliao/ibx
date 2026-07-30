# ibx — convenient cross-platform build shortcuts.
#
# Requirements:
#   - rustup + cargo (standard setup) and make
#   - cross builds require cargo-zigbuild + Zig:
#       cargo install cargo-zigbuild
#       brew install zig            # macOS
#       apt-get install zig -y      # Debian/Ubuntu
#
# Windows is NOT supported: ibx relies on Unix-only libc APIs (geteuid,
# localtime_r) and does not compile for Windows.

# Make the rustup toolchain's `cargo` win over any Homebrew/other shadow on
# PATH, so cargo-zigbuild's spawned `cargo` finds the cross-target std.
ifneq ($(shell command -v rustup 2>/dev/null),)
  RUSTUP_CARGO_DIR := $(dir $(shell rustup which cargo))
  CARGO_BIN_HOME   := $(HOME)/.cargo/bin
  export PATH      := $(RUSTUP_CARGO_DIR):$(CARGO_BIN_HOME):$(PATH)
endif

CARGO := cargo
ZBB   := zigbuild --release --target

# Rustup targets needed for every shortcut below.
TARGETS := aarch64-apple-darwin x86_64-apple-darwin \
           x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu \
           x86_64-unknown-linux-musl aarch64-unknown-linux-musl

.PHONY: help build targets zigbuild-install \
        build-macos build-linux build-linux-musl build-all clean

help:
	@echo "ibx build shortcuts:"
	@echo "  make build              # host release build"
	@echo "  make targets           # rustup target add (all cross targets)"
	@echo "  make zigbuild-install  # install cargo-zigbuild (+ Zig hint)"
	@echo "  make build-macos       # universal macOS (arm64+x86_64) -> dist/ibx"
	@echo "  make build-linux       # x86_64 + aarch64 Linux (glibc)"
	@echo "  make build-linux-musl  # x86_64 + aarch64 Linux (static musl)"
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
	$(CARGO) $(ZBB) x86_64-unknown-linux-gnu
	$(CARGO) $(ZBB) aarch64-unknown-linux-gnu

build-linux-musl:
	$(CARGO) $(ZBB) x86_64-unknown-linux-musl
	$(CARGO) $(ZBB) aarch64-unknown-linux-musl

build-all: build-macos build-linux build-linux-musl
	@echo "All cross-platform builds finished."

clean:
	$(CARGO) clean
