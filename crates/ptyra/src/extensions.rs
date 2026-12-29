//! Catalog, manifests, and install for M50 extensions. The server never loads
//! an extension into its own process.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{json, Value};

const CATALOG: &str = include_str!("../../../extensions/catalog.json");
const LOG_CAP: usize = 64 * 1024;

#[derive(Clone, Debug)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub description: String,
    pub kind: String,
    pub run: Vec<String>,
    pub methods: Vec<String>,
    /// The methods only a person's view may call (M56).
    pub view_methods: Vec<String>,
    /// This extension may call `agent.send`, `agent.decide`, and the `agents` stream (M65).
    pub agent_send: bool,
    pub platforms: Vec<String>,
    pub build: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct CatalogEntry {
    pub name: String,
    pub version: String,
    pub description: String,
    pub kind: String,
    pub platforms: HashMap<String, Archive>,
}

#[derive(Clone, Debug)]
pub struct Archive {
    pub url: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Default)]
pub struct Installed {
    pub version: String,
    pub enabled: bool,
}

pub fn platform() -> String {
    format!("{}-{}", env::consts::OS, env::consts::ARCH)
}

pub fn catalog() -> Vec<CatalogEntry> {
    let text = env::var("PTYRA_EXTENSIONS_CATALOG")
        .ok()
        .and_then(|path| fs::read_to_string(path).ok())
        .unwrap_or_else(|| CATALOG.to_string());
    parse_catalog(&text)
}

pub fn parse_catalog(text: &str) -> Vec<CatalogEntry> {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    value
        .get("extensions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let name = item.get("name")?.as_str()?.to_string();
            let mut platforms = HashMap::new();
            if let Some(map) = item.get("platforms").and_then(Value::as_object) {
                for (platform, archive) in map {
                    let url = archive.get("url")?.as_str()?.to_string();
                    let sha256 = archive.get("sha256")?.as_str()?.to_string();
                    platforms.insert(platform.clone(), Archive { url, sha256 });
                }
            }
            Some(CatalogEntry {
                name,
                version: item
                    .get("version")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                description: item
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                kind: item
                    .get("kind")
                    .and_then(Value::as_str)
                    .unwrap_or("service")
                    .to_string(),
                platforms,
            })
        })
        .collect()
}

pub fn read_manifest(dir: &Path) -> Result<Manifest, String> {
    let text = fs::read_to_string(dir.join("extension.json"))
        .map_err(|_| "missing extension.json".to_string())?;
    parse_manifest(&text)
}

pub fn parse_manifest(text: &str) -> Result<Manifest, String> {
    let value: Value = serde_json::from_str(text).map_err(|_| "bad extension.json".to_string())?;
    let name = value
        .get("name")
        .and_then(Value::as_str)
        .filter(|name| valid_name(name))
        .ok_or_else(|| "bad extension name".to_string())?
        .to_string();
    let kind = value
        .get("kind")
        .and_then(Value::as_str)
        .filter(|kind| *kind == "service" || *kind == "view")
        .ok_or_else(|| "kind must be service or view".to_string())?
        .to_string();
    let run = string_list(value.get("run"));
    if run.is_empty() {
        return Err("run is empty".into());
    }
    Ok(Manifest {
        name,
        version: value
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or("0")
            .to_string(),
        description: value
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        kind,
        run,
        methods: string_list(value.get("methods")),
        view_methods: string_list(value.get("view_methods")),
        agent_send: value.get("agent_send").and_then(Value::as_bool) == Some(true),
        platforms: string_list(value.get("platforms")),
        build: string_list(value.get("build")),
    })
}

fn string_list(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| item.as_str().map(str::to_string))
        .collect()
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

pub fn extensions_dir(state: &Path) -> PathBuf {
    state.join("extensions")
}

pub fn installed_dir(state: &Path, name: &str) -> PathBuf {
    extensions_dir(state).join(name)
}

pub fn log_path(state: &Path, name: &str) -> PathBuf {
    extensions_dir(state).join(format!("{name}.log"))
}

pub fn load_state(state: &Path) -> HashMap<String, Installed> {
    let Ok(text) = fs::read_to_string(state.join("extensions.json")) else {
        return HashMap::new();
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return HashMap::new();
    };
    let mut out = HashMap::new();
    if let Some(map) = value.as_object() {
        for (name, item) in map {
            out.insert(
                name.clone(),
                Installed {
                    version: item
                        .get("version")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    enabled: item.get("enabled").and_then(Value::as_bool).unwrap_or(true),
                },
            );
        }
    }
    out
}

pub fn save_state(state: &Path, installed: &HashMap<String, Installed>) -> Result<(), String> {
    fs::create_dir_all(state).map_err(|e| e.to_string())?;
    let mut map = serde_json::Map::new();
    for (name, item) in installed {
        map.insert(
            name.clone(),
            json!({"version": item.version, "enabled": item.enabled}),
        );
    }
    fs::write(
        state.join("extensions.json"),
        serde_json::to_string_pretty(&Value::Object(map)).unwrap_or_else(|_| "{}".into()),
    )
    .map_err(|e| e.to_string())
}

pub fn archive_url(url: &str) -> String {
    let Ok(base) = env::var("PTYRA_EXTENSIONS_URL") else {
        return url.to_string();
    };
    if base.is_empty() {
        return url.to_string();
    }
    let file = url.rsplit('/').next().unwrap_or(url);
    format!("{}/{}", base.trim_end_matches('/'), file)
}

/// An unpacked extension that is not installed yet. Preparing one can take a
/// minute, so it runs beside the main loop. Dropping it removes what it staged.
pub struct Staged {
    pub manifest: Manifest,
    root: PathBuf,
    staging: Staging,
}

struct Staging(PathBuf);

impl Staging {
    fn new(state: &Path, name: &str) -> Result<Self, String> {
        // Two installs of one extension can overlap.
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = extensions_dir(state).join(format!(
            ".{name}.{}-{}.staging",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        Ok(Self(dir))
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Staged {
    /// Puts the staged files in place. A failed rename puts the old version back.
    pub fn commit(self, state: &Path) -> Result<Manifest, String> {
        let dest = installed_dir(state, &self.manifest.name);
        let old = self.staging.0.join("replaced");
        let had = dest.exists();
        if had {
            fs::rename(&dest, &old).map_err(|e| e.to_string())?;
        }
        if let Err(error) = fs::rename(&self.root, &dest) {
            if had {
                let _ = fs::rename(&old, &dest);
            }
            return Err(error.to_string());
        }
        Ok(self.manifest)
    }
}

pub fn stage_catalog(state: &Path, name: &str) -> Result<Staged, String> {
    let catalog = catalog();
    let Some(entry) = catalog.iter().find(|entry| entry.name == name) else {
        return Err(format!("{name} is not in the catalog"));
    };
    let platform = platform();
    let Some(archive) = entry.platforms.get(&platform) else {
        return Err(format!("{name} is not listed for {platform}"));
    };
    let staging = Staging::new(state, name)?;
    let archive_path = staging.0.join("archive.tar.gz");
    download(&archive_url(&archive.url), &archive_path)?;
    if sha256_file(&archive_path)? != archive.sha256.to_ascii_lowercase() {
        return Err("SHA-256 does not match the catalog".into());
    }
    let unpacked = staging.0.join("unpacked");
    fs::create_dir_all(&unpacked).map_err(|e| e.to_string())?;
    unpack(&archive_path, &unpacked)?;
    let root = find_manifest_root(&unpacked)?;
    let manifest = read_manifest(&root)?;
    if manifest.name != name {
        return Err("archive name does not match the catalog".into());
    }
    Ok(Staged {
        manifest,
        root,
        staging,
    })
}

/// Runs the manifest's `build` command, if it has one.
pub fn build(source: &Path) -> Result<Manifest, String> {
    let manifest = read_manifest(source)?;
    if !manifest.build.is_empty() {
        let status = Command::new(&manifest.build[0])
            .args(&manifest.build[1..])
            .current_dir(source)
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err("build failed".into());
        }
    }
    Ok(manifest)
}

/// `source` is already built: the caller has the toolchain, this server may not.
pub fn stage_from(state: &Path, source: &Path) -> Result<Staged, String> {
    let manifest = read_manifest(source)?;
    let staging = Staging::new(state, &manifest.name)?;
    let root = staging.0.join("unpacked");
    copy_dir(source, &root)?;
    Ok(Staged {
        manifest,
        root,
        staging,
    })
}

pub fn uninstall(state: &Path, name: &str) -> Result<(), String> {
    if !valid_name(name) {
        return Err("bad extension name".into());
    }
    let dest = installed_dir(state, name);
    if dest.exists() {
        fs::remove_dir_all(&dest).map_err(|e| e.to_string())?;
    }
    let _ = fs::remove_file(log_path(state, name));
    Ok(())
}

pub fn append_log(state: &Path, name: &str, bytes: &[u8]) {
    let path = log_path(state, name);
    let _ = fs::create_dir_all(extensions_dir(state));
    let mut current = fs::read(&path).unwrap_or_default();
    current.extend_from_slice(bytes);
    if current.len() > LOG_CAP {
        current = current[current.len() - LOG_CAP..].to_vec();
    }
    let _ = fs::write(path, current);
}

pub fn log_tail(state: &Path, name: &str) -> String {
    let bytes = fs::read(log_path(state, name)).unwrap_or_default();
    String::from_utf8_lossy(&bytes).into_owned()
}

fn download(url: &str, dest: &Path) -> Result<(), String> {
    let output = Command::new("curl")
        .args(["-fsSL", "--max-time", "60", "-o"])
        .arg(dest)
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("download failed: {e}"))?;
    if !output.status.success() {
        return Err("download failed".into());
    }
    Ok(())
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let output = if cfg!(target_os = "macos") {
        Command::new("shasum")
            .args(["-a", "256"])
            .arg(path)
            .output()
    } else {
        Command::new("sha256sum").arg(path).output()
    }
    .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err("hash failed".into());
    }
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(text
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase())
}

fn unpack(archive: &Path, dest: &Path) -> Result<(), String> {
    let status = Command::new("tar")
        .args(["-xzf"])
        .arg(archive)
        .arg("-C")
        .arg(dest)
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err("unpack failed".into());
    }
    reject_escape(dest)
}

fn reject_escape(root: &Path) -> Result<(), String> {
    fn walk(root: &Path, dir: &Path) -> Result<(), String> {
        for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            let canon = path.canonicalize().map_err(|e| e.to_string())?;
            if !canon.starts_with(root) {
                return Err("archive path escapes the install directory".into());
            }
            if path.is_dir() {
                walk(root, &path)?;
            }
        }
        Ok(())
    }
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    walk(&root, root.as_path())
}

fn find_manifest_root(unpacked: &Path) -> Result<PathBuf, String> {
    if unpacked.join("extension.json").exists() {
        return Ok(unpacked.to_path_buf());
    }
    let mut dirs = fs::read_dir(unpacked)
        .map_err(|e| e.to_string())?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.is_dir());
    if let Some(dir) = dirs.next() {
        if dirs.next().is_none() && dir.join("extension.json").exists() {
            return Ok(dir);
        }
    }
    Err("archive has no extension.json".into())
}

fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    fs::create_dir_all(to).map_err(|e| e.to_string())?;
    for entry in fs::read_dir(from).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let dest = to.join(entry.file_name());
        let path = entry.path();
        if path.is_dir() {
            if entry.file_name() == "target" {
                continue;
            }
            copy_dir(&path, &dest)?;
        } else {
            fs::copy(&path, &dest).map_err(|e| e.to_string())?;
        }
    }
    if let Ok(manifest) = read_manifest(from) {
        if let Some(bin) = manifest.run.first() {
            let name = Path::new(bin)
                .file_name()
                .map(|name| name.to_owned())
                .unwrap_or_default();
            for candidate in [
                from.join("target/release").join(&name),
                from.join("target/debug").join(&name),
            ] {
                if candidate.exists() {
                    let dest = to.join(&name);
                    let _ = fs::copy(&candidate, &dest);
                    let _ = Command::new("chmod").args(["755"]).arg(&dest).status();
                    break;
                }
            }
        }
    }
    Ok(())
}

pub fn core_method(method: &str) -> bool {
    matches!(
        method.split('.').next().unwrap_or(""),
        "workspace"
            | "tab"
            | "pane"
            | "block"
            | "input"
            | "occupant"
            | "ask"
            | "events"
            | "model"
            | "view"
            | "extension"
            | "agent"
    )
}

/// Method names a moved feature already used (M51). An extension may claim these
/// without the `{name}.` prefix.
pub fn moved_method(method: &str) -> bool {
    matches!(
        method,
        "task.create"
            | "task.list"
            | "task.move"
            | "subagent.register"
            | "subagent.report"
            | "subagent.list"
            | "telemetry.opt"
    )
}

/// SHA-256 of a file, for tests that write a catalog.
pub fn hash_file(path: &Path) -> Result<String, String> {
    sha256_file(path)
}

pub fn pack_dir(source: &Path, archive: &Path) -> Result<(), String> {
    let status = Command::new("tar")
        .args(["-czf"])
        .arg(archive)
        .arg("-C")
        .arg(source)
        .arg(".")
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err("pack failed".into())
    }
}

pub fn write_catalog(path: &Path, entries: &[CatalogEntry]) -> Result<(), String> {
    let extensions: Vec<Value> = entries
        .iter()
        .map(|entry| {
            let mut platforms = serde_json::Map::new();
            for (platform, archive) in &entry.platforms {
                platforms.insert(
                    platform.clone(),
                    json!({"url": archive.url, "sha256": archive.sha256}),
                );
            }
            json!({
                "name": entry.name,
                "version": entry.version,
                "description": entry.description,
                "kind": entry.kind,
                "platforms": platforms,
            })
        })
        .collect();
    fs::write(
        path,
        serde_json::to_string_pretty(&json!({"extensions": extensions})).unwrap(),
    )
    .map_err(|e| e.to_string())
}
