use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use inkpress::site::{self, BuildOptions, Built};

struct Site(PathBuf);

impl Site {
    fn new(files: &[(&str, &str)]) -> Site {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("inkpress-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let _ = fs::remove_dir_all(&dir);
        let s = Site(dir);
        s.put("site.toml", "title = \"T & Co\"\nurl = \"https://x.test/blog\"\nposts_per_page = 2\n");
        for (p, t) in files {
            s.put(p, t);
        }
        s
    }
    fn put(&self, path: &str, text: &str) {
        let p = self.0.join(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    fn build(&self) -> Result<Built, Vec<String>> {
        site::build(&self.0, &BuildOptions { drafts: false, live: false, url: None })
    }
    fn errors(&self) -> String {
        self.build().unwrap_err().join("\n")
    }
}

impl Drop for Site {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn text<'a>(b: &'a Built, path: &str) -> &'a str {
    std::str::from_utf8(b.files.get(path).unwrap_or_else(|| panic!("no {path} in {:?}", b.files.keys()))).unwrap()
}

#[test]
fn a_whole_site() {
    let s = Site::new(&[
        ("posts/2026-01-01-one.md", "---\ntitle: One <b>\ntags: [Big Ideas]\n---\nSee [two](/two/#the-end) & [about](/about/). ![p](/pic.png)"),
        ("posts/2026-02-01-two.md", "---\ntitle: Two\ntags: [big ideas, Rust]\n---\n## The end\n"),
        ("posts/2026-03-01-three.md", "---\ntitle: Three\n---\nx"),
        ("posts/2026-04-01-draft.md", "---\ntitle: Draft\ndraft: true\n---\n[broken](/nowhere/)"),
        ("pages/about.md", "---\ntitle: About\n---\nMe"),
        ("static/pic.png", "PNG"),
    ]);
    let b = s.build().unwrap();
    assert_eq!((b.posts, b.drafts_left_out), (3, 1));
    let front = text(&b, "index.html");
    assert!(front.contains("<title>T &amp; Co</title>") && front.contains("Page 1 of 2") && front.contains("href=\"/blog/page/2/\""), "{front}");
    assert!(front.find("Three").unwrap() < front.find("Two").unwrap() && !front.contains("Draft"));
    assert!(text(&b, "page/2/index.html").contains("One &lt;b&gt;"));
    let one = text(&b, "one/index.html");
    assert!(one.contains("href=\"/blog/two/#the-end\"") && one.contains("src=\"/blog/pic.png\"") && one.contains("https://x.test/blog/one/"), "{one}");
    // "Big Ideas" and "big ideas" are one tag.
    let tag = text(&b, "tags/big-ideas/index.html");
    assert!(tag.contains("/blog/one/") && tag.contains("/blog/two/") && !tag.contains("/blog/three/"));
    let feed = text(&b, "feed.xml");
    assert!(
        feed.contains("<title>T &amp; Co</title>") && feed.contains("<link>https://x.test/blog/three/</link>") && feed.contains("Sun, 01 Mar 2026"),
        "{feed}"
    );
    assert!(feed.contains("href=&quot;https://x.test/blog/two/#the-end&quot;"), "links in the feed need the full address: {feed}");
    assert!(text(&b, "sitemap.xml").contains("<loc>https://x.test/blog/about/</loc>"));
    assert!(b.files.contains_key("404.html") && b.files.contains_key("style.css") && b.files["pic.png"] == b"PNG");
}

#[test]
fn every_mistake_is_reported_together() {
    let s = Site::new(&[
        ("posts/no-date.md", "---\ntitle: A\n---\n"),
        ("posts/2026-01-01-no-title.md", "hello"),
        ("posts/2026-01-02-bad.md", "---\ntitle: B\ncolour: red\n---\n"),
    ]);
    let e = s.errors();
    for want in ["no-date.md: there's no date", "no-title.md: there's no title", "line 3: there's no setting called \"colour\""] {
        assert!(e.contains(want), "{e}");
    }
}

#[test]
fn broken_links_stop_the_build() {
    let s = Site::new(&[(
        "posts/2026-01-01-one.md",
        "---\ntitle: One\n---\n[a](/gone/) [b](/one/#nope) [c](https://other.test/gone) ![d](/no.png) [e](../one/) [f](#here)\n\n## Here\n",
    )]);
    let e = s.build().unwrap_err();
    assert_eq!(
        e,
        [
            "/one/: the link \"/blog/gone/\" leads nowhere",
            "/one/: the link \"/blog/no.png\" leads nowhere",
            "/one/: the link \"/blog/one/#nope\" points at a heading that isn't there",
        ]
    );
}

#[test]
fn two_things_at_one_address() {
    let s = Site::new(&[("posts/2026-01-01-about.md", "---\ntitle: A\n---\n"), ("pages/about.md", "---\ntitle: B\n---\n")]);
    assert!(s.errors().contains("something else is already at /about/"));
}

#[test]
fn bad_settings() {
    for (toml, want) in [
        ("title = 1", "site.toml"),
        ("title = \"a\"\nurl = \"a.com\"", "should start with https://"),
        ("title = \"a\"\nurl = \"https://a.b\"\ntheme = \"x\"", "unknown field"),
    ] {
        let s = Site::new(&[("site.toml", toml)]);
        assert!(s.errors().contains(want), "{}", s.errors());
    }
}

#[test]
fn a_theme_of_your_own() {
    let s = Site::new(&[("theme/page.html", "<p>{{ title }}: {{ html|safe }}</p>"), ("theme/style.css", "body{}"), ("pages/a.md", "---\ntitle: A\n---\nhi")]);
    let b = s.build().unwrap();
    assert_eq!((text(&b, "a/index.html"), text(&b, "style.css")), ("<p>A: <p>hi</p>\n</p>", "body{}"));
    s.put("theme/page.html", "{% if %}");
    assert!(s.errors().contains("theme/page.html"));
}

#[test]
fn writing_replaces_only_its_own_work() {
    let s = Site::new(&[("pages/a.md", "---\ntitle: A\n---\n"), ("static/deep/er/x.txt", "x")]);
    let out = s.0.join("public");
    site::write(&s.build().unwrap().files, &out).unwrap();
    assert!(out.join("a/index.html").is_file() && out.join("deep/er/x.txt").is_file());
    fs::remove_file(s.0.join("pages/a.md")).unwrap();
    fs::remove_dir_all(s.0.join("static")).unwrap();
    site::write(&s.build().unwrap().files, &out).unwrap();
    assert!(!out.join("a").exists() && !out.join("deep").exists() && out.join("index.html").is_file());

    let mine = s.0.join("thesis");
    fs::create_dir(&mine).unwrap();
    fs::write(mine.join("chapter1.txt"), "months of work").unwrap();
    assert!(site::write(&s.build().unwrap().files, &mine).unwrap_err().contains("didn't make"));
    assert_eq!(fs::read_dir(&mine).unwrap().count(), 1);
}

#[test]
fn the_example_builds() {
    let b = site::build(Path::new("example"), &BuildOptions { drafts: true, live: false, url: None }).unwrap();
    assert_eq!(b.posts, 4);
}

fn fetch(addr: &str, path: &str) -> String {
    let mut c = TcpStream::connect(addr).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    write!(c, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    let mut out = String::new();
    c.read_to_string(&mut out).unwrap();
    out
}

#[test]
fn starting_a_site_and_editing_it_live() {
    let s = Site::new(&[]);
    let exe = env!("CARGO_BIN_EXE_inkpress");
    let dir = s.0.join("mine");
    assert!(Command::new(exe).arg("new").arg(&dir).status().unwrap().success());
    assert!(!Command::new(exe).arg("new").arg(&dir).status().unwrap().success(), "must not write over a site");
    assert!(Command::new(exe).args(["post", "Kazi ni", "kazi!"]).current_dir(&dir).status().unwrap().success());
    let built = Command::new(exe).arg("build").current_dir(&dir).output().unwrap();
    let said = String::from_utf8_lossy(&built.stdout).into_owned();
    assert!(said.starts_with("1 post,") && said.contains("1 draft left out"), "{said}");

    let mut child = Command::new(exe).args(["serve", "--port", "0"]).current_dir(&dir).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines().map_while(Result::ok);
    let addr = lines.find_map(|l| Some(l.split("http://").nth(1)?.split(' ').next()?.to_string())).unwrap();
    let front = fetch(&addr, "/");
    assert!(front.contains("200 OK") && front.contains("Kazi ni kazi!") && front.contains("/_inkpress/live.js"), "{front}");
    assert!(fetch(&addr, "/_inkpress/live.js").contains("location.reload"));
    assert!(fetch(&addr, "/about").contains("Location: /about/\r\n"));
    assert!(fetch(&addr, "/../site.toml").starts_with("HTTP/1.1 404"));
    let version = fetch(&addr, "/_inkpress/after/0").lines().last().unwrap().to_string();
    fs::write(dir.join("pages/about.md"), "no title").unwrap();
    let next = fetch(&addr, &format!("/_inkpress/after/{version}")).lines().last().unwrap().to_string();
    assert_ne!(next, version, "a change should wake the waiting page");
    assert!(fetch(&addr, "/").contains("couldn't be built"));
    fs::write(dir.join("pages/about.md"), "---\ntitle: Fixed\n---\n").unwrap();
    fetch(&addr, &format!("/_inkpress/after/{next}"));
    assert!(fetch(&addr, "/about/").contains("Fixed"));
    child.kill().unwrap();
    child.wait().unwrap();
}
