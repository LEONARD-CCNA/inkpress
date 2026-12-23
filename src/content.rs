//! Reading posts: the settings at the top of a file, and the Markdown under them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use pulldown_cmark::{CowStr, Event, HeadingLevel, Options, Parser, Tag, TagEnd, html};
use serde::Serialize;

use crate::date::Date;

/// What's written between the `---` lines at the top of a file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FrontMatter {
    pub title: Option<String>,
    pub date: Option<Date>,
    pub updated: Option<Date>,
    pub slug: Option<String>,
    pub summary: Option<String>,
    pub tags: Vec<String>,
    pub draft: bool,
}

fn unquote(s: &str) -> String {
    let s = s.trim();
    for q in ['"', '\''] {
        if let Some(inner) = s.strip_prefix(q).and_then(|s| s.strip_suffix(q)) {
            return inner.to_string();
        }
    }
    s.to_string()
}

/// Splits a file into its settings and its Markdown. Errors say which line is wrong.
pub fn split(text: &str) -> Result<(FrontMatter, &str), String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut fm = FrontMatter::default();
    let Some(rest) = text.strip_prefix("---\n").or_else(|| text.strip_prefix("---\r\n")) else {
        return Ok((fm, text));
    };
    let mut at = 0;
    for (i, raw) in rest.split_inclusive('\n').enumerate() {
        at += raw.len();
        let line = raw.trim();
        if line == "---" {
            return Ok((fm, &rest[at..]));
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fail = |msg: String| format!("line {}: {msg}", i + 2);
        let (key, value) = line.split_once(':').ok_or_else(|| fail(format!("expected \"name: value\", found {line:?}")))?;
        let value = value.trim();
        match key.trim() {
            "title" => fm.title = Some(unquote(value)),
            "date" => fm.date = Some(unquote(value).parse().map_err(fail)?),
            "updated" => fm.updated = Some(unquote(value).parse().map_err(fail)?),
            "slug" => {
                let s = unquote(value);
                if slugify(&s) != s {
                    return Err(fail(format!("slug {s:?} should be small letters, digits and dashes, like {:?}", slugify(&s))));
                }
                fm.slug = Some(s);
            }
            "summary" => fm.summary = Some(unquote(value)),
            "tags" => {
                let list = value.strip_prefix('[').and_then(|v| v.strip_suffix(']')).unwrap_or(value);
                for tag in list.split(',').map(unquote).filter(|t| !t.is_empty()) {
                    if slugify(&tag).is_empty() {
                        return Err(fail(format!("tag {tag:?} has no letters or digits")));
                    }
                    if !fm.tags.contains(&tag) {
                        fm.tags.push(tag);
                    }
                }
            }
            "draft" => {
                fm.draft = match value {
                    "true" | "yes" => true,
                    "false" | "no" => false,
                    _ => return Err(fail(format!("draft is true or false, not {value:?}"))),
                }
            }
            k => return Err(fail(format!("there's no setting called {k:?}"))),
        }
    }
    Err("the settings at the top never end; close them with a line of ---".into())
}

/// Turns a title into part of a web address: "Côte d'Ivoire, 2026!" becomes "cote-divoire-2026".
pub fn slugify(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars().flat_map(char::to_lowercase) {
        let plain = match c {
            'à'..='å' | 'ā' => "a",
            'ç' => "c",
            'è'..='ë' | 'ē' => "e",
            'ì'..='ï' | 'ī' | 'ĩ' => "i",
            'ñ' => "n",
            'ò'..='ö' | 'ø' | 'ō' => "o",
            'ù'..='ü' | 'ū' | 'ũ' => "u",
            'ß' => "ss",
            '\'' | '’' => continue,
            c if c.is_alphanumeric() => {
                out.push(c);
                continue;
            }
            _ => {
                if !out.is_empty() && !out.ends_with('-') {
                    out.push('-');
                }
                continue;
            }
        };
        out.push_str(plain);
    }
    out.trim_end_matches('-').to_string()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Heading {
    pub level: u8,
    pub text: String,
    pub id: String,
}

/// Markdown turned into HTML, with what was learnt on the way.
#[derive(Clone, Debug, Default)]
pub struct Rendered {
    pub html: String,
    pub headings: Vec<Heading>,
    pub words: usize,
    /// The first paragraph as plain text, for when a post has no summary.
    pub opening: String,
}

fn level(l: HeadingLevel) -> u8 {
    l as u8
}

/// Renders Markdown. `link` gets each address and may change it.
pub fn render(markdown: &str, link: impl Fn(&str) -> String) -> Rendered {
    let options = Options::ENABLE_TABLES | Options::ENABLE_FOOTNOTES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut events: Vec<Event> = Parser::new_ext(markdown, options).collect();
    let mut out = Rendered::default();
    let mut used: HashMap<String, usize> = HashMap::new();
    let (mut heading_at, mut heading_text) = (None, String::new());
    let (mut in_opening, mut in_code) = (false, false);
    for i in 0..events.len() {
        match &mut events[i] {
            Event::Start(Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. }) => {
                *dest_url = CowStr::from(link(dest_url));
            }
            Event::Start(Tag::Heading { .. }) => {
                heading_at = Some(i);
                heading_text.clear();
            }
            Event::End(TagEnd::Heading(l)) => {
                let l = level(*l);
                let base = Some(slugify(&heading_text)).filter(|s| !s.is_empty()).unwrap_or_else(|| "section".into());
                let n = used.entry(base.clone()).or_default();
                *n += 1;
                let name = if *n == 1 { base } else { format!("{base}-{n}") };
                out.headings.push(Heading { level: l, text: heading_text.trim().to_string(), id: name.clone() });
                if let Some(at) = heading_at.take()
                    && let Event::Start(Tag::Heading { id, .. }) = &mut events[at]
                {
                    *id = Some(CowStr::from(name));
                }
            }
            Event::Start(Tag::CodeBlock(_)) => in_code = true,
            Event::End(TagEnd::CodeBlock) => in_code = false,
            Event::Start(Tag::Paragraph) => in_opening = out.opening.is_empty(),
            Event::End(TagEnd::Paragraph) => in_opening = false,
            Event::Text(t) | Event::Code(t) => {
                if !in_code {
                    out.words += t.split_whitespace().count();
                }
                if heading_at.is_some() {
                    heading_text.push_str(t);
                }
                if in_opening {
                    out.opening.push_str(t);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if heading_at.is_some() {
                    heading_text.push(' ');
                }
                if in_opening {
                    out.opening.push(' ');
                }
            }
            _ => {}
        }
    }
    html::push_html(&mut out.html, events.into_iter());
    out.opening = shorten(out.opening.trim(), 200);
    out
}

/// Cuts text at a word's end so it fits.
fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max).collect();
    let end = cut.rfind(' ').unwrap_or(cut.len());
    format!("{}…", cut[..end].trim_end_matches([',', '.', ';', ':']))
}

/// One Markdown file, read but not yet rendered.
#[derive(Clone, Debug)]
pub struct Document {
    pub file: PathBuf,
    pub front: FrontMatter,
    pub title: String,
    pub slug: String,
    pub markdown: String,
}

/// Reads a file. A name like `2026-12-23-hello.md` gives the date and slug, unless the
/// settings inside say otherwise.
pub fn load(file: &Path, text: &str) -> Result<Document, String> {
    let (mut front, markdown) = split(text)?;
    let stem = file.file_stem().and_then(|s| s.to_str()).ok_or("the file name isn't valid text")?;
    let mut name = stem;
    if let Some((date, rest)) = stem.split_at_checked(10)
        && let Ok(d) = date.parse::<Date>()
    {
        front.date.get_or_insert(d);
        name = rest.trim_start_matches('-');
    }
    let title = front.title.clone().ok_or("there's no title; add \"title: ...\" between --- lines at the top")?;
    let slug = front.slug.clone().unwrap_or_else(|| slugify(name));
    if slug.is_empty() {
        return Err("the file name gives no web address; add a slug".into());
    }
    Ok(Document { file: file.to_path_buf(), title, slug, markdown: markdown.to_string(), front })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn front_matter() {
        let (f, body) =
            split("---\ntitle: \"Hello: a start\"\n# a note\ndate: 2026-12-23\ntags: [Rust, 'Web, dev', Rust]\ndraft: yes\n---\n\n# Hi\n---\n").unwrap();
        assert_eq!(f.title.as_deref(), Some("Hello: a start"));
        assert_eq!(f.date.unwrap().to_string(), "2026-12-23");
        assert_eq!(f.tags[0], "Rust");
        assert!(f.draft);
        assert_eq!(body, "\n# Hi\n---\n");
        assert_eq!(split("no settings").unwrap(), (FrontMatter::default(), "no settings"));
    }

    #[test]
    fn mistakes_name_the_line() {
        for (text, want) in [
            ("---\ntitle: a\ndate: soon\n---\n", "line 3: \"soon\" is not a date"),
            ("---\ntitel: a\n---\n", "line 2: there's no setting called \"titel\""),
            ("---\nhello\n---\n", "line 2: expected"),
            ("---\nslug: My Post\n---\n", "like \"my-post\""),
            ("---\ntags: [!!]\n---\n", "no letters or digits"),
            ("---\ntitle: a\n", "never end"),
        ] {
            let e = split(text).unwrap_err();
            assert!(e.contains(want), "{e}");
        }
    }

    #[test]
    fn slugs() {
        for (s, want) in [
            ("Hello, World!", "hello-world"),
            ("Côte d'Ivoire 2026", "cote-divoire-2026"),
            ("--a  b--", "a-b"),
            ("Mũrĩmi", "murimi"),
            ("日本", "日本"),
            ("!!", ""),
        ] {
            assert_eq!(slugify(s), want);
        }
    }

    #[test]
    fn headings_get_their_own_ids() {
        let r = render("# Set up\n\n## Set *up* `now`\n\n# Set up\n\n# !!\n", str::to_string);
        let ids: Vec<_> = r.headings.iter().map(|h| (h.level, h.id.as_str(), h.text.as_str())).collect();
        assert_eq!(ids, [(1, "set-up", "Set up"), (2, "set-up-now", "Set up now"), (1, "set-up-2", "Set up"), (1, "section", "!!")]);
        assert!(r.html.contains("<h1 id=\"set-up-2\">Set up</h1>"), "{}", r.html);
    }

    #[test]
    fn opening_words_and_links() {
        let r = render("# T\n\nFirst *part*\nof it.\n\nSecond [x](/a) ![y](/b.png)\n\n```\nnot words\n```\n", |l| format!("/blog{l}"));
        assert_eq!((r.opening.as_str(), r.words), ("First part of it.", 8));
        assert!(r.html.contains("href=\"/blog/a\"") && r.html.contains("src=\"/blog/b.png\""));
        assert_eq!(shorten(&"word ".repeat(100), 20), "word word word word…");
    }

    #[test]
    fn file_names() {
        let d = load(Path::new("posts/2026-12-23-Hello_there.md"), "---\ntitle: Hi\n---\n").unwrap();
        assert_eq!((d.slug.as_str(), d.front.date.unwrap().to_string().as_str()), ("hello-there", "2026-12-23"));
        let d = load(Path::new("about.md"), "---\ntitle: Hi\nslug: me\n---\n").unwrap();
        assert_eq!((d.slug.as_str(), d.front.date), ("me", None));
        assert!(load(Path::new("a.md"), "text").unwrap_err().contains("no title"));
    }
}
