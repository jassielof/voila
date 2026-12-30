use std::fs;
use std::process::Command;

use voila::amalgamator::{AmalgamateOptions, amalgamate};
use voila::minifier::minify;

fn compile_isolated(typst_source: &str) {
    let isolated = tempfile::tempdir().unwrap();
    let typ_file = isolated.path().join("minified.typ");
    let pdf_file = isolated.path().join("minified.pdf");
    fs::write(&typ_file, typst_source).unwrap();

    let output = match Command::new("typst")
        .args(["compile"])
        .arg(&typ_file)
        .arg(&pdf_file)
        .output()
    {
        Ok(out) => out,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        Err(e) => panic!("failed to run typst: {e}"),
    };

    assert!(
        output.status.success(),
        "typst compile failed:\n{}\n--- SOURCE ---\n{typst_source}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(pdf_file.is_file());
}

#[test]
fn strips_comments_and_compacts_code_while_preserving_semantics() {
    let source = r#"// Leading comment
#let my-val = 10
#let diff = my-val - 3 /* inline comment */
#let msg = "keep // this /* too */   spaces"

= Title

Paragraph one with   extra   spaces.


Paragraph two with math $a b + c$ and `raw   // keep`.

```typst
// raw block comment must stay
#let  x  =  1
```

Result: #diff #msg
"#;

    let minified = minify(source);
    assert!(!minified.contains("Leading comment"));
    assert!(!minified.contains("inline comment"));
    assert!(minified.contains("\"keep // this /* too */   spaces\""));
    assert!(minified.contains("`raw   // keep`"));
    assert!(minified.contains("// raw block comment must stay"));
    assert!(minified.contains("$a b + c$"));
    assert!(minified.contains("my-val - 3"));
    assert!(minified.contains("\n\n"));
    assert!(minified.len() < source.len());

    compile_isolated(&minified);
}

#[test]
fn preserves_less_than_before_ident_and_compiles_minified_z85() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();

    fs::write(root.join("data.bin"), [0x01, 0x02, 0x03, 0x04, 0x05]).unwrap();
    fs::write(
        root.join("main.typ"),
        r#"// Test < operator and Z85 asset after minification
#let n = 10
#let i = 0
#let sum = 0
#while i < n {
  sum += i
  i += 1
}
#let raw = read("data.bin", encoding: none)
#assert.eq(raw.len(), 5)
Sum: #sum, Bytes: #raw.len()
"#,
    )
    .unwrap();

    let amalgamated = amalgamate(&root.join("main.typ"), AmalgamateOptions::default()).unwrap();
    let minified = minify(&amalgamated);
    assert!(minified.len() < amalgamated.len());
    compile_isolated(&minified);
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
