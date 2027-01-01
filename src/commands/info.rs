use std::fs;
use std::path::{Path, PathBuf};

use semver::Version;
use vivace::{Command, ParseContext, Positional, VivaceError};

use crate::error::{TerminalUi, VoilaError};
use crate::git_source::GitSource;
use crate::support;
use crate::typst_paths::{self, TypstPackageDirectory};

pub const DEFAULT_LOCAL_NAMESPACE: &str = "local";

pub fn command() -> Command {
    Command::new("info")
        .brief("Show information from an installed or remote Typst package/template.")
        .description(
            "Looks up an already-installed package by name first. A bare name is assumed to be a locally bundled package (`bundle`'s default namespace) and resolves to its newest installed version; `namespace/name` and `namespace/name/version` also work, for any namespace. If none is found, treats the argument as a Git source (URL or alias like gh/user/repo) and clones it to inspect its manifest instead. Prints one block per typst.toml found, including the monorepo path when a repository contains more than one package.",
        )
        .help_on_empty_args(true)
        .positional(
            Positional::new("package")
                .brief("Installed package (bare name, namespace/name, or namespace/name/version), or a Git URL/alias to inspect remotely.")
                .required(true),
        )
        .run(run)
}

fn run(ctx: &ParseContext) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let package_name = ctx
        .positional(0)
        .ok_or_else(|| VivaceError::MissingRequiredPositional("package".to_string()))?;

    if try_print_installed_package_info(package_name)? {
        return Ok(());
    }

    let source = GitSource::parse(package_name)
        .map_err(|_| VoilaError::with_detail("Invalid Git source URL or alias:", package_name))?;

    let temp_dir = tempfile::Builder::new()
        .prefix("voila-info-git-")
        .tempdir()?;

    println!("Cloning {}...", source.repo_url_for_clone);
    support::clone_repository(&source, temp_dir.path())?;

    let search_dir = if source.path_in_repo.as_os_str().is_empty() {
        temp_dir.path().to_path_buf()
    } else {
        temp_dir.path().join(&source.path_in_repo)
    };

    let toml_paths = find_manifests(&search_dir)?;
    if toml_paths.is_empty() {
        return Err(Box::new(VoilaError::with_detail(
            "No typst.toml found in the cloned repository:",
            search_dir.display().to_string(),
        )));
    }

    let is_monorepo = toml_paths.len() > 1;
    if is_monorepo {
        TerminalUi::print_heading("Multiple packages found in this monorepo:");
        println!();
    }

    for (idx, toml_path) in toml_paths.iter().enumerate() {
        let rel_dir = support::relative_parent_dir(temp_dir.path(), toml_path);
        print_package_info(toml_path, is_monorepo.then_some(rel_dir.as_str()))?;
        if is_monorepo && idx + 1 < toml_paths.len() {
            println!();
        }
    }

    Ok(())
}

fn find_manifests(search_dir: &Path) -> Result<Vec<PathBuf>, VoilaError> {
    let direct = search_dir.join("typst.toml");
    if direct.is_file() {
        return Ok(vec![direct]);
    }
    support::collect_typst_toml_files(search_dir)
}

/// Resolves `package_name` to an installed package directory under `packages_root`, or `None`.
pub fn resolve_installed_package_dir(packages_root: &Path, package_name: &str) -> Option<PathBuf> {
    let candidate = if package_name.contains('/') {
        package_name.to_string()
    } else {
        format!("{DEFAULT_LOCAL_NAMESPACE}/{package_name}")
    };

    let mut dir_path = packages_root.to_path_buf();
    for seg in candidate.split('/') {
        dir_path.push(seg);
    }

    if !dir_path.is_dir() {
        return None;
    }
    if dir_path.join("typst.toml").is_file() {
        return Some(dir_path);
    }
    newest_version_dir(&dir_path)
}

fn newest_version_dir(package_dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(package_dir).ok()?;
    let mut newest: Option<(Version, PathBuf)> = None;

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        let Ok(ver) = Version::parse(&name) else {
            continue;
        };
        if newest.as_ref().is_none_or(|(best, _)| ver > *best) {
            newest = Some((ver, path));
        }
    }

    newest.map(|(_, path)| path)
}

fn try_print_installed_package_info(package_name: &str) -> Result<bool, VoilaError> {
    let packages_root = typst_paths::package_directory(TypstPackageDirectory::Data)
        .map_err(|e| VoilaError::failure(e.to_string()))?;
    let Some(package_dir) = resolve_installed_package_dir(&packages_root, package_name) else {
        return Ok(false);
    };

    let toml_path = package_dir.join("typst.toml");
    if !toml_path.is_file() {
        return Err(VoilaError::with_detail(
            "No typst.toml found in the package directory:",
            package_dir.display().to_string(),
        ));
    }

    print_package_info(&toml_path, None)?;
    Ok(true)
}

fn print_package_info(toml_path: &Path, monorepo_path: Option<&str>) -> Result<(), VoilaError> {
    let parsed = support::read_package_file(toml_path)?;
    let pkg = parsed.package.unwrap_or_default();

    let name = pkg.name.as_deref().unwrap_or("<unknown>");
    let version = pkg.version.as_deref().unwrap_or("<unknown>");
    let authors = pkg.authors.unwrap_or_default().join(", ");

    if let Some(path) = monorepo_path {
        TerminalUi::print_label("Monorepo Path", if path.is_empty() { "." } else { path });
    }
    TerminalUi::print_label("Package", name);
    TerminalUi::print_label("Version", version);
    if let Some(desc) = pkg.description.as_deref().filter(|s| !s.is_empty()) {
        TerminalUi::print_label("Description", desc);
    }
    if !authors.is_empty() {
        TerminalUi::print_label("Authors", &authors);
    }
    TerminalUi::print_label("License", pkg.license.as_deref().unwrap_or("<unknown>"));
    if let Some(home) = pkg.homepage.as_deref().filter(|s| !s.is_empty()) {
        TerminalUi::print_label("Homepage", home);
    }
    if let Some(repo) = pkg.repository.as_deref().filter(|s| !s.is_empty()) {
        TerminalUi::print_label("Repository", repo);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn resolves_installed_package_dir_by_latest_version() {
        let tmp = tempfile::tempdir().unwrap();
        for sub in [
            "local/mypkg/0.1.0",
            "local/mypkg/0.2.0",
            "gh-typst/letter/0.1.0",
        ] {
            let dir = tmp.path().join(sub);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("typst.toml"), "").unwrap();
        }
        let bare = resolve_installed_package_dir(tmp.path(), "mypkg").unwrap();
        assert!(bare.to_string_lossy().contains("0.2.0"));
        assert!(resolve_installed_package_dir(tmp.path(), "ghost").is_none());
    }
}
