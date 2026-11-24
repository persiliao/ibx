//! `ibx compose` — generate a best-practice `docker-compose.yml` from the `.ibx`
//! config and run a one-click `pull` + `up --force-recreate` to refresh the
//! running service.
//!
//! Generation reads only from the `.ibx` config (never the process environment),
//! mirroring the rest of `ibx`. CLI flags override the corresponding config key
//! so ad-hoc tweaks don't require editing the config file.

use crate::cli::ComposeArgs;
use crate::config;
use crate::docker;
use crate::logger;
use anyhow::{anyhow, bail, Context, Result};
use std::io::Write;
use std::path::Path;

/// Resolve the image reference (`[registry/][org/]name:tag`) for the compose file.
///
/// Name: `--name` overrides `IBX_IMAGE_NAME` (required). Registry: `--registry`
/// overrides the first comma-separated `IBX_REGISTRY` entry (compose supports a
/// single image host). Org: `--org` overrides `IBX_ORG`, joined between the
/// registry and the name. Tag: `--tag` overrides — blank counts as unset, the way
/// the CPU and memory flags read them — otherwise prefer `latest` when it appears
/// in `IBX_IMAGE_TAG` (the common rolling-update case), else its first tag. An
/// unset `IBX_IMAGE_TAG` keeps the build's default of today's date, a blank one
/// falls back to `latest`.
fn resolve_image_ref(args: &ComposeArgs) -> Result<String> {
    let cfg = config::load_config();
    let app_name = match &args.name {
        Some(n) => n.clone(),
        None => cfg.get_owned("IBX_IMAGE_NAME").ok_or_else(|| {
            anyhow!(
                "required config 'IBX_IMAGE_NAME' is not set \
                 (add it to your .ibx config or pass --name)"
            )
        })?,
    };

    let registry = resolve_registry(args);

    let org = match &args.org {
        Some(o) => {
            let t = o.trim().to_string();
            if t.is_empty() {
                None
            } else {
                Some(t)
            }
        }
        None => cfg.get_owned("IBX_ORG").map(|s| s.trim().to_string()),
    };

    let tag = match args.tag.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => t.to_string(),
        None => {
            let tags_raw = cfg
                .get_owned("IBX_IMAGE_TAG")
                .unwrap_or_else(crate::clock::local_date_ymd);
            let tags: Vec<String> = tags_raw
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            if tags.iter().any(|t| t == "latest") {
                "latest".to_string()
            } else {
                tags.into_iter()
                    .next()
                    .unwrap_or_else(|| "latest".to_string())
            }
        }
    };

    let reg_host = registry
        .as_deref()
        .map(|r| r.trim_end_matches('/').to_string());
    let has_registry = reg_host.is_some();

    let mut base = if has_registry {
        reg_host.clone().unwrap()
    } else {
        app_name.clone()
    };
    if let Some(o) = &org {
        let o = o.trim_start_matches('/').trim_end_matches('/');
        if !o.is_empty() {
            base = if has_registry {
                format!("{}/{}", base, o)
            } else {
                format!("{}/{}", o, app_name)
            };
        }
    }
    if has_registry {
        base = format!("{}/{}", base, app_name);
    }
    Ok(format!("{}:{}", base, tag))
}

/// The registry the compose image comes from: `--registry` (first
/// comma-separated value) overrides the first `IBX_REGISTRY` entry. `None` means
/// the reference is a bare name with no registry to pull it from.
fn resolve_registry(args: &ComposeArgs) -> Option<String> {
    match &args.registry {
        Some(r) => first_split(r),
        None => config::load_config()
            .get_owned("IBX_REGISTRY")
            .and_then(|r| first_split(&r)),
    }
}

/// Take the first non-empty, comma-separated segment of `s`.
fn first_split(s: &str) -> Option<String> {
    s.split(',')
        .map(|p| p.trim().to_string())
        .find(|p| !p.is_empty())
}

/// Split a comma-separated list into trimmed, non-empty segments.
fn split_list(s: &str) -> Vec<String> {
    s.split(',')
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect()
}

/// Resolve an optional list field: the CLI flag wins, otherwise the config key.
fn resolve_list(args: &ComposeArgs, flag: ListFlag) -> Vec<String> {
    let raw = match flag {
        ListFlag::Ports => args.ports.clone(),
        ListFlag::Volumes => args.volumes.clone(),
        ListFlag::EnvFile => args.env_file.clone(),
    };
    match raw {
        Some(s) => split_list(&s),
        None => {
            let key = match flag {
                ListFlag::Ports => "IBX_COMPOSE_PORTS",
                ListFlag::Volumes => "IBX_COMPOSE_VOLUMES",
                ListFlag::EnvFile => "IBX_COMPOSE_ENV_FILE",
            };
            config::load_config()
                .get_owned(key)
                .as_deref()
                .map(split_list)
                .unwrap_or_default()
        }
    }
}

/// Resolve a scalar field: the CLI flag wins, otherwise the config key,
/// falling back to `default`. Used for `cpu` / `memory` limits.
fn resolve_scalar(flag: Option<String>, key: &str, default: &str) -> String {
    match flag {
        Some(s) => {
            let t = s.trim().to_string();
            if t.is_empty() {
                default.to_string()
            } else {
                t
            }
        }
        None => config::load_config()
            .get_owned(key)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| default.to_string()),
    }
}

#[derive(Clone, Copy)]
enum ListFlag {
    Ports,
    Volumes,
    EnvFile,
}

/// Render a best-practice `docker-compose.yml` body.
///
/// Active `ports`/`volumes`/`env_file` sections are emitted only when
/// configured; otherwise commented scaffolds are included so the user can fill
/// them in. Defaults always applied: CPU/memory limits via
/// `deploy.resources.limits`, `restart: unless-stopped`, `init: true`,
/// `no-new-privileges`, bounded `json-file` logging, and a commented
/// healthcheck template.
fn render_compose(
    name: &str,
    image_ref: &str,
    ports: &[String],
    volumes: &[String],
    env_file: &[String],
    cpu: &str,
    memory: &str,
) -> String {
    let mut s = String::new();
    s.push_str("# docker-compose.yml\n");
    s.push_str(&format!(
        "# Generated by `ibx compose init` at {}\n",
        crate::clock::local_datetime()
    ));
    s.push_str(
        "# Source of truth: your .ibx config (IBX_IMAGE_NAME, IBX_REGISTRY, IBX_ORG, IBX_IMAGE_TAG, ...)\n",
    );
    s.push_str("# Edit freely; re-run `ibx compose init` to regenerate from .ibx.\n\n");
    s.push_str(&format!("name: {}\n\n", name));
    s.push_str("services:\n");
    s.push_str(&format!("  {}:\n", name));
    s.push_str(&format!("    image: {}\n", image_ref));
    s.push_str("    restart: unless-stopped\n");
    s.push_str("    init: true\n");
    s.push_str("    security_opt:\n      - no-new-privileges:true\n");

    // Resource limits — always applied so a runaway container can't starve the
    // host. Emitted as `deploy.resources.limits` (honoured by Docker Compose v2
    // for `docker compose up`, no Swarm required). `cpus` is numeric when it
    // parses as f64, otherwise quoted; `memory` is always a quoted size string.
    let cpu_yaml = if cpu.parse::<f64>().is_ok() {
        cpu.to_string()
    } else {
        format!("\"{}\"", cpu)
    };
    s.push_str("    deploy:\n      resources:\n        limits:\n");
    s.push_str(&format!("          cpus: {}\n", cpu_yaml));
    s.push_str(&format!("          memory: \"{}\"\n", memory));

    if !ports.is_empty() {
        s.push_str("    ports:\n");
        for p in ports {
            s.push_str(&format!("      - \"{}\"\n", p));
        }
    } else {
        s.push_str("    # ports:\n    #   - \"8080:80\"\n");
    }

    if !volumes.is_empty() {
        s.push_str("    volumes:\n");
        for v in volumes {
            s.push_str(&format!("      - \"{}\"\n", v));
        }
    } else {
        s.push_str("    # volumes:\n    #   - ./data:/app/data\n");
    }

    if !env_file.is_empty() {
        s.push_str("    env_file:\n");
        for e in env_file {
            s.push_str(&format!("      - \"{}\"\n", e));
        }
    } else {
        s.push_str("    # env_file:\n    #   - .env\n");
    }

    // Healthcheck scaffold (commented — every app's probe differs).
    s.push_str("    # healthcheck:\n");
    s.push_str("    #   test: [\"CMD\", \"curl\", \"-f\", \"http://localhost/health\"]\n");
    s.push_str("    #   interval: 30s\n");
    s.push_str("    #   timeout: 5s\n");
    s.push_str("    #   retries: 3\n");
    s.push_str("    #   start_period: 10s\n");

    // Bounded local logging — prevents the container from filling the disk.
    s.push_str("    logging:\n");
    s.push_str("      driver: json-file\n");
    s.push_str("      options:\n");
    s.push_str("        max-size: \"10m\"\n");
    s.push_str("        max-file: \"3\"\n");
    s
}

/// Generate the compose file from config + overrides and write it to disk.
fn write_compose(args: &ComposeArgs) -> Result<()> {
    let cfg = config::load_config();
    let name = args
        .name
        .clone()
        .or_else(|| cfg.get_owned("IBX_IMAGE_NAME"))
        .ok_or_else(|| {
            anyhow!(
                "required config 'IBX_IMAGE_NAME' is not set \
                 (add it to your .ibx config or pass --name)"
            )
        })?;
    // The name doubles as the YAML service key, so a blank one writes a compose
    // file that no longer parses (`  :`).
    if name.trim().is_empty() {
        bail!("compose service name is empty (set IBX_IMAGE_NAME or pass --name)");
    }
    let image_ref = resolve_image_ref(args)?;
    let ports = resolve_list(args, ListFlag::Ports);
    let volumes = resolve_list(args, ListFlag::Volumes);
    let env_file = resolve_list(args, ListFlag::EnvFile);
    let cpu = resolve_scalar(args.cpu.clone(), "IBX_COMPOSE_CPU", "1.0");
    let memory = resolve_scalar(args.memory.clone(), "IBX_COMPOSE_MEMORY", "512m");

    let content = render_compose(
        &name, &image_ref, &ports, &volumes, &env_file, &cpu, &memory,
    );
    std::fs::write(&args.file, &content)
        .with_context(|| format!("failed to write {}", args.file.display()))?;
    logger::success(&format!("Compose file written to {}", args.file.display()));
    logger::tip(&format!(
        "Validate with: docker compose -f {} config",
        args.file.display()
    ));
    Ok(())
}

/// `ibx compose init` — generate the compose file (prompts before overwriting).
pub fn init(args: &ComposeArgs) -> Result<()> {
    if args.file.exists() && !args.force {
        logger::warn(&format!("{} already exists", args.file.display()));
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
    write_compose(args)
}

/// Ensure the Docker Compose v2 plugin is available.
fn ensure_compose() -> Result<()> {
    let ok = std::process::Command::new("docker")
        .args(["compose", "version"])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok {
        bail!(
            "`docker compose` (Compose v2 plugin) is not available; \
             install it from https://docs.docker.com/compose/install/"
        );
    }
    Ok(())
}

/// Run `docker compose -f <file> <extra...>` and fail on a non-zero exit.
fn run_compose(file: &Path, extra: &[&str]) -> Result<()> {
    let mut cmd = std::process::Command::new("docker");
    cmd.arg("compose").arg("-f").arg(file);
    cmd.args(extra);
    logger::info(&format!("Running: {}", docker::render_cmd(&cmd)));
    let status = cmd
        .status()
        .with_context(|| format!("failed to spawn `docker compose {}`", extra.join(" ")))?;
    if !status.success() {
        bail!(
            "docker compose {} failed (exit status: {})",
            extra.join(" "),
            status
        );
    }
    Ok(())
}

/// `ibx compose up` — one-click update: generate if missing, pull latest,
/// then recreate the service.
pub fn up(args: &ComposeArgs) -> Result<()> {
    if !args.file.exists() {
        logger::info(&format!(
            "{} not found; generating it from .ibx first",
            args.file.display()
        ));
        write_compose(args)?;
    }
    ensure_compose()?;
    if !docker::docker_daemon_ok() {
        bail!("Docker daemon is not accessible");
    }

    // Only a registry-backed image has something to pull. Without a registry the
    // generated file names an image built on this host, and `docker compose pull`
    // answers "pull access denied" — which used to abort the one-click update
    // before anything was recreated.
    if resolve_registry(args).is_some() {
        logger::info("Pulling the latest image(s)...");
        run_compose(&args.file, &["pull"])?;
    } else {
        logger::tip(
            "No registry configured (IBX_REGISTRY / --registry): skipping the pull and \
             recreating from the image on this host",
        );
    }

    logger::info("Recreating the service with the updated image...");
    run_compose(&args.file, &["up", "-d", "--force-recreate"])?;

    logger::success("Service updated and recreated");
    // Surface the resulting container state for quick confirmation.
    let _ = run_compose(&args.file, &["ps"]);
    Ok(())
}

/// `ibx compose down` — stop and remove the service.
pub fn down(args: &ComposeArgs) -> Result<()> {
    if !args.file.exists() {
        bail!(
            "{} not found; run `ibx compose init` first",
            args.file.display()
        );
    }
    ensure_compose()?;
    if !docker::docker_daemon_ok() {
        bail!("Docker daemon is not accessible");
    }
    run_compose(&args.file, &["down", "--remove-orphans"])?;
    logger::success("Service stopped and removed");
    Ok(())
}
