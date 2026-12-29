import sys,glob
from fontTools.ttLib import TTFont
def ren(src,dst,fam):
    f=TTFont(src)
    for n in f['name'].names:
        if n.nameID in (1,16): n.string=fam
        if n.nameID==4: n.string=fam
        if n.nameID==6: n.string=fam.replace(' ','')
    f.save(dst)
d=sys.argv[3]
ren(sys.argv[1],d+'/segoeui.ttf','Segoe UI'); ren(sys.argv[2],d+'/consola.ttf','Consolas'); ren(sys.argv[1],d+'/SegoeIcons.ttf','Segoe Fluent Icons'); ren(sys.argv[1],d+'/arial.ttf','Arial')
