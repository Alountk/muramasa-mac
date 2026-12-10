import sys,struct,mmap,os
src,out,count=sys.argv[1],sys.argv[2],int(sys.argv[3])
f=open(src,'rb'); m=mmap.mmap(f.fileno(),0,access=mmap.ACCESS_READ)
i=0; got={1:0,2:0}; k=0
while min(got.values())<count//2:
    i=m.find(b'RIFF',i)
    if i<0: break
    size=struct.unpack('<I',m[i+4:i+8])[0]
    if m[i+8:i+16]==b'WAVEfmt ' and struct.unpack('<H',m[i+20:i+22])[0]==0xfffe:
        ch=struct.unpack('<H',m[i+22:i+24])[0]
        # every 37th file of each kind, for variety
        k+=1
        if got.get(ch,99)<count//2 and k%37==0:
            open(os.path.join(out,f'{ch}ch_{got[ch]:02d}.at9'),'wb').write(m[i:i+8+size]); got[ch]+=1
    i+=4
print(got)
