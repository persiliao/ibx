//! Thin wrapper around the `docker buildx` CLI and a few `docker` helpers.
//!
//! Every function shells out to the docker CLI exactly as the original shell
//! helper did — `ibx` stays a thin, auditable control plane over buildx rather
//! than reimplementing the build engine.

use crate::{config, logger};
use anyhow::{anyhow, bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const IBX_BUILDER_NAME: &str = "multi";
pub const IBX_CACHE_DIR: &str = ".buildx-cache";

/// Recommended ceiling for `--cache-max`. Values above this trigger a warning.
pub const CACHE_MAX_LIMIT_BYTES: u64 = 10 * 1_000_000_000; // 10GB

/// Parse a docker-style size string (e.g. `5GB`, `512MB`, `10G`) into bytes.
/// Uses decimal multipliers (1 GB = 10^9) to match buildkit's interpretation.
/// Returns `None` for unparseable input.
pub fn parse_size_bytes(s: &str) -> Option<u64> {
    let s = s.trim();
    let num_len = s
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .count();
    let (num_part, unit_part) = s.split_at(num_len);
    let value: f64 = num_part.trim().parse().ok()?;
    let unit = unit_part.trim().to_ascii_uppercase();
    let mult = match unit.as_str() {
        "B" | "" => 1.0,
        "K" | "KB" => 1e3,
        "M" | "MB" => 1e6,
        "G" | "GB" => 1e9,
        "T" | "TB" => 1e12,
        _ => return None,
    };
    Some((value * mult) as u64)
}

#[derive(Debug, Clone, Copy)]
pub enum BuildMode {
    Load,
    Push,
    Tar,
}

#[derive(Debug, Clone, Default)]
pub struct BuildOpts {
    pub name: Option<String>,
    pub tag: Vec<String>,
    pub latest: bool,
    pub tag_sha: bool,
    pub tag_branch: bool,
    pub git: bool,
    pub registry: Vec<String>,
    pub org: Option<String>,
    pub file: Option<std::path::PathBuf>,
    pub context: std::path::PathBuf,
    pub target: Option<String>,
    pub build_arg: Vec<String>,
    pub label: Vec<String>,
    pub annotation: Vec<String>,
    pub secret: Vec<String>,
    pub ssh: Vec<String>,
    pub add_host: Vec<String>,
    pub network: Option<String>,
    pub platform: Option<String>,
    pub cache: bool,
    pub cache_registry: Vec<String>,
    pub cache_gha: bool,
    pub no_cache: bool,
    pub pull: bool,
    pub sbom: bool,
    pub provenance: bool,
    pub progress: Option<String>,
    pub quiet: bool,
    pub dry_run: bool,
}

/// Return the short git commit SHA, or `None` if not a git repo.
pub fn git_short_sha() -> Option<String> {
    git_capture(&["rev-parse", "--short", "HEAD"])
}

/// Return the current git branch name, or `None`.
pub fn git_branch() -> Option<String> {
    git_capture(&["rev-parse", "--abbrev-ref", "HEAD"])
}

/// Current branch exactly as git reports it (`feature/login`, not the
/// docker-safe `feature-login` [`git_branch`] returns). Patterns in
/// `IBX_IMAGE_TAG_BRANCH` are written the git way, so they match this.
pub fn git_branch_name() -> Option<String> {
    git_capture_raw(&["rev-parse", "--abbrev-ref", "HEAD"])
}

/// Repository name of the current checkout (its top-level directory), already
/// sanitized into a valid image/repository name, or `None` outside a git repo.
/// Used by `ibx init` to propose a sensible `IBX_IMAGE_NAME`.
pub fn git_repo_name() -> Option<String> {
    let root = git_capture_raw(&["rev-parse", "--show-toplevel"])?;
    let dir = std::path::Path::new(&root)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())?;
    sanitize_image_name(&dir)
}

/// Normalize an arbitrary string (a repo directory name, usually) into a
/// repository name Docker accepts: lowercase, and anything outside
/// `a-z 0-9 . _ -` folded into `-`. `None` when nothing usable remains.
pub fn sanitize_image_name(raw: &str) -> Option<String> {
    let mut out = String::new();
    for c in raw.trim().chars() {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_alphanumeric() || c == '.' {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out
        .trim_matches(|c| c == '-' || c == '.' || c == '_')
        .to_string();
    (!out.is_empty()).then_some(out)
}

/// Return `git describe --tags --always`, or `None`.
pub fn git_describe() -> Option<String> {
    git_capture(&["describe", "--tags", "--always"])
}

fn git_capture(args: &[&str]) -> Option<String> {
    git_capture_raw(args).map(|s| s.replace('/', "-"))
}

/// Run git and return trimmed stdout unchanged (unlike [`git_capture`], which
/// also maps `/` to `-` for docker-tag safety).
fn git_capture_raw(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn silent(args: &[&str]) -> bool {
    Command::new("docker")
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn docker_daemon_ok() -> bool {
    silent(&["info"])
}

pub fn buildx_available() -> bool {
    silent(&["buildx", "version"])
}

pub fn builder_exists(name: &str) -> bool {
    silent(&["buildx", "inspect", name])
}

/// `docker buildx rm <name>` — removes a builder (and its BuildKit cache).
pub fn remove_builder(name: &str) -> Result<()> {
    let status = Command::new("docker")
        .args(["buildx", "rm", name])
        .status()
        .context("failed to spawn `docker buildx rm`")?;
    if !status.success() {
        bail!("failed to remove buildx builder '{}'", name);
    }
    Ok(())
}

/// Run `cmd`, failing with `what` in the message when it cannot start or
/// exits non-zero.
fn run(cmd: &mut Command, what: &str) -> Result<()> {
    let status = cmd
        .status()
        .with_context(|| format!("failed to spawn `{}`", what))?;
    if !status.success() {
        bail!("`{}` failed (exit status: {})", what, status);
    }
    Ok(())
}

/// Everything `docker buildx create` needs, plus the two follow-up steps.
#[derive(Debug, Clone)]
pub struct CreateBuilderOpts {
    pub name: String,
    pub driver: String,
    /// Node name for `--node`; buildx names the first node `<name>0`.
    pub node: Option<String>,
    /// Network of the BuildKit container itself (`--driver-opt network=`).
    /// Only honoured by the `docker-container` driver.
    pub network: Option<String>,
    /// Comma-separated platforms the builder advertises (`--platform`).
    /// Only honoured by the `docker-container` driver.
    pub platforms: Option<String>,
    /// `buildkitd.toml` handed to `--config`.
    pub config_path: Option<PathBuf>,
    /// Select the builder once created (`buildx use`).
    pub use_builder: bool,
    /// Start the BuildKit container once created (`buildx inspect --bootstrap`).
    pub bootstrap: bool,
}

/// Create a builder the recommended way: create it, select it, bootstrap it.
///
/// ```text
/// docker buildx create --name multi --driver docker-container \
///   --driver-opt network=host --node multi0 --platform linux/amd64,linux/arm64
/// docker buildx use multi
/// docker buildx inspect --bootstrap multi
/// ```
///
/// `network=host` puts the BuildKit container on the daemon's own network, so
/// base-image pulls, registry mirrors and proxies reachable from the host also
/// work inside the builder instead of timing out behind its NAT bridge.
///
/// Bootstrapping is a separate step on purpose: `create --bootstrap` reports a
/// node that fails to start as a failed creation, while `inspect --bootstrap`
/// keeps the created builder and prints why the node did not come up.
pub fn create_builder(opts: &CreateBuilderOpts) -> Result<()> {
    // The `docker` driver is a passthrough to the daemon and rejects both
    // `--driver-opt network=` and `--platform`; only docker-container has a
    // container whose network and platform list we can configure.
    let container_driver = opts.driver == "docker-container";

    let mut cmd = Command::new("docker");
    cmd.args([
        "buildx",
        "create",
        "--name",
        &opts.name,
        "--driver",
        &opts.driver,
    ]);
    if let Some(cfg) = &opts.config_path {
        cmd.arg("--config").arg(cfg);
    }
    if container_driver {
        if let Some(network) = &opts.network {
            cmd.arg("--driver-opt").arg(format!("network={}", network));
        }
        if let Some(platforms) = &opts.platforms {
            cmd.arg("--platform").arg(platforms);
        }
    }
    if let Some(node) = &opts.node {
        cmd.arg("--node").arg(node);
    }
    run(&mut cmd, "docker buildx create")?;

    if opts.use_builder {
        use_builder(&opts.name)?;
    }
    if opts.bootstrap {
        bootstrap_builder(&opts.name)?;
    }
    Ok(())
}

/// `docker buildx inspect --bootstrap <name>` — start the builder's node(s)
/// and report their state (driver options, platforms, GC policy).
pub fn bootstrap_builder(name: &str) -> Result<()> {
    let mut cmd = Command::new("docker");
    cmd.args(["buildx", "inspect", "--bootstrap", name]);
    run(&mut cmd, "docker buildx inspect --bootstrap")
}

/// Render a `buildkitd.toml` that enables BuildKit automatic GC with the
/// user-supplied cache ceiling. Mirrors the recommended docker-container
/// builder GC layout:
/// * `gcreservedspace` — overall reserved cache space
/// * gcpolicy #1 — drop stale source.local/cachemount/git checkout older
///   than `cache_keep_duration`
/// * gcpolicy #2 — trim any cache over `cache_max`
/// * gcpolicy #3 (`all = true`) — hard cap on all cache types
pub fn generate_buildkitd_toml(
    cache_max: &str,
    cache_reserved_local: &str,
    cache_keep_duration: u64,
) -> String {
    format!(
        r#"debug = false

[worker.oci]
enabled = true
gc = true
gcreservedspace = "{cache_max}"

[[worker.oci.gcpolicy]]
reservedSpace = "{cache_reserved_local}"
keepDuration = {cache_keep_duration}
filters = ["type==source.local", "type==exec.cachemount", "type==source.git.checkout"]

[[worker.oci.gcpolicy]]
reservedSpace = "{cache_max}"

[[worker.oci.gcpolicy]]
all = true
reservedSpace = "{cache_max}"
"#
    )
}

pub fn use_builder(name: &str) -> Result<()> {
    let status = Command::new("docker")
        .args(["buildx", "use", name])
        .status()
        .context("failed to spawn `docker buildx use`")?;
    if !status.success() {
        bail!("failed to switch to buildx builder '{}'", name);
    }
    Ok(())
}

/// List local images as `repo:tag`, skipping `<none>` entries.
pub fn list_images() -> Result<Vec<String>> {
    let out = Command::new("docker")
        .args(["images", "--format", "{{.Repository}}:{{.Tag}}"])
        .output()
        .context("failed to spawn `docker images`")?;
    let text = String::from_utf8_lossy(&out.stdout);
    let images = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.contains("<none>"))
        .map(str::to_string)
        .collect();
    Ok(images)
}

pub fn pull_image(img: &str) -> Result<bool> {
    let status = Command::new("docker")
        .args(["pull", img])
        .status()
        .with_context(|| format!("failed to spawn `docker pull {}`", img))?;
    Ok(status.success())
}

/// Return the IDs of dangling images.
pub fn dangling_ids() -> Result<Vec<String>> {
    let out = Command::new("docker")
        .args(["images", "--filter", "dangling=true", "-q"])
        .output()
        .context("failed to spawn `docker images`")?;
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect())
}

/// The host's own Docker target platform, e.g. `linux/arm64` on Apple Silicon
/// or `linux/amd64` on an x86_64 machine. Container builds always target Linux,
/// so the OS part is fixed to `linux` regardless of the host OS.
fn native_platform() -> String {
    let arch = match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        "arm" => "arm/v7",
        "i686" | "x86" => "386",
        "riscv64" => "riscv64",
        "powerpc64" => "ppc64le",
        "s390x" => "s390x",
        other => other,
    };
    format!("linux/{}", arch)
}

/// Config key that maps git branch patterns to image tags, git-flow style:
/// `IBX_IMAGE_TAG_BRANCH=main=latest,develop=dev,feature/*=preview,*=snapshot`.
pub(crate) const BRANCH_TAG_KEY: &str = "IBX_IMAGE_TAG_BRANCH";

/// Match `text` against a `*` glob: `*` stands for any run of characters,
/// `/` included, and every other character is literal.
fn glob_match(pattern: &str, text: &str) -> bool {
    let mut segments = pattern.split('*');
    let first = segments.next().unwrap_or_default();
    let mut rest = match text.strip_prefix(first) {
        Some(rest) => rest,
        None => return false,
    };
    for segment in segments {
        if segment.is_empty() {
            continue; // `**` behaves like `*`
        }
        match rest.find(segment) {
            Some(idx) => rest = &rest[idx + segment.len()..],
            None => return false,
        }
    }
    // A pattern that does not end in `*` must consume the whole branch name.
    pattern.ends_with('*') || rest.is_empty()
}

/// How specific a pattern is: literal characters beat wildcards, so `main`
/// outranks `release/1.*`, which outranks `release/*`, which outranks the
/// `*` catch-all.
fn pattern_specificity(pattern: &str) -> usize {
    pattern.chars().filter(|c| *c != '*').count()
}

/// Pick the tags `spec` assigns to `branch`.
///
/// `spec` is a comma-separated list of `<pattern>=<tag>` entries — one tag per
/// entry, an entry without `=` is ignored. Patterns are matched against both
/// the raw branch name and its docker-safe `-` form, so `feature/x=...` and
/// `feature-x=...` behave the same. Only the most specific matches win: an
/// exact name outranks any glob, a longer glob outranks a shorter one, and
/// `*` applies only when nothing else matched. A branch no entry matches
/// contributes no tags.
fn tags_for_branch(branch: &str, spec: &str) -> Vec<String> {
    let sanitized = branch.replace('/', "-");
    let mut best: Vec<String> = Vec::new();
    let mut best_score = 0;
    for entry in spec.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let Some((pattern, tag)) = entry.split_once('=') else {
            continue;
        };
        let (pattern, tag) = (pattern.trim(), tag.trim());
        if tag.is_empty() {
            continue;
        }
        if !(glob_match(pattern, branch) || glob_match(pattern, &sanitized)) {
            continue;
        }
        let score = pattern_specificity(pattern);
        if score > best_score {
            best.clear();
            best_score = score;
        }
        if score == best_score {
            best.push(tag.to_string());
        }
    }
    best
}

/// The tags `IBX_IMAGE_TAG_BRANCH` assigns to the current git branch, with the
/// branch they were matched against (the name `ibx doctor` attributes the tags
/// to).
///
/// `None` means "no per-branch configuration applies": the key is unset, the
/// working tree is not git-managed, or no entry matches the branch. Callers
/// then fall back to `IBX_IMAGE_TAG`.
fn branch_tag_match() -> Option<(String, Vec<String>)> {
    let spec = config::load_config().get_owned(BRANCH_TAG_KEY)?;
    let branch = git_branch_name()?;
    let tags = tags_for_branch(&branch, &spec);
    (!tags.is_empty()).then_some((branch, tags))
}

/// Collect the full, de-duplicated list of tags for this build, and name the
/// layer its base list came from (`--tag`, the branch mapping, `config`, or the
/// date default) plus whichever flags added tags on top.
///
/// Both the `--tag` CLI flag and the `IBX_IMAGE_TAG` config value accept
/// comma-separated tags (e.g. `1,2,3` expands to three tags). Each entry is
/// split, trimmed, and empty segments are skipped; the final list is
/// de-duplicated. Everything can cancel out — `--tag ,` for instance leaves no
/// tag at all — so callers must handle an empty list.
fn resolve_tags(opts: &BuildOpts) -> (Vec<String>, String) {
    let mut tags: Vec<String> = Vec::new();
    // Returns whether the tag was new, so the reported origin only names flags
    // that really contributed one.
    let mut push = |t: String| -> bool {
        if t.is_empty() || tags.contains(&t) {
            return false;
        }
        tags.push(t);
        true
    };

    let mut source = if opts.tag.is_empty() {
        // No explicit --tag: the per-branch mapping wins over the flat
        // IBX_IMAGE_TAG value — that is the point of configuring tags by
        // branch, `develop` must not inherit the `latest` set for `main` —
        // which in turn beats today's date.
        let (base, origin) = match branch_tag_match() {
            Some((branch, matched)) => (
                matched.join(","),
                format!("{} \u{2192} {}", BRANCH_TAG_KEY, branch),
            ),
            None => match config::load_config().get_owned("IBX_IMAGE_TAG") {
                Some(value) => (value, "config".to_string()),
                None => (
                    crate::clock::local_date_ymd(),
                    "default: today's date".to_string(),
                ),
            },
        };
        for part in base.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let _ = push(part.to_string());
        }
        origin
    } else {
        for t in &opts.tag {
            for part in t.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                let _ = push(part.to_string());
            }
        }
        "--tag".to_string()
    };

    let mut added: Vec<&str> = Vec::new();
    if opts.latest && push("latest".to_string()) {
        added.push("--latest");
    }
    if opts.tag_sha {
        match git_short_sha() {
            Some(sha) => {
                if push(sha) {
                    added.push("--tag-sha");
                }
            }
            None => logger::warn("--tag-sha ignored: not a git repository"),
        }
    }
    if opts.tag_branch {
        match git_branch() {
            Some(b) => {
                // Tag with `<branch>-<git-sha>` when git-managed (slashes → `-`),
                // falling back to the bare branch name if the SHA can't be read.
                let tag = match git_short_sha() {
                    Some(sha) => format!("{}-{}", b, sha),
                    None => b,
                };
                if push(tag) {
                    added.push("--tag-branch");
                }
            }
            None => logger::warn("--tag-branch ignored: not a git repository"),
        }
    }
    if opts.git {
        match git_describe() {
            Some(desc) => {
                if push(desc) {
                    added.push("--git");
                }
            }
            None => logger::warn("--git ignored: not a git repository"),
        }
    }
    if !added.is_empty() {
        source = format!("{} + {}", source, added.join(" + "));
    }
    (tags, source)
}

/// Split repeatable-flag values and comma-separated config values into the
/// trimmed, non-empty entries they stand for.
fn split_list<'a>(values: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    values
        .into_iter()
        .flat_map(|v| v.split(','))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// A resolved parameter together with the layer of the precedence chain that
/// supplied it.
///
/// `source` is display text for `ibx doctor`: the CLI flag that won, `config`,
/// the branch mapping that matched, the ibx default that filled the gap, or
/// `not set` when nothing supplied a value at all.
#[derive(Debug, Clone)]
pub struct Sourced<T> {
    pub value: T,
    pub source: String,
}

impl Sourced<Option<String>> {
    /// A config-file value and its origin, `not set` when the file is silent
    /// and no flag competed with it.
    fn from_config(value: Option<String>) -> Self {
        Sourced {
            source: if value.is_some() { "config" } else { "not set" }.to_string(),
            value,
        }
    }
}

/// The parameters that decide what a build produces, already resolved the way
/// [`build_buildx_cmd`] will hand them to buildx.
#[derive(Debug, Clone)]
pub struct ResolvedBuild {
    /// Image/repository name.
    pub name: Sourced<Option<String>>,
    /// Registries to push to; an empty list keeps the build on the local daemon.
    pub registries: Sourced<Vec<String>>,
    /// Organization / namespace under each registry.
    pub org: Sourced<Option<String>>,
    /// Every tag the build produces, in `-t` order.
    pub tags: Sourced<Vec<String>>,
    /// Value for `docker buildx --platform`.
    pub platform: Sourced<Option<String>>,
    /// `[registry/][org/]name` per registry: the prefix of every `-t` argument.
    /// Empty while the image name is unset — there is nothing to name.
    pub bases: Vec<String>,
    /// Every image reference the build produces: `bases` × `tags`.
    pub refs: Vec<String>,
}

/// Resolve `opts` against the config file, the current git branch, and the
/// defaults that apply to `mode`.
///
/// [`build_buildx_cmd`] assembles its arguments from this and `ibx doctor`
/// prints it, so the pre-flight table cannot disagree with what runs.
pub fn resolve(opts: &BuildOpts, mode: BuildMode) -> ResolvedBuild {
    // Build parameters are read from the parsed config map — never from the
    // process environment.
    let cfg = config::load_config();

    let name = match &opts.name {
        Some(n) => Sourced {
            value: Some(n.clone()),
            source: "--name".to_string(),
        },
        None => Sourced::from_config(cfg.get_owned("IBX_IMAGE_NAME")),
    };

    // Local `build`/`load` targets the host's own architecture: the configured
    // (possibly multi-arch) `IBX_IMAGE_PLATFORM` is ignored there, while an
    // explicit `--platform` wins in every mode.
    let platform = match &opts.platform {
        Some(p) => Sourced {
            value: Some(p.clone()),
            source: "--platform".to_string(),
        },
        None if matches!(mode, BuildMode::Load) => Sourced {
            value: Some(native_platform()),
            source: "host arch (`ibx build` ignores IBX_IMAGE_PLATFORM)".to_string(),
        },
        None => Sourced::from_config(cfg.get_owned("IBX_IMAGE_PLATFORM")),
    };

    // The CLI `--registry` flag is repeatable and/or comma-separated and beats
    // the comma-separated `IBX_REGISTRY` config value — even when the flag
    // carries nothing usable, it still wins. No registry at all means the image
    // only ever exists on the local daemon.
    let registries = if !opts.registry.is_empty() {
        Sourced {
            value: split_list(opts.registry.iter().map(String::as_str)),
            source: "--registry".to_string(),
        }
    } else if let Some(reg) = cfg.get_owned("IBX_REGISTRY") {
        Sourced {
            value: split_list([reg.as_str()]),
            source: "config".to_string(),
        }
    } else {
        Sourced {
            value: Vec::new(),
            source: "default: local daemon".to_string(),
        }
    };

    // Organization / namespace: the CLI `--org` flag wins over `IBX_ORG`.
    let org = match &opts.org {
        Some(o) => Sourced {
            value: Some(o.clone()),
            source: "--org".to_string(),
        },
        None => Sourced::from_config(cfg.get_owned("IBX_ORG")),
    };

    let (tags, tag_source) = resolve_tags(opts);
    let tags = Sourced {
        value: tags,
        source: tag_source,
    };

    // One tag base per registry; the org namespace is inserted between the
    // registry and the image name when present. Fall back to `org/name` (or the
    // bare image name) when no registry is configured (local load / tar builds).
    let bases = match &name.value {
        // Without an image name there is nothing to derive a reference from;
        // the build itself fails on the missing name.
        None => Vec::new(),
        Some(app_name) if registries.value.is_empty() => match &org.value {
            Some(o) => vec![format!(
                "{}/{}",
                o.trim_start_matches('/').trim_end_matches('/'),
                app_name
            )],
            None => vec![app_name.clone()],
        },
        Some(app_name) => registries
            .value
            .iter()
            .map(|reg| {
                let mut base = reg.trim_end_matches('/').to_string();
                if let Some(o) = &org.value {
                    let o = o.trim_start_matches('/').trim_end_matches('/');
                    if !o.is_empty() {
                        base = format!("{}/{}", base, o);
                    }
                }
                format!("{}/{}", base, app_name)
            })
            .collect(),
    };

    // Cross product of tag bases × tags (e.g. every pushed ref).
    let refs = bases
        .iter()
        .flat_map(|base| tags.value.iter().map(move |t| format!("{}:{}", base, t)))
        .collect();

    ResolvedBuild {
        name,
        registries,
        org,
        tags,
        platform,
        bases,
        refs,
    }
}

/// Assemble (but do not execute) the `docker buildx build` command for `mode`.
///
/// Returns the constructed [`Command`] plus the primary image reference. This is
/// the shared core used by both [`buildx_build`] (which executes) and
/// [`preview_build`] (dry-run of every output mode). Platform is required for
/// push/tar, matching the real build contract. Every parameter comes from
/// [`resolve`], which is also what `ibx doctor` prints.
pub fn build_buildx_cmd(
    opts: &BuildOpts,
    mode: BuildMode,
    tar_path: &Path,
) -> Result<(Command, String, Vec<String>)> {
    let resolved = resolve(opts, mode);
    if resolved.name.value.is_none() {
        bail!(
            "required config 'IBX_IMAGE_NAME' is not set \
                 (add it to your config file or pass --name)"
        );
    }

    // Platform is required for push/tar, optional for local load builds.
    let platform = resolved.platform.value;
    if !matches!(mode, BuildMode::Load) && platform.is_none() {
        bail!(
            "config 'IBX_IMAGE_PLATFORM' is not set \
             (add it to your config file or pass --platform)"
        );
    }

    let bases = resolved.bases;
    let tags = resolved.tags.value;
    // Nothing to name the image with (`--tag ,`, an empty IBX_IMAGE_TAG, ...).
    // Without this guard the primary ref below indexes into an empty list.
    if tags.is_empty() {
        bail!("no image tag resolved: every --tag / IBX_IMAGE_TAG value was empty");
    }
    let primary_ref = format!("{}:{}", bases[0], tags[0]);
    let tag_refs = resolved.refs;

    // The build command contains only parameters the user passes on the CLI
    // (or via the `.ibx` config -> explicit `--build-arg`). ibx does not inject
    // any implicit build-args (e.g. IBX_PATH); users forward those explicitly
    // with `--build-arg`.
    let mut cmd = Command::new("docker");
    cmd.arg("buildx").arg("build");

    for base in &bases {
        for t in &tags {
            cmd.arg("-t").arg(format!("{}:{}", base, t));
        }
    }

    // Dockerfile, context, target stage.
    if let Some(file) = &opts.file {
        cmd.arg("-f").arg(file);
    }
    if let Some(target) = &opts.target {
        cmd.arg("--target").arg(target);
    }

    // Arbitrary build args, labels, annotations.
    for ba in &opts.build_arg {
        cmd.arg("--build-arg").arg(ba);
    }
    for l in &opts.label {
        cmd.arg("--label").arg(l);
    }
    for a in &opts.annotation {
        cmd.arg("--annotation").arg(a);
    }

    // Secrets / SSH / hosts / network.
    for s in &opts.secret {
        cmd.arg("--secret").arg(s);
    }
    for s in &opts.ssh {
        cmd.arg("--ssh").arg(s);
    }
    for h in &opts.add_host {
        cmd.arg("--add-host").arg(h);
    }
    if let Some(net) = &opts.network {
        cmd.arg("--network").arg(net);
    }

    if opts.pull {
        cmd.arg("--pull");
    }
    if opts.no_cache {
        cmd.arg("--no-cache");
    }
    if opts.sbom {
        cmd.arg("--sbom=true");
    }
    if opts.provenance {
        cmd.arg("--provenance=true");
    }
    if opts.quiet {
        cmd.arg("-q");
    }
    if let Some(p) = &opts.progress {
        cmd.arg("--progress").arg(p);
    }

    if matches!(mode, BuildMode::Push | BuildMode::Tar) {
        // Borrowed, not moved: the tar exporter below reads the platform too.
        let plat = platform.as_deref().ok_or_else(|| {
            anyhow!("a target platform is required (use --platform or set IBX_IMAGE_PLATFORM)")
        })?;
        cmd.arg("--platform").arg(plat);
    } else if let Some(plat) = &platform {
        // Honor an explicit platform for local load builds too.
        cmd.arg("--platform").arg(plat);
    }

    // Cache backends. Local cache is skipped for push (it exports to disk);
    // registry/gha caches work in every mode.
    let local_cache = opts.cache && !matches!(mode, BuildMode::Push);
    if local_cache {
        cmd.arg("--cache-from")
            .arg(format!("type=local,src={}", IBX_CACHE_DIR));
        cmd.arg("--cache-to")
            .arg(format!("type=local,dest={}-new,mode=max", IBX_CACHE_DIR));
    }
    if !opts.cache_registry.is_empty() {
        // Each CLI entry is repeatable and/or comma-separated (mirrors
        // `--registry`). Split, trim, and skip empty segments.
        let mut refs: Vec<String> = Vec::new();
        for r in &opts.cache_registry {
            for part in r.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                refs.push(part.to_string());
            }
        }
        for reference in &refs {
            cmd.arg("--cache-from")
                .arg(format!("type=registry,ref={}", reference));
            cmd.arg("--cache-to")
                .arg(format!("type=registry,ref={},mode=max", reference));
        }
    }
    if opts.cache_gha {
        cmd.arg("--cache-from").arg("type=gha");
        cmd.arg("--cache-to").arg("type=gha,mode=max");
    }

    match mode {
        BuildMode::Load => {
            cmd.arg("--load");
        }
        BuildMode::Push => {
            cmd.arg("--push");
        }
        BuildMode::Tar => {
            cmd.arg("--output")
                .arg(tar_output(platform.as_deref(), tar_path));
        }
    }

    cmd.arg(&opts.context);

    Ok((cmd, primary_ref, tag_refs))
}

/// Shown whenever a tar goes out as an OCI layout, by the real build and by the
/// preview alike.
const OCI_EXPORT_TIP: &str = "multi-platform tar: buildx has no docker exporter for a \
    manifest list, so this is an OCI layout — `docker load` cannot read it, use \
    `podman load -i` or `ctr images import --all-platforms`";

/// The `--output` spec for a tar export.
///
/// `type=docker` is the `docker load`-able tarball, but buildx refuses it for a
/// manifest list ("docker exporter does not support exporting manifest lists, use
/// the oci exporter instead"), which was every `ibx tar` run against the
/// multi-platform `IBX_IMAGE_PLATFORM` that `ibx init` writes. A multi-platform
/// export therefore becomes an OCI layout: the same tar, different readers.
fn tar_output(platform: Option<&str>, tar_path: &Path) -> String {
    let exporter = match platform
        .map(|p| p.split(',').filter(|s| !s.trim().is_empty()).count())
        .unwrap_or(0)
    {
        0..=1 => "docker",
        _ => "oci",
    };
    format!("type={},dest={}", exporter, tar_path.display())
}

/// Whether an assembled build exports through the OCI exporter, read back from
/// the command itself so the explanation cannot disagree with what runs.
fn exports_oci(cmd: &Command) -> bool {
    cmd.get_args()
        .any(|a| a.to_string_lossy().starts_with("type=oci,"))
}

/// Run a docker buildx build for the given mode. Returns the primary image ref.
pub fn buildx_build(opts: &BuildOpts, mode: BuildMode, tar_path: &Path) -> Result<String> {
    let (mut cmd, primary_ref, tag_refs) = build_buildx_cmd(opts, mode, tar_path)?;
    if exports_oci(&cmd) {
        logger::tip(OCI_EXPORT_TIP);
    }

    if opts.dry_run {
        logger::info("Dry run — the following command would be executed:");
        println!("{}", render_cmd(&cmd));
        return Ok(primary_ref);
    }

    logger::debug(&format!("Executing: {:?}", cmd));

    let status = cmd
        .status()
        .context("failed to spawn `docker buildx build`")?;
    if !status.success() {
        bail!("docker buildx build failed (exit status: {})", status);
    }

    // Rotate the local cache directory (mirrors the bash helper).
    let local_cache = opts.cache && !matches!(mode, BuildMode::Push);
    if local_cache {
        logger::debug("Updating build cache");
        let _ = std::fs::remove_dir_all(IBX_CACHE_DIR);
        let _ = std::fs::rename(format!("{}-new", IBX_CACHE_DIR), IBX_CACHE_DIR);
    }

    match mode {
        BuildMode::Load => {
            logger::success(&format!("Image built successfully: {}", primary_ref));
            for r in &tag_refs {
                logger::info(&format!("  tag: {}", r));
            }
        }
        BuildMode::Push => {
            logger::success(&format!("Image pushed successfully: {}", primary_ref));
            for r in &tag_refs {
                logger::info(&format!("  tag: {}", r));
            }
        }
        BuildMode::Tar => logger::success(&format!("Image exported to: {}", tar_path.display())),
    }

    Ok(primary_ref)
}

/// Preview every build output mode — `build` (load), `push`, and `tar` — without
/// contacting the Docker daemon or building anything. Each mode's resolved
/// `docker buildx build` command is printed for inspection. Modes that cannot be
/// resolved (e.g. push/tar without a target platform) are skipped with a warning.
pub fn preview_build(opts: &BuildOpts, default_tar: &Path) -> Result<()> {
    let modes: &[(BuildMode, &str)] = &[
        (BuildMode::Load, "build → load into Docker daemon"),
        (BuildMode::Push, "push → registry"),
        (BuildMode::Tar, "export → tar file"),
    ];

    for (mode, label) in modes {
        match build_buildx_cmd(opts, *mode, default_tar) {
            Ok((cmd, primary_ref, _tag_refs)) => {
                logger::info(&format!("Would {}:", label));
                println!("  {}", render_cmd(&cmd));
                if exports_oci(&cmd) {
                    logger::tip(OCI_EXPORT_TIP);
                }
                logger::tip(&format!("primary ref: {}", primary_ref));
                println!();
            }
            Err(e) => {
                logger::warn(&format!("Skipped {} ({})", label, e));
                println!();
            }
        }
    }

    logger::success("Preview complete — no image was built");
    Ok(())
}

/// Render a `Command` as a shell string that reproduces it when pasted.
pub fn render_cmd(cmd: &Command) -> String {
    let mut parts = vec![shell_arg(&cmd.get_program().to_string_lossy())];
    for a in cmd.get_args() {
        parts.push(shell_arg(&a.to_string_lossy()));
    }
    parts.join(" ")
}

/// Quote one argument for the rendering above unless every character of it is
/// innocent in a POSIX shell.
///
/// Anything else has to be quoted to mean the same thing twice: a `*` would be
/// globbed, a `$` expanded, a leading `~` replaced by the home directory — none
/// of which happens to the argument ibx hands docker, so quoting is the faithful
/// rendering there too.
fn shell_arg(arg: &str) -> String {
    let safe = |c: char| {
        matches!(c,
            'a'..='z' | 'A'..='Z' | '0'..='9' | '.' | '_' | '-' | '/' | ':' | '='
            | ',' | '+' | '@' | '%'
        )
    };
    if !arg.is_empty() && arg.chars().all(safe) {
        arg.to_string()
    } else {
        // Close the quote, insert an escaped one, reopen: `it's` -> `'it'\''s'`.
        format!("'{}'", arg.replace('\'', "'\\''"))
    }
}

/// Assemble `docker run --rm [args...] <image>`.
///
/// The pass-through args go before the image name because that is where
/// `docker run` reads its own options: everything after the image becomes the
/// command of the container, so an `--env` rendered there is an executable
/// docker cannot find.
fn run_cmd(image: &str, args: &[String]) -> Command {
    let mut cmd = Command::new("docker");
    cmd.arg("run").arg("--rm").args(args).arg(image);
    cmd
}

/// `docker run --rm [args...] <image>`
pub fn docker_run(image: &str, args: &[String]) -> Result<()> {
    let mut cmd = run_cmd(image, args);
    logger::info(&format!("Running: {}", render_cmd(&cmd)));
    let status = cmd.status().context("failed to spawn `docker run`")?;
    if !status.success() {
        bail!("docker run exited with status: {}", status);
    }
    Ok(())
}

/// Preview the `docker run` command `ibx run` executes after the build, so a
/// dry run also shows the args passed after `--`.
pub fn preview_run(image: &str, args: &[String]) -> Result<()> {
    logger::info("Dry run — the built image would then be run as:");
    println!("{}", render_cmd(&run_cmd(image, args)));
    Ok(())
}

/// `docker buildx prune`
pub fn buildx_prune(
    all: bool,
    force: bool,
    max_used_space: Option<&str>,
    min_free_space: Option<&str>,
    reserved_space: Option<&str>,
    dry_run: bool,
) -> Result<()> {
    let mut cmd = build_prune_cmd(all, force, max_used_space, min_free_space, reserved_space);

    if dry_run {
        logger::info("Dry run — the following command would be executed:");
        println!("{}", render_cmd(&cmd));
        return Ok(());
    }

    let status = cmd
        .status()
        .context("failed to spawn `docker buildx prune`")?;
    if !status.success() {
        bail!("docker buildx prune failed (exit status: {})", status);
    }
    Ok(())
}

/// Assemble the `docker buildx prune` command without executing it.
fn build_prune_cmd(
    all: bool,
    force: bool,
    max_used_space: Option<&str>,
    min_free_space: Option<&str>,
    reserved_space: Option<&str>,
) -> Command {
    let mut cmd = Command::new("docker");
    cmd.arg("buildx").arg("prune");
    if all {
        cmd.arg("--all");
    }
    if force {
        cmd.arg("--force");
    }
    if let Some(v) = max_used_space {
        cmd.arg("--max-used-space").arg(v);
    }
    if let Some(v) = min_free_space {
        cmd.arg("--min-free-space").arg(v);
    }
    if let Some(v) = reserved_space {
        cmd.arg("--reserved-space").arg(v);
    }
    cmd
}

/// Preview the `docker buildx prune` command (used by `ibx test`) without
/// executing it.
pub fn preview_prune(
    max_used_space: Option<&str>,
    min_free_space: Option<&str>,
    reserved_space: Option<&str>,
) -> Result<()> {
    // Pruning always implies -f in a dry preview; it is not executed here.
    let cmd = build_prune_cmd(false, true, max_used_space, min_free_space, reserved_space);
    logger::info("Would prune build cache:");
    println!("  {}", render_cmd(&cmd));
    Ok(())
}

/// `docker buildx inspect <builder>`
pub fn buildx_inspect(name: &str) -> Result<()> {
    let status = Command::new("docker")
        .args(["buildx", "inspect", name])
        .status()
        .context("failed to spawn `docker buildx inspect`")?;
    if !status.success() {
        bail!("docker buildx inspect failed (exit status: {})", status);
    }
    Ok(())
}

/// `docker buildx ls`
pub fn buildx_ls() -> Result<()> {
    let status = Command::new("docker")
        .args(["buildx", "ls"])
        .status()
        .context("failed to spawn `docker buildx ls`")?;
    if !status.success() {
        bail!("docker buildx ls failed (exit status: {})", status);
    }
    Ok(())
}

/// `docker buildx bake [args...]`
pub fn buildx_bake(args: &[String]) -> Result<()> {
    let status = Command::new("docker")
        .arg("buildx")
        .arg("bake")
        .args(args)
        .status()
        .context("failed to spawn `docker buildx bake`")?;
    if !status.success() {
        bail!("docker buildx bake failed (exit status: {})", status);
    }
    Ok(())
}

/// Pull `source`, retag as `dest`, then push `dest`.
pub fn promote(source: &str, dest: &str) -> Result<()> {
    logger::info(&format!("Pulling {}", source));
    let ok = Command::new("docker")
        .args(["pull", source])
        .status()
        .context("failed to spawn `docker pull`")?
        .success();
    if !ok {
        bail!("failed to pull {}", source);
    }

    logger::info(&format!("Tagging {} -> {}", source, dest));
    let ok = Command::new("docker")
        .args(["tag", source, dest])
        .status()
        .context("failed to spawn `docker tag`")?
        .success();
    if !ok {
        bail!("failed to tag {} as {}", source, dest);
    }

    logger::info(&format!("Pushing {}", dest));
    let ok = Command::new("docker")
        .args(["push", dest])
        .status()
        .context("failed to spawn `docker push`")?
        .success();
    if !ok {
        bail!("failed to push {}", dest);
    }
    Ok(())
}

/// `docker scout cves <image>` (falls back with a helpful error).
pub fn scan(image: &str) -> Result<()> {
    let status = Command::new("docker")
        .args(["scout", "cves", image])
        .status()
        .context("failed to spawn `docker scout` (is Docker Scout installed?)")?;
    if !status.success() {
        bail!(
            "docker scout scan failed for {} (install/enable Docker Scout: https://docs.docker.com/scout/)",
            image
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{glob_match, tags_for_branch};

    #[test]
    fn exact_name_beats_glob_and_catch_all() {
        let spec = "main=latest,develop=dev,feature/*=preview,*=snapshot";
        assert_eq!(tags_for_branch("main", spec), vec!["latest".to_string()]);
        assert_eq!(tags_for_branch("develop", spec), vec!["dev".to_string()]);
        assert_eq!(
            tags_for_branch("feature/login", spec),
            vec!["preview".to_string()]
        );
        // A git-flow-free branch falls through to the catch-all.
        assert_eq!(tags_for_branch("spike", spec), vec!["snapshot".to_string()]);
    }

    #[test]
    fn longer_glob_outranks_shorter_glob() {
        let spec = "release/*=rc,release/1.*=canary,*=snapshot";
        assert_eq!(
            tags_for_branch("release/1.2.0", spec),
            vec!["canary".to_string()]
        );
        assert_eq!(
            tags_for_branch("release/2.0.0", spec),
            vec!["rc".to_string()]
        );
    }

    #[test]
    fn catch_all_only_applies_when_nothing_else_matches() {
        // `*` scores zero, so any literal match clears it.
        let spec = "*=snapshot,main=latest";
        assert_eq!(tags_for_branch("main", spec), vec!["latest".to_string()]);
        // Several equally specific entries all apply.
        let spec = "main=latest,MAIN=latest2";
        assert!(tags_for_branch("main", spec).contains(&"latest".to_string()));
    }

    #[test]
    fn both_spellings_of_a_slashed_branch_match() {
        // Patterns are matched against the raw ref and its docker-safe form,
        // so `feature/login=...` and `feature-login=...` are equivalent.
        let expected = vec!["preview".to_string()];
        assert_eq!(
            tags_for_branch("feature/login", "feature/login=preview"),
            expected
        );
        assert_eq!(
            tags_for_branch("feature/login", "feature-login=preview"),
            expected
        );
        // And the dashed pattern still matches a branch reported sanitized.
        assert_eq!(tags_for_branch("feature/x", "feature-x=preview"), expected);
    }

    #[test]
    fn unmatched_branch_has_no_tags() {
        assert!(tags_for_branch("topic", "main=latest").is_empty());
        // Malformed entries (no `=`, empty tag) are ignored.
        assert!(tags_for_branch("topic", "main,main=").is_empty());
    }

    /// `ibx tar` used to ask for the docker exporter even for a manifest list,
    /// which buildx rejects before the build even starts.
    #[test]
    fn a_multi_platform_tar_exports_as_oci() {
        let tar = std::path::Path::new("app.tar");
        assert_eq!(
            super::tar_output(None, tar),
            "type=docker,dest=app.tar".to_string()
        );
        assert_eq!(
            super::tar_output(Some("linux/amd64"), tar),
            "type=docker,dest=app.tar".to_string()
        );
        // A trailing separator is not a second platform.
        assert_eq!(
            super::tar_output(Some("linux/amd64,"), tar),
            "type=docker,dest=app.tar".to_string()
        );
        assert_eq!(
            super::tar_output(Some("linux/amd64,linux/arm64"), tar),
            "type=oci,dest=app.tar".to_string()
        );
    }

    /// The dry-run rendering is meant to be pasted back into a shell, so values
    /// the shell would interpret have to survive the round trip.
    #[test]
    fn rendered_commands_reproduce_their_arguments() {
        use std::process::Command;

        let mut cmd = Command::new("docker");
        cmd.args(["buildx", "build", "-t", "svc:latest", "--platform"]);
        cmd.arg("linux/amd64,linux/arm64")
            .arg("--build-arg")
            .arg("GREETING=hello world")
            .arg("--label")
            .arg("ci.job=nightly")
            .arg("--secret")
            .arg("id=token,src=secrets/*.env")
            .arg("--build-arg")
            .arg("MSG=it's here");
        assert_eq!(
            super::render_cmd(&cmd),
            "docker buildx build -t svc:latest --platform linux/amd64,linux/arm64 \
             --build-arg 'GREETING=hello world' --label ci.job=nightly \
             --secret 'id=token,src=secrets/*.env' --build-arg 'MSG=it'\\''s here'"
        );
    }

    /// What follows `ibx run --` configures the container, so it has to reach
    /// `docker run` before the image name: after it those same arguments are
    /// the command to execute, which is how `-- --env FOO=bar` ended up as
    /// `exec: "--env": executable file not found`.
    #[test]
    fn run_options_precede_the_image() {
        let args = [
            "-p".to_string(),
            "8080:80".to_string(),
            "--env".to_string(),
            "FOO=a b".to_string(),
        ];
        assert_eq!(
            super::render_cmd(&super::run_cmd("svc:1", &args)),
            "docker run --rm -p 8080:80 --env 'FOO=a b' svc:1"
        );
        assert_eq!(
            super::render_cmd(&super::run_cmd("svc:1", &[])),
            "docker run --rm svc:1"
        );
    }

    #[test]
    fn separators_only_tags_resolve_to_none() {
        // `--tag ,` and `--tag ' '` are accepted by clap and filtered out as
        // empty segments, which used to index-panic when the build was built.
        let opts = super::BuildOpts {
            tag: vec![",".to_string(), " ".to_string()],
            ..Default::default()
        };
        assert!(super::resolve_tags(&opts).0.is_empty());
    }

    /// What `ibx doctor` reports has to be what the build runs with, and a
    /// resolved value has to name the flag that produced it.
    #[test]
    fn cli_options_are_what_a_build_resolves_to() {
        let opts = super::BuildOpts {
            name: Some("my-svc".to_string()),
            tag: vec!["v2,v3".to_string()],
            latest: true,
            registry: vec!["ghcr.io, docker.io".to_string()],
            org: Some("me".to_string()),
            platform: Some("linux/amd64".to_string()),
            ..Default::default()
        };
        let resolved = super::resolve(&opts, super::BuildMode::Push);

        assert_eq!(resolved.name.value.as_deref(), Some("my-svc"));
        assert_eq!(resolved.name.source, "--name");
        assert_eq!(
            resolved.registries.value,
            vec!["ghcr.io".to_string(), "docker.io".to_string()]
        );
        assert_eq!(resolved.registries.source, "--registry");
        assert_eq!(resolved.tags.source, "--tag + --latest");
        assert_eq!(resolved.platform.source, "--platform");
        // Every registry x every tag, in `-t` order.
        assert_eq!(
            resolved.refs,
            vec![
                "ghcr.io/me/my-svc:v2",
                "ghcr.io/me/my-svc:v3",
                "ghcr.io/me/my-svc:latest",
                "docker.io/me/my-svc:v2",
                "docker.io/me/my-svc:v3",
                "docker.io/me/my-svc:latest",
            ]
        );
    }

    #[test]
    fn image_name_sanitizing() {
        assert_eq!(
            super::sanitize_image_name("My_Service").as_deref(),
            Some("my-service")
        );
        assert_eq!(super::sanitize_image_name("ibx").as_deref(), Some("ibx"));
        assert_eq!(
            super::sanitize_image_name("a  b//c").as_deref(),
            Some("a-b-c")
        );
        assert_eq!(super::sanitize_image_name("  ").as_deref(), None);
        assert_eq!(super::sanitize_image_name("...").as_deref(), None);
    }

    #[test]
    fn glob_semantics() {
        assert!(glob_match("feature/*", "feature/login"));
        assert!(glob_match("*", "anything/at/all"));
        assert!(glob_match("release/1.*", "release/1.2.0"));
        assert!(!glob_match("release/1.*", "release/2.0.0"));
        // Without a trailing `*` the pattern must match the whole name.
        assert!(!glob_match("feature/", "feature/login"));
        assert!(!glob_match("main", "main2"));
        assert!(glob_match("main", "main"));
        // `**` behaves like `*`.
        assert!(glob_match("hotfix/**", "hotfix/a/b"));
    }
}
