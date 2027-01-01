use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use semver::Version;

use crate::error::VoilaError;
use crate::git_source::GitSource;
use crate::manifest::{PackageManifest, TemplateSection};
use crate::version::matches_version_req;

/// Reads and parses a `typst.toml` manifest from disk.
pub fn read_package_file(toml_path: &Path) -> Result<PackageManifest, VoilaError> {
    let content = fs::read_to_string(toml_path).map_err(|e| {
        VoilaError::with_detail(
            format!("Failed to read {}:", toml_path.display()),
            e.to_string(),
        )
    })?;
    PackageManifest::parse(&content).map_err(|e| {
        VoilaError::with_detail(
            format!("Failed to parse {}:", toml_path.display()),
            e.to_string(),
        )
    })
}

/// Resolves `input_path` to a `typst.toml` file path (accepting either the file or its directory).
pub fn resolve_toml_path(input_path: &Path) -> Result<PathBuf, VoilaError> {
    if input_path.is_file() {
        return Ok(input_path.to_path_buf());
    }
    if input_path.is_dir() {
        let candidate = input_path.join("typst.toml");
        if !candidate.is_file() {
            return Err(VoilaError::with_detail(
                "No typst.toml found in directory:",
                input_path.display().to_string(),
            ));
        }
        return Ok(candidate);
    }
    Err(VoilaError::with_detail(
        "Path is neither a file nor a directory:",
        input_path.display().to_string(),
    ))
}

pub fn validate_package_config(
    name: Option<&str>,
    version: Option<&str>,
) -> Result<(), VoilaError> {
    if name.is_none() || version.is_none() {
        return Err(VoilaError::failure(
            "Error: 'package.name' and 'package.version' are required.",
        ));
    }
    Ok(())
}

/// Reports whether `name` is a valid Typst package identifier.
pub fn is_valid_package_name(name: &str) -> bool {
    if name.is_empty() || name == "." || name == ".." {
        return false;
    }
    let bytes = name.as_bytes();
    if !is_lower_alnum(bytes[0]) || !is_lower_alnum(bytes[bytes.len() - 1]) {
        return false;
    }

    let mut prev_sep = false;
    for &b in bytes {
        if is_lower_alnum(b) {
            prev_sep = false;
        } else if b == b'-' || b == b'_' {
            if prev_sep {
                return false;
            }
            prev_sep = true;
        } else {
            return false;
        }
    }
    true
}

fn is_lower_alnum(b: u8) -> bool {
    b.is_ascii_lowercase() || b.is_ascii_digit()
}

pub fn validate_package_name(package_name: &str) -> Result<(), VoilaError> {
    if !is_valid_package_name(package_name) {
        return Err(VoilaError::with_detail(
            "Package name must be a valid identifier (lowercase alphanumeric characters separated by single hyphens or underscores):",
            package_name,
        ));
    }
    Ok(())
}

pub fn get_typst_version() -> Result<Version, VoilaError> {
    let output = Command::new("typst").arg("--version").output().map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            VoilaError::with_detail(
                "typst was not found on PATH.",
                "Install Typst and make sure it is available on PATH: https://github.com/typst/typst#installation",
            )
        } else {
            VoilaError::TypstNotFound
        }
    })?;

    if !output.status.success() {
        return Err(VoilaError::TypstNotFound);
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let version_str = stdout
        .split_whitespace()
        .nth(1)
        .ok_or(VoilaError::InvalidTypstOutput)?;
    Version::parse(version_str).map_err(|_| VoilaError::InvalidSemver)
}

pub fn check_compiler_version(compiler_req: Option<&str>) -> Result<(), VoilaError> {
    let Some(req) = compiler_req else {
        return Ok(());
    };
    let current = match get_typst_version() {
        Ok(v) => v,
        Err(err @ VoilaError::Failure { .. }) => return Err(err),
        Err(_) => return Err(VoilaError::failure("Failed to determine Typst version.")),
    };

    let current_str = format!("{}.{}.{}", current.major, current.minor, current.patch);
    if !matches_version_req(req, &current) {
        return Err(VoilaError::failure(format!(
            "Package requires Typst version '{req}', but you have {current_str}."
        )));
    }

    println!("Typst version check passed (required: {req}, current: {current_str}).");
    Ok(())
}

pub fn build_template(
    toml_dir: &Path,
    template: Option<&TemplateSection>,
) -> Result<(), VoilaError> {
    let Some(tpl) = template else { return Ok(()) };
    let (Some(tpl_path), Some(tpl_entry)) = (tpl.path.as_deref(), tpl.entrypoint.as_deref()) else {
        return Ok(());
    };

    println!("Compiling template: {tpl_path}/{tpl_entry}");
    let input_path = toml_dir.join(tpl_path).join(tpl_entry);

    run_process_checked(
        "typst",
        &[
            "compile",
            "--root",
            &toml_dir.to_string_lossy(),
            &input_path.to_string_lossy(),
        ],
        "Template compilation failed.",
        true,
    )?;

    if let Some(thumb) = tpl.thumbnail.as_deref() {
        println!("Generating thumbnail: {thumb}");
        let output_path = toml_dir.join(thumb);
        run_process_checked(
            "typst",
            &[
                "compile",
                "--root",
                &toml_dir.to_string_lossy(),
                "--pages",
                "1",
                &input_path.to_string_lossy(),
                &output_path.to_string_lossy(),
            ],
            "Thumbnail generation failed.",
            true,
        )?;
    }

    Ok(())
}

pub fn copy_package_files(
    source_dir: &Path,
    dest_dir: &Path,
    exclude_patterns: &[String],
    package_import_base: &str,
    package_version: &str,
    package_entrypoint: &str,
) -> Result<(), VoilaError> {
    fs::create_dir_all(dest_dir)
        .map_err(|e| VoilaError::with_detail("Failed to create destination:", e.to_string()))?;

    let full_import = format!("@{package_import_base}:{package_version}");
    let entrypoint_name = Path::new(package_entrypoint)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(package_entrypoint);

    copy_recursive(
        source_dir,
        dest_dir,
        Path::new(""),
        exclude_patterns,
        entrypoint_name,
        &full_import,
    )
}

fn copy_recursive(
    source_dir: &Path,
    dest_dir: &Path,
    rel_dir: &Path,
    exclude_patterns: &[String],
    entrypoint_name: &str,
    full_import: &str,
) -> Result<(), VoilaError> {
    let current_src = if rel_dir.as_os_str().is_empty() {
        source_dir.to_path_buf()
    } else {
        source_dir.join(rel_dir)
    };

    let entries = fs::read_dir(&current_src)
        .map_err(|e| VoilaError::with_detail("Failed to read directory:", e.to_string()))?;

    for entry in entries {
        let entry =
            entry.map_err(|e| VoilaError::with_detail("Failed to read entry:", e.to_string()))?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        let rel_path = if rel_dir.as_os_str().is_empty() {
            PathBuf::from(&name)
        } else {
            rel_dir.join(&name)
        };
        let src_path = source_dir.join(&rel_path);
        let dst_path = dest_dir.join(&rel_path);
        let is_dir = src_path.is_dir();

        if should_exclude(&rel_path.to_string_lossy(), is_dir, exclude_patterns) {
            continue;
        }

        if is_dir {
            fs::create_dir_all(&dst_path).map_err(|e| {
                VoilaError::with_detail("Failed to create directory:", e.to_string())
            })?;
            copy_recursive(
                source_dir,
                dest_dir,
                &rel_path,
                exclude_patterns,
                entrypoint_name,
                full_import,
            )?;
        } else if src_path.is_file() {
            if let Some(parent) = dst_path.parent() {
                fs::create_dir_all(parent).map_err(|e| {
                    VoilaError::with_detail("Failed to create parent dir:", e.to_string())
                })?;
            }
            if name_str == "typst.toml" {
                let content = fs::read_to_string(&src_path).map_err(|e| {
                    VoilaError::with_detail("Failed to read typst.toml:", e.to_string())
                })?;
                fs::write(&dst_path, remove_schema_lines(&content)).map_err(|e| {
                    VoilaError::with_detail("Failed to write typst.toml:", e.to_string())
                })?;
            } else if name_str.ends_with(".typ") {
                let content = fs::read_to_string(&src_path).map_err(|e| {
                    VoilaError::with_detail("Failed to read .typ file:", e.to_string())
                })?;
                let rewritten = rewrite_imports(&content, entrypoint_name, full_import);
                fs::write(&dst_path, rewritten).map_err(|e| {
                    VoilaError::with_detail("Failed to write .typ file:", e.to_string())
                })?;
            } else {
                fs::copy(&src_path, &dst_path)
                    .map_err(|e| VoilaError::with_detail("Failed to copy file:", e.to_string()))?;
            }
        }
    }

    Ok(())
}

pub fn remove_schema_lines(content: &str) -> String {
    content
        .split('\n')
        .filter(|line| {
            let trimmed = line.trim_end_matches('\r').trim_start_matches([' ', '\t']);
            !trimmed.starts_with("#:schema")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn rewrite_imports(content: &str, entrypoint_name: &str, full_import: &str) -> String {
    content
        .split('\n')
        .map(|line| rewrite_import_line(line, entrypoint_name, full_import))
        .collect::<Vec<_>>()
        .join("\n")
}

fn rewrite_import_line(line: &str, entrypoint_name: &str, full_import: &str) -> String {
    let Some(idx) = line.find("#import") else {
        return line.to_string();
    };
    let rest = &line[idx + "#import".len()..];
    let trimmed = rest.trim_start_matches([' ', '\t']);
    let Some(after_quote) = trimmed.strip_prefix('"') else {
        return line.to_string();
    };
    let Some(end_quote) = after_quote.find('"') else {
        return line.to_string();
    };
    let target = &after_quote[..end_quote];
    if !should_rewrite_import(target, entrypoint_name) {
        return line.to_string();
    }

    let prefix_len = line.len() - after_quote.len();
    let suffix_start = prefix_len + end_quote;
    format!(
        "{}{}{}",
        &line[..prefix_len],
        full_import,
        &line[suffix_start..]
    )
}

fn should_rewrite_import(target: &str, entrypoint_name: &str) -> bool {
    if let Some(stripped) = target.strip_prefix('/') {
        return stripped == entrypoint_name;
    }
    let mut rest = target;
    let mut saw_parent = false;
    while let Some(stripped) = rest.strip_prefix("../") {
        saw_parent = true;
        rest = stripped;
    }
    saw_parent && rest == entrypoint_name
}

// MARK: - Exclusion & Glob Matching (.gitignore semantics)

pub fn should_exclude(rel_path: &str, is_dir: bool, patterns: &[String]) -> bool {
    let normalized_rel = normalize_to_posix(rel_path);
    for pattern in patterns {
        let trimmed = pattern.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let normalized_pat = normalize_to_posix(trimmed);
        if path_matches_pattern(&normalized_rel, is_dir, &normalized_pat) {
            return true;
        }
    }
    false
}

pub fn path_matches_pattern(normalized_rel: &str, is_dir: bool, pattern: &str) -> bool {
    if pattern.is_empty() {
        return false;
    }
    let is_dir_only = pattern.ends_with('/');
    let pat_no_trailing = pattern.strip_suffix('/').unwrap_or(pattern);
    if pat_no_trailing.is_empty() {
        return false;
    }

    let is_anchored = pat_no_trailing.contains('/');
    let pat = pat_no_trailing.strip_prefix('/').unwrap_or(pat_no_trailing);

    if is_anchored {
        if glob_match(pat, normalized_rel) && (!is_dir_only || is_dir) {
            return true;
        }
        for (idx, ch) in normalized_rel.char_indices() {
            if ch == '/' && glob_match(pat, &normalized_rel[..idx]) {
                return true;
            }
        }
        false
    } else {
        let basename = normalized_rel.rsplit('/').next().unwrap_or(normalized_rel);
        if glob_match(pat, basename) && (!is_dir_only || is_dir) {
            return true;
        }
        let segments: Vec<&str> = normalized_rel.split('/').collect();
        if segments.len() > 1 {
            for seg in &segments[..segments.len() - 1] {
                if glob_match(pat, seg) {
                    return true;
                }
            }
        }
        false
    }
}

pub fn glob_match(pattern: &str, candidate: &str) -> bool {
    glob_match_inner(pattern.as_bytes(), 0, candidate.as_bytes(), 0)
}

fn glob_match_inner(pattern: &[u8], mut p: usize, candidate: &[u8], mut c: usize) -> bool {
    while p < pattern.len() {
        if pattern[p] == b'*' {
            let crosses = p + 1 < pattern.len() && pattern[p + 1] == b'*';
            let mut rest = p + 1;
            while crosses && rest < pattern.len() && pattern[rest] == b'*' {
                rest += 1;
            }
            let mut ci = c;
            loop {
                if glob_match_inner(pattern, rest, candidate, ci) {
                    return true;
                }
                if ci >= candidate.len() {
                    return false;
                }
                if !crosses && candidate[ci] == b'/' {
                    return false;
                }
                ci += 1;
            }
        }
        if c >= candidate.len() {
            return false;
        }
        let byte = candidate[c];
        match pattern[p] {
            b'?' => {
                if byte == b'/' {
                    return false;
                }
                p += 1;
            }
            b'[' => {
                let Some(end) = find_class_end(pattern, p) else {
                    return false;
                };
                if byte == b'/' || !match_class(&pattern[p..=end], byte) {
                    return false;
                }
                p = end + 1;
            }
            lit => {
                if lit != byte {
                    return false;
                }
                p += 1;
            }
        }
        c += 1;
    }
    c >= candidate.len()
}

fn find_class_end(pattern: &[u8], start: usize) -> Option<usize> {
    let mut i = start + 1;
    if i < pattern.len() && pattern[i] == b'!' {
        i += 1;
    }
    while i < pattern.len() {
        if pattern[i] == b']' {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn match_class(class_pat: &[u8], byte: u8) -> bool {
    let negated = class_pat.len() >= 3 && class_pat[1] == b'!';
    let start = if negated { 2 } else { 1 };
    let matched = class_pat[start..class_pat.len() - 1].contains(&byte);
    if negated { !matched } else { matched }
}

fn normalize_to_posix(path: &str) -> String {
    if cfg!(target_os = "windows") {
        path.replace('\\', "/")
    } else {
        path.to_string()
    }
}

// MARK: - Git & Discovery

pub fn clone_repository(source: &GitSource, clone_dir: &Path) -> Result<(), VoilaError> {
    let mut args = vec!["clone", "--depth", "1"];
    if let Some(git_ref) = source.git_ref.as_deref() {
        args.push("--branch");
        args.push(git_ref);
    }
    let dir_str = clone_dir.to_string_lossy().to_string();
    args.push(&source.repo_url_for_clone);
    args.push(&dir_str);

    run_process_checked("git", &args, "Failed to clone repository.", false)
}

pub fn collect_typst_toml_files(dir_path: &Path) -> Result<Vec<PathBuf>, VoilaError> {
    let mut out = Vec::new();
    collect_toml_recursive(dir_path, &mut out)?;
    out.sort();
    Ok(out)
}

fn collect_toml_recursive(dir_path: &Path, out: &mut Vec<PathBuf>) -> Result<(), VoilaError> {
    let entries = fs::read_dir(dir_path)
        .map_err(|e| VoilaError::with_detail("Failed to read directory:", e.to_string()))?;

    for entry in entries {
        let entry =
            entry.map_err(|e| VoilaError::with_detail("Failed to read entry:", e.to_string()))?;
        let name = entry.file_name();
        let path = entry.path();
        if path.is_dir() {
            if name != ".git" {
                collect_toml_recursive(&path, out)?;
            }
        } else if name == "typst.toml" {
            out.push(path);
        }
    }
    Ok(())
}

pub fn relative_parent_dir(root: &Path, file_path: &Path) -> String {
    let parent = file_path.parent().unwrap_or(Path::new("."));
    relative_path(root, parent)
}

pub fn relative_path(base: &Path, target: &Path) -> String {
    let base_comps: Vec<Component<'_>> = base.components().collect();
    let target_comps: Vec<Component<'_>> = target.components().collect();

    let mut common = 0;
    while common < base_comps.len() && common < target_comps.len() {
        let eq = if cfg!(target_os = "windows") {
            base_comps[common]
                .as_os_str()
                .to_string_lossy()
                .eq_ignore_ascii_case(&target_comps[common].as_os_str().to_string_lossy())
        } else {
            base_comps[common] == target_comps[common]
        };
        if !eq {
            break;
        }
        common += 1;
    }

    let mut result = PathBuf::new();
    for _ in common..base_comps.len() {
        result.push("..");
    }
    for comp in &target_comps[common..] {
        result.push(comp.as_os_str());
    }
    result.to_string_lossy().to_string()
}

pub fn prompt_selection(max_choice: usize) -> Result<usize, VoilaError> {
    print!("Enter number (1-{max_choice}): ");
    let _ = io::stdout().flush();
    let mut input = String::new();
    io::stdin()
        .read_line(&mut input)
        .map_err(|_| VoilaError::failure("Invalid choice."))?;
    let choice = input
        .trim()
        .parse::<usize>()
        .map_err(|_| VoilaError::failure("Invalid choice."))?;
    if choice == 0 || choice > max_choice {
        return Err(VoilaError::failure("Invalid choice."));
    }
    Ok(choice)
}

pub fn run_process_checked(
    program: &str,
    args: &[&str],
    failure_message: &str,
    include_stdout_on_error: bool,
) -> Result<(), VoilaError> {
    let output = Command::new(program).args(args).output().map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            VoilaError::with_detail(
                format!("'{program}' was not found on PATH."),
                "Install it and make sure it is available on PATH.",
            )
        } else {
            VoilaError::with_detail("Failed to launch process:", program)
        }
    })?;

    if !output.status.success() {
        let mut raw = Vec::new();
        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        if include_stdout_on_error && !stdout.is_empty() {
            raw.push(stdout);
        }
        if !stderr.is_empty() {
            raw.push(stderr);
        }
        return Err(VoilaError::with_outputs(failure_message, raw));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn glob_and_exclude_honors_gitignore_semantics() {
        assert!(glob_match("*.typ", "a.typ"));
        assert!(!glob_match("*.typ", "dir/a.typ"));
        assert!(glob_match("**/*.typ", "dir/sub/a.typ"));
        assert!(glob_match("[abc]x", "bx"));
        assert!(glob_match("[!abc]x", "dx"));

        let pdf = vec!["*.pdf".to_string()];
        assert!(should_exclude("doc.pdf", false, &pdf));
        assert!(should_exclude("nested/deeply/manual.pdf", false, &pdf));
        assert!(!should_exclude("sub/doc.typ", false, &pdf));

        let anchored = vec!["/*.pdf".to_string()];
        assert!(should_exclude("doc.pdf", false, &anchored));
        assert!(!should_exclude("sub/doc.pdf", false, &anchored));

        let dir_only = vec!["build/".to_string()];
        assert!(should_exclude("build", true, &dir_only));
        assert!(should_exclude("build/x.txt", false, &dir_only));
        assert!(!should_exclude("build", false, &dir_only));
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

        copy_package_files(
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
    fn validates_package_names() {
        assert!(is_valid_package_name("example-package"));
        assert!(is_valid_package_name("my_pkg"));
        assert!(!is_valid_package_name("MyPackage"));
        assert!(!is_valid_package_name("foo--bar"));
        assert!(!is_valid_package_name("../foo"));
    }
}
