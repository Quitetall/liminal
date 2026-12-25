//! `lim init`: a new site to start from.

use std::fs;

use anyhow::{Context, Result};
use camino::{Utf8Path, Utf8PathBuf};
use liminal_dialect::{Code, Problem};

use crate::config::{FILE, under};
use crate::report::Problems;

/// The settings of a new site, `{title}` its title as a TOML string.
const SETTINGS: &str = r#"# The settings of this site, for lim build, lim check, lim serve and
# lim fmt. Every key is optional; the guide describes them all, at
# https://quitetall.github.io/liminal/config.html
# A flag on the command line wins over a key here.

[site]
title = {title}
# base_url = "https://example.com/"
# lang = "en"
# description = "What this site is about."
# favicon = "favicon.ico"

[build]
# Where lim build writes the site, relative to this file.
out = "site"
# How .md files are read. "gfmx" is GitHub's Markdown with attributes,
# divs, spans, definition lists, math, alerts and citations, so that
# lim query finds a heading written ## Fix login {.task status=open}; a
# file without them reads as GitHub reads it. "gfm", the default without
# this key, and "commonmark" read none of them.
markdown = "gfmx"
# Files and directories to leave out.
# exclude = ["drafts"]
# Files no dialect reads to make pages of anyway, read as plain text.
# pages = ["*.log"]
# Files to copy as they are, even if a dialect reads them.
# copy = ["downloads/*"]

[style]
# Stylesheets every page links after the default one.
# css = ["style.css"]
# Leave the default stylesheet out.
# default = false

# The guide describes the other sections: [nav] for the order of pages,
# [scripts] to leave the pages' scripts out, [classes] for the attributes
# a class's elements take, [links] for links lim check leaves alone, and
# [run] for what lim run allows a block.
"#;

const INDEX: &str = "# Welcome

This site is built by Liminal from the files in this directory. Each
Markdown file is a page, and `lim build` writes them all to `site/`.

Start with the [first note](notes/first-note.md), or add pages of your own.
";

const FIRST_NOTE: &str = "# First note

A page of its own. Links between pages are checked: `lim check` says so
when one names a page that does not exist.

Back to the [welcome page](../index.md).
";

const GITIGNORE: &str = "# What lim build writes.\n/site/\n";

/// The files `lim init` writes, by path from the directory.
fn files(title: &str) -> [(&'static str, String); 4] {
    // A JSON string is a TOML basic string.
    let title = serde_json::Value::String(title.to_owned()).to_string();
    [
        (FILE, SETTINGS.replace("{title}", &title)),
        ("index.md", INDEX.to_owned()),
        ("notes/first-note.md", FIRST_NOTE.to_owned()),
        (".gitignore", GITIGNORE.to_owned()),
    ]
}

/// Write `text` to a new file at `path`, failing if there is one. On Unix
/// it is made with mode 644 less the umask, so it never gives more than the
/// umask allows and everyone else can never write to it, which `lim` needs
/// to read the settings when it looks for them.
fn write_new(path: &Utf8Path, text: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o644);
    }
    let mut file = options.open(path)?;
    file.write_all(text.as_bytes())
}

/// Write a new site into `dir`, creating it if need be: its settings, a
/// welcome page that links to a second page, that page, and a `.gitignore`
/// for the output directory. The site is titled after the directory. Returns
/// the files written.
///
/// # Errors
///
/// Fails, writing nothing, with a [`Code::InitWouldOverwrite`] problem for
/// each file that is there already; and fails if a file cannot be written.
pub fn init(dir: &Utf8Path) -> Result<Vec<Utf8PathBuf>> {
    let absolute =
        std::path::absolute(dir).with_context(|| format!("cannot make {dir} absolute"))?;
    let title = absolute
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("My site");
    let files = files(title);
    let there: Vec<Problem> = files
        .iter()
        .map(|(name, _)| under(dir, name))
        .filter(|path| fs::symlink_metadata(path).is_ok())
        .map(|path| {
            Problem::new(
                Code::InitWouldOverwrite,
                "lim init would overwrite this file, so it wrote nothing",
            )
            .in_file(path)
        })
        .collect();
    if !there.is_empty() {
        return Err(Problems(there).into());
    }
    // A directory made here is made with mode 755 less the umask, so
    // everyone else can never write to it, as the directory of a
    // Liminal.toml must be for `lim` to read it when it looks; one that was
    // there is left as it is.
    if !dir.exists() {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt as _;
            builder.mode(0o755);
        }
        builder
            .create(dir)
            .with_context(|| format!("create {dir}"))?;
    }
    let mut written = Vec::with_capacity(files.len());
    for (name, text) in files {
        let path = under(dir, name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).with_context(|| format!("create {parent}"))?;
        }
        write_new(&path, &text).with_context(|| format!("write {path}"))?;
        written.push(path);
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_written_read_back_without_problems() {
        for title in ["notes", "Brian's \"site\""] {
            let [(_, settings), ..] = files(title);
            let config = crate::config::Config::parse(Utf8Path::new(FILE), &settings).unwrap();
            assert!(config.problems.is_empty(), "{:?}", config.problems);
            assert_eq!(config.site.title.as_deref(), Some(title));
            assert_eq!(config.build.out.as_deref(), Some(Utf8Path::new("site")));
        }
        assert!(GITIGNORE.contains("/site/"));
    }
}
