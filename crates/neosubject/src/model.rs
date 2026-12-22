//! The optional models behind the precise finder: where they come from, and keeping them on this
//! computer.
//!
//! The plain NeoSet does not contain them. The person decides to download one, once, straight from
//! its author's own release page; from then on everything happens on this computer and no picture
//! ever leaves it. A copy of NeoSet with the models built in (such as the `neoset-studio-ai`
//! package) puts them in a system folder instead, where they are found the same way and never
//! downloaded again; see [`folders`].

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// A model that can be downloaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Model {
    /// The usual one.
    Precise,
    /// Four times as large and as slow, with slightly finer edges.
    Finest,
}

impl Model {
    pub const ALL: [Model; 2] = [Model::Precise, Model::Finest];

    /// The size of the download in bytes.
    pub fn bytes(self) -> u64 {
        match self {
            Model::Precise => 224_005_088,
            Model::Finest => 972_666_916,
        }
    }

    /// The download size as people say it, such as "224 MB".
    pub fn size_label(self) -> String {
        format!("{} MB", (self.bytes() + 500_000) / 1_000_000)
    }

    /// Where the author publishes it.
    pub fn url(self) -> &'static str {
        match self {
            Model::Precise => "https://github.com/ZhengPeng7/BiRefNet/releases/download/v1/BiRefNet-general-bb_swin_v1_tiny-epoch_232.onnx",
            Model::Finest => "https://github.com/ZhengPeng7/BiRefNet/releases/download/v1/BiRefNet-general-epoch_244.onnx",
        }
    }

    /// Whose work it is, for the download dialog and the credits.
    pub fn credit(self) -> &'static str {
        "BiRefNet by Peng Zheng and others, MIT license"
    }

    /// The SHA-256 of the file. Anything else is not used.
    fn sha256(self) -> &'static str {
        match self {
            Model::Precise => "5600024376f572a557870a5eb0afb1e5961636bef4e1e22132025467d0f03333",
            Model::Finest => "58f621f00f5d756097615970a88a791584600dcf7c45b18a0a6267535a1ebd3c",
        }
    }

    fn file_name(self) -> &'static str {
        match self {
            Model::Precise => "subject-precise.onnx",
            Model::Finest => "subject-finest.onnx",
        }
    }

    /// Where a download of the model goes, in the person's own [`folder`], whether or not it is
    /// there yet.
    pub fn path(self) -> Option<PathBuf> {
        folder().map(|f| f.join(self.file_name()))
    }

    /// The model's file on this computer: the first complete copy in [`folders`], downloaded or
    /// built in.
    pub fn found(self) -> Option<PathBuf> {
        folders()
            .into_iter()
            .map(|f| f.join(self.file_name()))
            .find(|p| std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() == self.bytes()))
    }

    /// Whether the model is on this computer.
    pub fn installed(self) -> bool {
        self.found().is_some()
    }

    /// Whether the model came with this copy of NeoSet (from a system folder) rather than being
    /// downloaded. Such a copy is not the person's to delete: it goes with the package that brought
    /// it.
    pub fn built_in(self) -> bool {
        self.found().is_some_and(|p| Some(p) != self.path())
    }

    /// How much of the model an interrupted download has already brought (0 to 1).
    pub fn part_done(self) -> f32 {
        let part = self.path().map(|p| p.with_extension("part"));
        part.and_then(|p| std::fs::metadata(p).ok()).map_or(0.0, |m| (m.len() as f64 / self.bytes() as f64) as f32).min(1.0)
    }

    /// Deletes the downloaded model, and any unfinished download of it, from this computer. A
    /// [built-in](Model::built_in) copy stays.
    pub fn remove(self) -> std::io::Result<()> {
        let Some(path) = self.path() else { return Ok(()) };
        for p in [path.with_extension("part"), path] {
            match std::fs::remove_file(p) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
        Ok(())
    }
}

/// The folder downloaded models are kept in: `$NEOSET_MODELS`, or `models` in NeoSet's data folder
/// (`$XDG_DATA_HOME/neoset`, `~/.local/share/neoset`, `%APPDATA%\neoset` or
/// `~/Library/Application Support/neoset`).
pub fn folder() -> Option<PathBuf> {
    user_folder(&env)
}

/// Every folder a model is looked for in, in order: the person's own [`folder`], then the folders
/// a copy of NeoSet with built-in models puts them in. On Linux and other Unix systems those are
/// `neoset/models` in each of `$XDG_DATA_DIRS` (`/usr/local/share` and `/usr/share` when it is not
/// set); everywhere, `share/neoset/models` beside the folder of the program itself (so
/// `/usr/share/neoset/models` for `/usr/bin/neoset`, or the same place inside an unpacked archive).
pub fn folders() -> Vec<PathBuf> {
    let exe = std::env::current_exe().ok();
    search_path(&env, exe.as_deref(), cfg!(all(unix, not(target_os = "macos"))))
}

fn env(k: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(k).filter(|v| !v.is_empty())
}

fn user_folder(var: &dyn Fn(&str) -> Option<std::ffi::OsString>) -> Option<PathBuf> {
    let var = |k: &str| var(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(f) = var("NEOSET_MODELS") {
        return Some(f);
    }
    let data = if cfg!(windows) {
        var("APPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        var("XDG_DATA_HOME").or_else(|| var("HOME").map(|h| h.join(".local/share")))
    };
    data.map(|d| d.join("neoset").join("models"))
}

/// [`folders`], from the environment `var`, the program's path `exe`, and whether the XDG system
/// data folders apply.
fn search_path(var: &dyn Fn(&str) -> Option<std::ffi::OsString>, exe: Option<&std::path::Path>, xdg: bool) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = user_folder(var).into_iter().collect();
    if xdg {
        let dirs = var("XDG_DATA_DIRS").filter(|v| !v.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
        // Relative entries are not allowed by the XDG rules, and would depend on where NeoSet starts.
        all.extend(std::env::split_paths(&dirs).filter(|d| d.is_absolute()).map(|d| d.join("neoset").join("models")));
    }
    if let Some(prefix) = exe.and_then(std::path::Path::parent).and_then(std::path::Path::parent) {
        all.push(prefix.join("share").join("neoset").join("models"));
    }
    let mut seen = std::collections::HashSet::new();
    all.retain(|f| seen.insert(f.clone()));
    all
}

/// Why a download did not finish.
#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error("there is no folder to keep the model in")]
    NoFolder,
    #[error("the download page cannot be reached ({0})")]
    Unreachable(String),
    #[error("the model could not be saved: {0}")]
    Disk(#[from] std::io::Error),
    #[error("the downloaded file is not the one that was expected, so it was deleted")]
    WrongFile,
}

/// Downloads `model`, going on where an earlier try stopped. `progress` is called with the share
/// done (0 to 1) and stops the download by returning `false`; what has arrived is kept for the next
/// try. Returns whether the model is now installed.
#[cfg(feature = "precise")]
pub fn download(model: Model, progress: &dyn Fn(f32) -> bool) -> Result<bool, DownloadError> {
    download_from(model.url(), model.bytes(), model.sha256(), &model.path().ok_or(DownloadError::NoFolder)?, progress)
}

#[cfg(feature = "precise")]
fn download_from(
    url: &str,
    bytes: u64,
    sha256: &str,
    path: &std::path::Path,
    progress: &dyn Fn(f32) -> bool,
) -> Result<bool, DownloadError> {
    use std::io::{Read, Write};

    use sha2::{Digest, Sha256};
    use ureq::tls::{RootCerts, TlsConfig};

    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = path.with_extension("part");
    let mut hash = Sha256::new();
    let mut done = 0u64;
    // What an earlier try left counts, once it has been read back into the checksum.
    if let Ok(mut f) = std::fs::File::open(&part) {
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
            done += n as u64;
        }
    }
    if done > bytes {
        std::fs::remove_file(&part)?;
        (hash, done) = (Sha256::new(), 0);
    }
    if done < bytes {
        // The system's own certificates, so that networks with a company certificate work too.
        let tls = TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build();
        let agent = ureq::Agent::new_with_config(
            ureq::Agent::config_builder().tls_config(tls).timeout_connect(Some(std::time::Duration::from_secs(30))).build(),
        );
        let mut ask = agent.get(url);
        if done > 0 {
            ask = ask.header("Range", format!("bytes={done}-"));
        }
        let unreachable = |e: ureq::Error| DownloadError::Unreachable(e.to_string());
        let mut answer = ask.call().map_err(unreachable)?;
        if done > 0 && answer.status() != 206 {
            // The server sends the whole file after all.
            (hash, done) = (Sha256::new(), 0);
        }
        let mut out = std::fs::OpenOptions::new().create(true).write(true).truncate(done == 0).append(false).open(&part)?;
        std::io::Seek::seek(&mut out, std::io::SeekFrom::Start(done))?;
        let mut body = answer.body_mut().as_reader();
        let mut buf = vec![0u8; 1 << 17];
        loop {
            if !progress((done as f64 / bytes as f64) as f32) {
                out.flush()?;
                return Ok(false);
            }
            let n = body.read(&mut buf).map_err(|e| DownloadError::Unreachable(e.to_string()))?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])?;
            hash.update(&buf[..n]);
            done += n as u64;
            if done > bytes {
                break;
            }
        }
        out.sync_all()?;
        if done < bytes {
            return Err(DownloadError::Unreachable("the connection was cut".into()));
        }
    }
    let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if done != bytes || got != sha256 {
        std::fs::remove_file(&part)?;
        return Err(DownloadError::WrongFile);
    }
    std::fs::rename(&part, path)?;
    progress(1.0);
    Ok(true)
}

#[cfg(test)]
mod search_tests {
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};

    use super::*;

    fn vars(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let pairs: Vec<(String, OsString)> = pairs.iter().map(|(k, v)| ((*k).to_owned(), OsString::from(v))).collect();
        move |k: &str| pairs.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
    }

    #[test]
    fn the_persons_own_folder_comes_before_the_built_in_ones() {
        let var = vars(&[("NEOSET_MODELS", "/home/a/models"), ("XDG_DATA_DIRS", "/opt/share:/usr/share")]);
        let got = search_path(&var, Some(Path::new("/usr/bin/neoset")), true);
        let want: Vec<PathBuf> =
            ["/home/a/models", "/opt/share/neoset/models", "/usr/share/neoset/models"].iter().map(PathBuf::from).collect();
        // The program's own share folder is /usr/share here too, and is listed once.
        assert_eq!(got, want);
    }

    #[test]
    fn without_xdg_data_dirs_the_usual_system_folders_are_searched() {
        let var = vars(&[("NEOSET_MODELS", "/m")]);
        let got = search_path(&var, None, true);
        assert!(got.contains(&PathBuf::from("/usr/share/neoset/models")));
        assert!(got.contains(&PathBuf::from("/usr/local/share/neoset/models")));
        assert_eq!(got[0], PathBuf::from("/m"));
    }

    #[test]
    fn relative_entries_and_other_systems_add_only_the_programs_own_folder() {
        let var = vars(&[("NEOSET_MODELS", "/m"), ("XDG_DATA_DIRS", "share:/usr/share")]);
        assert!(!search_path(&var, None, true).iter().any(|f| f.is_relative()));
        let got = search_path(&var, Some(Path::new("/opt/neoset/bin/neoset")), false);
        assert_eq!(got, vec![PathBuf::from("/m"), PathBuf::from("/opt/neoset/share/neoset/models")]);
    }
}

#[cfg(feature = "precise")]
#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::sync::{Arc, Mutex};

    use sha2::{Digest, Sha256};

    use super::*;

    /// A tiny file server that honours `Range` and cuts its first answer short.
    fn serve(file: Vec<u8>, cut: Option<usize>) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let url = format!("http://{}/model", listener.local_addr().expect("address"));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        std::thread::spawn(move || {
            let mut cut = cut;
            for conn in listener.incoming() {
                let Ok(mut conn) = conn else { continue };
                let mut from = 0usize;
                let mut range = String::new();
                for line in BufReader::new(conn.try_clone().expect("socket")).lines().map_while(Result::ok).take_while(|l| !l.is_empty()) {
                    if let Some((_, v)) = line.split_once("bytes=") {
                        range = v.to_owned();
                        from = v.trim_end_matches('-').parse().expect("a number");
                    }
                }
                log.lock().expect("log").push(range);
                let rest = &file[from..];
                let status = if from > 0 { "206 Partial Content" } else { "200 OK" };
                let _ = write!(conn, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", rest.len());
                let _ = conn.write_all(&rest[..cut.take().unwrap_or(rest.len()).min(rest.len())]);
            }
        });
        (url, asked)
    }

    fn sha(b: &[u8]) -> String {
        Sha256::digest(b).iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn a_download_that_was_cut_goes_on_where_it_stopped() {
        let file: Vec<u8> = (0..400_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let (url, asked) = serve(file.clone(), Some(150_000));
        let dir = std::env::temp_dir().join(format!("neosubject-{}-a", std::process::id()));
        let path = dir.join("m.onnx");
        let get = || download_from(&url, file.len() as u64, &sha(&file), &path, &|_| true);
        assert!(matches!(get(), Err(DownloadError::Unreachable(_))));
        assert!(!path.exists() && path.with_extension("part").exists());
        assert!(get().expect("second try"));
        assert_eq!(std::fs::read(&path).expect("file"), file);
        assert_eq!(asked.lock().expect("log").as_slice(), ["", "150000-"]);
        std::fs::remove_dir_all(dir).expect("clean up");
    }

    #[test]
    fn a_file_with_another_checksum_is_refused_and_deleted() {
        let file = vec![7u8; 90_000];
        let (url, _) = serve(file.clone(), None);
        let dir = std::env::temp_dir().join(format!("neosubject-{}-b", std::process::id()));
        let path = dir.join("m.onnx");
        assert!(matches!(download_from(&url, file.len() as u64, &sha(b"something else"), &path, &|_| true), Err(DownloadError::WrongFile)));
        assert!(!path.exists() && !path.with_extension("part").exists());
        std::fs::remove_dir_all(dir).expect("clean up");
    }

    #[test]
    fn stopping_a_download_keeps_what_has_arrived() {
        let file = vec![9u8; 900_000];
        let (url, _) = serve(file.clone(), None);
        let dir = std::env::temp_dir().join(format!("neosubject-{}-c", std::process::id()));
        let path = dir.join("m.onnx");
        assert!(!download_from(&url, file.len() as u64, &sha(&file), &path, &|p| p < 0.3).expect("stopped"));
        let kept = std::fs::metadata(path.with_extension("part")).expect("part").len();
        assert!(kept > 200_000 && kept < 900_000);
        std::fs::remove_dir_all(dir).expect("clean up");
    }
}
