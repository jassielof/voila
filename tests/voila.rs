use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use semver::Version;
use voila::commands::{bundle, info};
use voila::git_source::GitSource;
use voila::manifest::PackageManifest;
use voila::support;
use voila::typst_paths::{
    PlatformOs, TypstPackageDirectory, TypstPathError, package_directory_for,
};
use voila::version::matches_version_req;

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

#[test]
fn parses_git_aliases_and_urls() {
    let alias = GitSource::parse("gh/example/demo/templates/report").unwrap();
    assert_eq!(
        alias.repo_url_for_clone,
        "https://github.com/example/demo.git"
    );
    assert_eq!(alias.git_ref, None);
    assert_eq!(
        alias.path_in_repo,
        PathBuf::from("templates").join("report")
    );

    let gh = GitSource::parse("https://github.com/example/demo/tree/main/packages/report").unwrap();
    assert_eq!(gh.repo_url_for_clone, "https://github.com/example/demo.git");
    assert_eq!(gh.git_ref.as_deref(), Some("main"));
    assert_eq!(gh.path_in_repo, PathBuf::from("packages").join("report"));

    let gl = GitSource::parse("https://gitlab.com/org/repo/-/tree/v1.0/sub").unwrap();
    assert_eq!(gl.repo_url_for_clone, "https://gitlab.com/org/repo.git");
    assert_eq!(gl.git_ref.as_deref(), Some("v1.0"));
    assert_eq!(gl.path_in_repo, PathBuf::from("sub"));

    let bb = GitSource::parse("https://bitbucket.org/team/pkg.git").unwrap();
    assert_eq!(bb.repo_url_for_clone, "https://bitbucket.org/team/pkg.git");
    assert_eq!(bb.git_ref, None);
}

#[test]
fn version_requirements_support_all_operators() {
    let v = Version::parse("0.13.0").unwrap();
    let cases = [
        (">0.12.0", true),
        (">0.13.0", false),
        ("<0.14.0", true),
        ("<0.13.0", false),
        (">=0.13.0", true),
        (">=0.13.1", false),
        ("<=0.13.0", true),
        ("<=0.12.9", false),
        ("==0.13.0", true),
        ("=0.13.0", true),
        ("=0.13.1", false),
        ("!=0.13.0", false),
        ("!=0.12.0", true),
        ("0.13.0", true),
        ("0.14.0", false),
        (">= 0.12.0", true),
        (">=0.12.0 <0.14.0", true),
        (">=0.12.0 <0.13.0", false),
        (">=", false),
        (">=not-a-version", false),
    ];
    for (req, expected) in cases {
        assert_eq!(matches_version_req(req, &v), expected, "req: {req}");
    }
}

#[test]
fn glob_and_exclude_honors_gitignore_semantics() {
    assert!(support::glob_match("*.typ", "a.typ"));
    assert!(!support::glob_match("*.typ", "dir/a.typ"));
    assert!(support::glob_match("**/*.typ", "dir/sub/a.typ"));
    assert!(support::glob_match("[abc]x", "bx"));
    assert!(support::glob_match("[!abc]x", "dx"));

    let pdf = vec!["*.pdf".to_string()];
    assert!(support::should_exclude("doc.pdf", false, &pdf));
    assert!(support::should_exclude(
        "nested/deeply/manual.pdf",
        false,
        &pdf
    ));
    assert!(!support::should_exclude("sub/doc.typ", false, &pdf));

    let anchored = vec!["/*.pdf".to_string()];
    assert!(support::should_exclude("doc.pdf", false, &anchored));
    assert!(!support::should_exclude("sub/doc.pdf", false, &anchored));

    let dir_only = vec!["build/".to_string()];
    assert!(support::should_exclude("build", true, &dir_only));
    assert!(support::should_exclude("build/x.txt", false, &dir_only));
    assert!(!support::should_exclude("build", false, &dir_only));
}

#[test]
fn copy_package_files_rewrites_manifests_and_imports_and_skips_exclusions() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    let dst = tmp.path().join("dst");
    fs::create_dir_all(src.join("sub")).unwrap();
    fs::create_dir_all(src.join("out")).unwrap();

    fs::write(
        src.join("typst.toml"),
        "#:schema https://example.com/s.json\n[package]\nname = \"p\"\n",
    )
    .unwrap();
    fs::write(
        src.join("main.typ"),
        "#import \"../main.typ\": *\nplain line\n",
    )
    .unwrap();
    fs::write(src.join("sub/nested.typ"), "#import \"../main.typ\": x\n").unwrap();
    fs::write(src.join("data.bin"), [0x00, 0x01, b'r', b'a', b'w']).unwrap();
    fs::write(src.join("out/skipped.txt"), "build output").unwrap();

    support::copy_package_files(
        &src,
        &dst,
        &["out".to_string()],
        "local/p",
        "0.1.0",
        "main.typ",
    )
    .unwrap();

    assert_eq!(
        fs::read_to_string(dst.join("typst.toml")).unwrap(),
        "[package]\nname = \"p\"\n"
    );
    assert_eq!(
        fs::read_to_string(dst.join("main.typ")).unwrap(),
        "#import \"@local/p:0.1.0\": *\nplain line\n"
    );
    assert_eq!(
        fs::read_to_string(dst.join("sub/nested.typ")).unwrap(),
        "#import \"@local/p:0.1.0\": x\n"
    );
    assert_eq!(
        fs::read(dst.join("data.bin")).unwrap(),
        vec![0x00, 0x01, b'r', b'a', b'w']
    );
    assert!(!dst.join("out/skipped.txt").exists());
}

#[test]
fn validates_package_names_and_parses_manifest() {
    assert!(support::is_valid_package_name("example-package"));
    assert!(support::is_valid_package_name("my_pkg"));
    assert!(!support::is_valid_package_name("MyPackage"));
    assert!(!support::is_valid_package_name("foo--bar"));
    assert!(!support::is_valid_package_name("../foo"));

    let manifest = PackageManifest::parse(
        r#"
        [package]
        name = "my-pkg"
        version = "0.2.1"
        authors = ["Alice", "Bob"]
        exclude = ["*.pdf"]
        [template]
        path = "template"
        entrypoint = "main.typ"
        "#,
    )
    .unwrap();
    assert_eq!(
        manifest.package.as_ref().unwrap().name.as_deref(),
        Some("my-pkg")
    );
    assert_eq!(
        manifest.template.as_ref().unwrap().path.as_deref(),
        Some("template")
    );
}

#[test]
fn bundle_and_info_helpers_and_cli_parsing() {
    let sep = std::path::MAIN_SEPARATOR_STR;
    assert!(bundle::path_is_same_or_inside(
        &format!("a{sep}b{sep}c"),
        &format!("a{sep}b")
    ));
    assert!(!bundle::path_is_same_or_inside(
        &format!("a{sep}bc"),
        &format!("a{sep}b")
    ));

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
    let bare = info::resolve_installed_package_dir(tmp.path(), "mypkg").unwrap();
    assert!(bare.to_string_lossy().contains("0.2.0"));
    assert!(info::resolve_installed_package_dir(tmp.path(), "ghost").is_none());

    let mut app = voila::make_app();
    let ctx = app.parse_from(&["bundle"]).unwrap();
    assert!(!ctx.help_requested);
    assert_eq!(ctx.positional(0), None);
    assert_eq!(ctx.string_flag("namespace"), Some("local"));
}
