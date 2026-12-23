use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;
use std::{env, fs};

use inkpress::content::slugify;
use inkpress::date::Date;
use inkpress::serve;
use inkpress::site::{self, BuildOptions};

const USAGE: &str = "\
inkpress: a folder of Markdown in, a blog out.

  inkpress new <folder>              start a site
  inkpress post <title>              start a post, as a draft
  inkpress build [--out public] [--url https://...] [--drafts]
  inkpress serve [--port 4000]       see it on this computer, updating as you write

post, build and serve work on the site in the current folder.
";

fn main() -> ExitCode {
    match run(&env::args().skip(1).collect::<Vec<_>>(), Path::new(".")) {
        Ok(()) => ExitCode::SUCCESS,
        Err(errors) => {
            for e in &errors {
                eprintln!("{e}");
            }
            if errors.len() > 1 {
                eprintln!("{} things to fix; nothing was written", errors.len());
            }
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String], root: &Path) -> Result<(), Vec<String>> {
    let one = |e: String| vec![e];
    let Some((command, rest)) = args.split_first() else { return Err(one(USAGE.into())) };
    let (mut words, mut out, mut url, mut port, mut drafts) = (Vec::new(), PathBuf::from("public"), None, 4000, false);
    let mut it = rest.iter();
    while let Some(a) = it.next() {
        let mut value = || it.next().cloned().ok_or_else(|| one(format!("{a} needs a value")));
        match a.as_str() {
            "--out" => out = value()?.into(),
            "--url" => url = Some(value()?),
            "--port" => port = value()?.parse().map_err(|_| one("--port needs a number up to 65535".into()))?,
            "--drafts" => drafts = true,
            a if a.starts_with("--") => return Err(one(format!("unknown option {a}\n\n{USAGE}"))),
            _ => words.push(a.clone()),
        }
    }
    match (command.as_str(), words.as_slice()) {
        ("new", [folder]) => start_site(Path::new(folder)).map_err(one),
        ("post", [_, ..]) => {
            let title = words.join(" ");
            let slug = slugify(&title);
            if slug.is_empty() {
                return Err(one("the title needs some letters or digits".into()));
            }
            let path = root.join("posts").join(format!("{}-{slug}.md", Date::today()));
            if path.exists() {
                return Err(one(format!("{} is already there", path.display())));
            }
            let text = format!("---\ntitle: \"{}\"\ntags: []\ndraft: true\n---\n\nStart here.\n", title.replace('"', "'"));
            write(&path, &text).map_err(one)?;
            println!("{}", path.display());
            Ok(())
        }
        ("build", []) => {
            let started = Instant::now();
            let built = site::build(root, &BuildOptions { drafts, live: false, url })?;
            site::write(&built.files, &root.join(&out)).map_err(one)?;
            print!("{}, {} in {} ms, all links checked", count(built.posts, "post"), count(built.files.len(), "file"), started.elapsed().as_millis());
            println!("{}", if built.drafts_left_out > 0 { format!("; {} left out", count(built.drafts_left_out, "draft")) } else { String::new() });
            Ok(())
        }
        ("serve", []) => serve::serve(root, port).map_err(|e| one(format!("port {port}: {e}"))),
        _ => Err(one(USAGE.into())),
    }
}

fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    let done = path.parent().map_or(Ok(()), fs::create_dir_all).and_then(|()| fs::write(path, text));
    done.map_err(|e| format!("{}: {e}", path.display()))
}

fn start_site(dir: &Path) -> Result<(), String> {
    if dir.join("site.toml").exists() {
        return Err(format!("{} already has a site in it", dir.display()));
    }
    write(
        &dir.join("site.toml"),
        "title = \"My blog\"\ndescription = \"What this blog is about\"\nurl = \"https://example.com\"\nauthor = \"Your name\"\n\n[[menu]]\nname = \"About\"\nlink = \"/about/\"\n",
    )?;
    write(&dir.join("pages/about.md"), "---\ntitle: About\n---\n\nSay who you are.\n")?;
    write(&dir.join("static/robots.txt"), "User-agent: *\nAllow: /\n")?;
    let post = dir.join(format!("posts/{}-hello.md", Date::today()));
    write(&post, "---\ntitle: Hello\ntags: [news]\n---\n\nThe first post. Read more [about me](/about/).\n")?;
    println!("made {0}; now run: cd {0} && inkpress serve", dir.display());
    Ok(())
}
