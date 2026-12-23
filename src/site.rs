//! Building the whole site in memory, checking its links, and writing it out.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Component, Path, PathBuf};

use minijinja::value::Serde;
use minijinja::{AutoEscape, Environment, context};
use serde::{Deserialize, Serialize};

use crate::content::{self, Document, Heading};
use crate::date::Date;

/// `site.toml`
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub title: String,
    #[serde(default)]
    pub description: String,
    /// Where the site will live, such as `https://example.com/blog`.
    pub url: String,
    #[serde(default)]
    pub author: String,
    #[serde(default = "english")]
    pub language: String,
    #[serde(default = "ten")]
    pub posts_per_page: usize,
    /// Links for the top of every page.
    #[serde(default)]
    pub menu: Vec<MenuItem>,
}

fn english() -> String {
    "en".into()
}
fn ten() -> usize {
    10
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MenuItem {
    pub name: String,
    pub link: String,
}

#[derive(Clone, Debug, Serialize)]
struct Post {
    title: String,
    link: String,
    date: String,
    date_long: String,
    updated_long: Option<String>,
    summary: String,
    tags: Vec<TagLink>,
    minutes: usize,
    draft: bool,
    html: String,
    headings: Vec<Heading>,
    #[serde(skip)]
    rss_date: String,
}

#[derive(Clone, Debug, Serialize)]
struct TagLink {
    name: String,
    link: String,
}

/// The finished site: every file by its path, such as `about/index.html`.
pub type Files = BTreeMap<String, Vec<u8>>;

pub struct BuildOptions {
    pub drafts: bool,
    /// Pages reload themselves when the site is rebuilt.
    pub live: bool,
    /// Use this instead of the address in `site.toml`.
    pub url: Option<String>,
}

#[derive(Debug)]
pub struct Built {
    pub files: Files,
    pub posts: usize,
    pub drafts_left_out: usize,
}

const BUILT_IN: [(&str, &str); 7] = [
    ("base.html", include_str!("../theme/base.html")),
    ("list.html", include_str!("../theme/list.html")),
    ("post.html", include_str!("../theme/post.html")),
    ("page.html", include_str!("../theme/page.html")),
    ("tags.html", include_str!("../theme/tags.html")),
    ("404.html", include_str!("../theme/404.html")),
    ("style.css", include_str!("../theme/style.css")),
];

/// Reads every `.md` file in a folder, which may not exist.
fn documents(dir: &Path, errors: &mut Vec<String>) -> Vec<Document> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else { return out };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "md")).collect();
    paths.sort();
    for p in paths {
        let read = fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| content::load(&p, &t));
        match read {
            Ok(d) => out.push(d),
            Err(e) => errors.push(format!("{}: {e}", p.display())),
        }
    }
    out
}

fn walk(dir: &Path, base: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    for e in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = e.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            walk(&path, base, out)?;
        } else if let Ok(rel) = path.strip_prefix(base) {
            let parts: Vec<_> = rel.components().map(|c| c.as_os_str().to_string_lossy()).collect();
            out.push((parts.join("/"), path.clone()));
        }
    }
    Ok(())
}

/// The path part of the site's address, without a slash at the end: `/blog`, or nothing.
fn base_path(url: &str) -> Result<String, String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://")).filter(|r| !r.is_empty() && !r.starts_with('/'));
    let rest = rest.ok_or_else(|| format!("site.toml: url {url:?} should start with https:// and a name"))?;
    if rest.contains(['?', '#', ' ']) {
        return Err(format!("site.toml: url {url:?} should have no ?, # or spaces"));
    }
    Ok(rest.find('/').map_or("", |i| &rest[i..]).trim_end_matches('/').to_string())
}

/// Adds the base path to links that start at the site's root, such as `/about/`.
fn rebase(link: &str, base: &str) -> String {
    if link.starts_with('/') && !link.starts_with("//") { format!("{base}{link}") } else { link.to_string() }
}

fn put(files: &mut Files, errors: &mut Vec<String>, path: String, bytes: Vec<u8>, from: &str) {
    if files.insert(path.clone(), bytes).is_some() {
        errors.push(format!("{from}: something else is already at /{}", path.trim_end_matches("index.html")));
    }
}

/// Builds the site. On failure, returns everything that's wrong, not just the first thing.
pub fn build(root: &Path, options: &BuildOptions) -> Result<Built, Vec<String>> {
    let one = |e: String| vec![e];
    let toml = fs::read_to_string(root.join("site.toml")).map_err(|e| one(format!("site.toml: {e}")))?;
    let mut config: Config = toml::from_str(&toml).map_err(|e| one(format!("site.toml: {e}")))?;
    if let Some(u) = &options.url {
        config.url = u.clone();
    }
    config.url = config.url.trim_end_matches('/').to_string();
    config.posts_per_page = config.posts_per_page.max(1);
    let base = base_path(&config.url).map_err(one)?;
    let origin = config.url[..config.url.len() - base.len()].to_string();
    for m in &mut config.menu {
        m.link = rebase(&m.link, &base);
    }

    let mut errors = Vec::new();
    let mut files = Files::new();

    let static_dir = root.join("static");
    if static_dir.is_dir() {
        let mut found = Vec::new();
        walk(&static_dir, &static_dir, &mut found).map_err(one)?;
        for (rel, path) in found {
            match fs::read(&path) {
                Ok(b) => put(&mut files, &mut errors, rel, b, &path.display().to_string()),
                Err(e) => errors.push(format!("{}: {e}", path.display())),
            }
        }
    }

    // A file in the site's own theme folder takes the place of the built-in one.
    let mut env = Environment::new();
    env.set_auto_escape_callback(|name| if name.ends_with(".html") { AutoEscape::Html } else { AutoEscape::None });
    // The usual escaping also turns every slash into &#x2f;, which is safe but makes ugly pages.
    env.set_formatter(|out, state, value| match value.as_str() {
        Some(s) if !value.is_safe() && matches!(state.auto_escape(), AutoEscape::Html) => out.write_str(&escape(s)).map_err(minijinja::Error::from),
        _ => minijinja::escape_formatter(out, state, value),
    });
    for (name, built_in) in BUILT_IN {
        let text = fs::read_to_string(root.join("theme").join(name)).unwrap_or_else(|_| built_in.to_string());
        if name == "style.css" {
            files.entry(name.into()).or_insert_with(|| text.into_bytes());
        } else if let Err(e) = env.add_template_owned(name, text) {
            errors.push(format!("theme/{name}: {e:#}"));
        }
    }
    env.add_global("site", Serde(&config));
    env.add_global("base", base.clone());
    env.add_global("live", options.live);
    env.add_global("year", Date::today().year);
    let page = |files: &mut Files, errors: &mut Vec<String>, template: &str, path: String, ctx: minijinja::Value, from: &str| {
        let url = format!("{}/{}", config.url, path.trim_end_matches("index.html"));
        match env.get_template(template).and_then(|t| t.render(context! { url, ..ctx })) {
            Ok(html) => put(files, errors, path, html.into_bytes(), from),
            Err(e) => errors.push(format!("theme/{template}: {e:#}")),
        }
    };

    // Posts, newest first.
    let mut docs = documents(&root.join("posts"), &mut errors);
    let all = docs.len();
    docs.retain(|d| options.drafts || !d.front.draft);
    let drafts_left_out = all - docs.len();
    docs.retain(|d| {
        if d.front.date.is_none() {
            errors.push(format!("{}: there's no date; add one, or start the file name with it", d.file.display()));
        }
        d.front.date.is_some()
    });
    docs.sort_by(|a, b| b.front.date.cmp(&a.front.date).then_with(|| a.slug.cmp(&b.slug)));
    let mut tag_names: BTreeMap<String, String> = BTreeMap::new(); // "rust" -> "Rust", as first written
    let mut posts = Vec::new();
    for d in &docs {
        let r = content::render(&d.markdown, |l| rebase(l, &base));
        let Some(date) = d.front.date else { continue };
        let tags = d.front.tags.iter().map(|t| {
            let slug = content::slugify(t);
            let name = tag_names.entry(slug.clone()).or_insert_with(|| t.clone()).clone();
            TagLink { name, link: format!("{base}/tags/{slug}/") }
        });
        posts.push(Post {
            title: d.title.clone(),
            link: format!("{base}/{}/", d.slug),
            date: date.to_string(),
            date_long: date.long(),
            updated_long: d.front.updated.map(|u| u.long()),
            summary: d.front.summary.clone().unwrap_or(r.opening),
            tags: tags.collect(),
            minutes: r.words.div_ceil(220).max(1),
            draft: d.front.draft,
            html: r.html,
            headings: r.headings.into_iter().filter(|h| h.level == 2 || h.level == 3).collect(),
            rss_date: date.rss(),
        });
    }
    let light = |p: &Post| context! { title => p.title.as_str(), link => p.link.as_str() };
    for (i, p) in posts.iter().enumerate() {
        let ctx = context! {
            title => p.title.as_str(), description => p.summary.as_str(), post => Serde(p),
            newer => i.checked_sub(1).map(|n| light(&posts[n])), older => posts.get(i + 1).map(light),
        };
        page(&mut files, &mut errors, "post.html", format!("{}/index.html", docs[i].slug), ctx, &docs[i].file.display().to_string());
    }

    // Lists: the front page and one for each tag, split into pages.
    let list = |files: &mut Files, errors: &mut Vec<String>, dir: &str, title: &str, description: &str, items: &[&Post]| {
        let pages = items.chunks(config.posts_per_page).collect::<Vec<_>>();
        let link = |n: usize| if n == 1 { format!("{base}/{dir}") } else { format!("{base}/{dir}page/{n}/") };
        for n in 1..=pages.len().max(1) {
            let ctx = context! {
                title, description, front => dir.is_empty(), posts => Serde(pages.get(n - 1).copied().unwrap_or_default()), page => n, pages => pages.len(),
                newer => (n > 1).then(|| link(n - 1)), older => (n < pages.len()).then(|| link(n + 1)),
            };
            let path = link(n)[base.len() + 1..].to_string() + "index.html";
            page(files, errors, "list.html", path, ctx, "the list of posts");
        }
    };
    let everything: Vec<&Post> = posts.iter().collect();
    list(&mut files, &mut errors, "", &config.title, &config.description, &everything);
    let mut tag_counts = Vec::new();
    for (slug, name) in &tag_names {
        let link = format!("{base}/tags/{slug}/");
        let tagged: Vec<&Post> = posts.iter().filter(|p| p.tags.iter().any(|t| t.link == link)).collect();
        list(&mut files, &mut errors, &format!("tags/{slug}/"), &format!("Posts about {name}"), "", &tagged);
        tag_counts.push(context! { name, link, count => tagged.len() });
    }
    page(&mut files, &mut errors, "tags.html", "tags/index.html".into(), context! { title => "Tags", tags => tag_counts }, "the list of tags");
    page(&mut files, &mut errors, "404.html", "404.html".into(), context! { title => "Page not found" }, "the 404 page");

    for d in documents(&root.join("pages"), &mut errors) {
        if d.front.draft && !options.drafts {
            continue;
        }
        let r = content::render(&d.markdown, |l| rebase(l, &base));
        let ctx = context! { title => d.title, description => d.front.summary.clone().unwrap_or(r.opening), html => r.html };
        page(&mut files, &mut errors, "page.html", format!("{}/index.html", d.slug), ctx, &d.file.display().to_string());
    }

    files.insert("feed.xml".into(), feed(&config, &origin, &posts).into_bytes());
    let sitemap: String = files
        .keys()
        .filter(|p| p.ends_with("index.html"))
        .map(|p| format!("<url><loc>{}</loc></url>\n", escape(&format!("{}/{}", config.url, p.trim_end_matches("index.html")))))
        .collect();
    let xml = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n{sitemap}</urlset>\n");
    files.insert("sitemap.xml".into(), xml.into_bytes());

    if errors.is_empty() {
        errors = broken_links(&files, &base);
    }
    if errors.is_empty() { Ok(Built { files, posts: posts.len(), drafts_left_out }) } else { Err(errors) }
}

pub fn escape(s: &str) -> String {
    // Control characters aren't allowed in XML at all, even escaped.
    let clean = s.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t'));
    clean.collect::<String>().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn feed(c: &Config, origin: &str, posts: &[Post]) -> String {
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<rss version=\"2.0\" xmlns:atom=\"http://www.w3.org/2005/Atom\">\n<channel>\n<title>{}</title>\n<link>{}/</link>\n<description>{}</description>\n<language>{}</language>\n<atom:link href=\"{}/feed.xml\" rel=\"self\" type=\"application/rss+xml\"/>\n",
        escape(&c.title),
        escape(&c.url),
        escape(&c.description),
        escape(&c.language),
        escape(&c.url)
    );
    for p in posts.iter().take(20) {
        let link = escape(&format!("{origin}{}", p.link));
        // Readers show the feed away from the site, so links in it need the full address.
        let html = p.html.replace("href=\"/", &format!("href=\"{origin}/")).replace("src=\"/", &format!("src=\"{origin}/"));
        out += &format!(
            "<item>\n<title>{}</title>\n<link>{link}</link>\n<guid>{link}</guid>\n<pubDate>{}</pubDate>\n<description>{}</description>\n</item>\n",
            escape(&p.title),
            p.rss_date,
            escape(&html)
        );
    }
    out + "</channel>\n</rss>\n"
}

/// All the values of one attribute in some HTML, with the few escapes a link can hold undone.
fn attributes<'a>(html: &'a str, name: &str) -> impl Iterator<Item = String> + use<'a> {
    let start = format!(" {name}=\"");
    html.match_indices(&start).map(|(i, s)| i + s.len()).collect::<Vec<_>>().into_iter().filter_map(|i| {
        let rest = &html[i..];
        rest.find('"').map(|end| rest[..end].replace("&amp;", "&"))
    })
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let hex = b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        match (b[i], hex) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Works out which file a link on a page leads to. `None` if it leaves the site.
fn target(page: &str, link: &str, base: &str) -> Option<Result<String, ()>> {
    let path = link.split(['#', '?']).next().unwrap_or("");
    if link.starts_with("//") || link.split(['/', '#', '?']).next().is_some_and(|first| first.contains(':')) {
        return None;
    }
    let decoded = percent_decode(path);
    let full = if path.is_empty() {
        return Some(Ok(page.to_string()));
    } else if decoded.starts_with('/') {
        match decoded.strip_prefix(base) {
            Some(rest) if rest.is_empty() || rest.starts_with('/') => rest.trim_start_matches('/').to_string(),
            _ => return Some(Err(())),
        }
    } else {
        let dir = page.rfind('/').map_or("", |i| &page[..=i]);
        format!("{dir}{decoded}")
    };
    let mut parts: Vec<String> = Vec::new();
    for c in Path::new(&full).components() {
        match c {
            Component::Normal(p) => parts.push(p.to_string_lossy().into_owned()),
            Component::ParentDir if parts.pop().is_none() => return Some(Err(())),
            _ => {}
        }
    }
    let mut out = parts.join("/");
    if out.is_empty() || full.ends_with('/') || full.ends_with("/..") {
        out += if out.is_empty() { "index.html" } else { "/index.html" };
    }
    Some(Ok(out))
}

/// Finds links between pages that lead nowhere, including to headings that don't exist.
fn broken_links(files: &Files, base: &str) -> Vec<String> {
    let pages: HashMap<&str, &str> =
        files.iter().filter(|(p, _)| p.ends_with(".html")).filter_map(|(p, b)| Some((p.as_str(), std::str::from_utf8(b).ok()?))).collect();
    let ids: HashMap<&str, BTreeSet<String>> = pages.iter().map(|(p, h)| (*p, attributes(h, "id").collect())).collect();
    let mut out = BTreeSet::new();
    for (page, html) in &pages {
        for link in attributes(html, "href").chain(attributes(html, "src")) {
            if link.starts_with("/_inkpress/") {
                continue; // the preview server's own script
            }
            let Some(to) = target(page, &link, base) else { continue };
            // A folder without its closing slash works too: web servers add it.
            let found = to.ok().and_then(|t| [t.clone(), format!("{t}/index.html")].into_iter().find(|t| files.contains_key(t)));
            let shown = format!("/{}", page.trim_end_matches("index.html"));
            match found {
                None => {
                    out.insert(format!("{shown}: the link {link:?} leads nowhere"));
                }
                Some(t) => {
                    let id = percent_decode(link.split_once('#').map_or("", |(_, id)| id));
                    if !id.is_empty() && ids.get(t.as_str()).is_some_and(|ids| !ids.contains(&id)) {
                        out.insert(format!("{shown}: the link {link:?} points at a heading that isn't there"));
                    }
                }
            }
        }
    }
    out.into_iter().collect()
}

/// Name of the file that marks a folder as ours to clear.
const MARK: &str = ".inkpress";

/// Writes the site into `out`, removing what an earlier build left there. A folder that
/// has other things in it is refused, so a slip in the name can't wipe someone's files.
pub fn write(files: &Files, out: &Path) -> Result<(), String> {
    let fail = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
    let marked = out.join(MARK).is_file();
    let empty = fs::read_dir(out).map_or(true, |mut d| d.next().is_none());
    if !marked && !empty {
        return Err(format!("{} already has files in it that inkpress didn't make; empty it or choose another folder", out.display()));
    }
    if marked {
        let mut old = Vec::new();
        walk(out, out, &mut old)?;
        for (rel, path) in old {
            if rel != MARK && !files.contains_key(&rel) {
                fs::remove_file(&path).map_err(|e| fail(&path, e))?;
                // Folders go once they're empty; remove_dir refuses the others.
                let mut dir = path.parent();
                while let Some(d) = dir.filter(|d| *d != out && fs::remove_dir(d).is_ok()) {
                    dir = d.parent();
                }
            }
        }
    }
    fs::create_dir_all(out).map_err(|e| fail(out, e))?;
    fs::write(out.join(MARK), "Made by inkpress. This folder is rewritten on every build.\n").map_err(|e| fail(out, e))?;
    for (rel, bytes) in files {
        let path = out.join(rel);
        if fs::read(&path).is_ok_and(|old| old == *bytes) {
            continue; // unchanged files keep their time, so uploads can skip them
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| fail(dir, e))?;
        }
        fs::write(&path, bytes).map_err(|e| fail(&path, e))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_paths() {
        assert_eq!(base_path("https://a.co.ke").unwrap(), "");
        assert_eq!(base_path("https://a.co.ke/").unwrap(), "");
        assert_eq!(base_path("http://a.github.io/blog/x").unwrap(), "/blog/x");
        for bad in ["a.co.ke", "https://", "https:///x", "https://a.co/?b", "ftp://a"] {
            assert!(base_path(bad).is_err(), "{bad}");
        }
        assert_eq!(
            (rebase("/a", "/b"), rebase("a", "/b"), rebase("//a", "/b"), rebase("https://x/", "/b")),
            ("/b/a".into(), "a".into(), "//a".into(), "https://x/".into())
        );
    }

    #[test]
    fn link_targets() {
        let t = |page, link, base| target(page, link, base).map(|r| r.unwrap_or_else(|()| "nowhere".into()));
        for (page, link, base, want) in [
            ("a/index.html", "/b/", "", Some("b/index.html")),
            ("a/index.html", "../b/#x", "", Some("b/index.html")),
            ("a/index.html", "pic%20one.png?v=2", "", Some("a/pic one.png")),
            ("a/index.html", "#x", "", Some("a/index.html")),
            ("a/index.html", "/", "", Some("index.html")),
            ("a/index.html", "/blog/", "/blog", Some("index.html")),
            ("a/index.html", "/blog", "/blog", Some("index.html")),
            ("a/index.html", "/blogger/", "/blog", Some("nowhere")),
            ("a/index.html", "../../x", "", Some("nowhere")),
            ("a/index.html", "https://x.com/", "", None),
            ("a/index.html", "mailto:a@b.c", "", None),
            ("a/index.html", "//x.com/a", "", None),
        ] {
            assert_eq!(t(page, link, base).as_deref(), want, "{link} on {page}");
        }
    }
}
