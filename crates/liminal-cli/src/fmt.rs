//! `lim fmt`: Markdown files rewritten in place in the canonical form of
//! their dialect, as `lim convert` writes it.
//!
//! A file is rewritten only when that loses nothing: the emitter reports
//! no loss, the file was read exactly as written, and the text written
//! renders the same HTML as the file. Otherwise the file is named, with
//! why, and left as it is.

use std::collections::BTreeSet;
use std::process::ExitCode;
use std::time::Instant;

use camino::{Utf8Path, Utf8PathBuf};
use liminal_cli::config::{self, Config, Settings};
use liminal_dialect::{Code, Dialect, Problem, Registry};
use liminal_workspace::glob::Glob;
use liminal_workspace::walk;

use crate::output::Output;
use crate::print::{self, counted, fail, note, seconds};

/// What `lim fmt` was asked to do.
pub(crate) struct Fmt {
    /// The files and directories to format; none for the whole site.
    pub(crate) paths: Vec<Utf8PathBuf>,
    /// List the files that would change, and change none.
    pub(crate) check: bool,
    /// The settings file to read instead of looking for one.
    pub(crate) config: Option<Utf8PathBuf>,
    /// Read no settings file.
    pub(crate) no_config: bool,
    /// The Markdown to read and write, over the settings'.
    pub(crate) markdown: Option<liminal_cli::Markdown>,
    /// Patterns to leave out, besides the settings'.
    pub(crate) exclude: Vec<String>,
}

/// How one file went.
enum Outcome {
    /// It is formatted already.
    Same,
    /// It was rewritten, or with `--check` would be.
    Changed,
    /// It cannot be formatted without loss, and was left as it is.
    Refused,
    /// It could not be read or written.
    Failed,
}

/// `lim fmt`. Exit 1 if a file could not be read or written, or with
/// `--check` if one would change; else 3 if a file was left as it is for
/// loss; else 0.
pub(crate) fn fmt(args: &Fmt, started: Instant) -> ExitCode {
    let Some(sites) = sites(args) else {
        return ExitCode::from(1);
    };
    let mut files = Vec::new();
    let mut seen = BTreeSet::new();
    for site in &sites {
        site.config.problems.iter().for_each(print::problem);
        let markdown = args
            .markdown
            .or(site.config.build.markdown)
            .unwrap_or_default()
            .dialect();
        let Some(found) = site_files(&site.root, &site.config, &site.paths, &args.exclude) else {
            return ExitCode::from(1);
        };
        for file in found {
            let Some(parts) = lexical(&file) else {
                return ExitCode::from(1);
            };
            if seen.insert(parts) {
                files.push((file, markdown));
            }
        }
    }
    let registry = liminal_cli::dialects();
    let (mut changed, mut refused, mut failed) = (0, 0, 0);
    let mut listed = Vec::new();
    for (file, markdown) in &files {
        match format_file(&registry, *markdown, file, args.check) {
            Outcome::Same => {}
            Outcome::Changed => {
                changed += 1;
                if args.check {
                    listed.push(file.as_str());
                } else if print::verbose() {
                    note(format_args!(
                        "formatted {}",
                        liminal_cli::report::slashed(file.as_str())
                    ));
                }
            }
            Outcome::Refused => refused += 1,
            Outcome::Failed => failed += 1,
        }
    }
    let printed = print::result(|out| {
        use std::io::Write as _;
        listed.iter().try_for_each(|file| {
            writeln!(
                out,
                "{}",
                liminal_cli::report::shown(&liminal_cli::report::slashed(file), false)
            )
        })
    });
    let mut parts = Vec::new();
    if args.check {
        parts.push(match changed {
            0 => "nothing to format".to_owned(),
            n => format!("{n} to format"),
        });
    } else {
        parts.push(match changed {
            0 => "none changed".to_owned(),
            n => format!("{n} changed"),
        });
    }
    if refused > 0 {
        parts.push(format!("{refused} refused"));
    }
    if failed > 0 {
        parts.push(format!("{failed} not read or written"));
    }
    let verb = if args.check { "checked" } else { "formatted" };
    note(format_args!(
        "{verb} {}: {}, in {}",
        counted(files.len(), "file"),
        parts.join(", "),
        seconds(started.elapsed())
    ));
    if failed > 0 || (args.check && changed > 0) || printed != ExitCode::SUCCESS {
        ExitCode::from(1)
    } else if refused > 0 {
        ExitCode::from(crate::REFUSED)
    } else {
        ExitCode::SUCCESS
    }
}

/// Format the Markdown `file`, or with `check` only say whether it would
/// change.
fn format_file(
    registry: &Registry,
    markdown: &'static dyn Dialect,
    file: &Utf8Path,
    check: bool,
) -> Outcome {
    let _reading = liminal_workspace::reading::reading(file.as_str());
    let source = match std::fs::read(file) {
        Ok(bytes) => bytes,
        Err(error) => {
            fail(format_args!("{file}: {error}"));
            return Outcome::Failed;
        }
    };
    let options = liminal_cli::ConvertOptions::default();
    let id = markdown.id();
    let converted = match liminal_cli::convert_with(
        registry,
        Utf8Path::new("."),
        file,
        id,
        Some(id),
        options,
    ) {
        Ok(converted) => converted,
        Err(error) => {
            print::error(&error);
            return Outcome::Failed;
        }
    };
    if converted.refused {
        converted
            .misread
            .iter()
            .chain(&converted.losses)
            .for_each(print::problem);
        let mut why = Vec::new();
        if !converted.misread.is_empty() {
            why.push("it was not read exactly as written".to_owned());
        }
        if !converted.losses.is_empty() {
            why.push(format!("{id} cannot carry everything in it"));
        }
        refuse(registry, file, id, &why.join(", and "));
        return Outcome::Refused;
    }
    if converted.output == source {
        return Outcome::Same;
    }
    // The emitter reports what it cannot write; the HTML catches what it
    // writes wrong.
    let text = String::from_utf8_lossy(&source);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let formatted = String::from_utf8_lossy(&converted.output);
    let html = |text: &str| {
        liminal_dialect::pipeline::html(registry, markdown, file.as_str(), text)
            .map(|rendered| rendered.html)
            .ok()
    };
    if html(text) != html(&formatted) {
        refuse(
            registry,
            file,
            id,
            "the formatted text would render differently",
        );
        return Outcome::Refused;
    }
    if check {
        return Outcome::Changed;
    }
    match Output::at(file).and_then(|output| output.write(&converted.output)) {
        Ok(()) => Outcome::Changed,
        Err(message) => {
            fail(message);
            Outcome::Failed
        }
    }
}

/// Say that `file`, in the dialect `id`, was left as it is, and `why`.
fn refuse(registry: &Registry, file: &Utf8Path, id: &str, why: &str) {
    print::problem(
        &Problem::new(
            Code::NotConverted,
            format!("not formatted: {why}; the file is left as it is"),
        )
        .in_file(file)
        .with_help(format!(
            "lim fmt rewrites a file only when nothing is lost; `{}` shows what it would write",
            liminal_cli::lossy_convert_command(registry, file, id)
        )),
    );
}

/// Whether `name` is a Markdown file: its extension is one GFM claims.
fn is_markdown(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, extension)| {
        liminal_cli::Markdown::Gfm
            .dialect()
            .extensions()
            .contains(&extension.to_ascii_lowercase().as_str())
    })
}

/// The Markdown pages of a site, found as `lim build` finds them.
struct Site<'a> {
    root: &'a Utf8Path,
    config: &'a Config,
    /// The patterns of `[build] exclude` and `--exclude`.
    exclude: Vec<Glob>,
    /// The output directory's name in the root, to leave out.
    skip: Option<String>,
    /// The pages of the root, by name and path, once walked.
    pages: Option<Vec<(String, Utf8PathBuf)>>,
}

impl Site<'_> {
    /// The Markdown pages under `dir`, by name from it and path, leaving
    /// out the output directory `skip` and what the settings copy as it is.
    fn walk(&self, dir: &Utf8Path, skip: Option<&str>) -> Option<Vec<(String, Utf8PathBuf)>> {
        let copied = |name: &str| {
            walk::is_site_file(name)
                || self
                    .config
                    .build
                    .copy
                    .iter()
                    .any(|glob| Glob::new(glob).matches(name))
        };
        let walked = walk::walk(
            dir,
            &walk::WalkOptions {
                skip,
                exclude: &self.exclude,
                ..walk::WalkOptions::default()
            },
        );
        match walked {
            Ok(walked) => Some(
                walked
                    .files
                    .into_iter()
                    .filter(|file| is_markdown(&file.name) && !copied(&file.name))
                    .map(|file| (file.name, file.path))
                    .collect(),
            ),
            Err(error) => {
                print::error(&error);
                None
            }
        }
    }

    /// The pages of the root, walked once.
    fn pages(&mut self) -> Option<&[(String, Utf8PathBuf)]> {
        if self.pages.is_none() {
            self.pages = Some(self.walk(self.root, self.skip.as_deref())?);
        }
        self.pages.as_deref()
    }

    /// The pages under the directory `path`, named `inside` from the root
    /// (parts, none for the root itself), as paths that start with `path`.
    /// They are the root's pages, so that the settings' patterns match
    /// names from the root.
    fn under(&mut self, path: &Utf8Path, inside: &[String]) -> Option<Vec<Utf8PathBuf>> {
        let prefix = inside.join("/");
        let pages = self.pages()?;
        Some(
            pages
                .iter()
                .filter_map(|(name, _)| {
                    let rest = if prefix.is_empty() {
                        name.as_str()
                    } else {
                        name.strip_prefix(prefix.as_str())?.strip_prefix('/')?
                    };
                    Some(config::under(path, rest))
                })
                .collect(),
        )
    }
}

/// `path` made absolute and folded (see [`walk::lexical`]), or `None`
/// after saying why it cannot be.
fn lexical(path: &Utf8Path) -> Option<Vec<String>> {
    match walk::lexical(path) {
        Ok(parts) => Some(parts),
        Err(error) => {
            print::error(&error);
            None
        }
    }
}

/// A site whose files are formatted with its settings.
struct Settled {
    /// The root of the site.
    root: Utf8PathBuf,
    /// Its settings.
    config: Config,
    /// The paths given that are in it, in order; none for all its pages.
    paths: Vec<Utf8PathBuf>,
}

/// The sites to format, each with the paths given that are in it. With
/// `--config` or `--no-config`, or no paths, there is one: the settings
/// `--config` names, or none, or those `lim check` finds from the current
/// directory. Otherwise each path is in the site of the nearest
/// `Liminal.toml` in its directory or above, found as `lim check` finds
/// one from the current directory, or else in a site of its own directory
/// with no settings. `None`, after saying why, if a path is not there or
/// is a file that is not Markdown, or if settings cannot be read.
fn sites(args: &Fmt) -> Option<Vec<Settled>> {
    let found = |settings: Settings<'_>| match config::find(settings) {
        Ok(found) => Some(found),
        Err(error) => {
            print::error(&error);
            None
        }
    };
    let one = match (&args.config, args.no_config) {
        (Some(file), _) => Some(Settings::File(file, None)),
        (None, true) => Some(Settings::None(None)),
        (None, false) if args.paths.is_empty() => Some(Settings::Find(None)),
        (None, false) => None,
    };
    let mut sites: Vec<Settled> = Vec::new();
    if let Some(settings) = one {
        let (root, config) = found(settings)?;
        sites.push(Settled {
            root,
            config,
            paths: Vec::new(),
        });
    }
    for path in &args.paths {
        let metadata = match std::fs::metadata(path) {
            Ok(metadata) => metadata,
            Err(error) => {
                fail(format_args!("{path}: {error}"));
                return None;
            }
        };
        if !metadata.is_dir() && !is_markdown(path.as_str()) {
            fail(format_args!(
                "{path}: not a Markdown file; lim fmt formats .md and .markdown files"
            ));
            return None;
        }
        if one.is_some() {
            sites[0].paths.push(path.clone());
            continue;
        }
        let dir = if metadata.is_dir() {
            path.as_path()
        } else {
            match path.parent() {
                Some(parent) if !parent.as_str().is_empty() => parent,
                _ => Utf8Path::new("."),
            }
        };
        let (root, config) = found(Settings::FindFrom(dir))?;
        // The same site, however its root is spelled.
        let real = |root: &Utf8Path| std::fs::canonicalize(root).ok();
        let resolved = real(&root);
        let same = sites
            .iter()
            .position(|site| resolved.is_some() && real(&site.root) == resolved);
        match same {
            Some(at) => sites[at].paths.push(path.clone()),
            None => sites.push(Settled {
                root,
                config,
                paths: vec![path.clone()],
            }),
        }
    }
    Some(sites)
}

/// The files to format, in order: those of `paths`, or with none every
/// Markdown page of the site at `root`. A directory is walked as
/// `lim build` walks it, leaving out what the settings and `exclude`
/// leave out, and what `[build] copy` copies as it is; a file is taken as
/// it is. `None`, after saying why, if a directory cannot be read.
fn site_files(
    root: &Utf8Path,
    config: &Config,
    paths: &[Utf8PathBuf],
    exclude: &[String],
) -> Option<Vec<Utf8PathBuf>> {
    let mut site = Site {
        root,
        config,
        exclude: config
            .build
            .exclude
            .iter()
            .chain(exclude)
            .map(|pattern| Glob::new(pattern))
            .collect(),
        skip: config
            .build
            .out
            .as_ref()
            .and_then(|out| walk::out_within_root(root, &config::under(root, out)).ok())
            .flatten(),
        pages: None,
    };
    if paths.is_empty() {
        return Some(site.pages()?.iter().map(|(_, path)| path.clone()).collect());
    }
    let mut chosen = Vec::new();
    let root_parts = lexical(root)?;
    for path in paths {
        if !path.is_dir() {
            chosen.push(path.clone());
        } else if let Some(inside) = lexical(path)?.strip_prefix(root_parts.as_slice()) {
            chosen.extend(site.under(path, inside)?);
        } else {
            let pages = site.walk(path, None)?;
            chosen.extend(pages.into_iter().map(|(_, path)| path));
        }
    }
    Some(chosen)
}
