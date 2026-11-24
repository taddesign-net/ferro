//! Resumable, verified downloads of the files in the manifest. Bytes go to
//! `<dest>.part`; an interrupted download continues from there with an
//! HTTP `Range` request. The finished file is checked against its size and
//! sha256 before it is renamed into place, and a `<dest>.sha256` marker is
//! written so later starts need not hash it again.

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// A body being read, and the byte offset it starts at.
pub struct Opened {
    /// The response body.
    pub body: Box<dyn Read + Send>,
    /// Offset of the body's first byte in the file (0 when the source
    /// ignored the requested range).
    pub start: u64,
}

/// Where bytes come from.
pub trait Fetch {
    /// Open `url` from byte `offset`.
    fn open(&self, url: &str, offset: u64) -> Result<Opened, String>;
}

/// HTTP(S) with `Range` requests (follows redirects).
pub struct HttpFetch;

impl Fetch for HttpFetch {
    fn open(&self, url: &str, offset: u64) -> Result<Opened, String> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_connect(Some(std::time::Duration::from_secs(20)))
            .build()
            .into();
        let mut req = agent.get(url);
        if offset > 0 {
            req = req.header("range", format!("bytes={offset}-"));
        }
        let resp = req.call().map_err(|e| e.to_string())?;
        let status = resp.status().as_u16();
        let start = match status {
            206 => offset,
            200 => 0,
            _ => return Err(format!("HTTP {status}")),
        };
        Ok(Opened {
            body: Box::new(resp.into_body().into_reader()),
            start,
        })
    }
}

/// `file://` URLs (tests and offline mirrors).
pub struct FileFetch;

impl Fetch for FileFetch {
    fn open(&self, url: &str, offset: u64) -> Result<Opened, String> {
        let path = url
            .strip_prefix("file://")
            .ok_or_else(|| format!("not a file URL: {url}"))?;
        let mut f = File::open(path).map_err(|e| format!("{path}: {e}"))?;
        f.seek(SeekFrom::Start(offset)).map_err(|e| e.to_string())?;
        Ok(Opened {
            body: Box::new(f),
            start: offset,
        })
    }
}

/// The fetcher for `url`'s scheme.
pub fn fetch_for(url: &str) -> Box<dyn Fetch> {
    if url.starts_with("file://") {
        Box::new(FileFetch)
    } else {
        Box::new(HttpFetch)
    }
}

/// One file to download.
#[derive(Debug, Clone, Copy)]
pub struct Target<'a> {
    /// Source URL.
    pub url: &'a str,
    /// Exact size, bytes.
    pub size: u64,
    /// Expected lower-case hex sha256.
    pub sha256: &'a str,
    /// Final path.
    pub dest: &'a Path,
}

/// Progress reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    /// Bytes on disk so far of `total`.
    Bytes {
        /// Bytes written (including a resumed part).
        done: u64,
        /// File size.
        total: u64,
    },
    /// All bytes are in; checking the sha256.
    Verifying,
}

/// Why a download did not finish.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadError {
    /// Not enough disk space: bytes needed and free.
    NoSpace {
        /// Bytes still to write plus a 1 GB margin.
        need: u64,
        /// Bytes free.
        free: u64,
    },
    /// The user stopped it; the part is kept for a later resume.
    Cancelled,
    /// The source failed after retries.
    Network(String),
    /// The file has the wrong size (the part is removed).
    Size {
        /// Bytes received.
        got: u64,
        /// Bytes expected.
        want: u64,
    },
    /// The sha256 does not match (the part is removed).
    Checksum,
    /// A local file error.
    Io(String),
}

impl std::fmt::Display for DownloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use super::probe::size_text;
        match self {
            DownloadError::NoSpace { need, free } => write!(
                f,
                "Not enough disk space: {} needed, {} free.",
                size_text(*need),
                size_text(*free)
            ),
            DownloadError::Cancelled => write!(f, "Paused. It continues where it stopped."),
            DownloadError::Network(m) => write!(f, "The download failed: {m}"),
            DownloadError::Size { got, want } => {
                write!(f, "The file has the wrong size ({got} of {want} bytes).")
            }
            DownloadError::Checksum => write!(
                f,
                "The file does not match its checksum and was deleted. Try again."
            ),
            DownloadError::Io(m) => write!(f, "Could not write the file: {m}"),
        }
    }
}

/// Automatic resumes after a dropped connection.
const RETRIES: usize = 3;
const CHUNK: usize = 1 << 20;

fn with_suffix(p: &Path, s: &str) -> PathBuf {
    let mut o = p.as_os_str().to_os_string();
    o.push(s);
    PathBuf::from(o)
}

/// The partial file of `dest`.
pub fn part_path(dest: &Path) -> PathBuf {
    with_suffix(dest, ".part")
}

fn marker_path(dest: &Path) -> PathBuf {
    with_suffix(dest, ".sha256")
}

/// Whether `dest` is a finished, verified download of `size` bytes with
/// `sha256` (checks the size and the marker; does not hash).
pub fn is_installed(dest: &Path, size: u64, sha256: &str) -> bool {
    dest.metadata().is_ok_and(|m| m.len() == size)
        && std::fs::read_to_string(marker_path(dest)).is_ok_and(|t| t.trim() == sha256)
}

/// Bytes already in the part file of `dest`.
pub fn resumable_bytes(dest: &Path) -> u64 {
    part_path(dest).metadata().map(|m| m.len()).unwrap_or(0)
}

/// Lower-case hex sha256 of the file at `p`.
pub fn sha256_file(p: &Path) -> Result<String, String> {
    let mut f = File::open(p).map_err(|e| e.to_string())?;
    let mut ctx = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buf = vec![0u8; CHUNK];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        ctx.update(&buf[..n]);
    }
    Ok(ctx
        .finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Download `t` with `fetch`, resuming a part left by an earlier run.
/// `free` is the free disk space (`None`: unknown). `on` gets progress and
/// returns false to stop.
pub fn download(
    fetch: &dyn Fetch,
    t: &Target,
    free: Option<u64>,
    on: &mut dyn FnMut(Progress) -> bool,
) -> Result<(), DownloadError> {
    if is_installed(t.dest, t.size, t.sha256) {
        return Ok(());
    }
    if let Some(d) = t.dest.parent() {
        std::fs::create_dir_all(d).map_err(|e| DownloadError::Io(e.to_string()))?;
    }
    let part = part_path(t.dest);
    let mut have = resumable_bytes(t.dest);
    if have > t.size {
        have = 0;
    }
    if let Some(free) = free {
        let need = (t.size - have).saturating_add(super::manifest::GB);
        if free < need {
            return Err(DownloadError::NoSpace { need, free });
        }
    }
    let io = |e: std::io::Error| DownloadError::Io(e.to_string());
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&part)
        .map_err(io)?;
    file.set_len(have).map_err(io)?;
    let mut failures = 0;
    let mut buf = vec![0u8; CHUNK];
    while have < t.size {
        if !on(Progress::Bytes {
            done: have,
            total: t.size,
        }) {
            return Err(DownloadError::Cancelled);
        }
        let opened = match fetch.open(t.url, have) {
            Ok(o) => o,
            Err(m) => {
                failures += 1;
                if failures > RETRIES {
                    return Err(DownloadError::Network(m));
                }
                continue;
            }
        };
        if opened.start != have {
            have = opened.start.min(have);
            file.set_len(have).map_err(io)?;
        }
        file.seek(SeekFrom::Start(have)).map_err(io)?;
        let mut body = opened.body;
        let mut dropped: Option<String> = None;
        loop {
            match body.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    let n = n.min((t.size - have) as usize);
                    file.write_all(&buf[..n]).map_err(io)?;
                    have += n as u64;
                    if have >= t.size {
                        break;
                    }
                    if !on(Progress::Bytes {
                        done: have,
                        total: t.size,
                    }) {
                        file.flush().map_err(io)?;
                        return Err(DownloadError::Cancelled);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => {
                    dropped = Some(e.to_string());
                    break;
                }
            }
        }
        file.flush().map_err(io)?;
        if have < t.size {
            failures += 1;
            if failures > RETRIES {
                return Err(DownloadError::Network(
                    dropped.unwrap_or_else(|| "the connection closed early".into()),
                ));
            }
        }
    }
    drop(file);
    on(Progress::Verifying);
    let got = part.metadata().map(|m| m.len()).unwrap_or(0);
    if got != t.size {
        let _ = std::fs::remove_file(&part);
        return Err(DownloadError::Size { got, want: t.size });
    }
    let sum = sha256_file(&part).map_err(DownloadError::Io)?;
    if sum != t.sha256 {
        let _ = std::fs::remove_file(&part);
        return Err(DownloadError::Checksum);
    }
    std::fs::rename(&part, t.dest).map_err(io)?;
    std::fs::write(marker_path(t.dest), t.sha256).map_err(io)?;
    Ok(())
}

/// Remove a finished download, its marker and any part.
pub fn remove(dest: &Path) {
    for p in [dest.to_path_buf(), marker_path(dest), part_path(dest)] {
        let _ = std::fs::remove_file(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ferro-dl-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A deterministic 3 MB + 17 bytes source file, its URL and sha256.
    fn source(dir: &Path) -> (String, Vec<u8>, String) {
        let data: Vec<u8> = (0..(3 * CHUNK + 17))
            .map(|i| (i * 31 % 251) as u8)
            .collect();
        let p = dir.join("src.bin");
        std::fs::write(&p, &data).unwrap();
        let sum = sha256_file(&p).unwrap();
        (format!("file://{}", p.display()), data, sum)
    }

    fn target<'a>(url: &'a str, data: &[u8], sum: &'a str, dest: &'a Path) -> Target<'a> {
        Target {
            url,
            size: data.len() as u64,
            sha256: sum,
            dest,
        }
    }

    #[test]
    fn sha256_known_vectors() {
        let d = scratch("sha");
        let p = d.join("abc");
        std::fs::write(&p, b"abc").unwrap();
        assert_eq!(
            sha256_file(&p).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        std::fs::write(&p, b"").unwrap();
        assert_eq!(
            sha256_file(&p).unwrap(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn downloads_verifies_and_marks() {
        let d = scratch("full");
        let (url, data, sum) = source(&d);
        let dest = d.join("models/m.gguf");
        let mut last = None;
        download(
            &FileFetch,
            &target(&url, &data, &sum, &dest),
            None,
            &mut |p| {
                last = Some(p);
                true
            },
        )
        .unwrap();
        assert_eq!(last, Some(Progress::Verifying));
        assert_eq!(std::fs::read(&dest).unwrap(), data);
        assert!(!part_path(&dest).exists());
        assert!(is_installed(&dest, data.len() as u64, &sum));
        // A second run is a no-op (the marker is trusted).
        let opened = Cell::new(0);
        struct Never<'a>(&'a Cell<i32>);
        impl Fetch for Never<'_> {
            fn open(&self, _: &str, _: u64) -> Result<Opened, String> {
                self.0.set(self.0.get() + 1);
                Err("should not fetch".into())
            }
        }
        download(
            &Never(&opened),
            &target(&url, &data, &sum, &dest),
            None,
            &mut |_| true,
        )
        .unwrap();
        assert_eq!(opened.get(), 0);
        remove(&dest);
        assert!(!dest.exists() && !is_installed(&dest, data.len() as u64, &sum));
    }

    /// Counts where each request starts.
    struct Spy<'a, F: Fetch> {
        inner: F,
        offsets: &'a RefCell<Vec<u64>>,
    }
    impl<F: Fetch> Fetch for Spy<'_, F> {
        fn open(&self, url: &str, offset: u64) -> Result<Opened, String> {
            self.offsets.borrow_mut().push(offset);
            self.inner.open(url, offset)
        }
    }

    #[test]
    fn resumes_from_a_part_file() {
        let d = scratch("resume");
        let (url, data, sum) = source(&d);
        let dest = d.join("m.gguf");
        let half = data.len() / 2;
        std::fs::write(part_path(&dest), &data[..half]).unwrap();
        assert_eq!(resumable_bytes(&dest), half as u64);
        let offsets = RefCell::new(Vec::new());
        let spy = Spy {
            inner: FileFetch,
            offsets: &offsets,
        };
        download(&spy, &target(&url, &data, &sum, &dest), None, &mut |_| true).unwrap();
        assert_eq!(*offsets.borrow(), vec![half as u64]);
        assert_eq!(std::fs::read(&dest).unwrap(), data);
    }

    /// The first body breaks after `cut` bytes; later opens work.
    struct Flaky {
        cut: usize,
        broke: Cell<bool>,
    }
    struct Broken {
        inner: File,
        left: usize,
    }
    impl Read for Broken {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            if self.left == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::ConnectionReset,
                    "reset",
                ));
            }
            let n = b.len().min(self.left);
            let n = self.inner.read(&mut b[..n])?;
            self.left -= n;
            Ok(n)
        }
    }
    impl Fetch for Flaky {
        fn open(&self, url: &str, offset: u64) -> Result<Opened, String> {
            let o = FileFetch.open(url, offset)?;
            if self.broke.replace(true) {
                return Ok(o);
            }
            let path = url.trim_start_matches("file://");
            let mut f = File::open(path).map_err(|e| e.to_string())?;
            f.seek(SeekFrom::Start(offset)).map_err(|e| e.to_string())?;
            Ok(Opened {
                body: Box::new(Broken {
                    inner: f,
                    left: self.cut,
                }),
                start: offset,
            })
        }
    }

    #[test]
    fn a_dropped_connection_resumes_by_itself() {
        let d = scratch("flaky");
        let (url, data, sum) = source(&d);
        let dest = d.join("m.gguf");
        let offsets = RefCell::new(Vec::new());
        let spy = Spy {
            inner: Flaky {
                cut: CHUNK + 5,
                broke: Cell::new(false),
            },
            offsets: &offsets,
        };
        download(&spy, &target(&url, &data, &sum, &dest), None, &mut |_| true).unwrap();
        assert_eq!(*offsets.borrow(), vec![0, (CHUNK + 5) as u64]);
        assert_eq!(std::fs::read(&dest).unwrap(), data);
    }

    #[test]
    fn a_source_that_ignores_ranges_restarts_from_zero() {
        struct NoRange;
        impl Fetch for NoRange {
            fn open(&self, url: &str, _: u64) -> Result<Opened, String> {
                FileFetch.open(url, 0)
            }
        }
        let d = scratch("norange");
        let (url, data, sum) = source(&d);
        let dest = d.join("m.gguf");
        std::fs::write(part_path(&dest), b"garbage that is not the file").unwrap();
        download(
            &NoRange,
            &target(&url, &data, &sum, &dest),
            None,
            &mut |_| true,
        )
        .unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), data);
    }

    #[test]
    fn a_bad_checksum_deletes_the_part() {
        let d = scratch("badsum");
        let (url, data, _) = source(&d);
        let dest = d.join("m.gguf");
        let wrong = "0".repeat(64);
        let r = download(
            &FileFetch,
            &target(&url, &data, &wrong, &dest),
            None,
            &mut |_| true,
        );
        assert_eq!(r, Err(DownloadError::Checksum));
        assert!(!dest.exists() && !part_path(&dest).exists());
        // A part longer than the file is thrown away, not trusted.
        let (url, data, sum) = source(&d);
        let mut long = data.clone();
        long.extend_from_slice(b"extra");
        std::fs::write(part_path(&dest), &long).unwrap();
        download(
            &FileFetch,
            &target(&url, &data, &sum, &dest),
            None,
            &mut |_| true,
        )
        .unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), data);
    }

    #[test]
    fn short_source_size_error_and_network_error() {
        let d = scratch("short");
        let (url, data, sum) = source(&d);
        let dest = d.join("m.gguf");
        let mut t = target(&url, &data, &sum, &dest);
        let bigger = data.len() as u64 + 10;
        t.size = bigger;
        let r = download(&FileFetch, &t, None, &mut |_| true);
        assert!(matches!(r, Err(DownloadError::Network(_))), "{r:?}");
        assert!(part_path(&dest).exists(), "kept for a resume");
        remove(&dest);
        let missing = format!("file://{}", d.join("missing.bin").display());
        let t = target(&missing, &data, &sum, &dest);
        assert!(matches!(
            download(&FileFetch, &t, None, &mut |_| true),
            Err(DownloadError::Network(_))
        ));
    }

    #[test]
    fn no_space_and_cancel() {
        let d = scratch("space");
        let (url, data, sum) = source(&d);
        let dest = d.join("m.gguf");
        let t = target(&url, &data, &sum, &dest);
        let need = data.len() as u64 + crate::local_ai::manifest::GB;
        assert_eq!(
            download(&FileFetch, &t, Some(need - 1), &mut |_| true),
            Err(DownloadError::NoSpace {
                need,
                free: need - 1
            })
        );
        download(&FileFetch, &t, Some(need), &mut |_| true).unwrap();
        remove(&dest);
        // Stop after the first chunk: the part stays for a resume.
        let mut calls = 0;
        let r = download(&FileFetch, &t, None, &mut |_| {
            calls += 1;
            calls < 2
        });
        assert_eq!(r, Err(DownloadError::Cancelled));
        assert_eq!(resumable_bytes(&dest), CHUNK as u64);
        assert!(DownloadError::Cancelled.to_string().contains("continues"));
    }

    /// `HttpFetch` against a one-thread HTTP server on 127.0.0.1 that
    /// honours `Range` (no outside network).
    #[test]
    fn http_range_resume_on_loopback() {
        use std::io::BufRead;
        let d = scratch("http");
        let (_, data, sum) = source(&d);
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let served = data.clone();
        let server = std::thread::spawn(move || {
            let mut ranges = Vec::new();
            for _ in 0..1 {
                let (mut s, _) = listener.accept().unwrap();
                let mut r = std::io::BufReader::new(s.try_clone().unwrap());
                let mut start = 0usize;
                loop {
                    let mut line = String::new();
                    if r.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                        break;
                    }
                    let l = line.to_ascii_lowercase();
                    if let Some(v) = l.strip_prefix("range: bytes=") {
                        start = v.trim().trim_end_matches('-').parse().unwrap();
                    }
                }
                ranges.push(start);
                let body = &served[start..];
                let head = if start > 0 {
                    format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nConnection: close\r\n\r\n",
                        body.len(),
                        start,
                        served.len() - 1,
                        served.len()
                    )
                } else {
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    )
                };
                s.write_all(head.as_bytes()).unwrap();
                s.write_all(body).unwrap();
            }
            ranges
        });
        let dest = d.join("m.gguf");
        let third = data.len() / 3;
        std::fs::write(part_path(&dest), &data[..third]).unwrap();
        let url = format!("http://127.0.0.1:{port}/m.gguf");
        download(
            &HttpFetch,
            &target(&url, &data, &sum, &dest),
            None,
            &mut |_| true,
        )
        .unwrap();
        assert_eq!(server.join().unwrap(), vec![third]);
        assert_eq!(std::fs::read(&dest).unwrap(), data);
    }
}
