//! Implementations of every `ibx` subcommand.
//!
//! `build`/`push`/`tar` run a pre-flight [`doctor`] check first, exactly like
//! the original shell helper.

use crate::cli::{
    BakeArgs, BuildArgs, BuilderArgs, Cli, CompletionsArgs, ConfigCmd, ConfigSubcommand,
    DaemonArgs, InitArgs, PromoteArgs, PruneArgs, RunArgs, ScanArgs, TarArgs, TestArgs,
};
use crate::config;
use crate::docker;
use crate::logger;
use anyhow::{anyhow, bail, Context, Result};
use clap::Arg;
use clap::Command as ClapCommand;
use clap::CommandFactory;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;

/// Display a config path, but show `./<name>` when it is the current working
/// directory's config file. This keeps the common "I ran ibx in my project dir"
/// case free of a long absolute path while still showing the real location for
/// the exe-dir or `$HOME/<name>` fallbacks.
fn display_config_path(path: &Path) -> String {
    let name = config::config_file_name();
    if let Ok(cwd) = std::env::current_dir() {
        if path == cwd.join(&name) {
            // Config lives in the current directory: show just the file name
            // without the redundant `./` prefix.
            return name;
        }
    }
    path.display().to_string()
}

/// Convert shared [`BuildArgs`] into the docker wrapper's [`docker::BuildOpts`].
fn to_opts(a: &BuildArgs) -> docker::BuildOpts {
    docker::BuildOpts {
        name: a.name.clone(),
        tag: a.tag.clone(),
        latest: a.latest,
        tag_sha: a.tag_sha,
        tag_branch: a.tag_branch,
        git: a.git,
        registry: a.registry.clone(),
        org: a.org.clone(),
        file: a.file.clone(),
        context: a.context.clone(),
        target: a.target.clone(),
        build_arg: a.build_arg.clone(),
        label: a.label.clone(),
        annotation: a.annotation.clone(),
        secret: a.secret.clone(),
        ssh: a.ssh.clone(),
        add_host: a.add_host.clone(),
        network: a.network.clone(),
        platform: a.platform.clone(),
        cache: a.cache,
        cache_registry: a.cache_registry.clone(),
        cache_gha: a.cache_gha,
        no_cache: a.no_cache,
        pull: a.pull,
        sbom: a.sbom,
        provenance: a.provenance,
        progress: a.progress.clone(),
        quiet: a.quiet,
        dry_run: a.dry_run,
    }
}

/// Verify the Docker / buildx environment and report the parameters the next
/// build will actually run with. Returns `Err` when any check fails.
///
/// `args` and `mode` are the pending build's options when this runs as the
/// pre-flight of `build`/`push`/`tar`/`run`/`test`, so a `--flag` shows up as
/// what it changes; plain `ibx doctor` passes `None` and reports the config
/// file plus the defaults a build would fall back to.
pub fn doctor(args: Option<&BuildArgs>, mode: docker::BuildMode) -> Result<()> {
    logger::info("Checking Docker environment...");

    let mut ok = true;

    if docker::docker_daemon_ok() {
        logger::success("Docker daemon is running");
    } else {
        logger::error("Docker daemon is not accessible");
        ok = false;
    }

    if docker::buildx_available() {
        logger::success("Docker Buildx is available");
    } else {
        logger::error("Docker Buildx is not available");
        ok = false;
    }

    let cfg = config::load_config();
    match &cfg.path {
        Some(path) => logger::success(&format!("Config file found: {}", display_config_path(path))),
        None => {
            logger::warn("Config file not found");
            logger::warning("Run 'ibx init' to create one");
        }
    }

    // Resolved by the very function that assembles `docker buildx build`, so
    // the table below is the build, not a re-reading of the config file.
    let opts = args.map(to_opts).unwrap_or_default();
    let resolved = docker::resolve(&opts, mode);
    print_effective_params(&resolved, cfg);

    if resolved.name.value.is_none() {
        logger::error("Missing configuration:");
        logger::error("  - IBX_IMAGE_NAME");
        ok = false;
    }

    println!();

    if ok {
        logger::success("All checks passed!");
        print_refs(&resolved);
        Ok(())
    } else {
        logger::error("Some checks failed. Please review the issues above.");
        Err(anyhow!("environment checks failed"))
    }
}

/// One line of the parameter table: the config key, what the config file sets,
/// what the build will really use, and which layer decided.
struct ParamRow<'a> {
    key: &'a str,
    /// Value written in the config file; `None` when the file leaves it out.
    file: Option<&'a str>,
    /// Value handed to `docker buildx`; `None` when nothing supplies one.
    value: Option<&'a str>,
    /// The layer `value` came from.
    source: &'a str,
}

/// View a resolved list as one cell, `None` when the list is empty so the table
/// shows a placeholder instead of a blank.
fn present(list: &str) -> Option<&str> {
    (!list.is_empty()).then_some(list)
}

/// Shown in a column when neither the config file nor a flag supplies a value.
const UNSET: &str = "\u{2014}";

/// Longest value shown in a column, so one stray long value cannot wrap the
/// table and destroy the comparison.
const MAX_CELL: usize = 40;

/// Render `rows` as aligned `config` and `effective` columns.
///
/// A row whose effective value is not the file's own value is prefixed with `*`
/// and its value emphasized. The marker carries the meaning on its own, so the
/// difference is still visible when the output is piped and colors are off.
fn render_param_table(rows: &[ParamRow]) -> String {
    let clipped = |v: &str| match v.char_indices().nth(MAX_CELL) {
        Some((idx, _)) => format!("{}\u{2026}", &v[..idx]),
        None => v.to_string(),
    };
    let cell = |v: Option<&str>| v.map_or_else(|| UNSET.to_string(), clipped);
    let width = |cells: &[String], heading: &str| {
        cells
            .iter()
            .map(|c| c.chars().count())
            .chain([heading.chars().count()])
            .max()
            .unwrap_or(0)
    };

    let keys: Vec<String> = rows.iter().map(|r| r.key.to_string()).collect();
    let files: Vec<String> = rows.iter().map(|r| cell(r.file)).collect();
    let values: Vec<String> = rows.iter().map(|r| cell(r.value)).collect();
    let (kw, fw, vw) = (
        width(&keys, "parameter"),
        width(&files, "config"),
        width(&values, "effective"),
    );

    let mut out = logger::dim(&format!(
        "  {:<kw$}  {:<fw$}  {:<vw$}  source",
        "parameter",
        "config",
        "effective",
        kw = kw,
        fw = fw,
        vw = vw
    ));
    out.push('\n');

    for (i, row) in rows.iter().enumerate() {
        let overridden = row.file != row.value;
        let mut line = String::from(if overridden { "* " } else { "  " });
        line.push_str(&format!(
            "{:<kw$}  {:<fw$}  ",
            keys[i],
            files[i],
            kw = kw,
            fw = fw
        ));
        let value = format!("{:<vw$}", values[i], vw = vw);
        line.push_str(&if overridden {
            logger::emphasize(&value)
        } else {
            value
        });
        line.push_str("  ");
        line.push_str(&logger::dim(row.source));
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// Print the parameter table: for every key the config file can feed into a
/// build, the value written in the file next to the value the build will use
/// once CLI flags, the branch mapping, and the ibx defaults have had their say.
fn print_effective_params(resolved: &docker::ResolvedBuild, cfg: &config::Config) {
    let joined_registries = resolved.registries.value.join(",");
    let joined_tags = resolved.tags.value.join(",");

    let rows = [
        ParamRow {
            key: "IBX_IMAGE_NAME",
            file: cfg.get("IBX_IMAGE_NAME").map(String::as_str),
            value: resolved.name.value.as_deref(),
            source: &resolved.name.source,
        },
        ParamRow {
            key: "IBX_REGISTRY",
            file: cfg.get("IBX_REGISTRY").map(String::as_str),
            value: present(&joined_registries),
            source: &resolved.registries.source,
        },
        ParamRow {
            key: "IBX_ORG",
            file: cfg.get("IBX_ORG").map(String::as_str),
            value: resolved.org.value.as_deref(),
            source: &resolved.org.source,
        },
        ParamRow {
            key: "IBX_IMAGE_TAG",
            file: cfg.get("IBX_IMAGE_TAG").map(String::as_str),
            value: present(&joined_tags),
            source: &resolved.tags.source,
        },
        ParamRow {
            key: "IBX_IMAGE_PLATFORM",
            file: cfg.get("IBX_IMAGE_PLATFORM").map(String::as_str),
            value: resolved.platform.value.as_deref(),
            source: &resolved.platform.source,
        },
    ];

    logger::info("Effective parameters:");
    print!("{}", render_param_table(&rows));

    // Keys the build never reads — `IBX_COMPOSE_*`, a stale key, a typo — stay
    // on screen so the file's contents are fully accounted for. The branch
    // mapping is not one of them: it is the origin of the tag row above.
    let mut unused: Vec<&str> = cfg
        .vars
        .keys()
        .map(String::as_str)
        .filter(|k| !rows.iter().any(|r| r.key == *k) && *k != docker::BRANCH_TAG_KEY)
        .collect();
    unused.sort_unstable();
    if !unused.is_empty() {
        logger::tip(&format!("Not used by the build: {}", unused.join(", ")));
    }
}

/// Print the image references the build produces, capped because registries ×
/// tags grows multiplicatively.
fn print_refs(resolved: &docker::ResolvedBuild) {
    const MAX_LISTED: usize = 8;
    let total = resolved.refs.len();
    if total == 0 {
        return;
    }
    logger::info(&format!(
        "Target image{}:",
        if total == 1 { "" } else { "s" }
    ));
    for reference in resolved.refs.iter().take(MAX_LISTED) {
        println!("  {}", reference);
    }
    if total > MAX_LISTED {
        println!("  \u{2026} and {} more", total - MAX_LISTED);
    }
}

pub fn build(args: &BuildArgs) -> Result<()> {
    docker::buildx_build(&to_opts(args), docker::BuildMode::Load, Path::new(""))?;
    Ok(())
}

pub fn push(args: &BuildArgs) -> Result<()> {
    docker::buildx_build(&to_opts(args), docker::BuildMode::Push, Path::new(""))?;
    Ok(())
}

pub fn tar(args: &TarArgs) -> Result<()> {
    docker::buildx_build(&to_opts(&args.build), docker::BuildMode::Tar, &args.path)?;
    Ok(())
}

/// Preview all build outputs (build/load, push, tar) and the prune command
/// without building or pruning anything.
pub fn test(args: &TestArgs) -> Result<()> {
    docker::preview_build(&to_opts(&args.build), Path::new("app.tar"))?;
    docker::preview_prune(
        args.max_used_space.as_deref(),
        args.min_free_space.as_deref(),
        args.reserved_space.as_deref(),
    )
}

/// Build the image locally, then `docker run` it (trailing args after `--`).
pub fn run(args: &RunArgs) -> Result<()> {
    let opts = to_opts(&args.build);
    let image = docker::buildx_build(&opts, docker::BuildMode::Load, Path::new(""))?;
    if opts.dry_run {
        return docker::preview_run(&image, &args.args);
    }
    docker::docker_run(&image, &args.args)
}

pub fn prune(args: &PruneArgs) -> Result<()> {
    if args.dry_run {
        docker::buildx_prune(
            args.all,
            args.force,
            args.max_used_space.as_deref(),
            args.min_free_space.as_deref(),
            args.reserved_space.as_deref(),
            true,
        )?;
        return Ok(());
    }
    logger::info("Pruning buildx build cache...");
    docker::buildx_prune(
        args.all,
        args.force,
        args.max_used_space.as_deref(),
        args.min_free_space.as_deref(),
        args.reserved_space.as_deref(),
        false,
    )?;
    logger::success("Build cache pruned");
    Ok(())
}

pub fn inspect() -> Result<()> {
    docker::buildx_inspect(docker::IBX_BUILDER_NAME)
}

pub fn ls() -> Result<()> {
    docker::buildx_ls()
}

pub fn bake(args: &BakeArgs) -> Result<()> {
    docker::buildx_bake(&args.args)
}

pub fn promote(args: &PromoteArgs) -> Result<()> {
    docker::promote(&args.source, &args.dest)?;
    logger::success(&format!("Promoted {} -> {}", args.source, args.dest));
    Ok(())
}

pub fn scan(args: &ScanArgs) -> Result<()> {
    logger::info(&format!("Scanning {} for vulnerabilities...", args.image));
    docker::scan(&args.image)
}

pub fn pull() -> Result<()> {
    logger::info("Pulling all local images...");
    let images = docker::list_images()?;
    if images.is_empty() {
        logger::warn("No images to pull");
        return Ok(());
    }
    for img in &images {
        logger::info(&format!("Pulling: {}", img));
        if !docker::pull_image(img)? {
            logger::warn(&format!("Failed to pull: {}", img));
        }
    }
    logger::success("Pull completed");
    Ok(())
}

pub fn clean() -> Result<()> {
    logger::info("Cleaning dangling images...");
    let ids = docker::dangling_ids()?;
    if ids.is_empty() {
        logger::warning("No dangling images found");
        return Ok(());
    }
    let status = std::process::Command::new("docker")
        .arg("rmi")
        .args(&ids)
        .status()
        .context("failed to spawn `docker rmi`")?;
    if !status.success() {
        bail!("docker rmi failed");
    }
    logger::success("Removed dangling images");
    Ok(())
}

pub fn builder(args: &BuilderArgs) -> Result<()> {
    if docker::builder_exists(&args.name) {
        if args.no_use {
            logger::info(&format!("Builder '{}' already exists", args.name));
        } else {
            docker::use_builder(&args.name)?;
            logger::info(&format!("Switched to builder '{}'", args.name));
        }
        logger::tip("GC / network / platform config only takes effect when a builder is created; use `ibx rebuild` to remove and recreate it with new settings");
        return Ok(());
    }
    create_builder_with_config(args)
}

/// Remove the existing builder (if any), then recreate it with the same
/// GC / cache-limit config. Useful for applying new cache caps, which only
/// take effect at creation time. Alias: `ibx rb`.
pub fn rebuild(args: &BuilderArgs) -> Result<()> {
    if docker::builder_exists(&args.name) {
        logger::info(&format!("Removing existing builder '{}'...", args.name));
        docker::remove_builder(&args.name)?;
    } else {
        logger::info(&format!(
            "No existing builder '{}'; creating fresh",
            args.name
        ));
    }
    create_builder_with_config(args)
}

/// Generate the buildkitd.toml (unless --config is supplied) and create the
/// builder with GC / cache-limit config. Shared by `builder` and `rebuild`.
fn create_builder_with_config(args: &BuilderArgs) -> Result<()> {
    // The cap is baked into the generated buildkitd.toml, so say so on every
    // creation path — `--cache-max` advertises the warning, not just `rebuild`.
    if let Some(bytes) = docker::parse_size_bytes(&args.cache_max) {
        if bytes > docker::CACHE_MAX_LIMIT_BYTES {
            logger::warn(&format!(
                "cache-max {} exceeds the recommended 10GB ceiling; the new builder will be created with this cap",
                args.cache_max
            ));
        }
    }

    let config_path = match &args.config {
        Some(p) => p.clone(),
        None => {
            let toml = docker::generate_buildkitd_toml(
                &args.cache_max,
                &args.cache_reserved_local,
                args.cache_keep_duration,
            );
            let tmp = std::env::temp_dir().join("ibx-buildkitd.toml");
            std::fs::write(&tmp, toml)
                .with_context(|| format!("failed to write {}", tmp.display()))?;
            logger::info(&format!("Generated buildkitd config: {}", tmp.display()));
            tmp
        }
    };

    // Advertise the configured platform list on the builder node; `ibx build`
    // still builds the host's native platform, but the builder reports (and can
    // serve) every platform the project targets.
    let platforms = args
        .platform
        .clone()
        .or_else(|| config::load_config().get_owned("IBX_IMAGE_PLATFORM"));
    let network = Some(args.network.clone()).filter(|n| !n.trim().is_empty());

    docker::create_builder(&docker::CreateBuilderOpts {
        name: args.name.clone(),
        driver: args.driver.clone(),
        // buildx names the first node `<name>0`; pass it explicitly so the
        // generated command and the node name stay predictable.
        node: Some(
            args.node
                .clone()
                .unwrap_or_else(|| format!("{}0", args.name)),
        ),
        network,
        platforms,
        config_path: Some(config_path),
        use_builder: !args.no_use,
        bootstrap: !args.no_bootstrap,
    })?;
    logger::success(&format!(
        "Builder '{}' created (driver={}, cache cap={})",
        args.name, args.driver, args.cache_max
    ));
    Ok(())
}

/// The `.ibx` file written by `ibx init`. `name` is the image/repository name
/// and `stamp` the generation timestamp, both already formatted.
///
/// Only the keys ibx needs to do anything are emitted active. Everything else
/// ships as a commented example: an active placeholder (a registry host, an
/// org, a compose port map) would silently change what builds, pushes or
/// `docker compose` do, so those stay the user's decision.
pub(crate) fn init_template(name: &str, stamp: &str) -> String {
    format!(
        concat!(
            "# Docker buildx configuration\n",
            "# Generated by ibx init at {}\n",
            "# Image reference = [IBX_REGISTRY/][IBX_ORG/]IBX_IMAGE_NAME:IBX_IMAGE_TAG\n",
            "\n",
            "# --- image ---------------------------------------------------------------\n",
            "# Image / repository name (required).\n",
            "IBX_IMAGE_NAME={}\n",
            "\n",
            "# --- registry ------------------------------------------------------------\n",
            "# Registry host, e.g. docker.io or ghcr.io. CLI --registry overrides this;\n",
            "# comma-separated values push to several registries at once. Leave it commented\n",
            "# out to build/pull from the local Docker daemon only.\n",
            "# IBX_REGISTRY=docker.io\n",
            "# Organization / namespace under the registry, e.g. myuser or myteam.\n",
            "# CLI --org overrides this; only meaningful when a registry is set.\n",
            "# IBX_ORG=myuser\n",
            "\n",
            "# --- tags ----------------------------------------------------------------\n",
            "# Default tag(s). CLI --tag overrides this; comma-separated values build several\n",
            "# tags at once (e.g. 1,2,3). Left unset, ibx tags with today's date (YYYYMMDD).\n",
            "IBX_IMAGE_TAG=latest\n",
            "# Tags by git branch, git-flow style: comma-separated <pattern>=<tag> entries\n",
            "# matched against the current branch, where `*` matches any run of characters.\n",
            "# The most specific match wins and replaces IBX_IMAGE_TAG above; --tag still wins.\n",
            "# IBX_IMAGE_TAG_BRANCH=main=latest,develop=dev,release/*=rc,feature/*=preview,*=snapshot\n",
            "\n",
            "# --- platforms -----------------------------------------------------------\n",
            "# Target platform(s) for `ibx push` / `ibx tar`, comma-separated. Ignored by\n",
            "# `ibx build`, which uses the host's native architecture unless --platform is set.\n",
            "IBX_IMAGE_PLATFORM=linux/amd64,linux/arm64\n",
            "\n",
            "# --- compose (only read by `ibx compose init`) ----------------------------\n",
            "# Ports, volumes and env files are comma-separated; CPU and memory become\n",
            "# deploy.resources.limits (defaults: 1.0 CPU, 512m memory).\n",
            "# IBX_COMPOSE_PORTS=8080:80,9090:90\n",
            "# IBX_COMPOSE_VOLUMES=./data:/app/data\n",
            "# IBX_COMPOSE_ENV_FILE=.env\n",
            "# IBX_COMPOSE_CPU=1.0\n",
            "# IBX_COMPOSE_MEMORY=512m\n"
        ),
        stamp, name
    )
}

pub fn init(args: &InitArgs) -> Result<()> {
    let target_dir = args
        .dir
        .clone()
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let config_file = target_dir.join(config::config_file_name());

    if config_file.exists() {
        logger::warn(&format!("{} already exists", config_file.display()));
        print!("Overwrite existing file? [y/N] ");
        let _ = std::io::stdout().flush();
        let mut line = String::new();
        let confirmed = std::io::stdin()
            .read_line(&mut line)
            .map(|_| {
                let c = line.trim();
                c == "y" || c == "Y"
            })
            .unwrap_or(false);
        if !confirmed {
            logger::warning("Aborted");
            return Ok(());
        }
    }

    let name = match &args.name {
        // Inside a git repo the repository directory is a far better starting
        // point than the generic `app`.
        Some(raw) => raw.clone(),
        None => docker::git_repo_name().unwrap_or_else(|| "app".to_string()),
    };
    let stamp = crate::clock::local_datetime();
    let content = init_template(&name, &stamp);

    std::fs::write(&config_file, content)
        .with_context(|| format!("failed to write {}", config_file.display()))?;
    logger::success(&format!(
        "Configuration written to {}",
        config_file.display()
    ));
    logger::warning(&format!(
        "Edit {} to customize settings",
        config_file.display()
    ));
    logger::tip("Run 'ibx doctor' to verify configuration");
    Ok(())
}

#[cfg(unix)]
fn is_root() -> bool {
    unsafe { libc::geteuid() == 0 }
}

#[cfg(not(unix))]
fn is_root() -> bool {
    false
}

/// Host-configuration dispatcher. `config user` is Linux-only; `config daemon`
/// works on every common platform and auto-detects the config location.
pub fn config(cmd: &ConfigCmd) -> Result<()> {
    match &cmd.command {
        Some(ConfigSubcommand::User) => config_user(),
        // The daemon flags may also be written before the subcommand
        // (`ibx config --registry-mirror m daemon`), so inherit those.
        Some(ConfigSubcommand::Daemon(args)) => config_daemon(&args.merged_with(&cmd.daemon)),
        Some(ConfigSubcommand::All) | None => config_all(&cmd.daemon),
    }
}

/// Apply both the user-group (Linux only) and daemon configuration.
pub fn config_all(args: &DaemonArgs) -> Result<()> {
    if std::env::consts::OS == "linux" {
        config_user()?;
    } else {
        logger::info("`ibx config user` is Linux-only; skipping on this platform");
    }
    config_daemon(args)?;
    Ok(())
}

/// The account `ibx config user` adds to the `docker` group.
///
/// The command needs root, so it is normally run through `sudo`, where
/// `$SUDO_USER` is the human who actually lacks the group and `$USER` may well be
/// `root` (`su -`, `sudo -i`) — adding root would change nothing for them.
fn docker_group_user(sudo_user: Option<&str>, user: Option<&str>) -> String {
    [sudo_user, user]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|name| !name.is_empty())
        .unwrap_or("root")
        .to_string()
}

/// Add the current user to the `docker` group so Docker can run without sudo.
/// Linux only; requires root.
pub fn config_user() -> Result<()> {
    if std::env::consts::OS != "linux" {
        bail!("`ibx config user` is only supported on Linux");
    }
    if !is_root() {
        bail!("root privileges required (run `ibx config user` with sudo)");
    }

    let user = docker_group_user(
        std::env::var("SUDO_USER").ok().as_deref(),
        std::env::var("USER").ok().as_deref(),
    );

    let group_exists = std::process::Command::new("getent")
        .args(["group", "docker"])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    if !group_exists {
        let st = std::process::Command::new("groupadd")
            .arg("docker")
            .status()
            .context("failed to spawn `groupadd docker`")?;
        if !st.success() {
            bail!("failed to create docker group");
        }
        logger::success("Docker group created");
    }

    let in_group = std::process::Command::new("id")
        .args(["-nG", &user])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains("docker"))
        .unwrap_or(false);

    if in_group {
        logger::warning(&format!("User {} is already in the docker group", user));
    } else {
        let st = std::process::Command::new("usermod")
            .args(["-aG", "docker", &user])
            .status()
            .context("failed to spawn `usermod -aG docker`")?;
        if !st.success() {
            bail!("failed to add user to the docker group");
        }
        logger::success(&format!("User {} added to the docker group!", user));
        logger::warning("Please log out and back in for changes to take effect");
    }

    Ok(())
}

/// Where the Docker daemon configuration lives on this platform.
enum DaemonTarget {
    /// A plain `/etc/docker/daemon.json` (native Linux Docker); needs root.
    DirectFile(PathBuf),
    /// Docker Desktop `settings.json`; the daemon config is the
    /// `dockerDaemonConfig` JSON *string* stored inside it.
    DesktopSettings(PathBuf),
}

/// Resolve the daemon configuration target for the current OS, or error on
/// unsupported platforms. `config user` stays Linux-only; `config daemon`
/// covers every platform ibx ships for (Linux, macOS and Windows).
fn daemon_target() -> Result<DaemonTarget> {
    let home = config::home_dir().context("could not determine the user home directory")?;
    match std::env::consts::OS {
        "linux" => Ok(DaemonTarget::DirectFile(PathBuf::from(
            "/etc/docker/daemon.json",
        ))),
        "macos" => Ok(DaemonTarget::DesktopSettings(
            home.join("Library/Containers/com.docker.docker/Data/settings.json"),
        )),
        "windows" => {
            let appdata = std::env::var("APPDATA")
                .map(PathBuf::from)
                .context("APPDATA is not set; cannot locate Docker Desktop settings")?;
            Ok(DaemonTarget::DesktopSettings(
                appdata.join("Docker/settings.json"),
            ))
        }
        other => bail!("`ibx config daemon` is not supported on {other}"),
    }
}

/// Parse a file as JSON, returning an empty object for empty content.
fn read_json_value(path: &Path) -> Result<serde_json::Value> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read {}", path.display()))?;
    if text.trim().is_empty() {
        return Ok(serde_json::json!({}));
    }
    serde_json::from_str(&text).with_context(|| format!("{} is not valid JSON", path.display()))
}

/// Edit common parameters in the Docker daemon configuration. Works on Linux,
/// macOS, and Windows; the config location is auto-detected per platform:
/// native Linux Docker uses `/etc/docker/daemon.json` (root required), while
/// macOS / Windows Docker Desktop stores it inside `settings.json` under the
/// `dockerDaemonConfig` key. Only the requested keys are set; everything else in the existing config
/// is preserved.
pub fn config_daemon(args: &DaemonArgs) -> Result<()> {
    // Nothing requested: don't touch the config.
    if args.registry_mirror.is_empty()
        && args.insecure_registry.is_empty()
        && args.data_root.is_none()
        && args.log_driver.is_none()
        && args.log_max_size.is_none()
        && args.log_max_file.is_none()
        && args.dns.is_empty()
        && args.storage_driver.is_none()
        && args.cgroup_driver.is_none()
    {
        logger::info("No daemon configuration parameters specified; nothing to change");
        return Ok(());
    }

    let target = daemon_target()?;
    if let DaemonTarget::DirectFile(_) = &target {
        if !is_root() {
            bail!("root privileges required (run `ibx config daemon` with sudo)");
        }
    }

    // Load the current daemon config object. For Docker Desktop we also keep the
    // surrounding `settings.json` and whether `dockerDaemonConfig` was stored as
    // a string (most versions) or an object, so we can write back in the same
    // format and avoid breaking the file.
    let mut cfg: serde_json::Value;
    let mut desktop: Option<(serde_json::Value, bool)> = None;
    match &target {
        DaemonTarget::DirectFile(path) => {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)
                    .with_context(|| format!("failed to create {}", parent.display()))?;
            }
            cfg = if path.exists() {
                read_json_value(path)?
            } else {
                serde_json::json!({})
            };
        }
        DaemonTarget::DesktopSettings(path) => {
            if !path.exists() {
                bail!(
                    "Docker Desktop settings not found at {}; start Docker Desktop once so it creates its settings file",
                    path.display()
                );
            }
            let settings = read_json_value(path)?;
            let was_string = matches!(
                settings.get("dockerDaemonConfig"),
                Some(serde_json::Value::String(_))
            );
            cfg = match settings.get("dockerDaemonConfig") {
                Some(serde_json::Value::String(s)) if !s.trim().is_empty() => {
                    serde_json::from_str(s).with_context(|| {
                        format!("{}: dockerDaemonConfig is not valid JSON", path.display())
                    })?
                }
                Some(serde_json::Value::Object(_)) => settings["dockerDaemonConfig"].clone(),
                _ => serde_json::json!({}),
            };
            desktop = Some((settings, was_string));
        }
    };
    if !cfg.is_object() {
        bail!("the existing daemon configuration is not a JSON object");
    }

    // Apply the requested parameters.
    if !args.registry_mirror.is_empty() {
        cfg["registry-mirrors"] = serde_json::json!(args.registry_mirror);
    }
    if !args.insecure_registry.is_empty() {
        cfg["insecure-registries"] = serde_json::json!(args.insecure_registry);
    }
    if let Some(v) = &args.data_root {
        cfg["data-root"] = serde_json::json!(v);
    }
    if let Some(v) = &args.log_driver {
        cfg["log-driver"] = serde_json::json!(v);
    }
    if args.log_max_size.is_some() || args.log_max_file.is_some() {
        let mut opts = serde_json::Map::new();
        if let Some(v) = &args.log_max_size {
            opts.insert("max-size".to_string(), serde_json::json!(v));
        }
        if let Some(v) = &args.log_max_file {
            opts.insert("max-file".to_string(), serde_json::json!(v));
        }
        cfg["log-opts"] = serde_json::Value::Object(opts);
    }
    if !args.dns.is_empty() {
        cfg["dns"] = serde_json::json!(args.dns);
    }
    if let Some(v) = &args.storage_driver {
        cfg["storage-driver"] = serde_json::json!(v);
    }
    if let Some(v) = &args.cgroup_driver {
        cfg["exec-opts"] = serde_json::json!([format!("native.cgroupdriver={}", v)]);
    }

    let pretty =
        serde_json::to_string_pretty(&cfg).context("failed to serialize daemon configuration")?;

    // Write back to the platform-correct location.
    match &target {
        DaemonTarget::DirectFile(path) => {
            std::fs::write(path, &pretty)
                .with_context(|| format!("failed to write {}", path.display()))?;
            logger::success(&format!("Updated {}", path.display()));
            logger::tip("Restart Docker to apply: `sudo systemctl restart docker` (or `sudo service docker restart`)");
        }
        DaemonTarget::DesktopSettings(path) => {
            let (mut settings, was_string) = desktop
                .take()
                .expect("desktop settings captured during load");
            if !settings.is_object() {
                bail!("{} is not a JSON object", path.display());
            }
            // Preserve the original storage format.
            settings["dockerDaemonConfig"] = if was_string {
                serde_json::json!(pretty)
            } else {
                cfg.clone()
            };
            let out = serde_json::to_string_pretty(&settings)
                .context("failed to serialize Docker Desktop settings")?;
            std::fs::write(path, out)
                .with_context(|| format!("failed to write {}", path.display()))?;
            logger::success(&format!(
                "Updated Docker Desktop config at {}",
                path.display()
            ));
            logger::tip("Restart Docker Desktop to apply the new daemon configuration");
        }
    }

    Ok(())
}

pub fn completions(args: &CompletionsArgs) -> Result<()> {
    // Build the Command used for completion generation. `clap_complete` does
    // not honour `hide(true)` for the enumerated subcommand list, so we
    // physically remove the `completions` subcommand here: it should not be
    // offered as an auto-complete target. It stays visible in `ibx --help` and
    // remains fully usable, because the real parsing/help path builds a fresh
    // `Cli::command()` that still contains it.
    let mut full = Cli::command();
    // Take ownership of every subcommand (leaving a default in the original
    // slot), then drop `completions`.
    let subcommands: Vec<ClapCommand> = full
        .get_subcommands_mut()
        .map(std::mem::take)
        .filter(|s| s.get_name() != "completions")
        .collect();
    // Carry the root-level (global) args forward so flag completion still works.
    let root_args: Vec<Arg> = full.get_arguments().cloned().collect();
    let mut cmd = ClapCommand::new(env!("CARGO_PKG_NAME"));
    for a in root_args {
        cmd = cmd.arg(a);
    }
    for s in subcommands {
        cmd = cmd.subcommand(s);
    }
    let name = cmd.get_name().to_string();

    // Resolve target shell: explicit arg wins, otherwise detect from $SHELL.
    let shell = match args.shell {
        Some(s) => s,
        None => detect_shell()?,
    };

    if args.print {
        clap_complete::generate(shell, &mut cmd, &name, &mut std::io::stdout());
        return Ok(());
    }

    // Determine the install destination per shell + OS.
    let home = config::home_dir().unwrap_or_else(|| PathBuf::from("."));
    let (dir, filename) = completion_install_path(shell, &home)?;
    std::fs::create_dir_all(&dir).with_context(|| format!("failed to create {}", dir.display()))?;
    let dest = dir.join(&filename);
    let mut file = std::fs::File::create(&dest)
        .with_context(|| format!("failed to write {}", dest.display()))?;
    clap_complete::generate(shell, &mut cmd, &name, &mut file);
    logger::success(&format!(
        "Completion for {:?} installed to {}",
        shell,
        dest.display()
    ));

    // Wire it into the shell rc so it is active for new shells.
    match shell {
        clap_complete::Shell::Zsh => {
            ensure_zsh_fpath(&home)?;
            // Force a rebuild of the completion cache on next shell start.
            let _ = std::fs::remove_file(home.join(".zcompdump"));
            logger::tip("Run `exec zsh` (or `source ~/.zshrc`) to activate in this session");
        }
        clap_complete::Shell::Bash => {
            if cfg!(target_os = "macos") {
                logger::tip(
                    "macOS: ensure `[[ -r \"$(brew --prefix)/etc/profile.d/bash_completion.sh\" ]] && . \"$(brew --prefix)/etc/profile.d/bash_completion.sh\"` is in ~/.bashrc",
                );
            } else {
                logger::tip("Bash auto-loads completions from the install dir via bash-completion");
            }
            logger::tip("Run `source ~/.bashrc` to activate in this session");
        }
        clap_complete::Shell::Fish => {
            logger::tip(
                "Fish auto-loads ~/.config/fish/completions; run `source ~/.config/fish/completions/ibx.fish` for this session",
            );
        }
        other => {
            logger::tip(&format!(
                "Automatic activation is not supported for {:?}; re-source its rc file",
                other
            ));
        }
    }
    Ok(())
}

/// Detect the user's current shell from `$SHELL` (falling back to the
/// basename of the value). Returns an error prompting for `--shell` if the
/// shell is unknown.
fn detect_shell() -> Result<clap_complete::Shell> {
    let shell = std::env::var("SHELL").unwrap_or_default();
    let base = std::path::Path::new(&shell)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match base.as_str() {
        "zsh" => Ok(clap_complete::Shell::Zsh),
        "bash" => Ok(clap_complete::Shell::Bash),
        "fish" => Ok(clap_complete::Shell::Fish),
        "powershell" | "pwsh" => Ok(clap_complete::Shell::PowerShell),
        "elvish" => Ok(clap_complete::Shell::Elvish),
        other => bail!(
            "could not detect the current shell from $SHELL ({:?}); pass it explicitly, e.g. `ibx completions zsh`",
            if other.is_empty() { "<empty>" } else { other }
        ),
    }
}

/// Pick a standard install location for the completion script, accounting for
/// the shell and (where relevant) the operating system.
fn completion_install_path(shell: clap_complete::Shell, home: &Path) -> Result<(PathBuf, String)> {
    let p = |sub: &str| home.join(sub);
    Ok(match shell {
        clap_complete::Shell::Zsh => (p(".zsh/completions"), "_ibx".to_string()),
        clap_complete::Shell::Bash => {
            // On macOS, Homebrew's bash-completion v2 scans its prefix dir.
            if cfg!(target_os = "macos") {
                if let Ok(prefix) = std::process::Command::new("brew")
                    .arg("--prefix")
                    .output()
                {
                    if prefix.status.success() {
                        let prefix = String::from_utf8_lossy(&prefix.stdout).trim().to_string();
                        if !prefix.is_empty() {
                            return Ok((
                                PathBuf::from(prefix)
                                    .join("share/bash-completion/completions"),
                                "ibx".to_string(),
                            ));
                        }
                    }
                }
            }
            (p(".local/share/bash-completion/completions"), "ibx".to_string())
        }
        clap_complete::Shell::Fish => (p(".config/fish/completions"), "ibx.fish".to_string()),
        other => bail!(
            "automatic install is not supported for {:?}; use `ibx completions {:?} --print` and source it manually",
            other, other
        ),
    })
}

/// Ensure `~/.zshrc` adds `~/.zsh/completions` to `fpath` so the installed
/// completion is picked up. The line is prepended at the very top so it is
/// set *before* any framework (oh-my-zsh, prezto, ...) runs `compinit`.
/// Idempotent.
fn ensure_zsh_fpath(home: &Path) -> Result<()> {
    let rc = home.join(".zshrc");
    let marker = "~/.zsh/completions";
    let block =
        "# ibx shell completion (added by `ibx completions`)\nfpath+=(~/.zsh/completions)\n";

    let content = std::fs::read_to_string(&rc).unwrap_or_default();
    if content.contains(marker) {
        return Ok(());
    }

    let new_content = format!("{}{}", block, content);
    std::fs::write(&rc, new_content)
        .with_context(|| format!("failed to update {}", rc.display()))?;
    logger::info(&format!("Prepended completion fpath to {}", rc.display()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{docker_group_user, render_param_table, ParamRow, UNSET};

    /// `ibx config user` runs as root, so the account that needs the group comes
    /// from sudo's environment rather than from `$USER`.
    #[test]
    fn the_sudoing_user_gets_the_docker_group() {
        assert_eq!(
            docker_group_user(Some("dev"), Some("root")),
            "dev".to_string()
        );
        // Run as root without sudo: the account in hand is the only candidate.
        assert_eq!(docker_group_user(None, Some("dev")), "dev".to_string());
        // Neither is usable (minimal service environments).
        assert_eq!(docker_group_user(Some("  "), Some("")), "root".to_string());
    }

    /// Strip the SGR codes so a test can reason about columns and offsets.
    fn plain(line: &str) -> String {
        let mut out = String::new();
        let mut rest = line;
        while let Some(idx) = rest.find('\x1b') {
            out.push_str(&rest[..idx]);
            rest = match rest[idx..].find('m') {
                Some(end) => &rest[idx + end + 1..],
                None => "",
            }
        }
        out.push_str(rest);
        out
    }

    /// The table is what `ibx doctor` exists to show: the value written in the
    /// config file and the value the build really uses side by side, in columns
    /// that line up, with every row that differs from the file marked.
    #[test]
    fn the_parameter_table_compares_config_with_effective() {
        let rows = [
            ParamRow {
                key: "IBX_IMAGE_TAG",
                file: Some("latest"),
                value: Some("dev"),
                source: "branch mapping",
            },
            ParamRow {
                key: "IBX_IMAGE_NAME",
                file: Some("my-svc"),
                value: Some("my-svc"),
                source: "the config file",
            },
            ParamRow {
                key: "IBX_ORG",
                file: None,
                value: None,
                source: "not set",
            },
        ];
        let lines: Vec<String> = render_param_table(&rows).lines().map(plain).collect();

        // Marked: the file says `latest`, the build uses `dev`. Not marked: the
        // file's own value is what runs.
        assert!(lines[1].starts_with("* IBX_IMAGE_TAG "), "{}", lines[1]);
        assert!(lines[2].starts_with("  IBX_IMAGE_NAME "), "{}", lines[2]);
        // The comparison reads left to right: file value, effective value, why.
        let row = &lines[1];
        let (file, value, source) = (
            row.find("latest").unwrap(),
            row.find("dev").unwrap(),
            row.find("branch mapping").unwrap(),
        );
        assert!(file < value && value < source, "{}", row);
        // A key nothing supplies is still a row, with a placeholder cell.
        assert!(lines[3].contains(UNSET), "{}", lines[3]);
        assert!(lines[3].ends_with("not set"), "{}", lines[3]);

        // One column layout for the whole table, header included.
        // Counted in characters: a cell may hold a multi-byte placeholder.
        let column = |line: &str, text: &str| -> usize {
            let idx = line.rfind(text).expect("column present");
            line[..idx].chars().count()
        };
        let starts = [
            column(&lines[0], "source"),
            column(&lines[1], "branch mapping"),
            column(&lines[2], "the config file"),
            column(&lines[3], "not set"),
        ];
        assert!(starts.iter().all(|s| *s == starts[0]), "{:?}", starts);
    }

    /// A long value (several registries, several platforms) must not push the
    /// source column past the edge of the terminal.
    #[test]
    fn long_values_are_cut_short() {
        let long = "linux/amd64,".repeat(10);
        let table = render_param_table(&[ParamRow {
            key: "IBX_IMAGE_PLATFORM",
            file: Some(&long),
            value: Some(&long),
            source: "config",
        }]);
        let row = plain(table.lines().nth(1).unwrap());
        assert!(!row.contains(&long), "{}", row);
        assert!(row.contains('\u{2026}'), "{}", row);
        assert!(row.ends_with("config"), "{}", row);
    }
}
