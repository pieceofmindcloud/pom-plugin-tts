//! The voices of this machine: the packages downloaded under
//! `<plugin dir>/voices/<package>/`, the downloads in progress, and the
//! speech engine (`pom-tts-engine`, one supervised child) that speaks them.
//!
//! A supervisor thread, started on the first `host.configure`, keeps the
//! engine running while at least one package is installed, rewrites its
//! catalog (`run/voices.json`) when the packages change, and marks it ready
//! once `GET /pom/health` answers. `query` only reads the shared state.

use crate::catalog::{self, Package};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

const INSTALLED_MARK: &str = ".pom-installed";
const ENGINE_ENV: &str = "POM_TTS_ENGINE";
const RESTART_AFTER: Duration = Duration::from_secs(5);
const TICK: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Default)]
struct Download {
    received: u64,
    unpacking: bool,
    error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct EngineStatus {
    /// `idle` (no voice installed), `starting`, `ready` or `error`.
    pub status: &'static str,
    pub port: u16,
    pub token: String,
    pub error: Option<String>,
}

#[derive(Default)]
struct Shared {
    base: Option<PathBuf>,
    downloads: HashMap<String, Download>,
    engine: EngineStatus,
    installed: Vec<String>,
}

#[derive(Clone, Default)]
pub struct Voices {
    shared: Arc<Mutex<Shared>>,
}

pub fn voices_dir(base: &Path) -> PathBuf {
    base.join("voices")
}

pub fn is_installed(base: &Path, name: &str) -> bool {
    voices_dir(base).join(name).join(INSTALLED_MARK).is_file()
}

pub fn installed(base: &Path) -> Vec<String> {
    catalog::PACKAGES
        .iter()
        .filter(|p| is_installed(base, p.name))
        .map(|p| p.name.to_owned())
        .collect()
}

/// The engine's catalog for the installed packages.
pub fn engine_catalog(base: &Path, installed: &[String]) -> Value {
    let mut map = Map::new();
    for package in installed.iter().filter_map(|name| catalog::package(name)) {
        let dir = voices_dir(base).join(package.name);
        for voice in catalog::voices(package) {
            map.insert(
                voice.id.clone(),
                json!({"engine": voice.engine.code(), "dir": dir.display().to_string(),
                       "sid": voice.sid, "lang": voice.espeak}),
            );
        }
    }
    json!({ "voices": map })
}

/// The engine the POM's development rebuild compiled (`scripts/dev-engine.sh`),
/// carried inside this library: the node installs only the library, and the
/// plugin sandbox cannot read the build folder, so `build.rs` embeds the
/// engine and the plugin writes it into its own folder.
#[cfg(pom_tts_engine_embedded)]
const EMBEDDED_ENGINE: Option<&[u8]> = Some(include_bytes!(env!("POM_TTS_ENGINE_BUILT")));
#[cfg(not(pom_tts_engine_embedded))]
const EMBEDDED_ENGINE: Option<&[u8]> = None;

/// Writes `bytes` as the engine in `<plugin dir>/engine/`, unless the copy
/// there is already the same.
pub fn unpack_engine(base: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    let folder = base.join("engine");
    let target = folder.join(format!("pom-tts-engine{}", std::env::consts::EXE_SUFFIX));
    if fs::read(&target).is_ok_and(|current| current == bytes) {
        return Ok(target);
    }
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let temporary = folder.join(".pom-tts-engine.unpack");
    fs::write(&temporary, bytes).map_err(|e| format!("writing the engine: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&temporary, fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
    }
    fs::rename(&temporary, &target).map_err(|e| e.to_string())?;
    Ok(target)
}

/// The engine to run, ready in this plugin's folder: the operator's
/// (`POM_TTS_ENGINE`), the one embedded by a development build, else one
/// found on disk (`find_engine`). `Ok(None)`: there is none.
pub fn engine_program(base: &Path) -> Result<Option<PathBuf>, String> {
    if std::env::var_os(ENGINE_ENV).is_none() {
        if let Some(bytes) = EMBEDDED_ENGINE {
            return unpack_engine(base, bytes).map(Some);
        }
    }
    match find_engine(base) {
        Some(found) => staged_engine(base, &found).map(Some),
        None => Ok(None),
    }
}

/// The engine binary on disk, first match wins: the operator's
/// (`POM_TTS_ENGINE`), the source's own `engine/target/release`, then the one
/// a release ships in the plugin's folder (`<plugin dir>/engine/`).
pub fn find_engine(base: &Path) -> Option<PathBuf> {
    let name = format!("pom-tts-engine{}", std::env::consts::EXE_SUFFIX);
    let candidates = [
        std::env::var_os(ENGINE_ENV).map(PathBuf::from),
        Some(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("engine/target/release")
                .join(&name),
        ),
        Some(base.join("engine").join(&name)),
    ];
    candidates.into_iter().flatten().find(|p| p.is_file())
}

/// The engine as it runs: a copy in this plugin's own folder
/// (`<plugin dir>/engine/`). The plugin sandbox lets a plugin execute only
/// from its library's folder and its own folders, and the engine the POM's
/// development rebuild compiles sits elsewhere. The copy is refreshed when
/// the source changes (size or modification time).
pub fn staged_engine(base: &Path, found: &Path) -> Result<PathBuf, String> {
    let name = found.file_name().ok_or("bad engine path")?;
    let folder = base.join("engine");
    let target = folder.join(name);
    if found == target {
        return Ok(target);
    }
    let source = fs::metadata(found).map_err(|e| format!("{}: {e}", found.display()))?;
    let current = fs::metadata(&target).ok();
    let fresh = current.is_some_and(|meta| {
        meta.len() == source.len()
            && match (meta.modified(), source.modified()) {
                (Ok(copied), Ok(built)) => copied >= built,
                _ => false,
            }
    });
    if fresh {
        return Ok(target);
    }
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let temporary = folder.join(".pom-tts-engine.copy");
    fs::copy(found, &temporary).map_err(|e| format!("copying the engine: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&temporary, fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
    }
    fs::rename(&temporary, &target).map_err(|e| e.to_string())?;
    Ok(target)
}

fn token() -> String {
    let mut bytes = [0u8; 24];
    if getrandom::getrandom(&mut bytes).is_err() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        bytes[..16].copy_from_slice(&nanos.to_le_bytes());
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn free_port() -> Option<u16> {
    std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .ok()
}

fn healthy(port: u16) -> bool {
    let Ok(mut stream) = TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        Duration::from_millis(300),
    ) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    if stream
        .write_all(b"GET /pom/health HTTP/1.0\r\nHost: 127.0.0.1\r\n\r\n")
        .is_err()
    {
        return false;
    }
    let mut head = [0u8; 16];
    let read = stream.read(&mut head).unwrap_or(0);
    String::from_utf8_lossy(&head[..read]).contains(" 200")
}

#[cfg(unix)]
extern "C" {
    fn kill(pid: i32, signal: i32) -> i32;
}
#[cfg(target_os = "linux")]
extern "C" {
    fn prctl(option: i32, ...) -> i32;
}

/// The engine process, in its own process group.
struct Engine {
    child: Child,
    pid_file: PathBuf,
}

impl Engine {
    fn spawn(program: &Path, run: &Path, port: u16, token: &str) -> Result<Self, String> {
        fs::create_dir_all(run).map_err(|e| e.to_string())?;
        let pid_file = run.join("engine.pid");
        stop_stale(&pid_file, program);
        let log = OpenOptions::new()
            .create(true)
            .append(true)
            .open(run.join("engine.log"))
            .map_err(|e| e.to_string())?;
        let errors = log.try_clone().map_err(|e| e.to_string())?;
        let mut command = Command::new(program);
        command
            .args(["--port", &port.to_string(), "--catalog"])
            .arg(run.join("voices.json"))
            .current_dir(run)
            .env_clear()
            .envs(
                ["PATH", "HOME"]
                    .iter()
                    .filter_map(|key| std::env::var(key).ok().map(|value| (*key, value))),
            )
            .env("POM_TTS_TOKEN", token)
            // The plugin host's stdin/stdout are its IPC with the node.
            .stdin(Stdio::null())
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(errors));
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
            #[cfg(target_os = "linux")]
            unsafe {
                command.pre_exec(|| {
                    // PR_SET_PDEATHSIG: the engine dies with the supervisor
                    // thread that spawned it.
                    if prctl(1, 15) != 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
        }
        let child = command
            .spawn()
            .map_err(|e| format!("{}: {e}", program.display()))?;
        let _ = fs::write(
            &pid_file,
            format!("{}\n{}\n", child.id(), program.display()),
        );
        Ok(Self { child, pid_file })
    }

    fn exited(&mut self) -> bool {
        self.child.try_wait().ok().flatten().is_some()
    }

    fn stop(mut self) {
        #[cfg(unix)]
        unsafe {
            kill(-(self.child.id() as i32), 15);
        }
        let until = Instant::now() + Duration::from_secs(3);
        while Instant::now() < until && !self.exited() {
            thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_file(&self.pid_file);
    }
}

/// Stops an engine left by a plugin host that was killed: the saved PID,
/// only when that process still runs the engine's program.
fn stop_stale(pid_file: &Path, program: &Path) {
    let Ok(text) = fs::read_to_string(pid_file) else {
        return;
    };
    let _ = fs::remove_file(pid_file);
    let Some(pid) = text
        .lines()
        .next()
        .and_then(|l| l.trim().parse::<i32>().ok())
    else {
        return;
    };
    let running = Command::new("ps")
        .args(["-o", "command=", "-p", &pid.to_string()])
        .stdin(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains(&program.display().to_string()))
        .unwrap_or(false);
    #[cfg(unix)]
    if running && pid > 1 {
        unsafe {
            kill(-pid, 9);
        }
    }
}

/// The last lines of the engine's log, for an error.
fn log_tail(run: &Path) -> String {
    let text = fs::read_to_string(run.join("engine.log")).unwrap_or_default();
    let lines: Vec<&str> = text.lines().rev().take(3).collect();
    lines.into_iter().rev().collect::<Vec<_>>().join(" | ")
}

impl Voices {
    fn lock(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts the supervisor once, for the plugin directory `base`.
    pub fn start(&self, base: PathBuf) {
        {
            let mut shared = self.lock();
            if shared.base.is_some() {
                return;
            }
            shared.base = Some(base.clone());
            shared.installed = installed(&base);
            shared.engine.status = "idle";
        }
        let me = self.clone();
        let _ = thread::Builder::new()
            .name("tts-supervisor".into())
            .spawn(move || me.supervise(base));
    }

    fn supervise(&self, base: PathBuf) {
        let run = base.join("run");
        let mut engine: Option<Engine> = None;
        let mut written = Value::Null;
        let mut retry_at = Instant::now();
        loop {
            let packages = installed(&base);
            let catalog = engine_catalog(&base, &packages);
            if catalog != written && fs::create_dir_all(&run).is_ok() {
                let temporary = run.join("voices.json.tmp");
                if fs::write(&temporary, catalog.to_string()).is_ok()
                    && fs::rename(&temporary, run.join("voices.json")).is_ok()
                {
                    written = catalog;
                }
            }
            let mut status = self.lock().engine.clone();
            self.lock().installed = packages.clone();
            if packages.is_empty() {
                if let Some(running) = engine.take() {
                    running.stop();
                }
                status = EngineStatus {
                    status: "idle",
                    ..EngineStatus::default()
                };
            } else if let Some(running) = engine.as_mut() {
                if running.exited() {
                    engine = None;
                    status = EngineStatus {
                        status: "error",
                        error: Some(format!("the speech engine stopped: {}", log_tail(&run))),
                        ..EngineStatus::default()
                    };
                    retry_at = Instant::now() + RESTART_AFTER;
                } else if status.status == "starting" && healthy(status.port) {
                    status.status = "ready";
                }
            } else if Instant::now() >= retry_at {
                match engine_program(&base) {
                    Err(error) => {
                        status = EngineStatus {
                            status: "error",
                            error: Some(error),
                            ..EngineStatus::default()
                        };
                        retry_at = Instant::now() + RESTART_AFTER;
                    }
                    Ok(None) => {
                        status = EngineStatus {
                            status: "error",
                            error: Some(
                                "the speech engine is not installed (pom-tts-engine)".into(),
                            ),
                            ..EngineStatus::default()
                        };
                        retry_at = Instant::now() + RESTART_AFTER;
                    }
                    Ok(Some(program)) => {
                        let port = free_port().unwrap_or(0);
                        let secret = token();
                        let started = Engine::spawn(&program, &run, port, &secret);
                        match started {
                            Ok(started) => {
                                engine = Some(started);
                                status = EngineStatus {
                                    status: "starting",
                                    port,
                                    token: secret,
                                    error: None,
                                };
                            }
                            Err(error) => {
                                status = EngineStatus {
                                    status: "error",
                                    error: Some(error),
                                    ..EngineStatus::default()
                                };
                                retry_at = Instant::now() + RESTART_AFTER;
                            }
                        }
                    }
                }
            }
            self.lock().engine = status;
            thread::sleep(TICK);
        }
    }

    pub fn engine(&self) -> EngineStatus {
        self.lock().engine.clone()
    }

    /// The voices this machine can speak now (installed packages).
    pub fn voices(&self) -> Vec<catalog::Voice> {
        self.lock()
            .installed
            .iter()
            .filter_map(|name| catalog::package(name))
            .flat_map(catalog::voices)
            .collect()
    }

    /// `host.services`: one `speech` service while a voice is installed.
    pub fn services(&self, plugin_code: &str) -> Value {
        let voices = self.voices();
        if voices.is_empty() {
            return json!({ "services": [] });
        }
        let engine = self.engine();
        let mut service = json!({
            "id": "speech",
            "kind": "speech",
            "plugin_code": plugin_code,
            "name": "Text to Speech",
            "status": engine.status,
            "voices": voices.iter().map(catalog::Voice::listing).collect::<Vec<_>>(),
            "in_flight": 0,
        });
        if let Some(error) = engine.error {
            service["error"] = json!(error);
        }
        json!({ "services": [service] })
    }

    /// `speech.upstream`: where the node reaches the engine (node only).
    pub fn upstream(&self) -> Value {
        let engine = self.engine();
        match engine.status {
            "ready" => json!({"status": "ready", "port": engine.port, "token": engine.token}),
            "error" => json!({"status": "error", "error": engine.error}),
            "idle" => json!({"status": "error", "error": "no voice is installed on this machine"}),
            other => json!({ "status": other }),
        }
    }

    /// The packages with their state, for the screen (no secrets).
    pub fn catalog(&self) -> Value {
        let shared = self.lock();
        let packages: Vec<Value> = catalog::PACKAGES
            .iter()
            .map(|p| {
                let installed = shared.installed.iter().any(|n| n == p.name);
                let download = shared.downloads.get(p.name);
                let state = match download {
                    Some(d) if d.error.is_none() && d.unpacking => "unpacking",
                    Some(d) if d.error.is_none() => "downloading",
                    _ if installed => "installed",
                    _ => "available",
                };
                json!({
                    "name": p.name, "label": p.label, "engine": p.engine.code(), "size": p.size,
                    "license": p.license, "license_url": p.license_url, "commercial": p.commercial,
                    "state": state,
                    "received": download.map(|d| d.received).unwrap_or(0),
                    "error": download.and_then(|d| d.error.clone()),
                    "voices": catalog::voices(p).iter().map(catalog::Voice::listing).collect::<Vec<_>>(),
                })
            })
            .collect();
        json!({
            "packages": packages,
            "engine": {"status": shared.engine.status, "error": shared.engine.error},
        })
    }

    /// Starts downloading `name` on a thread of its own.
    pub fn download(&self, name: &str) -> Result<(), String> {
        let package = catalog::package(name).ok_or("unknown voice package")?;
        let base = {
            let mut shared = self.lock();
            let base = shared
                .base
                .clone()
                .ok_or("the plugin is not configured yet")?;
            if is_installed(&base, name) {
                return Err("the package is already installed".into());
            }
            if shared
                .downloads
                .get(name)
                .is_some_and(|d| d.error.is_none())
            {
                return Err("the package is already downloading".into());
            }
            shared
                .downloads
                .insert(name.to_owned(), Download::default());
            base
        };
        let me = self.clone();
        let package = package.clone();
        thread::Builder::new()
            .name(format!("tts-download-{name}"))
            .spawn(move || {
                let result = me.fetch(&base, &package);
                let mut shared = me.lock();
                match result {
                    Ok(()) => {
                        shared.downloads.remove(package.name);
                        shared.installed = installed(&base);
                    }
                    Err(error) => {
                        if let Some(d) = shared.downloads.get_mut(package.name) {
                            d.error = Some(error);
                            d.unpacking = false;
                        }
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn progress(&self, name: &str, received: u64, unpacking: bool) {
        if let Some(d) = self.lock().downloads.get_mut(name) {
            d.received = received;
            d.unpacking = unpacking;
        }
    }

    fn fetch(&self, base: &Path, package: &Package) -> Result<(), String> {
        let dir = voices_dir(base);
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let archive = dir.join(format!(".{}.tar.bz2.part", package.name));
        let response = ureq::get(&package.url())
            .call()
            .map_err(|e| format!("download failed: {e}"))?;
        let mut reader = response.into_reader().take(package.size + 1);
        let mut file = fs::File::create(&archive).map_err(|e| e.to_string())?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0u8; 1 << 20];
        let mut total = 0u64;
        let mut reported = Instant::now();
        loop {
            let read = reader.read(&mut buffer).map_err(|e| e.to_string())?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
            file.write_all(&buffer[..read]).map_err(|e| e.to_string())?;
            total += read as u64;
            if reported.elapsed() > Duration::from_millis(250) {
                self.progress(package.name, total, false);
                reported = Instant::now();
            }
        }
        drop(file);
        if total != package.size || format!("{:x}", hasher.finalize()) != package.sha256 {
            let _ = fs::remove_file(&archive);
            return Err("the download does not match the pinned size and SHA-256".into());
        }
        self.progress(package.name, total, true);
        let result = unpack(&archive, &dir, package.name);
        let _ = fs::remove_file(&archive);
        result
    }

    /// Removes an installed package (the engine's catalog follows).
    pub fn delete(&self, name: &str) -> Result<(), String> {
        catalog::package(name).ok_or("unknown voice package")?;
        let base = {
            let mut shared = self.lock();
            if shared
                .downloads
                .get(name)
                .is_some_and(|d| d.error.is_none())
            {
                return Err("the package is downloading".into());
            }
            shared.downloads.remove(name);
            shared
                .base
                .clone()
                .ok_or("the plugin is not configured yet")?
        };
        let target = voices_dir(&base).join(name);
        if target.exists() {
            fs::remove_dir_all(&target).map_err(|e| e.to_string())?;
        }
        self.lock().installed = installed(&base);
        Ok(())
    }
}

/// Unpacks `archive` (one top folder named `name`) into `dir/name`.
pub fn unpack(archive: &Path, dir: &Path, name: &str) -> Result<(), String> {
    let unpacking = dir.join(format!(".unpacking-{name}"));
    let _ = fs::remove_dir_all(&unpacking);
    fs::create_dir_all(&unpacking).map_err(|e| e.to_string())?;
    let file = fs::File::open(archive).map_err(|e| e.to_string())?;
    let mut tar = tar::Archive::new(bzip2::read::BzDecoder::new(file));
    for entry in tar.entries().map_err(|e| e.to_string())? {
        let mut entry = entry.map_err(|e| e.to_string())?;
        // `unpack_in` refuses a path that leaves the folder.
        if !entry.unpack_in(&unpacking).map_err(|e| e.to_string())? {
            let _ = fs::remove_dir_all(&unpacking);
            return Err("the archive has an unsafe path".into());
        }
    }
    let inner = unpacking.join(name);
    if !inner.is_dir() {
        let _ = fs::remove_dir_all(&unpacking);
        return Err(format!("the archive has no folder {name}"));
    }
    let target = dir.join(name);
    let _ = fs::remove_dir_all(&target);
    fs::rename(&inner, &target).map_err(|e| e.to_string())?;
    let _ = fs::remove_dir_all(&unpacking);
    fs::write(target.join(INSTALLED_MARK), b"").map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    fn tar_bz2(path: &Path, entries: &[(&str, &[u8])]) {
        let file = fs::File::create(path).unwrap();
        let encoder = bzip2::write::BzEncoder::new(file, bzip2::Compression::fast());
        let mut builder = tar::Builder::new(encoder);
        for (name, data) in entries {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            builder.append_data(&mut header, name, *data).unwrap();
        }
        builder.into_inner().unwrap().finish().unwrap();
    }

    #[test]
    fn an_archive_unpacks_into_its_folder_and_is_marked_installed() {
        let dir = base();
        let name = "vits-piper-pt_BR-faber-medium";
        let archive = dir.path().join("a.tar.bz2");
        tar_bz2(&archive, &[(&format!("{name}/tokens.txt"), b"a 1")]);
        let voices = voices_dir(dir.path());
        fs::create_dir_all(&voices).unwrap();
        unpack(&archive, &voices, name).unwrap();
        assert!(is_installed(dir.path(), name));
        assert_eq!(installed(dir.path()), vec![name.to_owned()]);
        let catalog = engine_catalog(dir.path(), &installed(dir.path()));
        let entry = &catalog["voices"]["piper:pt_BR-faber-medium"];
        assert_eq!(entry["engine"], "piper");
        assert!(entry["dir"].as_str().unwrap().ends_with(name));
    }

    #[test]
    fn an_archive_without_the_package_folder_is_refused() {
        let dir = base();
        let archive = dir.path().join("a.tar.bz2");
        tar_bz2(&archive, &[("other/tokens.txt", b"x")]);
        assert!(unpack(&archive, dir.path(), "pkg").is_err());
        assert!(!dir.path().join("pkg").exists());
    }

    #[test]
    fn the_service_appears_with_the_first_voice_and_hides_the_token() {
        let dir = base();
        let voices = Voices::default();
        assert_eq!(voices.services("tts")["services"], json!([]));
        {
            let mut shared = voices.lock();
            shared.base = Some(dir.path().into());
            shared.installed = vec!["kokoro-multi-lang-v1_0".into()];
            shared.engine = EngineStatus {
                status: "ready",
                port: 4000,
                token: "secret".into(),
                error: None,
            };
        }
        let services = voices.services("tts");
        let service = &services["services"][0];
        assert_eq!(service["kind"], "speech");
        assert_eq!(service["status"], "ready");
        // the node drops a service without an id
        assert_eq!(service["id"], "speech");
        assert!(service["voices"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["id"] == "kokoro:pf_dora"));
        assert!(!services.to_string().contains("secret"));
        assert!(!voices.catalog().to_string().contains("secret"));
        assert_eq!(voices.upstream()["token"], "secret");
    }

    #[test]
    fn an_idle_machine_refuses_the_upstream() {
        let voices = Voices::default();
        voices.lock().engine.status = "idle";
        assert_eq!(voices.upstream()["status"], "error");
    }

    #[test]
    fn downloads_need_a_known_package_and_a_configured_plugin() {
        let voices = Voices::default();
        assert!(voices.download("nope").is_err());
        assert!(voices.download("vits-piper-pt_BR-faber-medium").is_err());
    }

    #[test]
    fn the_engine_runs_from_a_copy_in_the_plugin_folder() {
        let dir = base();
        let built = dir.path().join("build/pom-tts-engine");
        fs::create_dir_all(built.parent().unwrap()).unwrap();
        fs::write(&built, b"one").unwrap();
        let staged = staged_engine(dir.path(), &built).unwrap();
        assert_eq!(staged, dir.path().join("engine/pom-tts-engine"));
        assert_eq!(fs::read(&staged).unwrap(), b"one");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&staged).unwrap().permissions().mode() & 0o111,
                0o111
            );
        }
        std::thread::sleep(Duration::from_millis(20));
        fs::write(&built, b"two!").unwrap();
        assert_eq!(
            fs::read(staged_engine(dir.path(), &built).unwrap()).unwrap(),
            b"two!"
        );
        assert_eq!(staged_engine(dir.path(), &staged).unwrap(), staged);
    }

    #[test]
    fn an_embedded_engine_is_written_once_into_the_plugin_folder() {
        let dir = base();
        let path = unpack_engine(dir.path(), b"engine").unwrap();
        assert_eq!(
            path,
            dir.path()
                .join("engine")
                .join(format!("pom-tts-engine{}", std::env::consts::EXE_SUFFIX))
        );
        assert_eq!(fs::read(&path).unwrap(), b"engine");
        let written = fs::metadata(&path).unwrap().modified().unwrap();
        std::thread::sleep(Duration::from_millis(20));
        unpack_engine(dir.path(), b"engine").unwrap();
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), written);
        unpack_engine(dir.path(), b"newer").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"newer");
    }
}
