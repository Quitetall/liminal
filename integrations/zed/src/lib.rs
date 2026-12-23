//! The Zed extension for Liminal: starts `lim lsp` for Markdown files.
//!
//! `lim` is found, in order, at the `lsp.liminal.binary.path` setting, on
//! the worktree's PATH, or in a release downloaded from GitHub.

use std::fs;

use zed_extension_api::{self as zed, LanguageServerId, Result, settings::LspSettings};

const REPOSITORY: &str = "Quitetall/liminal";

struct Liminal {
    downloaded: Option<String>,
}

impl Liminal {
    /// The release target name for this platform, as `release.yml` names it.
    fn target() -> Result<&'static str> {
        match zed::current_platform() {
            (zed::Os::Linux, zed::Architecture::X8664) => Ok("x86_64-unknown-linux-gnu"),
            (zed::Os::Mac, zed::Architecture::Aarch64) => Ok("aarch64-apple-darwin"),
            (zed::Os::Windows, zed::Architecture::X8664) => Ok("x86_64-pc-windows-msvc"),
            _ => Err("there is no lim release for this platform: install lim \
                      (cargo install --git https://github.com/Quitetall/liminal liminal-cli) \
                      and put it on PATH"
                .into()),
        }
    }

    /// `lim` from the latest release, downloaded once into the extension's
    /// own directory. When GitHub cannot be reached, the release downloaded
    /// before.
    fn download(&mut self, id: &LanguageServerId) -> Result<String> {
        if let Some(path) = &self.downloaded
            && is_file(path)
        {
            return Ok(path.clone());
        }
        let target = Self::target()?;
        let windows = matches!(zed::current_platform().0, zed::Os::Windows);
        let (archive, kind, exe) = if windows {
            ("zip", zed::DownloadedFileType::Zip, "lim.exe")
        } else {
            ("tar.gz", zed::DownloadedFileType::GzipTar, "lim")
        };
        zed::set_language_server_installation_status(
            id,
            &zed::LanguageServerInstallationStatus::CheckingForUpdate,
        );
        let release = match zed::latest_github_release(
            REPOSITORY,
            zed::GithubReleaseOptions {
                require_assets: true,
                pre_release: false,
            },
        ) {
            Ok(release) => release,
            // Offline, or over GitHub's rate limit.
            Err(error) => {
                let path = Self::earlier_download(target, exe).ok_or_else(|| {
                    format!("cannot find the latest lim release on GitHub: {error}")
                })?;
                self.downloaded = Some(path.clone());
                return Ok(path);
            }
        };
        let version = release.version.trim_start_matches('v');
        let name = format!("lim-{version}-{target}");
        let asset_name = format!("{name}.{archive}");
        let asset = release
            .assets
            .iter()
            .find(|asset| asset.name == asset_name)
            .ok_or_else(|| format!("the latest lim release has no {asset_name}"))?;
        let dir = format!("lim-{version}");
        let path = format!("{dir}/{name}/{exe}");
        if !is_file(&path) {
            zed::set_language_server_installation_status(
                id,
                &zed::LanguageServerInstallationStatus::Downloading,
            );
            zed::download_file(&asset.download_url, &dir, kind)
                .map_err(|error| format!("cannot download {asset_name}: {error}"))?;
            zed::make_file_executable(&path)?;
            // Older downloads are no longer needed.
            if let Ok(entries) = fs::read_dir(".") {
                for entry in entries.flatten() {
                    let file = entry.file_name();
                    let file = file.to_string_lossy();
                    if file.starts_with("lim-") && file != dir {
                        let _ = fs::remove_dir_all(entry.path());
                    }
                }
            }
        }
        self.downloaded = Some(path.clone());
        Ok(path)
    }

    /// `lim` from a release downloaded before, if one is here.
    fn earlier_download(target: &str, exe: &str) -> Option<String> {
        fs::read_dir(".").ok()?.flatten().find_map(|entry| {
            let dir = entry.file_name().into_string().ok()?;
            let version = dir.strip_prefix("lim-")?;
            let path = format!("{dir}/lim-{version}-{target}/{exe}");
            is_file(&path).then_some(path)
        })
    }
}

fn is_file(path: &str) -> bool {
    fs::metadata(path).is_ok_and(|meta| meta.is_file())
}

impl zed::Extension for Liminal {
    fn new() -> Self {
        Self { downloaded: None }
    }

    fn language_server_command(
        &mut self,
        id: &LanguageServerId,
        worktree: &zed::Worktree,
    ) -> Result<zed::Command> {
        let binary = LspSettings::for_worktree("liminal", worktree)
            .ok()
            .and_then(|settings| settings.binary);
        let arguments = binary
            .as_ref()
            .and_then(|binary| binary.arguments.clone())
            .unwrap_or_else(|| vec!["lsp".into()]);
        let env = binary
            .as_ref()
            .and_then(|binary| binary.env.clone())
            .map(|env| env.into_iter().collect())
            .unwrap_or_else(|| worktree.shell_env());
        let command = match binary.and_then(|binary| binary.path) {
            Some(path) => path,
            None => match worktree.which("lim") {
                Some(path) => path,
                None => self.download(id)?,
            },
        };
        Ok(zed::Command {
            command,
            args: arguments,
            env,
        })
    }
}

zed::register_extension!(Liminal);
