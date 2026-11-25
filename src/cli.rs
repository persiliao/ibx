//! `clap` command-line interface for `ibx`.
//!
//! Subcommand aliases (`load`/`l`, `p`, `t`) preserve muscle memory from the
//! original shell helper. Build/push/tar share [`BuildArgs`] through flattening.
//!
//! `builder`, `compose` and `config` take their options on either side of the
//! subcommand (`ibx builder --cache-max 8GB rebuild` == `ibx builder rebuild
//! --cache-max 8GB`), which the dispatch resolves with `merged_with` below.

use clap::{Args, Parser, Subcommand};
use clap_complete::Shell;
use std::path::PathBuf;

/// One option of a grouped command, resolved from its two possible spellings.
///
/// `sub` is what the subcommand parsed, `parent` what was written before the
/// subcommand, `default` the option's unset value. The subcommand wins when it
/// was given explicitly, otherwise the parent's value is inherited.
///
/// Because clap fills unset options with the same default that is passed in
/// here, `sub == default` is as close to "the user did not write it" as a
/// flattened argument set gets; writing the default twice by hand simply keeps
/// the default.
fn inherit<T: PartialEq + Clone>(sub: T, parent: T, default: T) -> T {
    if sub == default {
        parent
    } else {
        sub
    }
}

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

    /// Export the image to a tar file, as an OCI layout when several platforms
    /// are built (alias: t)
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

    /// Arguments passed through to `docker run` (after `--`); they are placed
    /// before the image name, so `docker run` reads them as its own options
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

/// Defaults for `ibx builder`, shared by the clap attributes and
/// [`BuilderArgs::default`] so the two can never disagree about what "unset"
/// means — [`merged_with`](BuilderArgs::merged_with) depends on that.
pub const DEFAULT_BUILDER_NAME: &str = "multi";
/// Buildx driver used when `--driver` is omitted; the only driver that honours
/// the `--network` / `--platform` options.
pub const DEFAULT_BUILDER_DRIVER: &str = "docker-container";
/// Network of the BuildKit container, see [`BuilderArgs::network`].
pub const DEFAULT_BUILDER_NETWORK: &str = "host";
/// BuildKit cache ceiling / reserved space, see [`BuilderArgs::cache_max`].
pub const DEFAULT_CACHE_MAX: &str = "5GB";
/// Reserved space of the stale-local-cache GC policy, see
/// [`BuilderArgs::cache_reserved_local`].
pub const DEFAULT_CACHE_RESERVED_LOCAL: &str = "5GB";
/// How long stale local cache is kept, in seconds (48 hours).
pub const DEFAULT_CACHE_KEEP_DURATION: u64 = 172_800;

/// `builder` creates (or switches to) a buildx builder and configures BuildKit
/// automatic garbage collection via a generated `buildkitd.toml`.
#[derive(Args, Debug, Clone, PartialEq)]
pub struct BuilderArgs {
    /// Builder instance name (default: multi)
    #[arg(long, default_value = DEFAULT_BUILDER_NAME)]
    pub name: String,

    /// Buildx driver for the builder (default: docker-container)
    #[arg(long, default_value = DEFAULT_BUILDER_DRIVER)]
    pub driver: String,

    /// BuildKit node name (default: <name>0)
    #[arg(long)]
    pub node: Option<String>,

    /// Network of the BuildKit container itself, e.g. host or bridge
    /// (docker-container only). host lets pulls, registry mirrors and proxies
    /// reachable from the host work inside the builder. Pass an empty value
    /// (--network=) to omit the driver-opt.
    #[arg(long, default_value = DEFAULT_BUILDER_NETWORK)]
    pub network: String,

    /// Platforms the builder advertises, e.g. linux/amd64,linux/arm64
    /// (docker-container only). Defaults to IBX_IMAGE_PLATFORM from the .ibx
    /// file; the build itself always uses the host's native platform.
    #[arg(long)]
    pub platform: Option<String>,

    /// Hard cache ceiling / GC reserved space, e.g. 5GB (gcreservedspace and
    /// the `all=true` policy's reservedSpace). Values above 10GB trigger a
    /// warning.
    #[arg(long, default_value = DEFAULT_CACHE_MAX)]
    pub cache_max: String,

    /// Space kept for stale source.local / exec.cachemount / source.git.checkout
    /// before GC, e.g. 5GB (first gcpolicy)
    #[arg(long, default_value = DEFAULT_CACHE_RESERVED_LOCAL)]
    pub cache_reserved_local: String,

    /// Max age in seconds before stale cache is collected, e.g. 172800 (48h)
    #[arg(long, default_value_t = DEFAULT_CACHE_KEEP_DURATION)]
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

impl Default for BuilderArgs {
    /// Every option at its default, used as the "the user did not write this"
    /// reference by [`BuilderArgs::merged_with`].
    fn default() -> Self {
        Self {
            name: DEFAULT_BUILDER_NAME.to_string(),
            driver: DEFAULT_BUILDER_DRIVER.to_string(),
            node: None,
            network: DEFAULT_BUILDER_NETWORK.to_string(),
            platform: None,
            cache_max: DEFAULT_CACHE_MAX.to_string(),
            cache_reserved_local: DEFAULT_CACHE_RESERVED_LOCAL.to_string(),
            cache_keep_duration: DEFAULT_CACHE_KEEP_DURATION,
            config: None,
            no_use: false,
            no_bootstrap: false,
        }
    }
}

impl BuilderArgs {
    /// Resolve the builder options against `parent`, the flattened set the user
    /// wrote before the subcommand: `ibx builder --cache-max 8GB rebuild` keeps
    /// the 8GB cap instead of silently rebuilding with the 5GB default.
    pub(crate) fn merged_with(&self, parent: &Self) -> Self {
        let d = Self::default();
        Self {
            name: inherit(self.name.clone(), parent.name.clone(), d.name),
            driver: inherit(self.driver.clone(), parent.driver.clone(), d.driver),
            node: self.node.clone().or_else(|| parent.node.clone()),
            network: inherit(self.network.clone(), parent.network.clone(), d.network),
            platform: self.platform.clone().or_else(|| parent.platform.clone()),
            cache_max: inherit(
                self.cache_max.clone(),
                parent.cache_max.clone(),
                d.cache_max,
            ),
            cache_reserved_local: inherit(
                self.cache_reserved_local.clone(),
                parent.cache_reserved_local.clone(),
                d.cache_reserved_local,
            ),
            cache_keep_duration: inherit(
                self.cache_keep_duration,
                parent.cache_keep_duration,
                d.cache_keep_duration,
            ),
            config: self.config.clone().or_else(|| parent.config.clone()),
            no_use: self.no_use || parent.no_use,
            no_bootstrap: self.no_bootstrap || parent.no_bootstrap,
        }
    }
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
#[derive(Args, Debug, Clone, Default, PartialEq)]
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

impl DaemonArgs {
    /// Resolve the daemon options against `parent`, the flattened set written
    /// before the subcommand, so `ibx config --registry-mirror m daemon` sets
    /// the mirror instead of silently applying nothing. Every field is empty by
    /// default, so anything the subcommand left empty is inherited.
    pub(crate) fn merged_with(&self, parent: &Self) -> Self {
        let empty = Self::default();
        Self {
            registry_mirror: inherit(
                self.registry_mirror.clone(),
                parent.registry_mirror.clone(),
                empty.registry_mirror,
            ),
            insecure_registry: inherit(
                self.insecure_registry.clone(),
                parent.insecure_registry.clone(),
                empty.insecure_registry,
            ),
            data_root: self.data_root.clone().or_else(|| parent.data_root.clone()),
            log_driver: self
                .log_driver
                .clone()
                .or_else(|| parent.log_driver.clone()),
            log_max_size: self
                .log_max_size
                .clone()
                .or_else(|| parent.log_max_size.clone()),
            log_max_file: self
                .log_max_file
                .clone()
                .or_else(|| parent.log_max_file.clone()),
            dns: inherit(self.dns.clone(), parent.dns.clone(), empty.dns),
            storage_driver: self
                .storage_driver
                .clone()
                .or_else(|| parent.storage_driver.clone()),
            cgroup_driver: self
                .cgroup_driver
                .clone()
                .or_else(|| parent.cgroup_driver.clone()),
        }
    }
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
///
/// Compose file written when `--file` is omitted.
pub const DEFAULT_COMPOSE_FILE: &str = "docker-compose.yml";

#[derive(Args, Debug, Clone, PartialEq)]
pub struct ComposeArgs {
    /// Path to the docker-compose file (default: docker-compose.yml)
    #[arg(short = 'f', long, default_value = DEFAULT_COMPOSE_FILE)]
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

impl Default for ComposeArgs {
    /// Every option at its default; the "the user did not write this" reference
    /// for [`ComposeArgs::merged_with`].
    fn default() -> Self {
        Self {
            file: PathBuf::from(DEFAULT_COMPOSE_FILE),
            name: None,
            registry: None,
            org: None,
            tag: None,
            ports: None,
            volumes: None,
            env_file: None,
            cpu: None,
            memory: None,
            force: false,
        }
    }
}

impl ComposeArgs {
    /// Resolve the compose options against `parent`, the flattened set written
    /// before the subcommand, so `ibx compose --file prod.yml up` refreshes
    /// `prod.yml` rather than the default file.
    pub(crate) fn merged_with(&self, parent: &Self) -> Self {
        let d = Self::default();
        Self {
            file: inherit(self.file.clone(), parent.file.clone(), d.file),
            name: self.name.clone().or_else(|| parent.name.clone()),
            registry: self.registry.clone().or_else(|| parent.registry.clone()),
            org: self.org.clone().or_else(|| parent.org.clone()),
            tag: self.tag.clone().or_else(|| parent.tag.clone()),
            ports: self.ports.clone().or_else(|| parent.ports.clone()),
            volumes: self.volumes.clone().or_else(|| parent.volumes.clone()),
            env_file: self.env_file.clone().or_else(|| parent.env_file.clone()),
            cpu: self.cpu.clone().or_else(|| parent.cpu.clone()),
            memory: self.memory.clone().or_else(|| parent.memory.clone()),
            force: self.force || parent.force,
        }
    }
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

    /// Pull the latest image and recreate the service — one-click update. With no
    /// registry configured there is nothing to pull, so the service is recreated
    /// from the image on this host (alias: u)
    #[command(alias = "u")]
    Up(ComposeArgs),

    /// Stop and remove the service (`docker compose down`)
    Down(ComposeArgs),
}

#[cfg(test)]
mod tests {
    use super::{
        BuilderArgs, BuilderSubcommand, Cli, Commands, ComposeArgs, ComposeSubcommand,
        ConfigSubcommand, DaemonArgs, DEFAULT_COMPOSE_FILE,
    };
    use clap::Parser;
    use std::path::PathBuf;

    fn parse(args: &[&str]) -> Cli {
        Cli::try_parse_from(args)
            .unwrap_or_else(|e| panic!("`ibx {}` failed to parse: {e}", args.join(" ")))
    }

    /// The options of a grouped command may be written on either side of the
    /// subcommand, so the ones before it must survive into it.
    #[test]
    fn options_before_a_subcommand_are_inherited() {
        let Cli {
            command: Some(Commands::Compose(cmd)),
            ..
        } = parse(&["ibx", "compose", "--file", "prod.yml", "--cpu", "2.0", "up"])
        else {
            panic!("expected a compose command");
        };
        let Some(ComposeSubcommand::Up(up)) = &cmd.command else {
            panic!("expected the up subcommand");
        };
        let merged = up.merged_with(&cmd.args);
        assert_eq!(merged.file, PathBuf::from("prod.yml"));
        assert_eq!(merged.cpu.as_deref(), Some("2.0"));
    }

    #[test]
    fn a_builder_option_before_the_subcommand_is_inherited() {
        let Cli {
            command: Some(Commands::Builder(cmd)),
            ..
        } = parse(&[
            "ibx",
            "builder",
            "--cache-max",
            "8GB",
            "--no-use",
            "rebuild",
        ])
        else {
            panic!("expected a builder command");
        };
        let Some(BuilderSubcommand::Rebuild(rebuild)) = &cmd.command else {
            panic!("expected the rebuild subcommand");
        };
        let merged = rebuild.merged_with(&cmd.args);
        assert_eq!(merged.cache_max, "8GB");
        assert!(merged.no_use);
    }

    #[test]
    fn a_daemon_option_before_the_subcommand_is_inherited() {
        let Cli {
            command: Some(Commands::Config(cmd)),
            ..
        } = parse(&[
            "ibx",
            "config",
            "--registry-mirror",
            "https://m.example",
            "daemon",
        ])
        else {
            panic!("expected a config command");
        };
        let Some(ConfigSubcommand::Daemon(daemon)) = &cmd.command else {
            panic!("expected the daemon subcommand");
        };
        assert_eq!(
            daemon.merged_with(&cmd.daemon).registry_mirror,
            vec!["https://m.example".to_string()]
        );
    }

    /// The more specific spelling still wins, and a command that names nothing
    /// keeps the documented default.
    #[test]
    fn the_subcommand_option_still_wins_and_nothing_given_keeps_the_default() {
        let Cli {
            command: Some(Commands::Compose(cmd)),
            ..
        } = parse(&["ibx", "compose", "--file", "a.yml", "up", "--file", "b.yml"])
        else {
            panic!("expected a compose command");
        };
        let Some(ComposeSubcommand::Up(up)) = &cmd.command else {
            panic!("expected the up subcommand");
        };
        assert_eq!(up.merged_with(&cmd.args).file, PathBuf::from("b.yml"));

        let Cli {
            command: Some(Commands::Compose(cmd)),
            ..
        } = parse(&["ibx", "compose", "up"])
        else {
            panic!("expected a compose command");
        };
        let Some(ComposeSubcommand::Up(up)) = &cmd.command else {
            panic!("expected the up subcommand");
        };
        assert_eq!(
            up.merged_with(&cmd.args).file,
            PathBuf::from(DEFAULT_COMPOSE_FILE)
        );
    }

    /// The merge rule is "subcommand value equals the default => inherit", so
    /// the defaults the attributes advertise and the ones `Default` compares
    /// against have to be the same values.
    #[test]
    fn the_argument_defaults_match_the_clap_defaults() {
        let Cli {
            command: Some(Commands::Builder(cmd)),
            ..
        } = parse(&["ibx", "builder"])
        else {
            panic!("expected a builder command");
        };
        assert_eq!(cmd.args, BuilderArgs::default());

        let Cli {
            command: Some(Commands::Compose(cmd)),
            ..
        } = parse(&["ibx", "compose"])
        else {
            panic!("expected a compose command");
        };
        assert_eq!(cmd.args, ComposeArgs::default());

        let Cli {
            command: Some(Commands::Config(cmd)),
            ..
        } = parse(&["ibx", "config"])
        else {
            panic!("expected a config command");
        };
        assert_eq!(cmd.daemon, DaemonArgs::default());
    }
}
