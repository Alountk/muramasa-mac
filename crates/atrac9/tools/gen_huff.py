"""Generates crates/atrac9/src/huffman_tables.rs from LibAtrac9's C/src/huffCodes.c (MIT)."""
import re,sys
src=open(sys.argv[1]).read()
arrays={}
for m in re.finditer(r'static const uint(8|16)_t (\w+)\[(\d+)\]\s*=\s*\{([^}]*)\}',src):
    w,name,n,body=m.groups()
    vals=[int(v,0) for v in re.findall(r'0x[0-9a-fA-F]+|\d+',body)]
    n=int(n); vals+= [0]*(n-len(vals)); assert len(vals)==n,name
    arrays[name]=(w,vals)
def snake(n):
    return re.sub(r'(?<=[a-z0-9])([A-Z])',r'_\1',n).upper()
out=["//! Huffman codebooks of ATRAC9, generated from LibAtrac9's `C/src/huffCodes.c` (MIT, Copyright (c) 2018 Alex Barney)",
     "//! by a script; do not edit by hand.","","use crate::huffman::Book;",""]
for name,(w,vals) in arrays.items():
    t='u8' if w=='8' else 'u16'
    lines=[]
    for i in range(0,len(vals),16):
        lines.append('    '+', '.join(f'{v:#x}' if t=='u16' else str(v) for v in vals[i:i+16])+',')
    out.append(f"const {snake(name)}: [{t}; {len(vals)}] = [\n"+'\n'.join(lines)+"\n];")
def entry(s):
    s=s.strip()
    if s in ('{0}','{{0}}'): return 'None'
    p=[x.strip() for x in s.strip('{}').split(',')]
    b,c,_l,length,vc,vcp,vb,vmax,maxb=p
    return (f"Some(Book {{ bits: &{snake(b)}, codes: &{snake(c)}, value_count: {vc}, value_count_power: {vcp}, "
            f"value_bits: {vb}, value_max: {vmax}, max_bit_size: {maxb} }})")
def table(name):
    m=re.search(r'HuffmanCodebook '+name+r'\[[^=]*=\s*(\{.*?\n\});',src,re.S)
    return m.group(1)
items=lambda body: re.findall(r'\{\{0\}\}|\{0\}|\{\w+Bits[^}]*\}',body)
for cname,rname,n in (('HuffmanScaleFactorsUnsigned','SCALE_FACTORS_UNSIGNED',7),('HuffmanScaleFactorsSigned','SCALE_FACTORS_SIGNED',6)):
    es=[entry(e) for e in items(table(cname))]; assert len(es)==n,(cname,len(es))
    out.append(f"pub(crate) const {rname}: [Option<Book>; {n}] = [\n"+''.join(f"    {e},\n" for e in es)+"];")
body=table('HuffmanSpectrum')
es=items(body)
# {{0}} stands for a whole precision row of four empty books
flat=[]
for e in es:
    flat += ['None']*4 if e=='{{0}}' else [entry(e)]
assert len(flat)==64,len(flat)
rows=[]
for s in range(2):
    ps=[]
    for p in range(8):
        ps.append("        ["+", ".join(flat[s*32+p*4:s*32+p*4+4])+"],")
    rows.append("    [\n"+"\n".join(ps)+"\n    ],")
out.append("pub(crate) const SPECTRUM: [[[Option<Book>; 4]; 8]; 2] = [\n"+"\n".join(rows)+"\n];")
open(sys.argv[2],'w').write('\n'.join(out)+'\n')
print(len(arrays),'arrays')
