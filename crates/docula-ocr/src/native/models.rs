//! The model files: where they come from, where they are kept, and the check that they are the right ones.

use crate::error::OcrError;
use docula_core::DoculaConfig;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Environment variable naming the model directory; it wins over the per-user cache directory.
pub const MODEL_DIR_VARIABLE: &str = "DOCULA_OCR_MODELS";

/// One pinned file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelFile {
    /// Name in the model directory.
    pub name: &'static str,
    /// Download address, pinned to one revision.
    pub url: &'static str,
    /// SHA-256 of the content, in lower-case hexadecimal.
    pub sha256: &'static str,
}

/// PP-OCRv6 small text detector (PaddlePaddle, Apache-2.0, 9.9 MB).
pub const DETECTOR: ModelFile = ModelFile {
    name: "ppocrv6-small-det.onnx",
    url: "https://huggingface.co/PaddlePaddle/PP-OCRv6_small_det_onnx/resolve/28fe5895c24fd108c19eb3e8479f4ab385fbfc62/inference.onnx",
    sha256: "d73e0058b7a8086bbd57f3d10b8bcd4ff95363f67e06e2762b5e814fe9c9410e",
};

/// PP-OCRv6 small text recogniser (PaddlePaddle, Apache-2.0, 21.2 MB).
pub const RECOGNIZER: ModelFile = ModelFile {
    name: "ppocrv6-small-rec.onnx",
    url: "https://huggingface.co/PaddlePaddle/PP-OCRv6_small_rec_onnx/resolve/b8f84f0b80c529de40b4fbb3544b84fa7233a513/inference.onnx",
    sha256: "5435fd747c9e0efe15a96d0b378d5bd157e9492ed8fd80edf08f30d02fa24634",
};

/// Configuration of the recogniser, which holds its alphabet.
pub const ALPHABET: ModelFile = ModelFile {
    name: "ppocrv6-small-rec.yml",
    url: "https://huggingface.co/PaddlePaddle/PP-OCRv6_small_rec_onnx/resolve/b8f84f0b80c529de40b4fbb3544b84fa7233a513/inference.yml",
    sha256: "ab078671bb49f06228eadccd34f1bb501e157f7a047095ffb943ba81512c77d1",
};

/// A directory holding the model files.
///
/// Nothing is fetched unless [`ModelStore::download`] is called; reading a model only ever touches the disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelStore {
    dir: PathBuf,
}

impl ModelStore {
    /// Origin and licence of the files, to show or ship wherever they are redistributed.
    pub const ATTRIBUTION: &str = "PP-OCRv6 small text detection and recognition models by the PaddleOCR \
        authors (PaddlePaddle), https://github.com/PaddlePaddle/PaddleOCR, Apache License 2.0 \
        (https://www.apache.org/licenses/LICENSE-2.0), used unmodified.";

    /// Every file the engine needs.
    pub const FILES: [ModelFile; 3] = [DETECTOR, RECOGNIZER, ALPHABET];

    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// The directory of `[ocr] model_dir`, or else [`ModelStore::default_dir`].
    ///
    /// # Errors
    /// [`OcrError::ModelNotFound`] when neither is known.
    pub fn from_config(config: &DoculaConfig) -> Result<Self, OcrError> {
        match &config.ocr.model_dir {
            Some(dir) => Ok(Self::new(dir)),
            None => Self::default_dir(),
        }
    }

    /// `$DOCULA_OCR_MODELS`, or `docula/ocr` in the user's cache directory.
    ///
    /// # Errors
    /// [`OcrError::ModelNotFound`] when the environment names no such directory.
    pub fn default_dir() -> Result<Self, OcrError> {
        default_dir_from(|name| std::env::var_os(name).map(PathBuf::from))
            .map(Self::new)
            .ok_or_else(|| OcrError::ModelNotFound {
                path: PathBuf::from("docula/ocr"),
                reason: format!("no cache directory for this user; set {MODEL_DIR_VARIABLE}"),
            })
    }

    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Downloads the files that are missing or damaged, checks them, and returns the names it fetched.
    ///
    /// Nothing in this crate calls it; only a caller who wants the download does. It runs the system's `curl`,
    /// because the usual Rust TLS stacks (`ring`, `aws-lc-rs`) contain C. Windows 10 and later and macOS have
    /// `curl`; small Linux images often do not. Use [`ModelStore::download_with`] there, or put the
    /// [`ModelStore::FILES`] into the directory under their `name`s. A connection that is not made within 30
    /// seconds, or that stalls for a minute, is retried three times and then given up.
    ///
    /// # Errors
    /// [`OcrError::ModelDownload`] when `curl` is missing or fails, [`OcrError::ModelCorrupt`] when the
    /// content is not the pinned one (nothing is installed then).
    pub fn download(&self) -> Result<Vec<&'static str>, OcrError> {
        self.download_with(fetch_with_curl)
    }

    /// Like [`ModelStore::download`] with the caller's own HTTP client: `fetch` gets an address and the file to
    /// write its content to. The content is checked against the pinned SHA-256 whatever `fetch` does.
    ///
    /// # Errors
    /// [`OcrError::ModelDownload`] with the reason `fetch` returned, [`OcrError::ModelCorrupt`] when the content
    /// is not the pinned one.
    pub fn download_with(
        &self,
        fetch: impl Fn(&str, &Path) -> Result<(), String>,
    ) -> Result<Vec<&'static str>, OcrError> {
        self.install(Self::FILES.iter(), fetch)
    }

    fn install<'a>(
        &self,
        files: impl Iterator<Item = &'a ModelFile>,
        fetch: impl Fn(&str, &Path) -> Result<(), String>,
    ) -> Result<Vec<&'static str>, OcrError> {
        fs::create_dir_all(&self.dir)?;
        let mut fetched = Vec::new();
        for file in files {
            if self.read(file).is_ok() {
                continue;
            }
            let partial = PartialFile::create(&self.dir, file.name)?;
            fetch(file.url, &partial.path).map_err(|reason| OcrError::ModelDownload {
                url: file.url.to_string(),
                reason,
            })?;
            read_checked(&partial.path, file)?;
            partial.install(&self.dir.join(file.name))?;
            fetched.push(file.name);
        }
        Ok(fetched)
    }

    /// Checks that every file is present and is the pinned one.
    ///
    /// # Errors
    /// [`OcrError::ModelNotFound`] or [`OcrError::ModelCorrupt`] for the first file that is not.
    pub fn verify(&self) -> Result<(), OcrError> {
        Self::FILES
            .iter()
            .try_for_each(|file| self.read(file).map(drop))
    }

    /// The content of a file, checked against its SHA-256.
    pub(super) fn read(&self, file: &ModelFile) -> Result<Vec<u8>, OcrError> {
        read_checked(&self.dir.join(file.name), file)
    }
}

/// The file a download is written to. No other download uses it, and it is removed unless it was installed.
struct PartialFile {
    path: PathBuf,
    installed: bool,
}

impl PartialFile {
    fn create(dir: &Path, name: &str) -> std::io::Result<Self> {
        let mut attempt = 0;
        loop {
            let path = dir.join(format!("{name}.{}.{attempt}.part", std::process::id()));
            // Fails when the file exists, so whoever creates it owns it.
            match fs::File::create_new(&path) {
                Ok(_) => {
                    return Ok(Self {
                        path,
                        installed: false,
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => attempt += 1,
                Err(error) => return Err(error),
            }
        }
    }

    fn install(mut self, target: &Path) -> std::io::Result<()> {
        fs::rename(&self.path, target)?;
        self.installed = true;
        Ok(())
    }
}

impl Drop for PartialFile {
    fn drop(&mut self) {
        if !self.installed {
            // The failure of the download is what matters; a leftover partial file is never loaded.
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn read_checked(path: &Path, file: &ModelFile) -> Result<Vec<u8>, OcrError> {
    let content = fs::read(path).map_err(|error| OcrError::ModelNotFound {
        path: path.to_path_buf(),
        reason: format!("{error}; run `docula ocr-models download` or call ModelStore::download"),
    })?;
    let actual: String = Sha256::digest(&content)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if actual != file.sha256 {
        return Err(OcrError::ModelCorrupt {
            path: path.to_path_buf(),
            expected: file.sha256.to_string(),
            actual,
        });
    }
    Ok(content)
}

fn default_dir_from(variable: impl Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    let set = |name| variable(name).filter(|path| !path.as_os_str().is_empty());
    set(MODEL_DIR_VARIABLE).or_else(|| {
        set("XDG_CACHE_HOME")
            .or_else(|| set("LOCALAPPDATA"))
            .or_else(|| set("HOME").map(|home| home.join(".cache")))
            .map(|cache| cache.join("docula").join("ocr"))
    })
}

/// When `curl` gives up, so that a dead connection cannot hold a program for ever. There is no limit on the
/// whole transfer: a slow line may take as long as it needs.
#[derive(Clone, Copy, Debug)]
struct CurlLimits {
    /// Seconds for the connection, TLS included.
    connect_seconds: u32,
    /// Seconds during which less than 1 kB/s arrives.
    stall_seconds: u32,
    retries: u32,
}

impl CurlLimits {
    const DEFAULT: Self = Self {
        connect_seconds: 30,
        stall_seconds: 60,
        retries: 3,
    };
}

fn fetch_with_curl(url: &str, target: &Path) -> Result<(), String> {
    fetch_with("curl", CurlLimits::DEFAULT, url, target)
}

fn fetch_with(program: &str, limits: CurlLimits, url: &str, target: &Path) -> Result<(), String> {
    // `-q` first: ignore the user's curlrc. HTTPS only, also after a redirect.
    let output = Command::new(program)
        .args(["-q", "--fail", "--location", "--silent", "--show-error"])
        .args(["--proto", "=https", "--proto-redir", "=https"])
        .args(["--connect-timeout", &limits.connect_seconds.to_string()])
        .args(["--speed-limit", "1000"])
        .args(["--speed-time", &limits.stall_seconds.to_string()])
        .args(["--retry", &limits.retries.to_string()])
        .arg("--output")
        .arg(target)
        .arg(url)
        .output()
        .map_err(|error| {
            format!("cannot run {program}: {error}; install it, or save the file yourself as described in docs/05")
        })?;
    if output.status.success() {
        return Ok(());
    }
    Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;
    use std::cell::Cell;
    use std::net::TcpListener;
    use std::sync::{Barrier, Mutex};

    /// The digest is that of "abc".
    const SAMPLE: ModelFile = ModelFile {
        name: "sample.bin",
        url: "https://models.invalid/sample.bin",
        sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
    };

    #[test]
    fn installs_once_and_then_works_offline() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = ModelStore::new(dir.path().join("nested"));
        let calls = Cell::new(0);
        let fetch = |url: &str, target: &Path| {
            calls.set(calls.get() + 1);
            assert_eq!(url, SAMPLE.url);
            fs::write(target, "abc").map_err(|e| e.to_string())
        };
        assert_eq!(
            store.install([SAMPLE].iter(), fetch).expect("install"),
            ["sample.bin"]
        );
        assert!(
            store
                .install([SAMPLE].iter(), fetch)
                .expect("again")
                .is_empty()
        );
        assert_eq!(calls.get(), 1);
        assert_eq!(store.read(&SAMPLE).expect("read"), b"abc");
    }

    #[rstest]
    #[case::wrong_content(Ok("abd"))]
    #[case::no_network(Err("offline"))]
    fn a_failed_download_installs_nothing(#[case] answer: Result<&'static str, &'static str>) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = ModelStore::new(dir.path());
        let result = store.install([SAMPLE].iter(), |_, target| {
            fs::write(target, answer?).map_err(|e| e.to_string())
        });
        match answer {
            Ok(_) => assert!(matches!(result, Err(OcrError::ModelCorrupt { .. }))),
            Err(_) => assert!(matches!(result, Err(OcrError::ModelDownload { .. }))),
        }
        assert_eq!(fs::read_dir(dir.path()).expect("list").count(), 0);
    }

    /// Two downloads of one process at the same time, as from two threads of a server.
    #[test]
    fn concurrent_downloads_do_not_share_a_partial_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = ModelStore::new(dir.path());
        let both_started = Barrier::new(2);
        let targets = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| {
                    let fetched = store.install([SAMPLE].iter(), |_, target| {
                        both_started.wait();
                        targets.lock().expect("lock").push(target.to_path_buf());
                        fs::write(target, "abc").map_err(|e| e.to_string())
                    });
                    assert_eq!(fetched.expect("install"), ["sample.bin"]);
                });
            }
        });
        let targets = targets.into_inner().expect("lock");
        assert_ne!(targets[0], targets[1]);
        let left: Vec<_> = fs::read_dir(dir.path())
            .expect("list")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert_eq!(left, [SAMPLE.name]);
    }

    #[test]
    fn a_server_that_never_answers_is_given_up() {
        // The connection is made, but nobody answers the TLS greeting.
        let server = TcpListener::bind("127.0.0.1:0").expect("bind");
        let url = format!("https://{}/model", server.local_addr().expect("address"));
        let dir = tempfile::tempdir().expect("tempdir");
        let limits = CurlLimits {
            connect_seconds: 1,
            stall_seconds: 1,
            retries: 0,
        };
        let error = fetch_with("curl", limits, &url, &dir.path().join("x")).unwrap_err();
        assert!(error.contains("(28)"), "curl's code for a timeout: {error}");
    }

    #[test]
    fn a_missing_curl_is_an_error_that_says_what_to_do() {
        let dir = tempfile::tempdir().expect("tempdir");
        let target = dir.path().join("x");
        let error =
            fetch_with("no-such-curl", CurlLimits::DEFAULT, SAMPLE.url, &target).unwrap_err();
        assert!(error.contains("cannot run no-such-curl"), "{error}");
        assert!(error.contains("docs/05"), "{error}");
    }

    #[test]
    fn a_damaged_file_is_fetched_again() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = ModelStore::new(dir.path());
        fs::write(dir.path().join(SAMPLE.name), "damaged").expect("write");
        assert!(matches!(
            store.read(&SAMPLE),
            Err(OcrError::ModelCorrupt { .. })
        ));
        let fetched = store.install([SAMPLE].iter(), |_, target| {
            fs::write(target, "abc").map_err(|e| e.to_string())
        });
        assert_eq!(fetched.expect("install"), ["sample.bin"]);
    }

    #[test]
    fn an_empty_directory_does_not_verify() {
        let dir = tempfile::tempdir().expect("tempdir");
        let result = ModelStore::new(dir.path()).verify();
        assert!(matches!(result, Err(OcrError::ModelNotFound { .. })));
    }

    #[rstest]
    #[case::explicit(&[("DOCULA_OCR_MODELS", "/m"), ("HOME", "/h")], Some("/m"))]
    #[case::empty_counts_as_unset(&[("DOCULA_OCR_MODELS", ""), ("HOME", "/h")], Some("/h/.cache/docula/ocr"))]
    #[case::xdg(&[("XDG_CACHE_HOME", "/x"), ("HOME", "/h")], Some("/x/docula/ocr"))]
    #[case::windows(&[("LOCALAPPDATA", "/l")], Some("/l/docula/ocr"))]
    #[case::unknown(&[], None)]
    fn finds_the_default_directory(#[case] set: &[(&str, &str)], #[case] expected: Option<&str>) {
        let found = default_dir_from(|name| {
            set.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| PathBuf::from(value))
        });
        assert_eq!(found, expected.map(PathBuf::from));
    }

    #[test]
    fn the_configured_directory_wins() {
        let config = DoculaConfig::builder()
            .with_ocr_model_dir("/models")
            .build()
            .expect("config");
        assert_eq!(
            ModelStore::from_config(&config).expect("store").dir(),
            Path::new("/models")
        );
    }
}
