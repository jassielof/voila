use std::fs;
use std::path::{Path, PathBuf};

use vivace::{Command, Flag, ParseContext, Positional, ValueHint};

use crate::error::{TerminalUi, VoilaError};
use crate::support;
use crate::typst_paths::{self, TypstPackageDirectory};

pub fn command() -> Command {
    Command::new("bundle")
        .brief("Build a Typst package/template from a typst.toml file to be published or installed.")
        .description(
            "Reads the package manifest, validates its name and version, checks the declared Typst compiler requirement, compiles any template listed under `[template]`, and copies the package files (respecting `exclude` patterns) into `<output-dir>/<name>/<version>`, rewriting local imports to the `@<namespace>/<name>:<version>` form along the way.\n\nWithout --output-dir the package goes straight into Typst's local package directory as `<namespace>/<name>/<version>`, so it can be imported right away. An existing package is never overwritten unless `--force` is given.",
        )
        .aliases(["build", "pack"])
        .positional(
            Positional::new("manifest")
                .completion_hint(ValueHint::FilePath)
                .brief("Path to the typst.toml file or its directory. Defaults to the current directory."),
        )
        .flag(
            Flag::string("output-dir")
                .short('o')
                .completion_hint(ValueHint::DirPath)
                .brief("Directory to place `<name>/<version>` in. Defaults to Typst's local package directory."),
        )
        .flag(
            Flag::string("namespace")
                .short('n')
                .default_string("local")
                .brief("Namespace for the package, as in `@<namespace>/<name>`."),
        )
        .flag(
            Flag::bool("force")
                .short('f')
                .brief("Overwrite the package if it already exists."),
        )
        .run(run)
}

fn run(ctx: &ParseContext) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let manifest = manifest_input(ctx.positional(0));
    let output_dir = ctx.string_flag("output-dir");
    let namespace = ctx.string_flag("namespace").unwrap_or("local");
    let force = ctx.bool_flag("force").unwrap_or(false);

    let toml_path = support::resolve_toml_path(Path::new(manifest))?;
    let toml_parent = toml_path.parent().unwrap_or(Path::new("."));
    let toml_dir = resolve_package_dir(toml_parent)?;

    let cfg = support::read_package_file(&toml_path)?;
    let pkg = cfg.package.unwrap_or_default();

    support::validate_package_config(pkg.name.as_deref(), pkg.version.as_deref())?;
    let package_name = pkg.name.as_deref().unwrap();
    let package_version = pkg.version.as_deref().unwrap();
    let package_entrypoint = pkg.entrypoint.as_deref().unwrap_or("main.typ");

    support::validate_package_name(package_name)?;
    support::check_compiler_version(pkg.compiler.as_deref())?;

    let final_output_dir = destination_dir(output_dir, namespace, package_name, package_version)?;

    let already_exists = final_output_dir.is_dir();
    if already_exists && !force {
        return Err(Box::new(VoilaError::with_detail(
            "Package already exists (use --force to overwrite it):",
            final_output_dir.display().to_string(),
        )));
    }

    support::build_template(&toml_dir, cfg.template.as_ref())?;

    let excludes = exclude_patterns(pkg.exclude.as_deref(), output_dir);
    if already_exists {
        remove_existing(&toml_dir, &final_output_dir)?;
    }

    println!("Copying files to: {}", final_output_dir.display());
    let import_base = format!("{namespace}/{package_name}");
    support::copy_package_files(
        &toml_dir,
        &final_output_dir,
        &excludes,
        &import_base,
        package_version,
        package_entrypoint,
    )?;

    TerminalUi::print_success(&format!(
        "Package '{package_name}' v{package_version} built successfully to {}",
        final_output_dir.display()
    ));
    Ok(())
}

pub fn manifest_input(positional: Option<&str>) -> &str {
    positional.unwrap_or(".")
}

pub fn resolve_package_dir(path: &Path) -> Result<PathBuf, VoilaError> {
    fs::canonicalize(path)
        .map_err(|e| VoilaError::with_detail("Failed to resolve package directory:", e.to_string()))
}

fn destination_dir(
    output_dir: Option<&str>,
    namespace: &str,
    package_name: &str,
    package_version: &str,
) -> Result<PathBuf, VoilaError> {
    if let Some(dir) = output_dir {
        return Ok(PathBuf::from(dir).join(package_name).join(package_version));
    }
    let root = typst_paths::package_directory(TypstPackageDirectory::Data)
        .map_err(|e| VoilaError::failure(e.to_string()))?;
    Ok(root
        .join(namespace)
        .join(package_name)
        .join(package_version))
}

fn exclude_patterns(manifest_excludes: Option<&[String]>, output_dir: Option<&str>) -> Vec<String> {
    let mut excludes = manifest_excludes
        .map(<[String]>::to_vec)
        .unwrap_or_default();
    if let Some(dir) = output_dir
        && let Some(name) = Path::new(dir).file_name().and_then(|s| s.to_str())
        && !excludes.iter().any(|e| e == name)
    {
        excludes.push(name.to_string());
    }
    excludes
}

fn remove_existing(toml_dir: &Path, final_output_dir: &Path) -> Result<(), VoilaError> {
    let inner = fs::canonicalize(toml_dir).unwrap_or_else(|_| toml_dir.to_path_buf());
    let outer =
        fs::canonicalize(final_output_dir).unwrap_or_else(|_| final_output_dir.to_path_buf());
    if path_is_same_or_inside(&inner.to_string_lossy(), &outer.to_string_lossy()) {
        return Err(Box::new(VoilaError::with_detail(
            "Refusing to overwrite the package's own source:",
            final_output_dir.display().to_string(),
        ))
        .into_inner());
    }
    fs::remove_dir_all(final_output_dir)
        .map_err(|e| VoilaError::with_detail("Failed to remove existing package:", e.to_string()))
}

trait BoxIntoInner<T> {
    fn into_inner(self) -> T;
}

impl<T> BoxIntoInner<T> for Box<T> {
    fn into_inner(self) -> T {
        *self
    }
}

pub fn path_is_same_or_inside(inner: &str, outer: &str) -> bool {
    if inner.len() < outer.len() {
        return false;
    }
    let prefix = &inner[..outer.len()];
    let matches = if cfg!(target_os = "windows") {
        prefix.eq_ignore_ascii_case(outer)
    } else {
        prefix == outer
    };
    if !matches {
        return false;
    }
    if inner.len() == outer.len() {
        return true;
    }
    let next = inner.as_bytes()[outer.len()] as char;
    let last_outer = outer.chars().last();
    is_sep(next) || last_outer.is_some_and(is_sep)
}

fn is_sep(c: char) -> bool {
    if cfg!(target_os = "windows") {
        c == '\\' || c == '/'
    } else {
        c == '/'
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_is_same_or_inside_checks_path_boundaries() {
        let sep = std::path::MAIN_SEPARATOR_STR;
        assert!(path_is_same_or_inside(
            &format!("a{sep}b{sep}c"),
            &format!("a{sep}b")
        ));
        assert!(!path_is_same_or_inside(
            &format!("a{sep}bc"),
            &format!("a{sep}b")
        ));
    }
}
