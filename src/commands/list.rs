use std::cmp::Ordering;
use std::fs;
use std::path::Path;

use semver::Version;
use vivace::{Command, Flag, ParseContext};

use crate::error::{TerminalUi, VoilaError};
use crate::support;
use crate::typst_paths::{self, TypstPackageDirectory};

struct VersionInfo {
    version: String,
    description: String,
}

pub fn command() -> Command {
    Command::new("list")
        .brief("List installed Typst packages.")
        .description(
            "Lists packages from the Typst data directory (installed via `voila install`) and the Typst Universe cache, grouped by namespace, with all installed versions and a description sourced from the newest available typst.toml. Shows both by default.",
        )
        .flag(
            Flag::bool("universe")
                .brief("List only Universe (cache) packages installed from Typst Universe."),
        )
        .flag(Flag::bool("local").brief("List only packages from the data directory."))
        .flag(Flag::string("namespace").brief("Filter packages by namespace."))
        .run(run)
}

fn run(ctx: &ParseContext) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let want_local = ctx.bool_flag("local").unwrap_or(false);
    let want_universe = ctx.bool_flag("universe").unwrap_or(false);
    let namespace = ctx.string_flag("namespace");
    let list_all = !want_local && !want_universe;

    if want_local || list_all {
        let root = typst_paths::package_directory(TypstPackageDirectory::Data)
            .map_err(|e| VoilaError::failure(e.to_string()))?;
        TerminalUi::print_heading("Data Packages");
        list_packages_in_root(&root, "data", namespace)?;
    }

    if want_universe || list_all {
        let root = typst_paths::package_directory(TypstPackageDirectory::Cache)
            .map_err(|e| VoilaError::failure(e.to_string()))?;
        TerminalUi::print_heading("Cache Packages");
        list_packages_in_root(&root, "cache", namespace)?;
    }

    Ok(())
}

fn list_packages_in_root(
    packages_root: &Path,
    root_type: &str,
    filter_namespace: Option<&str>,
) -> Result<usize, VoilaError> {
    if !packages_root.is_dir() {
        TerminalUi::print_muted(&format!(
            "  No packages found in {root_type} directory ({} does not exist).",
            packages_root.display()
        ));
        return Ok(0);
    }

    let mut namespaces: Vec<String> = fs::read_dir(packages_root)
        .map_err(|e| VoilaError::with_detail("Failed to read directory:", e.to_string()))?
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    namespaces.sort();

    let mut count = 0;
    for ns in namespaces {
        if let Some(expected) = filter_namespace {
            if ns != expected {
                continue;
            }
        }
        count += list_namespace(&packages_root.join(&ns), &ns)?;
    }

    if count == 0 {
        if let Some(ns) = filter_namespace {
            TerminalUi::print_muted(&format!(
                "  No {root_type} packages found with namespace '{ns}'."
            ));
        } else {
            TerminalUi::print_muted(&format!("  No {root_type} packages found."));
        }
    }

    Ok(count)
}

fn list_namespace(namespace_path: &Path, namespace: &str) -> Result<usize, VoilaError> {
    let mut pkgs: Vec<String> = fs::read_dir(namespace_path)
        .map_err(|e| VoilaError::with_detail("Failed to read namespace:", e.to_string()))?
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    pkgs.sort();

    let mut count = 0;
    for pkg in pkgs {
        count += list_package(&namespace_path.join(&pkg), namespace, &pkg)?;
    }
    Ok(count)
}

fn list_package(
    package_path: &Path,
    namespace: &str,
    package_name: &str,
) -> Result<usize, VoilaError> {
    let mut versions = Vec::new();
    for entry in fs::read_dir(package_path)
        .map_err(|e| VoilaError::with_detail("Failed to read package dir:", e.to_string()))?
        .flatten()
    {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Ok(ver_name) = entry.file_name().into_string() else {
            continue;
        };
        let description = read_package_description(&path);
        versions.push(VersionInfo {
            version: ver_name,
            description,
        });
    }

    if versions.is_empty() {
        return Ok(0);
    }

    versions.sort_by(
        |a, b| match (Version::parse(&a.version), Version::parse(&b.version)) {
            (Ok(pa), Ok(pb)) => pb.cmp(&pa),
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            (Err(_), Err(_)) => b.version.cmp(&a.version),
        },
    );

    TerminalUi::print_package_header(&format!("@{namespace}/{package_name}"));
    let version_list: Vec<&str> = versions.iter().map(|v| v.version.as_str()).collect();
    println!("    Versions: {}", version_list.join(", "));
    if let Some(desc) = versions
        .iter()
        .map(|v| v.description.as_str())
        .find(|d| !d.is_empty())
    {
        println!("    Description: {desc}");
    }

    Ok(versions.len())
}

fn read_package_description(version_dir: &Path) -> String {
    let toml_path = version_dir.join("typst.toml");
    if !toml_path.is_file() {
        return String::new();
    }
    support::read_package_file(&toml_path)
        .ok()
        .and_then(|m| m.package)
        .and_then(|p| p.description)
        .unwrap_or_default()
}
