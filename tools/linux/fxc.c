#define COBJMACROS
#include <windows.h>
#include <d3dcompiler.h>
#include <stdio.h>
typedef HRESULT (WINAPI *PC)(LPCVOID,SIZE_T,LPCSTR,const D3D_SHADER_MACRO*,ID3DInclude*,LPCSTR,LPCSTR,UINT,UINT,ID3DBlob**,ID3DBlob**);
int main(int c,char**v){ // dll hlsl entry profile out
 HMODULE m=LoadLibraryA(v[1]); PC f=(PC)GetProcAddress(m,"D3DCompile"); if(!f){puts("no compiler");return 2;}
 FILE*i=fopen(v[2],"rb"); static char b[1<<20]; size_t n=fread(b,1,sizeof b,i); fclose(i);
 ID3DBlob*o=0,*e=0; HRESULT h=f(b,n,v[2],0,0,v[3],v[4],D3DCOMPILE_OPTIMIZATION_LEVEL3,0,&o,&e);
 if(e)printf("%s\n",(char*)ID3D10Blob_GetBufferPointer(e)); if(FAILED(h)){printf("%lx\n",h);return 1;}
 FILE*w=fopen(v[5],"wb"); fwrite(ID3D10Blob_GetBufferPointer(o),1,ID3D10Blob_GetBufferSize(o),w); fclose(w); return 0; }
