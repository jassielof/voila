use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;

/// Which of Typst's two package directories to resolve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypstPackageDirectory {
    /// Packages downloaded from Typst Universe (`@preview/...`).
    Cache,
    /// Locally installed packages (`@local/...` and custom namespaces).
    Data,
}

impl TypstPackageDirectory {
    fn override_variable(self) -> &'static str {
        match self {
            Self::Cache => "TYPST_PACKAGE_CACHE_PATH",
            Self::Data => "TYPST_PACKAGE_PATH",
        }
    }
}

/// Target operating system used for platform-specific Typst directory resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformOs {
    Windows,
    MacOs,
    Linux,
}

impl PlatformOs {
    pub fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Linux
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypstPathError {
    HomeDirectoryNotFound,
}

impl fmt::Display for TypstPathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::HomeDirectoryNotFound => write!(f, "could not determine home directory"),
        }
    }
}

impl std::error::Error for TypstPathError {}

struct Location {
    variable: Option<&'static str>,
    home_suffix: &'static [&'static str],
}

fn location(os: PlatformOs, package: TypstPackageDirectory) -> Location {
    match os {
        PlatformOs::Windows => match package {
            TypstPackageDirectory::Data => Location {
                variable: Some("APPDATA"),
                home_suffix: &["AppData", "Roaming"],
            },
            TypstPackageDirectory::Cache => Location {
                variable: Some("LOCALAPPDATA"),
                home_suffix: &["AppData", "Local"],
            },
        },
        PlatformOs::MacOs => match package {
            TypstPackageDirectory::Data => Location {
                variable: None,
                home_suffix: &["Library", "Application Support"],
            },
            TypstPackageDirectory::Cache => Location {
                variable: None,
                home_suffix: &["Library", "Caches"],
            },
        },
        PlatformOs::Linux => match package {
            TypstPackageDirectory::Data => Location {
                variable: Some("XDG_DATA_HOME"),
                home_suffix: &[".local", "share"],
            },
            TypstPackageDirectory::Cache => Location {
                variable: Some("XDG_CACHE_HOME"),
                home_suffix: &[".cache"],
            },
        },
    }
}

/// Returns Typst's package directory for the current platform and environment.
pub fn package_directory(package: TypstPackageDirectory) -> Result<PathBuf, TypstPathError> {
    let env: HashMap<String, String> = std::env::vars().collect();
    package_directory_for(package, PlatformOs::current(), &env)
}

/// Returns Typst's package directory for a given OS and environment map.
pub fn package_directory_for(
    package: TypstPackageDirectory,
    os: PlatformOs,
    env: &HashMap<String, String>,
) -> Result<PathBuf, TypstPathError> {
    if let Some(path) = non_empty(env.get(package.override_variable())) {
        return Ok(PathBuf::from(path));
    }

    let base = base_directory(package, os, env)?;
    let mut path = base;
    path.push("typst");
    path.push("packages");
    Ok(path)
}

fn base_directory(
    package: TypstPackageDirectory,
    os: PlatformOs,
    env: &HashMap<String, String>,
) -> Result<PathBuf, TypstPathError> {
    let place = location(os, package);
    if let Some(var) = place.variable
        && let Some(path) = non_empty(env.get(var))
    {
        return Ok(PathBuf::from(path));
    }

    let home = home_directory(os, env).ok_or(TypstPathError::HomeDirectoryNotFound)?;
    let mut path = PathBuf::from(home);
    for segment in place.home_suffix {
        path.push(segment);
    }
    Ok(path)
}

fn home_directory(os: PlatformOs, env: &HashMap<String, String>) -> Option<&str> {
    if os == PlatformOs::Windows
        && let Some(profile) = non_empty(env.get("USERPROFILE"))
    {
        return Some(profile);
    }
    non_empty(env.get("HOME"))
}

fn non_empty(value: Option<&String>) -> Option<&str> {
    value.map(String::as_str).filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::PathBuf;

    use super::*;

    fn expect_package_dir(
        os: PlatformOs,
        pkg: TypstPackageDirectory,
        vars: &[(&str, &str)],
        expected_parts: &[&str],
    ) {
        let env: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        let actual = package_directory_for(pkg, os, &env).unwrap();
        let mut expected = PathBuf::new();
        for p in expected_parts {
            expected.push(p);
        }
        assert_eq!(actual, expected);
    }

    #[test]
    fn data_and_cache_resolve_per_platform() {
        expect_package_dir(
            PlatformOs::Windows,
            TypstPackageDirectory::Data,
            &[("APPDATA", "R")],
            &["R", "typst", "packages"],
        );
        expect_package_dir(
            PlatformOs::Windows,
            TypstPackageDirectory::Cache,
            &[("LOCALAPPDATA", "L")],
            &["L", "typst", "packages"],
        );
        expect_package_dir(
            PlatformOs::Windows,
            TypstPackageDirectory::Data,
            &[("USERPROFILE", "H")],
            &["H", "AppData", "Roaming", "typst", "packages"],
        );
        expect_package_dir(
            PlatformOs::Windows,
            TypstPackageDirectory::Cache,
            &[("USERPROFILE", "H")],
            &["H", "AppData", "Local", "typst", "packages"],
        );
        expect_package_dir(
            PlatformOs::MacOs,
            TypstPackageDirectory::Data,
            &[("HOME", "H")],
            &["H", "Library", "Application Support", "typst", "packages"],
        );
        expect_package_dir(
            PlatformOs::MacOs,
            TypstPackageDirectory::Cache,
            &[("HOME", "H")],
            &["H", "Library", "Caches", "typst", "packages"],
        );
        expect_package_dir(
            PlatformOs::Linux,
            TypstPackageDirectory::Data,
            &[("XDG_DATA_HOME", "D")],
            &["D", "typst", "packages"],
        );
        expect_package_dir(
            PlatformOs::Linux,
            TypstPackageDirectory::Cache,
            &[("XDG_CACHE_HOME", "C")],
            &["C", "typst", "packages"],
        );
        expect_package_dir(
            PlatformOs::Linux,
            TypstPackageDirectory::Data,
            &[("HOME", "H")],
            &["H", ".local", "share", "typst", "packages"],
        );
        expect_package_dir(
            PlatformOs::Linux,
            TypstPackageDirectory::Cache,
            &[("HOME", "H")],
            &["H", ".cache", "typst", "packages"],
        );
    }

    #[test]
    fn env_overrides_and_empty_vars_and_missing_home() {
        expect_package_dir(
            PlatformOs::Linux,
            TypstPackageDirectory::Data,
            &[
                ("TYPST_PACKAGE_PATH", "custom/data"),
                ("XDG_DATA_HOME", "D"),
            ],
            &["custom/data"],
        );
        expect_package_dir(
            PlatformOs::Linux,
            TypstPackageDirectory::Cache,
            &[("TYPST_PACKAGE_CACHE_PATH", "custom/cache"), ("HOME", "H")],
            &["custom/cache"],
        );
        expect_package_dir(
            PlatformOs::Linux,
            TypstPackageDirectory::Data,
            &[
                ("TYPST_PACKAGE_PATH", ""),
                ("XDG_DATA_HOME", ""),
                ("HOME", "H"),
            ],
            &["H", ".local", "share", "typst", "packages"],
        );

        let empty = HashMap::new();
        assert_eq!(
            package_directory_for(TypstPackageDirectory::Data, PlatformOs::Linux, &empty),
            Err(TypstPathError::HomeDirectoryNotFound)
        );
    }
}
