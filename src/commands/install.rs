use std::fs;
use std::path::{Path, PathBuf};

use vivace::{Command, ParseContext, Positional, VivaceError};

use crate::error::{TerminalUi, VoilaError};
use crate::git_source::GitSource;
use crate::support;
use crate::typst_paths::{self, TypstPackageDirectory};

pub fn command() -> Command {
    Command::new("install")
        .brief("Install a package from a Git URL or alias.")
        .description(
            "Clones the given Git repository (or resolves a _gh/gl/bb_ alias) into a temporary directory, locates its typst.toml — prompting if more than one is found in a monorepo — validates the manifest, and copies it into Typst's data directory under `@<provider>-<owner>/<name>:<version>`.",
        )
        .positional(
            Positional::new("git-source")
                .brief("Git URL or alias (e.g., gh/user/repo[/path]).")
                .required(true),
        )
        .run(run)
}

fn run(ctx: &ParseContext) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let git_source_input = ctx
        .positional(0)
        .ok_or_else(|| VivaceError::MissingRequiredPositional("git-source".to_string()))?;

    println!("Attempting to install from: {git_source_input}");

    let source = GitSource::parse(git_source_input).map_err(|_| {
        VoilaError::with_detail("Invalid Git source URL or alias:", git_source_input)
    })?;

    let temp_dir = tempfile::Builder::new()
        .prefix("typst-build-git-")
        .tempdir()?;

    println!(
        "Cloning {} into {}...",
        source.repo_url_for_clone,
        temp_dir.path().display()
    );
    support::clone_repository(&source, temp_dir.path())?;
    println!("Clone successful.");

    let search_dir = if source.path_in_repo.as_os_str().is_empty() {
        temp_dir.path().to_path_buf()
    } else {
        temp_dir.path().join(&source.path_in_repo)
    };

    let (package_dir, toml_path) = locate_manifest(temp_dir.path(), &search_dir)?;

    let cfg = support::read_package_file(&toml_path)?;
    let pkg = cfg.package.unwrap_or_default();

    support::validate_package_config(pkg.name.as_deref(), pkg.version.as_deref())?;
    let name = pkg.name.as_deref().unwrap();
    let version = pkg.version.as_deref().unwrap();

    support::check_compiler_version(pkg.compiler.as_deref())?;

    let packages_root = typst_paths::package_directory(TypstPackageDirectory::Data)
        .map_err(|e| VoilaError::failure(e.to_string()))?;
    let provider = GitSource::provider_prefix(&source.provider_host);
    let namespace = format!("{provider}-{}", source.user_or_org);
    let final_install_dir = packages_root.join(&namespace).join(name).join(version);

    fs::create_dir_all(&final_install_dir)?;
    println!("Installing to: {}", final_install_dir.display());

    let import_base = format!("{namespace}/{name}");
    support::copy_package_files(
        &package_dir,
        &final_install_dir,
        pkg.exclude.as_deref().unwrap_or(&[]),
        &import_base,
        version,
        pkg.entrypoint.as_deref().unwrap_or("main.typ"),
    )?;

    println!();
    TerminalUi::print_success(&format!(
        "Package '{name}' v{version} installed successfully."
    ));
    println!("You can now import it using: #import \"@{namespace}/{name}:{version}\": ...");
    Ok(())
}

fn locate_manifest(repo_root: &Path, search_dir: &Path) -> Result<(PathBuf, PathBuf), VoilaError> {
    let direct = search_dir.join("typst.toml");
    if direct.is_file() {
        return Ok((search_dir.to_path_buf(), direct));
    }

    println!(
        "typst.toml not found at {}. Searching recursively in {}...",
        direct.display(),
        search_dir.display()
    );

    let found = support::collect_typst_toml_files(search_dir)?;
    if found.is_empty() {
        return Err(VoilaError::with_detail(
            "No typst.toml found under",
            search_dir.display().to_string(),
        ));
    }

    let toml_path = if found.len() == 1 {
        println!("Found typst.toml at: {}", found[0].display());
        found[0].clone()
    } else {
        println!("\nMultiple typst.toml files found. Please choose one to install:");
        for (idx, path) in found.iter().enumerate() {
            let display = support::relative_path(repo_root, path);
            println!("  {}: {display}", idx + 1);
        }
        let choice = support::prompt_selection(found.len())?;
        let selected = found[choice - 1].clone();
        println!("Selected: {}", selected.display());
        selected
    };

    let package_dir = toml_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| repo_root.to_path_buf());
    Ok((package_dir, toml_path))
}
