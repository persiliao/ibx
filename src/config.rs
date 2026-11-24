//! Discovery and loading of the `ibx` configuration file.
//!
//! The config is searched with the same priority as the original shell helper:
//! 1. `${PWD}/<name>`            (current working directory)
//! 2. `<exe_dir>/<name>`         (directory of the `ibx` executable)
//! 3. `${HOME}/<name>`           (user home; `${USERPROFILE}` on Windows)
//!
//! where `<name>` defaults to `.ibx` but can be overridden through the
//! `IBX_CONFIG` environment variable (a bare name is searched in the three
//! locations above; a value containing a path separator is used directly).
//!
//! When found, the file is parsed into an in-memory key/value map. `ibx` then
//! reads build parameters (e.g. `IBX_IMAGE_NAME`) from that map — **not**
//! from the process environment — and the CLI flags always take precedence.

use crate::logger;
use anyhow::{Context, Result};
use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;
use std::sync::OnceLock;

/// The user home directory, or `None` when the platform exposes neither
/// `$HOME` (Unix) nor `$USERPROFILE` (Windows).
pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// The configuration file name, overridable via the `IBX_CONFIG` environment
/// variable. Only the file name is overridable; the search directories stay the
/// same (cwd, exe dir, home).
pub fn config_file_name() -> String {
    std::env::var("IBX_CONFIG").unwrap_or_else(|_| ".ibx".to_string())
}

/// Search the candidate paths and return the first one that exists.
pub fn find_config() -> Option<PathBuf> {
    let name = config_file_name();
    let mut candidates: Vec<PathBuf> = Vec::new();

    // A `IBX_CONFIG` value that looks like a path is used directly.
    if name.contains('/') || name.contains('\\') {
        candidates.push(PathBuf::from(&name));
    } else {
        if let Ok(cwd) = std::env::current_dir() {
            candidates.push(cwd.join(&name));
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(parent) = exe.parent() {
                candidates.push(parent.join(&name));
            }
        }
        if let Some(home) = home_dir() {
            candidates.push(home.join(&name));
        }
    }

    candidates.into_iter().find(|p| p.is_file())
}

/// The parsed configuration: the path it was loaded from (if any) and the
/// key/value map of variables defined in the file.
pub struct Config {
    pub path: Option<PathBuf>,
    pub vars: HashMap<String, String>,
}

impl Config {
    /// Look up a variable defined in the config file.
    pub fn get(&self, key: &str) -> Option<&String> {
        self.vars.get(key)
    }

    /// Owned variant of [`Config::get`].
    pub fn get_owned(&self, key: &str) -> Option<String> {
        self.vars.get(key).cloned()
    }
}

static LOADED: OnceLock<Config> = OnceLock::new();

/// Find, parse, and cache the configuration.
///
/// The result is memoized for the process lifetime, so the file is read at most
/// once no matter how many commands run. A missing config is **not** fatal here:
/// callers that need a variable will fail later through the resolved `Config`,
/// producing the same behaviour as the shell helper.
pub fn load_config() -> &'static Config {
    LOADED.get_or_init(|| match find_config() {
        Some(path) => {
            let vars = parse_env_file(&path)
                .map_err(|e| {
                    logger::error(&format!(
                        "Failed to parse config {}: {:#}",
                        path.display(),
                        e
                    ));
                })
                .unwrap_or_default();
            logger::debug(&format!("Loaded configuration from: {}", path.display()));
            Config {
                path: Some(path),
                vars,
            }
        }
        None => {
            logger::warn("Configuration file not found in current directory");
            logger::warning("Run 'ibx init' to create one");
            Config {
                path: None,
                vars: HashMap::new(),
            }
        }
    })
}

/// Parse a simple `KEY=VALUE` config file into a map.
///
/// Lines are trimmed; blank lines and `#` comments are skipped. An optional
/// leading `export ` is tolerated. Surrounding single/double quotes are stripped
/// from values. Variables are taken **only** from this file — they are not read
/// from, and do not overwrite, the process environment.
fn parse_env_file(path: &Path) -> Result<HashMap<String, String>> {
    let content = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read config file: {}", path.display()))?;
    Ok(parse_env_lines(&content))
}

/// Parse the `KEY=VALUE` body of a config file.
///
/// Split out of [`parse_env_file`] so callers (and tests) can parse a string
/// without a file on disk.
fn parse_env_lines(content: &str) -> HashMap<String, String> {
    let mut vars = HashMap::new();
    for raw in content.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line).trim();

        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim();
            if key.is_empty() {
                continue;
            }
            let mut val = v.trim();
            // Strip one layer of matching quotes. A lone quote is both the first
            // and the last character of the value, so a pair takes two of them:
            // without the length check `KEY="` sliced past the end and panicked.
            if val.len() > 1
                && ((val.starts_with('"') && val.ends_with('"'))
                    || (val.starts_with('\'') && val.ends_with('\'')))
            {
                val = &val[1..val.len() - 1];
            }
            vars.insert(key.to_string(), val.to_string());
        }
    }
    vars
}

#[cfg(test)]
mod tests {
    use super::parse_env_lines;

    /// `ibx init` emits most keys commented out; none of those may leak into
    /// the parsed config, and the active ones must survive intact.
    #[test]
    fn init_template_parses_to_exactly_its_active_keys() {
        let template = crate::commands::init_template("my-svc", "2026-11-16 12:00:00");
        let vars = parse_env_lines(&template);
        let mut keys: Vec<&str> = vars.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            vec!["IBX_IMAGE_NAME", "IBX_IMAGE_PLATFORM", "IBX_IMAGE_TAG",]
        );
        assert_eq!(vars["IBX_IMAGE_NAME"], "my-svc");
        assert_eq!(vars["IBX_IMAGE_TAG"], "latest");
        assert_eq!(vars["IBX_IMAGE_PLATFORM"], "linux/amd64,linux/arm64");
    }

    #[test]
    fn parser_basics() {
        let vars = parse_env_lines(
            "# comment\n\nexport A=1\nB=\"2\"\nC='3'\nD=a, b\nnot_a_pair\nE=\"\nF='\nG=\"\"\n",
        );
        assert_eq!(vars["A"], "1");
        assert_eq!(vars["B"], "2");
        assert_eq!(vars["C"], "3");
        assert_eq!(vars["D"], "a, b");
        // An unterminated quote stays part of the value.
        assert_eq!(vars["E"], "\"");
        assert_eq!(vars["F"], "'");
        // An empty pair of quotes stays empty.
        assert_eq!(vars["G"], "");
        assert_eq!(vars.len(), 7);
    }
}
