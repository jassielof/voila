// Test < operator and Z85 binary asset after amalgamation + minification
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
