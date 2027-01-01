// Code constructs, operators, and spacing edge cases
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
    }
    i += 1
  }
  acc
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

#let total = compute(6, offset: 1) + meta.first - meta.second

= Summary

Total: #total, Items: #items.join(", ")
