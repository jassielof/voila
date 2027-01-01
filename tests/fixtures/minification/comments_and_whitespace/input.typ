// Leading file comment
#let my-val = 10
#let diff = my-val - 3 /* inline block comment */
#let msg = "keep // this /* too */   spaces"

/* Multi-line
   /* nested block comment */
   comment before heading */
= Title

Paragraph one with   extra   spaces and
a soft line break.


Paragraph two with inline raw `raw   // keep` and `a   b`.

```typst
// raw block comment must stay
#let  x  =  1
```

Result: #diff #msg
