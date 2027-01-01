use std::fs;
use std::path::Path;
use std::process::Command;

use voila::minifier::minify;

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

fn assert_minifies_identically(name: &str, input: &str, expected: &str) {
    let minified = minify(input);
    let expected = expected.trim();

    assert_eq!(minified, expected, "minified output mismatch for `{name}`");
    assert!(
        minified.len() < input.len(),
        "`{name}` did not shrink ({} -> {} bytes)",
        input.len(),
        minified.len()
    );
    assert_eq!(
        minify(&minified),
        minified,
        "minification is not idempotent for `{name}`"
    );

    let isolated = tempfile::tempdir().unwrap();
    let orig_typ = isolated.path().join("original.typ");
    let orig_pdf_path = isolated.path().join("original.pdf");
    fs::write(&orig_typ, input).unwrap();

    let Some(orig_pdf) = compile_pdf(&orig_typ, isolated.path(), &orig_pdf_path) else {
        return;
    };

    let min_typ = isolated.path().join("minified.typ");
    let min_pdf_path = isolated.path().join("minified.pdf");
    fs::write(&min_typ, &minified).unwrap();

    let min_pdf = compile_pdf(&min_typ, isolated.path(), &min_pdf_path)
        .expect("typst was available for original compile");

    assert!(
        orig_pdf == min_pdf,
        "PDF output diverged for `{name}` (original {} bytes vs minified {} bytes)\n--- MINIFIED ---\n{minified}",
        orig_pdf.len(),
        min_pdf.len()
    );
}

#[test]
fn comments_strings_and_raw_blocks() {
    let input = r#"// Leading file comment
#let/*comment between tokens*/my-val = 10
#let diff = my-val/*inline*/- 3 /* trailing block comment */
#let msg = "keep // this /* too */   \"quoted\"   spaces"

/* Multi-line
   /* nested block comment */
   comment before heading */
= Title

Paragraph one with   extra   spaces and
a soft line break.


Paragraph two with inline raw `raw   // keep /* too */` and `a   b`.

```typst
// raw block comment must stay
#let  x  =  1
```

Result: #diff, #msg
"#;

    let expected = r#"#let my-val=10
#let diff=my-val - 3
#let msg="keep // this /* too */   \"quoted\"   spaces"

= Title

Paragraph one with extra spaces and
a soft line break.

Paragraph two with inline raw `raw   // keep /* too */` and `a   b`.

```typst
// raw block comment must stay
#let  x  =  1
```

Result: #diff, #msg"#;

    assert_minifies_identically("comments_strings_and_raw_blocks", input, expected);
}

#[test]
fn code_control_flow_and_operators() {
    let input = r#"// Code constructs, operators, and spacing edge cases
#set page(
  width: 12cm,
  height: auto,
  margin: 1cm,
)
#show heading: it => {
  set text(weight: "bold")
  it
}

#let compute(limit, offset: 1) = {
  let acc = 0
  let i = 0
  while i < limit {
    if i >= 2 and i <= limit - 1 {
      acc += i - offset
    } else if i == 1 {
      acc += 1
    } else if i != 0 {
      break
    }
    i += 1
  }
  return acc
}

#let sum-all(..nums) = {
  let total = 0
  for n in nums.pos() {
    if n < 0 {
      continue
    }
    total += n
  }
  total
}

#let items = (
  "alpha",
  "beta",
  "gamma",
)

#let meta = (
  first: 10,
  second: 20,
)

#let total = compute(6, offset: 1) + sum-all(1, -2, 3) + meta.first - meta.second - -2

= Summary

Total: #total, Items: #items.join(", ")
"#;

    let expected = r#"#set page(width:12cm,height:auto,margin:1cm,)
#show heading:it=>{set text(weight:"bold")
it}

#let compute(limit,offset:1)={let acc=0
let i=0
while i< limit{if i>=2 and i<=limit - 1{acc+=i - offset}else if i==1{acc+=1}else if i!=0{break}
i+=1}
return acc}

#let sum-all(..nums)={let total=0
for n in nums.pos(){if n< 0{continue}
total+=n}
total}

#let items=("alpha","beta","gamma",)

#let meta=(first:10,second:20,)

#let total=compute(6,offset:1)+sum-all(1,-2,3)+meta.first - meta.second - -2

= Summary

Total: #total, Items: #items.join(", ")"#;

    assert_minifies_identically("code_control_flow_and_operators", input, expected);
}

#[test]
fn math_markup_and_cross_references() {
    let input = r#"// Math, labels, references, escapes, and tables
#set heading(numbering: "1.")

= Introduction <sec:intro>

Inline math $a b + c <= d$ must keep variable spacing.

Display math:
$
  sum_(i = 1)^n x_i^2 = alpha + beta
$

See @sec:intro for *bold*, _italic_, line \
break, and escaped \# \$ \* \_ symbols.

#table(
  columns: 2,
  [Key], [Value],
  [A],   [1],
  [B],   [2],
)
"#;

    let expected = r#"#set heading(numbering:"1.")

= Introduction <sec:intro>

Inline math $a b + c <= d$ must keep variable spacing.

Display math:
$
sum_(i = 1)^n x_i^2 = alpha + beta
$

See @sec:intro for *bold*, _italic_, line \
break, and escaped \# \$ \* \_ symbols.

#table(columns:2,[Key],[Value],[A],[1],[B],[2],)"#;

    assert_minifies_identically("math_markup_and_cross_references", input, expected);
}

#[test]
fn nested_lists_enums_and_terms() {
    let input = r#"// Nested lists, numbered enums, and term lists
= Structure

- Top level item 1
  - Nested bullet A
    - Deep nested bullet
  - Nested bullet B
- Top level item 2

+ First step
  + Sub-step one
  + Sub-step two
+ Second step

/ Term A: Definition of term A
/ Term B: Definition of term B
"#;

    let expected = r#"= Structure

- Top level item 1
  - Nested bullet A
    - Deep nested bullet
  - Nested bullet B
- Top level item 2

+ First step
  + Sub-step one
  + Sub-step two
+ Second step

/ Term A: Definition of term A
/ Term B: Definition of term B"#;

    assert_minifies_identically("nested_lists_enums_and_terms", input, expected);
}

#[test]
fn realistic_document_end_to_end() {
    let input = r#"// Mini technical report combining metadata, context, helpers, math, and footnotes
#set document(
  title: "Technical Note",
  author: "Voila",
)
#set page(
  paper: "a6",
  margin: 1.2cm,
  footer: context [
    #set align(center)
    Page #counter(page).display("1 / 1", both: true)
  ],
)
#set heading(numbering: "1.1")

#let callout(title, body) = block(
  width: 100%,
  inset: 8pt,
  radius: 4pt,
  stroke: 0.5pt + luma(140),
  fill: luma(245),
)[
  *#title* \
  #body
]

= Overview <sec:overview>

This report verifies that *minification* preserves layout, footnotes#footnote[Footnotes must stay attached.], and dynamic counters.

#callout("Note")[
  For any $x > 0$, we have $x + 1 > x$ as discussed in @sec:overview.
]

== Measurements

#let rows = (
  ("Alpha", 12, 0.98),
  ("Beta",  24, 0.95),
)

#table(
  columns: (1fr, auto, auto),
  align: (left, right, right),
  [*Name*], [*Count*], [*Score*],
  ..rows.map(((name, count, score)) => (
    [#name],
    [#count],
    [#calc.round(score * 100, digits: 1)%],
  )).flatten(),
)
"#;

    let expected = r#"#set document(title:"Technical Note",author:"Voila",)
#set page(paper:"a6",margin:1.2cm,footer:context[
#set align(center)
Page #counter(page).display("1 / 1",both:true)
],)
#set heading(numbering:"1.1")

#let callout(title,body)=block(width:100%,inset:8pt,radius:4pt,stroke:0.5pt+luma(140),fill:luma(245),)[
*#title* \
#body
]

= Overview <sec:overview>

This report verifies that *minification* preserves layout, footnotes#footnote[Footnotes must stay attached.], and dynamic counters.

#callout("Note")[
For any $x > 0$, we have $x + 1 > x$ as discussed in @sec:overview.
]

== Measurements

#let rows=(("Alpha",12,0.98),("Beta",24,0.95),)

#table(columns:(1fr,auto,auto),align:(left,right,right),[*Name*],[*Count*],[*Score*],..rows.map(((name,count,score))=>([#name],[#count],[#calc.round(score*100,digits:1)%],)).flatten(),)"#;

    assert_minifies_identically("realistic_document_end_to_end", input, expected);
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
