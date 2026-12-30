use std::fs;
use std::process::Command;

use voila::amalgamator::{amalgamate, encode_z85, AmalgamateOptions};

/// Minimal valid 1x1 red PNG.
const SAMPLE_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0xFC, 0xCF, 0xC0, 0x50,
    0x0F, 0x00, 0x04, 0x85, 0x01, 0x80, 0x84, 0xA9, 0x8C, 0x21, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

const SAMPLE_SVG: &str =
    "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'><rect width='10' height='10' fill='blue'/></svg>";

fn compile_isolated(typst_source: &str) {
    let isolated = tempfile::tempdir().unwrap();
    let typ_file = isolated.path().join("standalone.typ");
    let pdf_file = isolated.path().join("standalone.pdf");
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
fn recursively_inlines_includes_with_lexical_scoping_and_compiles_standalone() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir_all(root.join("chapters/sections")).unwrap();

    fs::write(
        root.join("main.typ"),
        "= Thesis\n#include \"chapters/ch1.typ\"\n#include \"/chapters/ch2.typ\"\n",
    )
    .unwrap();
    fs::write(
        root.join("chapters/ch1.typ"),
        "#let local-title = \"Chapter One\"\n== #local-title\n#include \"sections/sec1.typ\"\n",
    )
    .unwrap();
    fs::write(
        root.join("chapters/sections/sec1.typ"),
        "=== Section 1.1\nNested section body.\n",
    )
    .unwrap();
    fs::write(
        root.join("chapters/ch2.typ"),
        "#let local-title = \"Chapter Two\"\n== #local-title\nNo collision.\n",
    )
    .unwrap();

    let result = amalgamate(&root.join("main.typ"), AmalgamateOptions::default()).unwrap();
    assert!(!result.contains("#include"));
    assert!(result.contains("Nested section body."));
    assert!(result.contains("Chapter Two"));
    compile_isolated(&result);
}

#[test]
fn hoists_shared_and_diamond_imports_once_without_duplicate_declarations() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();

    fs::write(
        root.join("common.typ"),
        "#let pi = 3.14159\n#let square(x) = x * x\n#let label-text = \"Common\"\n",
    )
    .unwrap();
    fs::write(
        root.join("a.typ"),
        "#import \"common.typ\": pi, square as sq\n#let area(r) = pi * sq(r)\n",
    )
    .unwrap();
    fs::write(
        root.join("b.typ"),
        "#import \"common.typ\" as c\n#let badge() = [Badge: #c.label-text]\n",
    )
    .unwrap();
    fs::write(
        root.join("main.typ"),
        "#import \"common.typ\": *\n#import \"a.typ\": area\n#import \"b.typ\"\nArea: #area(2), Square: #square(5), #b.badge()\n",
    )
    .unwrap();

    let result = amalgamate(&root.join("main.typ"), AmalgamateOptions::default()).unwrap();
    assert_eq!(result.matches("3.14159").count(), 1);
    compile_isolated(&result);
}

#[test]
fn preserves_namespaced_packages_comments_and_raw_blocks() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(
        root.join("main.typ"),
        "// #include \"nonexistent.typ\"\n#import \"@preview/cetz:0.3.2\": canvas\n#import \"@local/my-lib:0.1.0\": helper\n```typst\n#include \"also-nonexistent.typ\"\n```\nHello.\n",
    )
    .unwrap();

    let result = amalgamate(&root.join("main.typ"), AmalgamateOptions::default()).unwrap();
    assert!(result.contains("#import \"@preview/cetz:0.3.2\": canvas"));
    assert!(result.contains("#import \"@local/my-lib:0.1.0\": helper"));
    assert!(result.contains("#include \"also-nonexistent.typ\""));
}

#[test]
fn embeds_all_assets_and_compiles_standalone() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir_all(root.join("assets")).unwrap();

    fs::write(root.join("assets/pixel.png"), SAMPLE_PNG).unwrap();
    fs::write(root.join("assets/box.svg"), SAMPLE_SVG).unwrap();
    fs::write(
        root.join("assets/refs.bib"),
        "@article{doe2025, author={Doe, Jane}, title={Voila Test}, year={2025}}\n",
    )
    .unwrap();
    fs::write(root.join("assets/data.json"), "{\"count\": 42}").unwrap();
    fs::write(root.join("assets/config.yaml"), "title: Embedded YAML\n").unwrap();
    fs::write(root.join("assets/table.csv"), "k,v\nalpha,10\n").unwrap();
    fs::write(root.join("assets/meta.toml"), "version = \"1.2.3\"\n").unwrap();
    fs::write(root.join("assets/info.xml"), "<root>hello-xml</root>").unwrap();
    fs::write(root.join("assets/note.txt"), "Plain note text.").unwrap();

    fs::write(
        root.join("main.typ"),
        r#"= Asset Test
#image("assets/pixel.png", width: 10pt)
#image("assets/pixel.png", width: 20pt)
#image("assets/box.svg", width: 10pt)

#let j = json("assets/data.json")
#let y = yaml("assets/config.yaml")
#let c = csv("assets/table.csv")
#let t = toml("assets/meta.toml")
#let x = xml("assets/info.xml")
#let note = read("assets/note.txt")

Values: #j.count | #y.title | #c.at(1).at(1) | #t.version | #x.first().children.first() | #note

Citation: @doe2025
#bibliography("assets/refs.bib")
"#,
    )
    .unwrap();

    let result = amalgamate(&root.join("main.typ"), AmalgamateOptions::default()).unwrap();
    assert_eq!(result.matches("__voila_z85(\"").count(), 1);
    compile_isolated(&result);
}

#[test]
fn z85_encodes_spec_vector_and_decodes_large_unaligned_binary_in_typst() {
    assert_eq!(
        encode_z85(&[0x86, 0x4F, 0xD2, 0x6F, 0xB5, 0x59, 0xF7, 0x5B]),
        "HelloWorld"
    );
    assert_eq!(encode_z85(&[]), "");

    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();

    let big: Vec<u8> = (0..65_537usize)
        .map(|i| ((i * 31 + 17) & 0xFF) as u8)
        .collect();
    fs::write(root.join("empty.bin"), []).unwrap();
    fs::write(root.join("five.bin"), [0xDE, 0xAD, 0xBE, 0xEF, 0x42]).unwrap();
    fs::write(root.join("big.bin"), &big).unwrap();

    fs::write(
        root.join("main.typ"),
        format!(
            r#"#let empty = read("empty.bin", encoding: none)
#let five = read("five.bin", encoding: none)
#let big = read("big.bin", encoding: none)
#assert.eq(empty.len(), 0)
#assert.eq(five.len(), 5)
#assert.eq(array(five), (222, 173, 190, 239, 66))
#assert.eq(big.len(), 65537)
#assert.eq(big.at(0), {})
#assert.eq(big.at(12345), {})
#assert.eq(big.at(65536), {})
OK: #big.len()
"#,
            big[0], big[12345], big[65536]
        ),
    )
    .unwrap();

    let result = amalgamate(&root.join("main.typ"), AmalgamateOptions::default()).unwrap();
    compile_isolated(&result);
}

#[test]
fn detects_cyclic_includes_and_imports_and_registers_cli() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();

    fs::write(root.join("a.typ"), "#include \"b.typ\"").unwrap();
    fs::write(root.join("b.typ"), "#include \"a.typ\"").unwrap();
    assert!(amalgamate(&root.join("a.typ"), AmalgamateOptions::default()).is_err());

    fs::write(root.join("c.typ"), "#import \"d.typ\": x").unwrap();
    fs::write(root.join("d.typ"), "#import \"c.typ\": y").unwrap();
    assert!(amalgamate(&root.join("c.typ"), AmalgamateOptions::default()).is_err());

    let mut app = voila::make_app();
    let ctx = app
        .parse_from(&["amalg", "main.typ", "-o", "out.typ", "--no-assets", "-m"])
        .unwrap();
    assert_eq!(ctx.positional(0), Some("main.typ"));
    assert_eq!(ctx.string_flag("output"), Some("out.typ"));
    assert_eq!(ctx.bool_flag("assets"), Some(false));
    assert_eq!(ctx.bool_flag("minify"), Some(true));
}
