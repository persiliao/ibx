//! `clap` command-line interface for `ibx`.
//!
//! Subcommand aliases (`load`/`l`, `p`, `t`) preserve muscle memory from the
//! original shell helper. Build/push/tar share [`BuildArgs`] through flattening.

use clap::{Args, Parser, Subcommand};
use clap_complete::Shell;
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(
    name = "ibx",
    version,
    about = "A fast Docker buildx helper CLI written in Rust",
    long_about = "ibx wraps docker buildx for building, pushing, and exporting container \
images with sane defaults, layer caching, and rich shell completion."
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,

    /// Enable verbose (debug) logging
    #[arg(short, long, global = true)]
    pub verbose: bool,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Build the image locally and load it into the Docker daemon (aliases: load, l)
    #[command(alias = "load", alias = "l")]
    Build(BuildArgs),

    /// Build and push the image to a registry (alias: p)
    #[command(alias = "p")]
    Push(BuildArgs),

    /// Export the image to a tar file (alias: t)
    #[command(alias = "t")]
    Tar(TarArgs),

    /// Preview every build output (build/push/tar) and the prune command without doing anything
    #[command(alias = "preview")]
    Test(TestArgs),

    /// Build locally then `docker run` it for a quick smoke test
    Run(RunArgs),

    /// Pull every locally known image
    Pull,

    /// Remove dangling images
    Clean,

    /// Prune the buildx build cache (docker buildx prune)
    Prune(PruneArgs),

    /// Manage the buildx builder (create / switch / rebuild with GC / cache-limit config)
    Builder(BuilderCmd),

    /// Inspect the buildx builder (docker buildx inspect)
    Inspect,

    /// List buildx builders (docker buildx ls)
    Ls,

    /// Run a buildx bake target (docker buildx bake)
    Bake(BakeArgs),

    /// Copy an image from one reference to another (pull, retag, push)
    Promote(PromoteArgs),

    /// Scan an image for vulnerabilities (docker scout)
    Scan(ScanArgs),

    /// Create a .ibx configuration file
    Init(InitArgs),

    /// Check the Docker / buildx environment health
    Doctor,

    /// Host configuration helpers for Docker: add the current user to the docker group (Linux only) and edit common daemon.json settings (all platforms)
    Config(ConfigCmd),

    /// Generate (or install) a shell completion script
    Completions(CompletionsArgs),

    /// Generate a best-practice docker-compose.yml from `.ibx` and one-click update/recreate the service
    #[command(alias = "c")]
    Compose(ComposeCmd),
}

/// Options shared by `build`, `push`, `tar`, and `run`.
#[derive(Args, Debug, Clone)]
pub struct BuildArgs {
    /// Override the image name (defaults to IBX_IMAGE_NAME)
    #[arg(long)]
    pub name: Option<String>,

    /// Image tag(s); highest priority, repeatable (default: today's date YYYYMMDD).
    /// A single value may carry several comma-separated tags, e.g. `--tag 1,2,3`
    /// builds three tags (1, 2, and 3).
    #[arg(long)]
    pub tag: Vec<String>,

    /// Also tag the image as :latest
    #[arg(long)]
    pub latest: bool,

    /// Also tag with the short git commit SHA
    #[arg(long)]
    pub tag_sha: bool,

    /// Also tag with `<branch>-<git-sha>` (only when the repo is git-managed; slashes → `-`)
    #[arg(long)]
    pub tag_branch: bool,

    /// Also tag with `git describe --tags --always`
    #[arg(long)]
    pub git: bool,

    /// Registry host, e.g. docker.io or ghcr.io (CLI overrides the `IBX_REGISTRY`
    /// config value). The org/namespace is a separate `--org` flag. Repeatable
    /// and/or comma-separated: `--registry a.io,b.io` or `--registry a.io
    /// --registry b.io` pushes the same tags to every registry listed.
    #[arg(long)]
    pub registry: Vec<String>,

    /// Organization / namespace under the registry (e.g. `myuser` in
    /// `docker.io/myuser/my-svc`). CLI `--org` overrides `IBX_ORG`. Joined as
    /// `[registry/][org/]name`; only meaningful when a registry is set.
    #[arg(long)]
    pub org: Option<String>,

    /// Path to the Dockerfile (docker buildx -f)
    #[arg(short = 'f', long)]
    pub file: Option<PathBuf>,

    /// Build context directory (default: .)
    #[arg(long, default_value = ".")]
    pub context: PathBuf,

    /// Build to a specific stage (--target)
    #[arg(long)]
    pub target: Option<String>,

    /// Build argument KEY=VALUE (repeatable)
    #[arg(long = "build-arg", value_name = "KEY=VALUE")]
    pub build_arg: Vec<String>,

    /// OCI label KEY=VALUE (repeatable)
    #[arg(long, value_name = "KEY=VALUE")]
    pub label: Vec<String>,

    /// OCI annotation KEY=VALUE (repeatable)
    #[arg(long, value_name = "KEY=VALUE")]
    pub annotation: Vec<String>,

    /// Secret to expose to the build (repeatable), e.g. id=mysecret,src=./secret
    #[arg(long)]
    pub secret: Vec<String>,

    /// SSH agent socket or key to forward (repeatable), e.g. default
    #[arg(long)]
    pub ssh: Vec<String>,

    /// Extra host-to-IP mapping host:ip (repeatable, --add-host)
    #[arg(long = "add-host", value_name = "HOST:IP")]
    pub add_host: Vec<String>,

    /// Networking mode for RUN instructions (--network)
    #[arg(long)]
    pub network: Option<String>,

    /// Target platform(s), comma-separated, e.g. linux/amd64,linux/arm64.
    /// For `ibx build` (local load) this overrides the native default; the
    /// `IBX_IMAGE_PLATFORM` config is ignored in that mode.
    #[arg(long)]
    pub platform: Option<String>,

    /// Enable local layer caching (.buildx-cache)
    #[arg(long)]
    pub cache: bool,

    /// Use a registry-backed cache at the given reference (type=registry).
    /// Repeatable and/or comma-separated: `--cache-registry r1,r2` or
    /// `--cache-registry r1 --cache-registry r2` attaches every listed cache
    /// registry as both a `--cache-from` and `--cache-to` source.
    #[arg(long, value_name = "REF")]
    pub cache_registry: Vec<String>,

    /// Use the GitHub Actions cache backend (type=gha)
    #[arg(long)]
    pub cache_gha: bool,

    /// Do not use any build cache (--no-cache)
    #[arg(long)]
    pub no_cache: bool,

    /// Always attempt to pull a newer base image (--pull)
    #[arg(long)]
    pub pull: bool,

    /// Generate a Software Bill of Materials (--sbom=true)
    #[arg(long)]
    pub sbom: bool,

    /// Generate provenance attestation (--provenance=true)
    #[arg(long)]
    pub provenance: bool,

    /// Progress output type: auto, plain, tty, rawjson
    #[arg(long)]
    pub progress: Option<String>,

    /// Suppress build output, print image ID only (-q)
    #[arg(short, long)]
    pub quiet: bool,

    /// Print the docker buildx command that would run, without executing it
    #[arg(long)]
    pub dry_run: bool,
}

/// `tar` adds a positional output path to the shared build options.
#[derive(Args, Debug, Clone)]
pub struct TarArgs {
    /// Output tar path
    #[arg(default_value = "app.tar")]
    pub path: PathBuf,

    #[command(flatten)]
    pub build: BuildArgs,
}

/// `run` builds locally then runs the image; trailing args go to `docker run`.
#[derive(Args, Debug, Clone)]
pub struct RunArgs {
    #[command(flatten)]
    pub build: BuildArgs,

    /// Arguments passed through to `docker run` (after `--`)
    #[arg(last = true)]
    pub args: Vec<String>,
}

#[derive(Args, Debug, Clone)]
pub struct PruneArgs {
    /// Remove all cache, not just dangling (--all)
    #[arg(short, long)]
    pub all: bool,

    /// Do not prompt for confirmation (--force)
    #[arg(short, long)]
    pub force: bool,

    /// Prune until total cache usage is at or below this size (e.g. 10gb)
    #[arg(long)]
    pub max_used_space: Option<String>,

    /// Prune until at least this much disk space is free (e.g. 15gb)
    #[arg(long)]
    pub min_free_space: Option<String>,

    /// Always keep at least this much space reserved for the cache (e.g. 5gb)
    #[arg(long)]
    pub reserved_space: Option<String>,

    /// Print the docker buildx prune command that would run, without executing it
    #[arg(long)]
    pub dry_run: bool,
}

/// `test`/`preview` combines the shared build options with the prune space
/// controls, so the prune command can be previewed alongside the build outputs.
#[derive(Args, Debug, Clone)]
pub struct TestArgs {
    #[command(flatten)]
    pub build: BuildArgs,

    /// Prune cache usage ceiling for the previewed prune command (e.g. 10gb)
    #[arg(long)]
    pub max_used_space: Option<String>,

    /// Prune free-space target for the previewed prune command (e.g. 15gb)
    #[arg(long)]
    pub min_free_space: Option<String>,

    /// Reserved cache space for the previewed prune command (e.g. 5gb)
    #[arg(long)]
    pub reserved_space: Option<String>,
}

/// `builder` creates (or switches to) a buildx builder and configures BuildKit
/// automatic garbage collection via a generated `buildkitd.toml`.
#[derive(Args, Debug, Clone)]
pub struct BuilderArgs {
    /// Builder instance name (default: multi)
    #[arg(long, default_value = "multi")]
    pub name: String,

    /// Buildx driver for the builder (default: docker-container)
    #[arg(long, default_value = "docker-container")]
    pub driver: String,

    /// BuildKit node name (default: <name>0)
    #[arg(long)]
    pub node: Option<String>,

    /// Network of the BuildKit container itself, e.g. host or bridge
    /// (docker-container only). host lets pulls, registry mirrors and proxies
    /// reachable from the host work inside the builder. Pass an empty value
    /// (--network=) to omit the driver-opt.
    #[arg(long, default_value = "host")]
    pub network: String,

    /// Platforms the builder advertises, e.g. linux/amd64,linux/arm64
    /// (docker-container only). Defaults to IBX_IMAGE_PLATFORM from the .ibx
    /// file; the build itself always uses the host's native platform.
    #[arg(long)]
    pub platform: Option<String>,

    /// Hard cache ceiling / GC reserved space, e.g. 5GB (gcreservedspace and
    /// the `all=true` policy's reservedSpace). Values above 10GB trigger a
    /// warning.
    #[arg(long, default_value = "5GB")]
    pub cache_max: String,

    /// Space kept for stale source.local / exec.cachemount / source.git.checkout
    /// before GC, e.g. 5GB (first gcpolicy)
    #[arg(long, default_value = "5GB")]
    pub cache_reserved_local: String,

    /// Max age in seconds before stale cache is collected, e.g. 172800 (48h)
    #[arg(long, default_value_t = 172800)]
    pub cache_keep_duration: u64,

    /// Use a custom buildkitd.toml instead of the generated one
    #[arg(long)]
    pub config: Option<PathBuf>,

    /// Do not set the new builder as the current default (buildx use)
    #[arg(long)]
    pub no_use: bool,

    /// Do not start the builder after creating it (buildx inspect --bootstrap)
    #[arg(long)]
    pub no_bootstrap: bool,
}

/// `ibx builder` groups the builder subcommands. When invoked with no
/// subcommand (e.g. `ibx builder --name ci`), it behaves like `create`.
#[derive(Args, Debug, Clone)]
pub struct BuilderCmd {
    #[command(subcommand)]
    pub command: Option<BuilderSubcommand>,

    /// Builder options (used when no subcommand is given)
    #[command(flatten)]
    pub args: BuilderArgs,
}

/// Subcommands of `ibx builder`.
#[derive(Subcommand, Debug, Clone)]
pub enum BuilderSubcommand {
    /// Create (or switch to) a buildx builder; configures BuildKit auto-GC / cache limits
    Create(BuilderArgs),

    /// Remove and recreate the builder to apply new GC / cache-limit config
    /// (alias: rb)
    #[command(alias = "rb")]
    Rebuild(BuilderArgs),
}

/// `ibx config` groups host-configuration helpers. `config user` is Linux
/// only; `config daemon` / `config all` (and `config` with no subcommand)
/// apply the daemon.json tweaks on every platform. The daemon flags are
/// flattened here so they work directly (`ibx config --registry-mirror …`)
/// and repeated on the `daemon` subcommand (mirrors the `builder` pattern).
#[derive(Args, Debug, Clone)]
pub struct ConfigCmd {
    #[command(subcommand)]
    pub command: Option<ConfigSubcommand>,

    /// Daemon configuration options (used when no subcommand is given)
    #[command(flatten)]
    pub daemon: DaemonArgs,
}

/// Subcommands of `ibx config`.
#[derive(Subcommand, Debug, Clone)]
pub enum ConfigSubcommand {
    /// Add the current user to the docker group so Docker runs without sudo (Linux only)
    User,

    /// Edit common Docker daemon configuration (all platforms; on macOS/Windows this updates Docker Desktop settings)
    Daemon(Box<DaemonArgs>),

    /// Apply both user-group (Linux only) and daemon configuration (default when run with no subcommand)
    All,
}

/// Parameters edited in the Docker daemon configuration by `ibx config daemon`.
/// On Linux this is `/etc/docker/daemon.json`; on macOS/Windows it is the
/// `dockerDaemonConfig` field of Docker Desktop's `settings.json`. Each provided
/// flag overrides that key (other existing keys are preserved).
#[derive(Args, Debug, Clone, Default)]
pub struct DaemonArgs {
    /// Set registry-mirrors (repeatable), e.g. https://mirror.example.com
    #[arg(long)]
    pub registry_mirror: Vec<String>,

    /// Set insecure-registries (repeatable), e.g. 10.0.0.1:5000
    #[arg(long)]
    pub insecure_registry: Vec<String>,

    /// Set the Docker data root directory
    #[arg(long)]
    pub data_root: Option<String>,

    /// Set the default log driver (e.g. json-file, journald)
    #[arg(long)]
    pub log_driver: Option<String>,

    /// Set log-opts max-size (e.g. 100m)
    #[arg(long)]
    pub log_max_size: Option<String>,

    /// Set log-opts max-file (e.g. 3)
    #[arg(long)]
    pub log_max_file: Option<String>,

    /// Set DNS servers for containers (repeatable)
    #[arg(long)]
    pub dns: Vec<String>,

    /// Set the storage driver (e.g. overlay2)
    #[arg(long)]
    pub storage_driver: Option<String>,

    /// Set the cgroup driver via exec-opts (e.g. systemd)
    #[arg(long)]
    pub cgroup_driver: Option<String>,
}

#[derive(Args, Debug, Clone)]
pub struct BakeArgs {
    /// Targets and flags passed through to `docker buildx bake`
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    pub args: Vec<String>,
}

#[derive(Args, Debug, Clone)]
pub struct PromoteArgs {
    /// Source image reference
    pub source: String,

    /// Destination image reference
    pub dest: String,
}

#[derive(Args, Debug, Clone)]
pub struct ScanArgs {
    /// Image reference to scan
    pub image: String,
}

#[derive(Args, Debug, Clone)]
pub struct CompletionsArgs {
    /// Target shell (bash, zsh, fish, powershell, elvish). Detected from $SHELL when omitted
    pub shell: Option<Shell>,

    /// Print the completion script to stdout instead of installing it
    #[arg(long)]
    pub print: bool,
}

#[derive(Args, Debug, Clone)]
pub struct InitArgs {
    /// Application / image name (default: the git repository directory name,
    /// sanitized, else `app`)
    #[arg(long)]
    pub name: Option<String>,

    /// Target directory for the generated .ibx file
    #[arg(long)]
    pub dir: Option<PathBuf>,
}

/// `ibx compose` generates a best-practice `docker-compose.yml` from the `.ibx`
/// config and runs one-click `pull` + `up --force-recreate` to refresh the
/// running service. The shared options are flattened onto `ComposeCmd` (so
/// `ibx compose --file x up` works) and repeated on each subcommand (mirrors the
/// `builder` pattern).
#[derive(Args, Debug, Clone, Default)]
pub struct ComposeArgs {
    /// Path to the docker-compose file (default: docker-compose.yml)
    #[arg(short = 'f', long, default_value = "docker-compose.yml")]
    pub file: PathBuf,

    /// Override the image/repository name (defaults to `IBX_IMAGE_NAME`)
    #[arg(long)]
    pub name: Option<String>,

    /// Override the registry prefix (defaults to the first `IBX_REGISTRY`);
    /// single value, used as the compose `image:` host
    #[arg(long)]
    pub registry: Option<String>,

    /// Override the organization / namespace (defaults to `IBX_ORG`); joined as
    /// `[registry/][org/]name`
    #[arg(long)]
    pub org: Option<String>,

    /// Override the image tag used in the compose file (defaults to `latest`
    /// if present in `IBX_IMAGE_TAG`, otherwise the first tag)
    #[arg(long)]
    pub tag: Option<String>,

    /// Ports to publish, comma-separated `host:container` (e.g. `8080:80,9090:90`).
    /// Overrides `IBX_COMPOSE_PORTS`
    #[arg(long, value_name = "MAP")]
    pub ports: Option<String>,

    /// Volumes to mount, comma-separated (e.g. `./data:/app/data`). Overrides
    /// `IBX_COMPOSE_VOLUMES`
    #[arg(long, value_name = "MOUNT")]
    pub volumes: Option<String>,

    /// Env file(s) to inject via `env_file:`, comma-separated (e.g. `.env`).
    /// Overrides `IBX_COMPOSE_ENV_FILE`
    #[arg(long, value_name = "FILE")]
    pub env_file: Option<String>,

    /// CPU limit for the service, e.g. `1.0` or `0.5` (Compose `deploy.resources.limits.cpus`).
    /// Overrides `IBX_COMPOSE_CPU` (default: `1.0`)
    #[arg(long, value_name = "CPUS")]
    pub cpu: Option<String>,

    /// Memory limit for the service, e.g. `512m` or `1g` (Compose `deploy.resources.limits.memory`).
    /// Overrides `IBX_COMPOSE_MEMORY` (default: `512m`)
    #[arg(long, value_name = "SIZE")]
    pub memory: Option<String>,

    /// Overwrite an existing compose file without prompting (used by `init`)
    #[arg(long)]
    pub force: bool,
}

/// `ibx compose` groups the compose subcommands. With no subcommand (e.g.
/// `ibx compose`) it behaves like `up` (one-click update + recreate).
#[derive(Args, Debug, Clone)]
pub struct ComposeCmd {
    #[command(subcommand)]
    pub command: Option<ComposeSubcommand>,

    /// Shared compose options (used when no subcommand is given)
    #[command(flatten)]
    pub args: ComposeArgs,
}

/// Subcommands of `ibx compose`.
#[derive(Subcommand, Debug, Clone)]
pub enum ComposeSubcommand {
    /// Generate a best-practice docker-compose.yml from the `.ibx` config
    /// (alias: gen)
    #[command(alias = "gen")]
    Init(ComposeArgs),

    /// Pull the latest image and recreate the service — one-click update
    /// (alias: u)
    #[command(alias = "u")]
    Up(ComposeArgs),

    /// Stop and remove the service (`docker compose down`)
    Down(ComposeArgs),
}
