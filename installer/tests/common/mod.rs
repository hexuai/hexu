//! A GitHub that serves the releases a test names.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    env, fs,
    io::{Read, Write},
    net::{SocketAddr, TcpListener},
    path::Path,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

pub struct MockGitHub {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MockGitHub {
    pub fn start(
        releases_by_repo: HashMap<String, Value>,
        latest_by_repo: HashMap<String, String>,
        files: HashMap<String, Vec<u8>>,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_srv = Arc::clone(&stop);
        let api_bodies: HashMap<String, Vec<u8>> = releases_by_repo
            .into_iter()
            .map(|(repo, val)| (repo, val.to_string().into_bytes()))
            .collect();

        let handle = thread::spawn(move || {
            while !stop_srv.load(Ordering::Relaxed) {
                let Ok((mut stream, _)) = listener.accept() else {
                    thread::sleep(Duration::from_millis(5));
                    continue;
                };
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut req = [0u8; 4096];
                let n = stream.read(&mut req).unwrap_or(0);
                let line = std::str::from_utf8(&req[..n])
                    .unwrap_or("")
                    .lines()
                    .next()
                    .unwrap_or("");
                let path = line.split_whitespace().nth(1).unwrap_or("");

                if let Some(rest) = path.strip_prefix("/repos/")
                    && let Some((repo, _)) = rest.split_once("/releases")
                    && let Some(api_body) = api_bodies.get(repo)
                {
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        api_body.len()
                    );
                    let _ = stream.write_all(header.as_bytes());
                    let _ = stream.write_all(api_body);
                } else if let Some(rest) = path.strip_prefix('/')
                    && let Some(repo) = rest.strip_suffix("/releases/latest")
                {
                    if let Some(tag) = latest_by_repo.get(repo) {
                        let resp = format!(
                            "HTTP/1.1 302 Found\r\nLocation: http://{addr}/{repo}/releases/tag/{tag}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        );
                        let _ = stream.write_all(resp.as_bytes());
                    } else {
                        let _ = stream.write_all(
                            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                    }
                } else if let Some(body) = files.get(path) {
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(header.as_bytes());
                    let _ = stream.write_all(body);
                } else {
                    let _ = stream.write_all(
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                }
            }
        });

        Self {
            addr,
            stop,
            handle: Some(handle),
        }
    }

    /// Serves one release for each `(repo, tag, asset, body)`.
    #[allow(dead_code, reason = "not every test file uses it")]
    pub fn serving(assets: &[(&str, &str, &str, &[u8])]) -> Self {
        let mut files = HashMap::new();
        let mut releases = HashMap::new();
        let mut latest = HashMap::new();
        for &(repo, tag, asset, body) in assets {
            add_asset(&mut files, repo, tag, asset, body.to_vec());
            releases.insert(
                repo.to_owned(),
                json!([{"tag_name": tag, "draft": false, "prerelease": false, "assets": [{"name": asset}]}]),
            );
            latest.insert(repo.to_owned(), tag.to_owned());
        }
        Self::start(releases, latest, files)
    }

    pub fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }
}

impl Drop for MockGitHub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = std::net::TcpStream::connect(self.addr);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn sha256_hex(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

pub fn add_asset(
    files: &mut HashMap<String, Vec<u8>>,
    repo: &str,
    tag: &str,
    name: &str,
    body: Vec<u8>,
) {
    let sum = sha256_hex(&body);
    files.insert(format!("/{repo}/releases/download/{tag}/{name}"), body);
    files.insert(
        format!("/{repo}/releases/download/{tag}/{name}.sha256"),
        format!("{sum}  {name}\n").into_bytes(),
    );
}

/// Compiles a stand-in program, so that one source serves Linux and Windows.
#[allow(dead_code, reason = "not every test file uses it")]
pub fn compile_program(dir: &Path, source: &str) -> Vec<u8> {
    let source_file = dir.join("fake.rs");
    let program = dir.join(format!("fake{}", env::consts::EXE_SUFFIX));
    fs::write(&source_file, source).unwrap();
    let status = Command::new(env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
        .args(["--edition", "2024", "-o"])
        .arg(&program)
        .arg(&source_file)
        .status()
        .unwrap();
    assert!(status.success(), "could not build the fake program");
    fs::read(program).unwrap()
}
