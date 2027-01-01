#let my-val=10
#let diff=my-val - 3
#let msg="keep // this /* too */   spaces"

= Title

Paragraph one with extra spaces and
a soft line break.

Paragraph two with inline raw `raw   // keep` and `a   b`.

```typst
// raw block comment must stay
#let  x  =  1
```

Result: #diff #msg
