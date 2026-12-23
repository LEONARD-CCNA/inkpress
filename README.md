# inkpress

A static site generator in Rust: a folder of Markdown goes in, a fast blog comes out. Two thousand posts take about half a second, and if any link on the site is broken, the build stops and tells you which.

![The front page of the example blog](docs/front.png)

## Try it

You need [Rust 1.88](https://rustup.rs) or newer.

```bash
cargo install --path .
inkpress new myblog && cd myblog
inkpress serve
```

Open http://127.0.0.1:4000 and edit a post: the page updates as soon as you save. To see the site in the picture, run `inkpress serve` in the [example](example) folder.

```bash
inkpress post "Reading an error message"   # starts a draft
inkpress build                             # writes the site to public/
```

```text
3 posts, 16 files in 2 ms, all links checked; 1 draft left out
```

`public/` is plain files. Put it on GitHub Pages, Netlify or any web server.

## Writing

```markdown
---
title: Reading an error message
date: 2026-12-10
tags: [debugging, habits]
summary: Optional. The first paragraph is used if you leave it out.
draft: true
---

Read the first line, then see [the last post](/what-a-subnet-mask-does/).
```

The date can go in the file name instead: `2026-12-10-reading-an-error-message.md`. Pages without a date, like About, go in `pages/`. Pictures and other files go in `static/`.

| Folder | What's in it |
|---|---|
| `site.toml` | the site's title, address, author, menu and posts per page |
| `posts/`, `pages/` | Markdown |
| `static/` | copied as it is |
| `theme/` | optional: your own version of any file in the [built-in theme](theme) |

## What you get

- A front page and a page for each tag, split into numbered pages
- A contents list on posts with several headings, reading times, and links to the posts before and after
- An RSS feed, a sitemap, a 404 page, descriptions for search engines and link previews
- A theme that works on phones and in dark mode, in one 4 KB stylesheet with no scripts
- Tables, footnotes, task lists and strikethrough

![A post with a contents list](docs/post.png)

## Mistakes it catches

Everything wrong is reported in one go, and nothing is written until it's fixed:

```text
posts/2026-01-02-bad.md: line 3: there's no setting called "colour"
posts/no-date.md: there's no date; add one, or start the file name with it
/one/: the link "/gone/" leads nowhere
/one/: the link "/two/#nope" points at a heading that isn't there
```

It also refuses to write into a folder holding files it didn't make, so a slip in `--out` can't wipe your work.

Links to other websites aren't checked.

## Layout

```text
src/content.rs   settings at the top of a file, Markdown, headings and web addresses
src/site.rs      builds every page in memory, checks the links, writes the files
src/serve.rs     the preview server, which rebuilds and refreshes as you write
src/date.rs      dates
theme/           the built-in templates and stylesheet
```

Markdown is parsed by [pulldown-cmark](https://crates.io/crates/pulldown-cmark), templates by [minijinja](https://crates.io/crates/minijinja).

## Tests

```bash
cargo test
```

They build whole sites and look at the pages: links under a sub-folder address, tags that differ only in capitals, feed links, every kind of mistake, and a theme of your own. One starts a site with the real program, edits it while the preview is running and checks that the open page is told. CI also validates the feed and sitemap with `xmllint` and builds a site of two thousand posts.

## Licence

MIT
