use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use voila::amalgamator::{AmalgamateOptions, amalgamate};
use voila::minifier::minify;

fn fixture_dir(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("minification")
        .join(name)
}

fn normalize_newlines(text: &str) -> String {
    text.replace("\r\n", "\n")
}

fn should_update_snapshots() -> bool {
    env::var("UPDATE_SNAPSHOTS")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

fn assert_snapshot(expected_path: &Path, actual: &str) {
    let actual_norm = normalize_newlines(actual);
    if should_update_snapshots() {
        fs::write(expected_path, format!("{actual_norm}\n")).unwrap_or_else(|e| {
            panic!("failed to write snapshot {}: {e}", expected_path.display())
        });
        return;
    }

    let expected_raw = fs::read_to_string(expected_path).unwrap_or_else(|e| {
        panic!(
            "missing snapshot {} ({e}). Run with UPDATE_SNAPSHOTS=1 to generate it.",
            expected_path.display()
        )
    });
    let expected_norm = normalize_newlines(&expected_raw);
    let expected = expected_norm.strip_suffix('\n').unwrap_or(&expected_norm);

    assert_eq!(
        actual_norm,
        expected,
        "minification snapshot mismatch for {}\nRun `UPDATE_SNAPSHOTS=1 cargo test --test minification` if the change is intentional.",
        expected_path.display()
    );
}

fn compile_pdf(typ_file: &Path, root_dir: &Path, out_pdf: &Path) -> Option<Vec<u8>> {
    let output = match Command::new("typst")
        .args([
            "compile",
            "--creation-timestamp",
            "0",
            "--ignore-system-fonts",
            "--root",
        ])
        .arg(root_dir)
        .arg(typ_file)
        .arg(out_pdf)
        .output()
    {
        Ok(out) => out,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => panic!("failed to run typst: {e}"),
    };

    assert!(
        output.status.success(),
        "typst compile failed for {}:\n{}",
        typ_file.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    Some(fs::read(out_pdf).expect("failed to read compiled PDF"))
}

fn assert_same_pdf(fixture: &str, original_file: &Path, original_root: &Path, minified: &str) {
    let isolated = tempfile::tempdir().unwrap();
    let orig_pdf_path = isolated.path().join("original.pdf");
    let Some(orig_pdf) = compile_pdf(original_file, original_root, &orig_pdf_path) else {
        return;
    };

    let min_dir = isolated.path().join("minified");
    fs::create_dir_all(&min_dir).unwrap();
    let min_typ_path = min_dir.join("main.typ");
    let min_pdf_path = isolated.path().join("minified.pdf");
    fs::write(&min_typ_path, minified).unwrap();

    let min_pdf = compile_pdf(&min_typ_path, &min_dir, &min_pdf_path)
        .expect("typst was available for original compile");

    assert!(
        orig_pdf == min_pdf,
        "PDF output diverged for fixture `{fixture}` (original {} bytes vs minified {} bytes)",
        orig_pdf.len(),
        min_pdf.len()
    );
}

fn run_minify_fixture(name: &str) {
    let dir = fixture_dir(name);
    let input_path = dir.join("input.typ");
    let expected_path = dir.join("expected.typ");

    let input = fs::read_to_string(&input_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", input_path.display()));
    let minified = minify(&input);

    assert_snapshot(&expected_path, &minified);
    assert!(
        minified.len() < input.len(),
        "fixture `{name}` did not shrink ({} -> {} bytes)",
        input.len(),
        minified.len()
    );
    assert_eq!(
        minify(&minified),
        minified,
        "minification is not idempotent for fixture `{name}`"
    );

    assert_same_pdf(name, &input_path, &dir, &minified);
}

fn run_amalgamate_minify_fixture(name: &str) {
    let dir = fixture_dir(name);
    let input_path = dir.join("input.typ");
    let expected_path = dir.join("expected.typ");

    let amalgamated = amalgamate(&input_path, AmalgamateOptions::default()).unwrap();
    let minified = minify(&amalgamated);

    assert_snapshot(&expected_path, &minified);
    assert!(
        minified.len() < amalgamated.len(),
        "amalgamated fixture `{name}` did not shrink ({} -> {} bytes)",
        amalgamated.len(),
        minified.len()
    );
    assert_eq!(
        minify(&minified),
        minified,
        "minification is not idempotent for amalgamated fixture `{name}`"
    );

    assert_same_pdf(name, &input_path, &dir, &minified);
}

#[test]
fn fixture_comments_and_whitespace() {
    run_minify_fixture("comments_and_whitespace");
}

#[test]
fn fixture_code_and_operators() {
    run_minify_fixture("code_and_operators");
}

#[test]
fn fixture_math_and_markup() {
    run_minify_fixture("math_and_markup");
}

#[test]
fn fixture_lists_and_structure() {
    run_minify_fixture("lists_and_structure");
}

#[test]
fn fixture_amalgamated_z85() {
    run_amalgamate_minify_fixture("amalgamated_z85");
}

#[test]
fn cli_registers_minify_command_and_flags() {
    let mut app = voila::make_app();
    let ctx = app
        .parse_from(&["min", "in.typ", "-o", "out.min.typ"])
        .unwrap();
    assert_eq!(ctx.positional(0), Some("in.typ"));
    assert_eq!(ctx.string_flag("output"), Some("out.min.typ"));
}
