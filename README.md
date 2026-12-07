# ibx

📖 **Documentation**: [English](README.md) | [简体中文](README.zh-CN.md)

> A fast, dependency-light **Docker buildx helper**

`ibx` wraps `docker buildx` to make building, pushing, and exporting container
images pleasant: sane defaults, local layer caching, git-aware image tags, a
friendly `doctor` check, and first-class shell completion.

```
$ ibx init --name my-svc
$ ibx doctor
$ ibx build --cache
$ ibx push --registry docker.io/me --latest
```

---

## Installation

### 1. Prebuilt binaries (recommended)

Download the binary for your platform from the
[Releases](https://github.com/persiliao/ibx/releases) page and drop it on your
`PATH`:

```bash
# example: Linux x86_64
curl -L https://github.com/persiliao/ibx/releases/latest/download/ibx-linux-x86_64.tar.gz \
  | tar -xz -C /usr/local/bin ibx
chmod +x /usr/local/bin/ibx
```

Every release ships `x86_64` **and** `aarch64` builds for Linux, macOS and
Windows (Windows artifacts are `.zip` archives holding `ibx.exe`), together with
a `SHA256SUMS.txt` covering the whole set:

```bash
sha256sum -c --ignore-missing SHA256SUMS.txt
```

Every Linux platform ships twice: `ibx-linux-<arch>` needs **glibc 2.17+**
(RHEL/CentOS 7, 2014, and anything newer), while `ibx-linux-<arch>-musl` is
fully static and needs nothing at runtime. If an older host rejects the
default build with

```
ibx: /lib64/libc.so.6: version `GLIBC_2.28' not found (required by ibx)
```

install the static artifact instead:

```bash
curl -L https://github.com/persiliao/ibx/releases/latest/download/ibx-linux-x86_64-musl.tar.gz \
  | tar -xz -C /usr/local/bin ibx
chmod +x /usr/local/bin/ibx
```

### 2. From source with Cargo

```bash
# from this repo
cargo install --path .
# or, once published:
cargo install ibx
```

### 3. Build locally

```bash
git clone https://github.com/persiliao/ibx && cd ibx
cargo build --release
./target/release/ibx --help
```

> Requires **Docker** with the **buildx** plugin (bundled with Docker Desktop
> and modern Docker Engine). `ibx` itself only shells out to the Docker CLI.

---

## Binary size

`ibx` is tuned to stay small. The release binary is **≈575 KB** (stripped,
`aarch64` macOS) — roughly half the size of a default `cargo build --release`
of the same feature set. All functionality is preserved; only dead weight is
removed.

What keeps it small:

- **Release profile** (`Cargo.toml`) — size-first optimization:
  ```toml
  [profile.release]
  opt-level = "z"   # optimize for size
  lto = true        # whole-program link-time optimization
  codegen-units = 1 # better optimization
  panic = "abort"   # drop unwinding tables (large on macOS)
  strip = true      # discard debug symbols
  ```
- **Minimal dependencies** — `clap` is built with `default-features = false`
  (only `derive`, `std`, `help`, `usage`, `error-context`); no `cargo` feature.
- **No heavy crates** — `colored` (replaced by inline ANSI + `IsTerminal`),
  `dotenvy` (replaced by a tiny built-in `.ibx` parser), and `chrono` (replaced
  by a `libc`-based local-clock helper, since `libc` is already required) were
  all removed.

Want it even smaller? Two optional, advanced steps (not enabled by default to
keep the build reproducible on stable Rust):

1. **UPX** — compress the built binary in place:
   ```bash
   upx --best --lzma target/release/ibx
   ```
   Typically shrinks the on-disk binary to ~200 KB (decompresses at load time).
2. **Nightly `build-std` + `panic = "abort"`** — rebuild the standard library
   itself without unwinding for an extra ~100–200 KB off.

---

## Cross-platform builds

`ibx` ships `make` targets and `cargo` aliases so you can build for every
common deployment target from a single machine.

### One-time setup

Cross-compilation uses [`cargo-zigbuild`](https://github.com/rust-cross/cargo-zigbuild)
+ [Zig](https://ziglang.org) as the cross linker/compiler (no per-target
toolchains needed):

```bash
make zigbuild-install        # cargo install cargo-zigbuild (+ Zig hint)
# macOS : brew install zig
# Linux : apt-get install zig -y
make targets                 # rustup target add (all cross targets)
```

> **Note:** the rustup-managed `cargo` must be first on `PATH` (the `Makefile`
> does this automatically). If a Homebrew/system `cargo` shadows it, cross
> targets' std won't be found.

### Build shortcuts

```bash
make build              # host release build
make build-macos        # universal macOS binary (arm64 + x86_64) -> dist/ibx
make build-linux        # x86_64 + aarch64 Linux (glibc >= 2.17)
make build-linux-musl   # x86_64 + aarch64 Linux (static musl — easy to ship)
make build-windows      # x86_64 Windows (mingw; the release ships MSVC)
make check-linux        # verify the Linux binaries' libc compatibility
make build-all          # everything above
```

Or use the equivalent `cargo` aliases (e.g. `cargo build-macos-arm64`,
`cargo build-linux-x86_64`, `cargo build-windows-x86_64`).

### glibc baseline

An unpinned `zigbuild` links the Linux binaries against a recent glibc, and
they then die on older distros at startup:

```
ibx: /lib64/libc.so.6: version `GLIBC_2.28' not found (required by ibx)
```

`make build-linux` therefore pins the baseline to **2.17** by passing a
versioned target to `cargo-zigbuild` (`x86_64-unknown-linux-gnu.2.17`) — the
manylinux2014 floor, i.e. RHEL/CentOS 7 and newer. The floor is a variable, so
raising it is explicit rather than accidental:

```bash
make build-linux LINUX_GLIBC=2.28   # drop RHEL 7 support on purpose
```

Both Linux targets finish with `tools/check-linux.sh`, and the release
workflow runs the same check per artifact, so a regression fails the build
instead of someone's terminal:

```
OK   target/x86_64-unknown-linux-gnu/release/ibx needs glibc >= 2.16 (baseline 2.17)
OK   target/aarch64-unknown-linux-gnu/release/ibx needs glibc >= 2.17 (baseline 2.17)
OK   target/x86_64-unknown-linux-musl/release/ibx is statically linked (no libc dependency)
```

### Supported targets

| Platform | Target triples | Notes |
|---|---|---|
| macOS | `aarch64-apple-darwin`, `x86_64-apple-darwin` | `make build-macos` lipo-merges both into `dist/ibx` |
| Linux (glibc) | `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu` | needs glibc >= 2.17 (`LINUX_GLIBC`) |
| Linux (static) | `x86_64-unknown-linux-musl`, `aarch64-unknown-linux-musl` | no libc dependency at runtime; use it on hosts too old for glibc 2.17 |
| Windows | `x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc` | built on Windows runners; `make build-windows` cross-builds the mingw (`windows-gnu`) exe instead |

**Windows notes.** `ibx.exe` only shells out to `docker`, so Docker (Desktop)
has to be on `PATH`. The Unix-only pieces are gated per platform: `ibx config
user` stays Linux-only, `ibx config daemon` edits Docker Desktop's
`%APPDATA%\Docker\settings.json`, and `ibx completions` writes the PowerShell
script where you put it yourself (`ibx completions powershell --print`) because
automatic install covers zsh, bash and fish.

### Publishing artifacts

`make build-all` only fills `dist/`; what people download comes from the Release
workflow (`.github/workflows/release.yml`), which builds the whole matrix and
publishes only once every target is green:

```bash
git tag v20261207.1 && git push origin v20261207.1   # build everything, then publish
```

The tag is the version number. The workflow stamps it into every binary
before compiling, so `ibx --version` on a downloaded artifact prints the tag it
was released under, and a smoke step fails the release if it does not. Cargo
only accepts `MAJOR.MINOR.PATCH`, so a short tag is padded
(`v20261207.1` → `20261207.1.0`) and a full semver tag is used as written; the
version in `Cargo.toml` is a placeholder for local builds and never ships.

The same workflow can be run by hand — Actions → Release → Run workflow — to
rehearse that: pick the branch, type a version, and leave **Publish** unticked to
build and package everything (the `release-bundle` artifact, `SHA256SUMS.txt`
included) without opening a release. Ticking **Publish** opens the release under
the version you typed and creates the tag on the commit being built, so run it
from the branch you mean to ship.

---

## Shell completion

`ibx` generates completion scripts for the major shells and can install them
for you. With no shell argument it auto-detects the current shell from `$SHELL`
and writes the script to the standard location, wiring it into your shell rc so
it is effective for new shells:

```bash
ibx completions                 # detect $SHELL, install + activate
ibx completions zsh             # explicit shell
ibx completions zsh --print     # just print to stdout (no install)

# what the installer does per shell:
#   zsh    → ~/.zsh/completions/_ibx  (prepends fpath to ~/.zshrc)
#   bash   → macOS: $(brew --prefix)/share/bash-completion/completions/ibx
#            Linux: ~/.local/share/bash-completion/completions/ibx
#   fish   → ~/.config/fish/completions/ibx.fish  (auto-loaded)
# Run `exec zsh` / `source ~/.bashrc` to activate in the current session.
```

Manual / one-off usage is still supported:

```bash
ibx completions zsh --print > ~/.zfunc/_ibx
source <(ibx completions bash)
ibx completions elvish
ibx completions powershell
```

---

## Quick start

```bash
# 1. Scaffold a config in the current project
ibx init --name my-svc

# 2. Validate your environment
ibx doctor

# 3. Build locally and load into the Docker daemon
ibx build --cache

# 4. Push to a registry
ibx push --registry docker.io/you --latest

# 5. Export a portable tar instead of pushing
ibx tar ./my-svc.tar --platform linux/amd64
```

---

## Commands

| Command | Aliases | Description |
|---|---|---|
| `build`  | `load`, `l` | Build the image locally and load it into the Docker daemon |
| `push`   | `p` | Build **and** push to a registry (multi-platform) |
| `tar`    | `t` | Build and export the image to a `.tar` file (an OCI layout when the build covers several platforms) |
| `test`   | `preview` | Preview every build output (build / push / tar) and `prune` as a dry run; nothing is built or pushed |
| `run`    | — | Build locally then `docker run` it for a quick smoke test; the args after `--` are handed to `docker run` ahead of the image name, so they configure the container |
| `pull`   | — | `docker pull` every locally known image |
| `clean`  | — | Remove dangling images |
| `prune`  | — | Prune the buildx build cache (`docker buildx prune`) |
| `builder` | `create` / `rebuild` | Manage the buildx builder; configures BuildKit auto-GC / cache limits. `ibx builder` (no sub) = create-or-switch; `ibx builder rebuild` (alias `ibx builder rb`) removes and recreates the builder |
| `inspect`| — | Inspect the `multi` builder (`docker buildx inspect`) |
| `ls`     | — | List buildx builders (`docker buildx ls`) |
| `bake`   | — | Run a bake target (`docker buildx bake`, args passed through) |
| `promote`| — | Pull an image, retag it, and push to another reference |
| `scan`   | — | Scan an image for vulnerabilities (`docker scout`) |
| `init`   | — | Write a `.ibx` configuration file |
| `doctor` | — | Check Docker / buildx / config health, and print the parameters a build will really use |
| `config` | `user` / `daemon` / `all` | Host configuration helpers: `ibx config user` (Linux only) adds the current user to the `docker` group; `ibx config daemon` edits common daemon params (`--registry-mirror`, `--insecure-registry`, `--data-root`, `--log-driver`, `--log-max-size`, `--log-max-file`, `--dns`, `--storage-driver`, `--cgroup-driver`) on **Linux, macOS and Windows** — Linux uses `/etc/docker/daemon.json`, macOS/Windows edit Docker Desktop `settings.json`; `ibx config` (no sub) runs both |
| `completions` | — | Install a shell completion script (auto-detects `$SHELL`; `--print` to stdout) |
| `compose` | `c` | Generate a best-practice `docker-compose.yml` from `.ibx` and one-click update/recreate the service (`init` / `up` / `down`; `up` is the default) |
| `help`   | — | Show help (also `--help`) |

`build` / `push` / `tar` / `run` / `test` run the read-only `doctor` check first
and abort if the environment is not healthy, so even `ibx test` — which builds
nothing — needs a reachable Docker daemon. That check also prints the parameters
the build will really use
(see [Seeing what a build will really use](#seeing-what-a-build-will-really-use)).

For the command groups (`builder`, `compose`, `config`) options may be written on
either side of the subcommand: `ibx compose --file prod.yml up` is
`ibx compose up -f prod.yml`, and the one written after the subcommand wins when
both are given.

### Shared build options

These apply to `build`, `push`, `tar`, and `run`.

**Naming & tagging**

| Flag | Meaning |
|---|---|
| `--name <NAME>` | Override the image name (otherwise `IBX_IMAGE_NAME` from your `.ibx` config) |
| `--registry <URL>` | Registry host, e.g. `docker.io` (org/namespace is a separate `--org`). **Repeatable and/or comma-separated** (e.g. `--registry a.io,b.io` or `--registry a.io --registry b.io`): the same tags are pushed to every registry listed. Overrides `IBX_REGISTRY`. |
| `--tag <TAG>` | Image tag; **repeatable** and **highest priority** — always beats `IBX_IMAGE_TAG_BRANCH` and `IBX_IMAGE_TAG` (default: today's date `YYYYMMDD`) |
| `--latest` | Also tag the image as `:latest` |
| `--tag-sha` | Also tag with the short git commit SHA |
| `--tag-branch` | Also tag with `<branch>-<git-sha>` (only when git-managed; slashes → `-`) |
| `--git` | Also tag with `git describe --tags --always` |

Tags resolve as `--tag` → `IBX_IMAGE_TAG_BRANCH` (per-branch, see
[Per-branch image tags](#per-branch-image-tags)) → `IBX_IMAGE_TAG` → today's
date; the `--latest` / `--tag-sha` / `--tag-branch` / `--git` flags each add an
extra tag on top of the result rather than replacing it.

**Build inputs**

| Flag | Meaning |
|---|---|
| `-f, --file <PATH>` | Path to the Dockerfile |
| `--context <PATH>` | Build context directory (default: `.`) |
| `--target <STAGE>` | Build up to a specific multi-stage target |
| `--build-arg <K=V>` | Build argument (repeatable) |
| `--label <K=V>` | OCI image label (repeatable) |
| `--annotation <K=V>` | OCI annotation (repeatable) |
| `--secret <SPEC>` | Build secret, e.g. `id=npm,src=.npmrc` (repeatable) |
| `--ssh <SPEC>` | SSH agent/key to forward, e.g. `default` (repeatable) |
| `--add-host <HOST:IP>` | Extra `/etc/hosts` entry (repeatable) |
| `--network <MODE>` | Networking mode for `RUN` instructions |
| `--platform <PLAT>` | Target platform(s), comma-separated. For `ibx build` (local load) this overrides the native default and `IBX_IMAGE_PLATFORM` is ignored in that mode. |

**Cache & output**

| Flag | Meaning |
|---|---|
| `--cache` | Enable local layer caching (`.buildx-cache`) |
| `--cache-registry <REF>` | Registry-backed cache (`type=registry`) — shareable across machines/CI. **Repeatable and/or comma-separated** (e.g. `--cache-registry r1,r2`); each is attached as both a `--cache-from` and `--cache-to` source. |
| `--cache-gha` | GitHub Actions cache backend (`type=gha`) |
| `--no-cache` | Disable all build cache |
| `--pull` | Always attempt to pull a newer base image |
| `--sbom` | Attach a Software Bill of Materials |
| `--provenance` | Attach provenance attestation |
| `--progress <TYPE>` | `auto` (default), `plain`, `tty`, `rawjson` |
| `-q, --quiet` | Suppress build output, print image ID only |
| `--dry-run` | Print the `docker buildx` command that would run, without executing |
| `-v, --verbose` | Print debug-level logging (global flag) |

With `--name` you can build without a `.ibx` config at all:

```bash
ibx build --name my-svc --platform linux/amd64
```

Inspect exactly what will run before committing to it:

```bash
ibx push --name my-svc --registry docker.io/me \
  --platform linux/amd64,linux/arm64 --latest --tag-sha --dry-run
```

Push the **same tags to multiple registries** in one build — comma-separated or
repeatable, e.g. `--registry docker.io/me,ghcr.io/me` (or
`--registry docker.io/me --registry ghcr.io/me`):

```bash
ibx push --name my-svc --registry docker.io/me,ghcr.io/me \
  --platform linux/amd64,linux/arm64 --tag v1 --dry-run
# → -t docker.io/me/my-svc:v1 -t ghcr.io/me/my-svc:v1  (--push)
```

To preview **every** output mode at once (build→load, push, and tar) without
building anything, use `ibx test`:

```bash
ibx test --name my-svc --platform linux/amd64 --latest --tag-sha
# → prints the resolved docker buildx build command for each mode
#   plus the matching `docker buildx prune` command; nothing is built or pruned
ibx test --name my-svc --max-used-space 10gb --min-free-space 15gb
# → the previewed prune command includes the space-control flags
```

### Utility subcommands

```bash
ibx run --name my-svc -- --env FOO=bar        # build, then `docker run --rm --env FOO=bar my-svc:<tag>`
ibx test --name my-svc --platform linux/amd64  # preview build/push/tar commands without building
ibx prune --all --force                        # reclaim buildx cache disk
ibx prune --max-used-space 10gb -f             # prune until cache usage <= 10GB (LRU eviction overage)
ibx prune --min-free-space 15gb -f             # prune until >= 15GB disk is free
ibx prune --reserved-space 5gb -f              # always keep >= 5GB reserved for the cache
ibx prune --max-used-space 10gb --min-free-space 15gb -f  # hard cap 10GB AND >= 15GB free
ibx prune --max-used-space 10gb -f --dry-run     # print the prune command without pruning
ibx ls                                          # list builders
ibx inspect                                     # inspect the `multi` builder
ibx bake -f docker-bake.hcl default            # everything after is passed to `buildx bake`
ibx promote app:staging docker.io/me/app:prod  # pull → retag → push
ibx scan docker.io/me/app:prod                 # docker scout CVE scan
ibx completions                                 # auto-detect shell and install completion
ibx completions zsh --print                      # print the zsh completion script only
```

### Builder management with cache limits (auto GC)

`ibx builder` is a command group for managing the buildx builder. Without a
subcommand it creates (or switches to) a builder and, on first creation, drops
a generated `buildkitd.toml` so BuildKit runs automatic garbage collection.
Subcommands `create` and `rebuild` accept the same options:

```bash
# defaults: 5GB cap, 5GB kept for stale local/cachemount/git, 48h (172800s) staleness
ibx builder                                  # create-or-switch (no subcommand)
ibx builder create                           # explicit create-or-switch
ibx builder create --name ci --cache-max 8GB --cache-keep-duration 86400

# builder plumbing: node name, BuildKit-container network, advertised platforms
ibx builder create --node multi0 --network host --platform linux/amd64,linux/arm64

# bring your own buildkitd.toml
ibx builder create --config ./buildkitd.toml

# GC config only applies at creation time; rebuild to re-apply new limits
ibx builder rebuild                          # remove + recreate (alias: ibx builder rb)
ibx builder rb --name ci --cache-max 8GB
```

The generated `buildkitd.toml` looks like:

```toml
debug = false

[worker.oci]
enabled = true
gc = true
gcreservedspace = "5GB"             # --cache-max

[[worker.oci.gcpolicy]]             # --cache-reserved-local + --cache-keep-duration
reservedSpace = "5GB"
keepDuration = 172800
filters = ["type==source.local", "type==exec.cachemount", "type==source.git.checkout"]

[[worker.oci.gcpolicy]]             # trim any cache over the cap
reservedSpace = "5GB"

[[worker.oci.gcpolicy]]             # hard cap on all cache types
all = true
reservedSpace = "5GB"
```

`gcreservedspace` / `reservedSpace` are the *space kept for the cache*; once
usage exceeds them BuildKit GC removes the least valuable entries (stale,
local, cachemount). GC config only applies at creation time — remove and
recreate the builder to change limits.

The recommended `--cache-max` ceiling is **10GB**. Specifying a larger value
prints a warning and reminds you that the change only takes effect if you
delete and recreate the builder (`docker buildx rm <name>`).

On creation the builder itself follows the recommended `docker-container`
incantation — the node name defaults to `<name>0`, the platform list to
`IBX_IMAGE_PLATFORM`, and bootstrapping is its own step so a node that fails to
start is reported as such instead of failing the creation:

```bash
docker buildx create --name multi --driver docker-container \
  --driver-opt network=host --node multi0 --platform linux/amd64,linux/arm64 \
  --config /tmp/ibx-buildkitd.toml
docker buildx use multi
docker buildx inspect --bootstrap multi
```

`network=host` puts the BuildKit container on the daemon's own network, so
base-image pulls, registry mirrors and proxies that work on the host also work
inside the builder instead of timing out behind its NAT bridge. Pass
`--network bridge` for an isolated network or `--network=` to omit the driver
option; `--no-use` / `--no-bootstrap` skip the last two steps. Both
`--network` and `--platform` are `docker-container` options and are dropped for
other drivers. Note that this `--network` configures the BuildKit container,
while the `--network` of `ibx build` configures the network of `RUN`
instructions.

### Compose

`ibx compose` turns your `.ibx` config into a best-practice `docker-compose.yml`
and can refresh a running service in one command. It reads the same config keys
as the build commands (`IBX_IMAGE_NAME`, `IBX_REGISTRY`, `IBX_IMAGE_TAG`) plus a
few compose-specific ones, and every CLI flag overrides its config counterpart.

| Subcommand | Aliases | Description |
|---|---|---|
| `init`  | `gen` | Generate `docker-compose.yml` from `.ibx` (prompts before overwriting; `--force` to skip the prompt) |
| `up`    | `u` | **One-click update:** generate the file if missing, `docker compose pull`, then `up -d --force-recreate`. With no registry configured there is nothing to pull, so the pull is skipped and the service is recreated from the image on this host |
| `down`  | — | Stop and remove the service (`docker compose down --remove-orphans`) |

`ibx compose` with no subcommand defaults to `up`, so the whole refresh loop is a
single command:

```bash
ibx compose                       # = ibx compose up: generate (if needed) → pull → recreate
ibx compose init                  # just (re)generate docker-compose.yml
ibx compose init --ports 8080:80 --volumes ./data:/app/data --env-file .env
ibx compose init --cpu 2.0 --memory 1g   # override the default CPU/memory limits
ibx compose up -f docker-compose.yml
ibx compose down
```

**Image reference resolution.** The compose `image:` is `[registry/]name:tag`:
the registry is the **first** entry of `IBX_REGISTRY` (or `--registry`), and the
tag is `--tag` if given, otherwise `latest` when it appears in `IBX_IMAGE_TAG`
(the common rolling-update case), otherwise the first `IBX_IMAGE_TAG` value.
`IBX_IMAGE_TAG_BRANCH` is deliberately **not** consulted here: a compose file is
a checked-in artifact, so its `image:` must not change with whichever branch
happens to be checked out. For a service that tracks the newest build, tag your
image with `:latest` (`ibx push --latest`) and the generated compose will
reference `:latest`.

**Best practices applied automatically:** `restart: unless-stopped`, `init: true`,
`no-new-privileges` security opt, bounded `json-file` logging (`max-size: 10m`,
`max-file: 3`), a stable project `name:`, an isolated `default` network, a
commented healthcheck scaffold to fill in, and **resource limits** via
`deploy.resources.limits` (`cpus` default `1.0`, `memory` default `512m`) so a
runaway container cannot starve the host. Configured `ports` / `volumes` /
`env_file` are emitted as active entries; when absent they are left as commented
templates you can uncomment.

Compose-specific config keys (all optional):

| Variable | Required | Default | Notes |
|---|---|---|---|
| `IBX_COMPOSE_PORTS` | no | — | Comma-separated `host:container` port mappings (e.g. `8080:80,9090:90`) |
| `IBX_COMPOSE_VOLUMES` | no | — | Comma-separated volume mounts (e.g. `./data:/app/data`) |
| `IBX_COMPOSE_ENV_FILE` | no | — | Comma-separated env file paths injected via `env_file:` (e.g. `.env`) |
| `IBX_COMPOSE_CPU` | no | `1.0` | CPU limit (`deploy.resources.limits.cpus`); override with `--cpu` |
| `IBX_COMPOSE_MEMORY` | no | `512m` | Memory limit (`deploy.resources.limits.memory`); override with `--memory` |


---

## Configuration

`ibx` reads a `.ibx` config file discovered with this priority:

1. `${PWD}/.ibx` — current working directory
2. `<dir of the ibx binary>/.ibx`
3. `${HOME}/.ibx`

The file name can be overridden with the `IBX_CONFIG` environment variable
(a bare name is searched in the three locations above; a value containing a
path separator is used directly). `ibx init` writes the file into the current
directory (`--dir <DIR>` targets another one) and never overwrites an existing
config without asking first. Without `--name` it derives the image name from the
git repository directory (sanitized to a valid repository name), falling back to
`app` outside a repo.

Build parameters are read **only** from this config file — never from the
process environment — and any matching CLI flag always takes precedence.

Variables understood:

| Variable | Required | Default | Notes |
|---|---|---|---|
| `IBX_IMAGE_NAME` | **yes** | — | Image/repository name |
| `IBX_REGISTRY` | no | — | Registry host (e.g. `docker.io`, `ghcr.io`); **comma-separated** to push to multiple registries (e.g. `docker.io,ghcr.io`). Combined with `IBX_ORG` as `[registry/][org/]name`; overridden by `--registry` |
| `IBX_ORG` | no | — | Organization / namespace under the registry (e.g. `myuser`); joined as `[registry/][org/]name`; overridden by `--org` |
| `IBX_IMAGE_TAG` | no | today's date | Overridden by `--tag`; accepts comma-separated tags (e.g. `1,2,3`) |
| `IBX_IMAGE_TAG_BRANCH` | no | — | Tags by git branch: comma-separated `<pattern>=<tag>` entries with `*` globs, most specific match first, `*` as catch-all; replaces `IBX_IMAGE_TAG` on a match, still overridden by `--tag` (see [Per-branch image tags](#per-branch-image-tags)) |
| `IBX_IMAGE_PLATFORM` | push/tar | — | e.g. `linux/amd64`; **ignored by `ibx build`** (which targets the host's native arch unless `--platform` is given) |

### Seeing what a build will really use

`ibx doctor` — and the same pre-flight that `build` / `push` / `tar` / `run` /
`test` run first — resolves the config file against your CLI flags, the branch
mapping, and the ibx defaults, then shows both sides of every decision:

```
$ ibx build --tag v9 --registry ghcr.io
[SUCCESS] Docker daemon is running
[SUCCESS] Docker Buildx is available
[SUCCESS] Config file found: .ibx
[INFO] Effective parameters:
  parameter           config                   effective    source
  IBX_IMAGE_NAME      my-svc                   my-svc       config
* IBX_REGISTRY        docker.io                ghcr.io      --registry
  IBX_ORG             persiliao                persiliao    config
* IBX_IMAGE_TAG       latest                   v9           --tag
* IBX_IMAGE_PLATFORM  linux/amd64,linux/arm64  linux/arm64  host arch (`ibx build` ignores IBX_IMAGE_PLATFORM)
[TIP] Not used by the build: IBX_COMPOSE_CPU, IBX_COMPOSE_PORTS

[SUCCESS] All checks passed!
[INFO] Target image:
  ghcr.io/persiliao/my-svc:v9
```

The `config` column is what the `.ibx` file says; the `effective` column is what
reaches `docker buildx`. A row prefixed with `*` is one where the two differ — a
flag won, the branch mapping replaced the tag, or nothing was configured and an
ibx default filled the gap — and `source` names the winner. The table is built
from the very resolution that assembles the build, so it cannot disagree with
what runs; `ibx test` prints the assembled `docker buildx build` command itself.

### Per-branch image tags

`IBX_IMAGE_TAG_BRANCH` derives the tag from the current git branch, so one
config covers a whole git-flow model. The value is a comma-separated list of
`<pattern>=<tag>` entries; the branch name is matched against each pattern and
`*` stands for any run of characters, `/` included:

```dotenv
IBX_IMAGE_TAG=latest
IBX_IMAGE_TAG_BRANCH=main=latest,develop=dev,release/*=rc,feature/*=preview,*=snapshot
```

The **most specific** match wins: an exact branch name outranks any glob, a
longer glob (`release/1.*`) outranks a shorter one (`release/*`), and a bare `*`
only applies when nothing else matched; equally specific entries all apply.
Patterns are matched against the raw ref *and* its docker-safe `-` form, so
`feature/login=x` and `feature-login=x` are the same rule.

Tags resolve in this order: `--tag`, the branch mapping, `IBX_IMAGE_TAG`,
today's date (`YYYYMMDD`). A branch with no entry — and a build outside a git
repository — keeps using `IBX_IMAGE_TAG`. The `ibx doctor` table names the entry
the current branch resolved to in its `source` column.

`--latest`, `--tag-sha`, `--tag-branch` and `--git` still add their extra tags on
top of whatever the mapping produced.

> `ibx` forwards **only** the parameters you pass on the CLI (or via the `.ibx`
> config → explicit `--build-arg`). It does **not** inject implicit build-args
> such as `IBX_PATH`. Pass them explicitly with `--build-arg` if your Dockerfile
> needs them.

A minimal `.ibx` generated by `ibx init`:

```dotenv
# Docker buildx configuration
# Generated by ibx init at 2026-09-12 23:00:00
# Image reference = [IBX_REGISTRY/][IBX_ORG/]IBX_IMAGE_NAME:IBX_IMAGE_TAG

# --- registry ------------------------------------------------------------
# Registry host, e.g. docker.io or ghcr.io. CLI --registry overrides this;
# comma-separated values push to several registries at once. Leave it commented
# out to build/pull from the local Docker daemon only.
# IBX_REGISTRY=docker.io
# Organization / namespace under the registry, e.g. myuser or myteam.
# CLI --org overrides this; only meaningful when a registry is set.
# IBX_ORG=myuser

# --- image ---------------------------------------------------------------
# Image / repository name (required).
IBX_IMAGE_NAME=my-svc

# --- tags ----------------------------------------------------------------
# Default tag(s). CLI --tag overrides this; comma-separated values build several
# tags at once (e.g. 1,2,3). Left unset, ibx tags with today's date (YYYYMMDD).
IBX_IMAGE_TAG=latest
# Tags by git branch, git-flow style: comma-separated <pattern>=<tag> entries
# matched against the current branch, where `*` matches any run of characters.
# The most specific match wins and replaces IBX_IMAGE_TAG above; --tag still wins.
# IBX_IMAGE_TAG_BRANCH=main=latest,develop=dev,release/*=rc,feature/*=preview,*=snapshot

# --- platforms -----------------------------------------------------------
# Target platform(s) for `ibx push` / `ibx tar`, comma-separated. Ignored by
# `ibx build`, which uses the host's native architecture unless --platform is set.
IBX_IMAGE_PLATFORM=linux/amd64,linux/arm64

# --- compose (only read by `ibx compose init`) ----------------------------
# Ports, volumes and env files are comma-separated; CPU and memory become
# deploy.resources.limits (defaults: 1.0 CPU, 512m memory).
# IBX_COMPOSE_PORTS=8080:80,9090:90
# IBX_COMPOSE_VOLUMES=./data:/app/data
# IBX_COMPOSE_ENV_FILE=.env
# IBX_COMPOSE_CPU=1.0
# IBX_COMPOSE_MEMORY=512m
```

`IBX_REGISTRY` and `IBX_ORG` are written commented out: they have no safe
universal default, and leaving them active would re-point every build/push at a
placeholder namespace. Uncomment and set them (or pass `--registry`/`--org`)
when you push to a remote. The image reference is assembled as
`[IBX_REGISTRY/][IBX_ORG/]IBX_IMAGE_NAME:IBX_IMAGE_TAG` (e.g.
`docker.io/myuser/my-svc:latest`); when both are unset the image is referenced by
its bare name and stored in the local Docker daemon.

See [`.ibx.example`](./.ibx.example) for the full set of options.

---

## How a build maps to `docker buildx`

`ibx push --registry docker.io/me --tag v1 --latest` roughly expands to:

```bash
docker buildx build \
  -t "docker.io/me/my-svc:v1" \
  -t "docker.io/me/my-svc:latest" \
  --platform "$IBX_IMAGE_PLATFORM" \
  --push .
```

`--cache` adds `--cache-from`/`--cache-to type=local,...` and rotates the local
cache directory after a successful build, exactly like the original helper.

`ibx tar` exports `--output type=docker,dest=…`, the tarball `docker load` reads.
A build that covers more than one platform cannot use that exporter — buildx
refuses it for a manifest list — so `ibx tar` says so and writes `type=oci`
instead: the same `.tar` as an OCI layout, imported with `podman load -i` or
`ctr images import --all-platforms`. Pass a single `--platform` for the
docker-loadable tarball.

---

## Development

```bash
cargo build                 # debug build
cargo clippy --all-targets  # lints
cargo fmt --all --check     # formatting
cargo test                  # unit tests (branch→tag resolution)
cargo run -- --help         # try it
```

The code is organized for readability:

```
src/
  main.rs      entry point + dispatch, pre-flight doctor for build ops
  cli.rs       clap command definitions (subcommands + aliases)
  clock.rs     dependency-free local date/time via libc (YYYYMMDD default tag)
  config.rs    .ibx discovery + load (IBX_CONFIG override), in-memory config map
  logger.rs    colored level logging (DEBUG/INFO/WARN/ERROR/SUCCESS/TIP)
  docker.rs    thin wrapper over `docker buildx` + `docker` helpers
  compose.rs   docker-compose.yml generation + `docker compose` passthrough
  commands.rs  command implementations
```

---

## License

[MIT](./LICENSE) © Persi.Liao <xiangchu.liao@gmail.com>
