//! `inkpress serve`: the site on this computer, rebuilt whenever a file changes.

use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, SystemTime};

use crate::site::{self, BuildOptions, Files};

#[derive(Default)]
struct State {
    version: u64,
    files: Files,
    problem: Option<String>,
}

type Shared = Arc<(Mutex<State>, Condvar)>;

/// Sizes and times of every file that goes into the site. Comparing two of these is
/// how changes are noticed, which works the same on every system.
fn fingerprint(root: &Path) -> Vec<(PathBuf, u64, Option<SystemTime>)> {
    fn add(p: &Path, out: &mut Vec<(PathBuf, u64, Option<SystemTime>)>) {
        let Ok(m) = fs::metadata(p) else { return };
        if m.is_dir() {
            for e in fs::read_dir(p).into_iter().flatten().flatten() {
                add(&e.path(), out);
            }
        } else {
            out.push((p.to_path_buf(), m.len(), m.modified().ok()));
        }
    }
    let mut out = Vec::new();
    for name in ["site.toml", "posts", "pages", "static", "theme"] {
        add(&root.join(name), &mut out);
    }
    out.sort();
    out
}

fn rebuild(root: &Path, options: &BuildOptions, shared: &Shared) {
    let result = site::build(root, options);
    let (lock, changed) = &**shared;
    let mut s = lock.lock().unwrap_or_else(|e| e.into_inner());
    s.version += 1;
    match result {
        Ok(b) => {
            println!("built {} files", b.files.len());
            (s.files, s.problem) = (b.files, None);
        }
        Err(errors) => {
            for e in &errors {
                eprintln!("{e}");
            }
            s.problem = Some(errors.join("\n"));
        }
    }
    changed.notify_all();
}

pub fn serve(root: &Path, port: u16) -> io::Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    let options = BuildOptions { drafts: true, live: true, url: Some(format!("http://{}", listener.local_addr()?)) };
    let shared = Shared::default();
    let mut seen = fingerprint(root);
    rebuild(root, &options, &shared);
    println!("open http://{} (drafts included); press Ctrl+C to stop", listener.local_addr()?);
    let (watched, watch_root) = (shared.clone(), root.to_path_buf());
    thread::spawn(move || {
        loop {
            thread::sleep(Duration::from_millis(300));
            let now = fingerprint(&watch_root);
            if now != seen {
                seen = now;
                rebuild(&watch_root, &options, &watched);
            }
        }
    });
    for stream in listener.incoming().flatten() {
        let shared = shared.clone();
        thread::spawn(move || answer(&stream, &shared));
    }
    Ok(())
}

fn mime(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "xml" => "application/xml; charset=utf-8",
        "json" => "application/json",
        "txt" => "text/plain; charset=utf-8",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

fn answer(stream: &TcpStream, shared: &Shared) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut line = String::new();
    let mut input = BufReader::new(stream).take(16 * 1024);
    input.read_line(&mut line)?;
    let mut header = String::new();
    while input.read_line(&mut header)? > 2 {
        header.clear();
    }
    let path = line.strip_prefix("GET ").and_then(|l| l.split(' ').next()).unwrap_or("");
    let path = path.split('?').next().unwrap_or("").to_string();
    let send = |status: &str, kind: &str, body: &[u8]| {
        let mut out = stream;
        write!(out, "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len())?;
        out.write_all(body)
    };
    let (lock, changed) = &**shared;
    let mut s = lock.lock().unwrap_or_else(|e| e.into_inner());

    if path == "/_inkpress/live.js" {
        drop(s);
        return send("200 OK", mime(&path), LIVE.as_bytes());
    }
    // The script on each page asks for this and hears back when there's a newer build.
    if let Some(have) = path.strip_prefix("/_inkpress/after/") {
        let have: u64 = have.parse().unwrap_or(0);
        if have != 0 && s.version == have {
            s = changed.wait_timeout_while(s, Duration::from_secs(25), |s| s.version == have).unwrap_or_else(|e| e.into_inner()).0;
        }
        let version = s.version.to_string();
        drop(s);
        return send("200 OK", "text/plain", version.as_bytes());
    }
    if let Some(p) = &s.problem {
        let html = format!(
            "<!doctype html><title>Not built</title><body style=\"font:16px system-ui;margin:40px auto;max-width:720px;padding:0 16px\"><h1>The site couldn't be built</h1><pre style=\"white-space:pre-wrap\">{}</pre><script>{}</script>",
            site::escape(p),
            LIVE
        );
        drop(s);
        return send("200 OK", mime("x.html"), html.as_bytes());
    }
    let name = path.trim_start_matches('/');
    let file = if name.is_empty() || name.ends_with('/') { format!("{name}index.html") } else { name.to_string() };
    let (status, name, body) = match s.files.get(&file) {
        Some(b) => ("200 OK", file.as_str(), b.clone()),
        None if s.files.contains_key(&format!("{file}/index.html")) => {
            drop(s);
            let mut out = stream;
            return write!(out, "HTTP/1.1 301 Moved Permanently\r\nLocation: /{file}/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
        None => ("404 Not Found", "404.html", s.files.get("404.html").cloned().unwrap_or_default()),
    };
    drop(s);
    send(status, mime(name), &body)
}

const LIVE: &str = include_str!("live.js");
