#let __voila_z85_lut={let t=(0,)*128
for(i,b)in array(bytes("0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ.-:+=^!/*?&<>()[]{}@%$#")).enumerate(){t.at(b)=i}
t}
#let __voila_z85(s,len)={if len==0{return bytes(())}
let lut=__voila_z85_lut
array(bytes(s)).chunks(5).map(c=>((((lut.at(c.at(0))*85+lut.at(c.at(1)))*85+lut.at(c.at(2)))*85+lut.at(c.at(3)))*85+lut.at(c.at(4))).to-bytes(endian:"big",size:4)).join().slice(0,len)}

#let __voila_asset_0=__voila_z85("0rJua1POJ5",5)

#let n=10
#let i=0
#let sum=0
#while i< n{sum+=i
i+=1}
#let raw=__voila_asset_0
#assert.eq(raw.len(),5)
Sum: #sum, Bytes: #raw.len()
