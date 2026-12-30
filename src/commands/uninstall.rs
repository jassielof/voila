use std::fs;

use vivace::{Command, Flag, ParseContext, Positional, VivaceError};

use crate::error::{TerminalUi, VoilaError};
use crate::typst_paths::{self, TypstPackageDirectory};

pub fn command() -> Command {
    Command::new("uninstall")
        .brief("Remove a package from the Typst data directory (local installs).")
        .description(
            "Deletes an installed package identified as namespace/name (as shown by `voila list`). Pass --version to remove a single version; otherwise every installed version of the package is removed. Only affects local installs, not the Typst Universe cache.",
        )
        .positional(
            Positional::new("package")
                .brief("Installed package as namespace/name (e.g. gh-user/repo).")
                .required(true),
        )
        .flag(
            Flag::string("version")
                .short('v')
                .brief("Remove only this version; omit to remove all installed versions."),
        )
        .run(run)
}

fn run(ctx: &ParseContext) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let spec = ctx
        .positional(0)
        .ok_or_else(|| VivaceError::MissingRequiredPositional("package".to_string()))?;
    let version_only = ctx.string_flag("version");

    let Some((namespace, name)) = spec.split_once('/') else {
        return Err(Box::new(VoilaError::with_detail(
            "Package must be namespace/name (exactly one slash), got:",
            spec,
        )));
    };
    if namespace.is_empty() || name.is_empty() || name.contains('/') {
        return Err(Box::new(VoilaError::with_detail(
            "Package must be namespace/name (exactly one slash), got:",
            spec,
        )));
    }
    if namespace.contains("..") || name.contains("..") {
        return Err(Box::new(VoilaError::with_detail(
            "Invalid package spec:",
            spec,
        )));
    }

    let packages_root = typst_paths::package_directory(TypstPackageDirectory::Data)
        .map_err(|e| VoilaError::failure(e.to_string()))?;

    if let Some(ver) = version_only {
        let target = packages_root.join(namespace).join(name).join(ver);
        if !target.is_dir() {
            return Err(Box::new(VoilaError::with_detail(
                "No such installed version:",
                target.display().to_string(),
            )));
        }
        fs::remove_dir_all(&target)?;
        TerminalUi::print_success(&format!("Removed version {ver} of @{namespace}/{name}."));
        return Ok(());
    }

    let package_dir = packages_root.join(namespace).join(name);
    if !package_dir.is_dir() {
        return Err(Box::new(VoilaError::with_detail(
            "Package is not installed:",
            spec,
        )));
    }
    fs::remove_dir_all(&package_dir)?;
    TerminalUi::print_success(&format!("Removed all versions of @{namespace}/{name}."));
    Ok(())
}
