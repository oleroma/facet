// GLSL shared by the viewer. All sizes are in device pixels, all distances in model units.

export const COMMON = /* glsl */ `
uniform float uTol, uRange, uWarp, uTopo, uFine, uK;
uniform vec3 uAdd, uDel, uMod, uTopoC;
uniform int uHeat;
// 0 at the tolerance, a clear step just above it, 1 at the largest change.
float level(float d){ return d<=uTol ? 0. : .3+.7*pow(clamp((d-uTol)/max(uRange-uTol,1e-20),0.,1.),uK); }
vec3 hot(vec3 c, float k){ return mix(mix(c,vec3(dot(c,vec3(.33)))+.25,.35*(1.-k)), c*1.35+.04, k); }
vec3 turbo(float x){
  const vec4 r=vec4(.13572138,4.6153926,-42.66032258,132.13108234), g=vec4(.09140261,2.19418839,4.84296658,-14.18503333), b=vec4(.1066733,12.64194608,-60.58204836,110.36276771);
  const vec2 r2=vec2(-152.94239396,59.28637943), g2=vec2(4.27729857,2.82956604), b2=vec2(-89.90310912,27.34824973);
  x=clamp(x,0.,1.); vec4 v=vec4(1.,x,x*x,x*x*x); vec2 w=v.zw*v.z;
  vec3 c=vec3(dot(v,r)+dot(w,r2),dot(v,g)+dot(w,g2),dot(v,b)+dot(w,b2));
  return pow(clamp(c,0.,1.),vec3(2.2));
}
vec3 diverge(float s){ // -1..1
  float a=abs(s); vec3 lo=mix(vec3(.0,.55,.95),vec3(.02,.16,.8),a), hi=mix(vec3(1.,.45,.02),vec3(.86,.02,.05),a);
  return mix(vec3(.62), s<0.?lo:hi, smoothstep(0.,.28,a)*.75+.25*a);
}
`

export const VERT_HEAD = /* glsl */ `
${COMMON}
varying vec3 vBary;
varying vec3 vWorldP;
attribute vec3 face;
uniform float uFlat;
#ifdef DIFF
attribute float dev;
attribute vec3 to;
attribute float paired;
varying float vDev, vPaired;
uniform float uMorph, uOld;
#endif
`

// The flat normal comes from the mesh. Taking it from screen derivatives leaves specks along the edges of triangles.
export const VERT_NORMAL = /* glsl */ `
#include <beginnormal_vertex>
if(uFlat>.5) objectNormal=face;
`

export const VERT_BEGIN = /* glsl */ `
#include <begin_vertex>
{ int c=gl_VertexID%3; vBary=vec3(c==0,c==1,c==2); }
#ifdef DIFF
vDev=dev; vPaired=paired;
// Exaggerate only movement off the surface; a vertex that slid along it changed no shape.
float off=uWarp==1.?1.:1.+(uWarp-1.)*smoothstep(.0,.6,abs(dev)/max(distance(position,to),1e-20));
transformed = uOld>.5 ? mix(position,to,uMorph) : to+(position-to)*uMorph*off;
#endif
vWorldP=(modelMatrix*vec4(transformed,1.)).xyz;
`

export const FRAG_HEAD = /* glsl */ `
${COMMON}
varying vec3 vBary;
varying vec3 vWorldP;
// Change per pixel across a border. fwidth would make it up to 1.4 times wider on slanted ones.
float perPixel(float x){ return length(vec2(dFdx(x),dFdy(x))); }
uniform int uShade;          // 0 studio 1 clay 2 metal 3 zebra 4 normals 5 flat
uniform float uFlat, uWire, uPx, uTint, uBackMark, uGhost, uXray, uBare, uSectionOn, uShared;
uniform vec3 uWireC, uCap, uSideTint;
uniform float uSideAmt;
#ifdef DIFF
varying float vDev, vPaired;
uniform float uMorph, uOld;
#endif
float gK=0.; vec3 gHue=vec3(0.);
vec3 clay(vec3 n, vec3 v){
  float up=n.y*.5+.5; float key=max(dot(n,normalize(vec3(-.45,.65,.6))),0.); float rim=pow(1.-abs(dot(n,v)),3.);
  float sp=pow(max(dot(reflect(-v,n),normalize(vec3(-.4,.7,.6))),0.),24.);
  return vec3(.16,.17,.2)*up+vec3(.95,.92,.88)*key*.8+vec3(.35,.42,.55)*rim*.5+sp*.18+.05;
}
vec3 metal(vec3 n, vec3 v){
  vec3 r=reflect(-v,n); float t=r.y*.5+.5;
  float band=smoothstep(.45,.52,t)*.75+smoothstep(.78,.86,t)*.6-smoothstep(.6,.72,t)*.35;
  return vec3(.08,.085,.095)+vec3(.93,.95,1.)*band+pow(max(r.x*.6+r.y*.5+r.z*.3,0.),10.)*.7;
}
`

export const FRAG_CLIP = /* glsl */ `
#include <clipping_planes_fragment>
`

export const FRAG_COLOR = /* glsl */ `
#include <color_fragment>
float tintOn=1., on=1.;
#ifdef DIFF
{
  float ad=abs(vDev); float fw=max(perPixel(ad),1e-20);
  on=clamp((ad-uTol)/fw+.5,0.,1.);
  bool grow=(uOld>.5)?vDev<0.:vDev>0.;
  // Old surface inside the new shape is buried under added material; only the part outside is "gone".
  if(uGhost>.5 && (on<=0. || grow)) discard;
  // Triangles cut differently on an unchanged face fade with the rest of that face.
  if(uBare>.5 && on<=0.) discard;
  tintOn=uShared>.5?on:1.;
  gK=level(max(ad,uTol*1.0001))*on;
  gHue=hot(grow?uAdd:uDel,gK);
  if(uHeat==1){ float s=sign(vDev)*(uOld>.5?-1.:1.)*pow(clamp(ad/uRange,0.,1.),.7); diffuseColor.rgb=mix(diffuseColor.rgb,diverge(s),on); }
  else if(uHeat==2){ diffuseColor.rgb=mix(diffuseColor.rgb,turbo(.06+.9*pow(clamp(ad/uRange,0.,1.),.7)),on); }
  else {
    diffuseColor.rgb=mix(diffuseColor.rgb,gHue,on*uTint*mix(.62,1.,gK));
    diffuseColor.rgb=mix(diffuseColor.rgb,uTopoC,(1.-on)*uTopo*.4);
  }
}
#endif
diffuseColor.rgb=mix(diffuseColor.rgb,uSideTint,uSideAmt*tintOn);
`

export const FRAG_NORMAL = /* glsl */ `
#include <normal_fragment_begin>
// Rounding can turn a triangle thinner than a pixel around; its own normal still knows the outside.
if(uFlat>.5){ normal=normalize(vNormal); if(dot(normal,vViewPosition)<0.) normal=-normal; nonPerturbedNormal=normal; }
if(uWarp!=1.){ normal=normalize(cross(dFdx(vViewPosition),dFdy(vViewPosition))); nonPerturbedNormal=normal; }
`

export const FRAG_OUT = /* glsl */ `
{
  vec3 V=normalize(vViewPosition); vec3 N=normal; vec3 base=diffuseColor.rgb;
  if(uShade==1) outgoingLight=clay(N,V)*base*1.35;
  else if(uShade==2) outgoingLight=metal(N,V)*mix(vec3(1.),base*1.5,.55);
  else if(uShade==3){ vec3 r=reflect(-V,N); float s=sin(atan(r.y,length(r.xz))*26.); float a=perPixel(s); outgoingLight=mix(vec3(.02),vec3(.95),smoothstep(-a,a,s))*mix(vec3(1.),base*1.4,.5); }
  else if(uShade==4) outgoingLight=pow(N*.5+.5,vec3(2.2));
  else if(uShade==5) outgoingLight=base*.9;
  // Big changes light up by themselves, so shadow and angle cannot hide them.
  if(uHeat==0) outgoingLight+=gHue*gK*gK*uTint*.42;
  if(!gl_FrontFacing){
    if(uSectionOn>.5){
      float h=smoothstep(.35,.65,abs(fract((gl_FragCoord.x+gl_FragCoord.y)/(9.*uPx))-.5)*2.);
      vec3 cap=mix(uCap,uCap*.72,h); if(gK>0.) cap=mix(cap,gHue,.75); outgoingLight=cap;
    }
    else if(uBackMark>.5) outgoingLight=vec3(.75,.08,.5)*(.35+.65*abs(dot(N,V)));
  }
  if(uWire>0.){
    vec3 d=vec3(perPixel(vBary.x),perPixel(vBary.y),perPixel(vBary.z)); vec3 e=smoothstep(d*(uWire*.5*uPx-.5),d*(uWire*.5*uPx+.6),vBary); float w=1.-min(min(e.x,e.y),e.z);
    // Fade out where triangles are smaller than the line, instead of going solid.
    float dens=max(max(d.x,d.y),d.z)*uWire*uPx; w*=1.-smoothstep(.35,1.1,dens)*.85;
    outgoingLight=mix(outgoingLight,uWireC,w*.85);
  }
  float f=1.-abs(dot(N,V));
  if(uGhost>.5){
    diffuseColor.a=clamp(.24+.2*gK+.4*f*f,0.,.9)*on*opacity; outgoingLight=gHue*(.55+.5*f+.35*gK);
  } else if(uXray>.5){
    diffuseColor.a=(.07+.75*pow(f,2.2))*opacity; outgoingLight=mix(base*(.5+f),gHue,step(.001,gK)*.9); if(gK>0.) diffuseColor.a=max(diffuseColor.a,.45);
  }
}
#include <opaque_fragment>
`

/**
 * Is a place on the model visible? Lines and points ask this about their own middle and then show at full
 * width or not at all. Testing each pixel's depth instead would let the surface that a line lies on cut into it,
 * by an amount that changes with the angle, and the line would look jagged from some places and fine from others.
 */
const SEEN = /* glsl */ `
uniform highp sampler2D tDepth;
uniform vec4 uView;   // first and last pixel of this view in the depth picture
uniform vec2 uRatio;  // depth pixels per pixel here
uniform vec3 uEye;    // depth of the projection, depth per pixel of width, 1 with perspective
float deep(vec2 q){ return texelFetch(tDepth,ivec2(clamp(q,uView.xy,uView.zw)),0).r; }
// How much depth one pixel of distance towards the eye is.
float pixelDepth(float z){ return (uEye.z>.5?abs(z*2.-1.+uEye.x):abs(uEye.x))*uEye.y; }
float least(float a, float b){ return min(abs(a),abs(b)); }
`

export const LINE_VERT = /* glsl */ `
${COMMON}
attribute vec3 iA, iB, iTA, iTB;
attribute float iV;
uniform vec2 uRes, uOrigin;
uniform float uPx, uWidth, uGrow, uMorph, uOld;
uniform int uKind;    // 0 plain edges, 1 changed edges, 2 travel lines
#if NUM_CLIPPING_PLANES > 0
uniform vec4 clippingPlanes[NUM_CLIPPING_PLANES];
#endif
flat varying vec4 vEnds;   // both ends in pixels
flat varying vec3 vDepth;  // depth at both ends, half the width
flat varying vec3 vLook;   // size of the change, 1 for new triangles only, 1 for an edge inside a flat face
vec3 warp(vec3 p, vec3 t){ return uOld>.5 ? mix(p,t,uMorph) : t+(p-t)*uMorph*uWarp; }
// Keeps the part of the line where the distance to a plane is positive; false when nothing is left.
bool keep(inout vec4 a, inout vec4 b, float da, float db){
  if(da<=0.&&db<=0.) return false;
  if(da<0.) a=mix(a,b,da/(da-db)); else if(db<0.) b=mix(b,a,db/(db-da));
  return true;
}
void main(){
  vec3 a=iA, b=iB; float k=0., topo=0., inner=0.;
  if(uKind==1){ a=warp(iA,iTA); b=warp(iB,iTB); inner=iV<0.?1.:0.; k=level(abs(iV)); if(k==0.) topo=1.; }
  if(uKind==2){ b=iTA+(iA-iTA)*uWarp; a=iTA; k=level(iV); }
  bool on=!(uKind==1&&((topo>.5&&uTopo<.5)||(inner>.5&&uFine<.5)))&&!(uKind==2&&k==0.);
  vec4 va=modelViewMatrix*vec4(a,1.), vb=modelViewMatrix*vec4(b,1.);
  if(projectionMatrix[2][3]==-1.){ float near=projectionMatrix[3][2]/(projectionMatrix[2][2]-1.)*1.0001; on=on&&keep(va,vb,-va.z-near,-vb.z-near); }
  #if NUM_CLIPPING_PLANES > 0
  for(int i=0;i<NUM_CLIPPING_PLANES;i++){ vec4 p=clippingPlanes[i]; on=on&&keep(va,vb,p.w+dot(va.xyz,p.xyz),p.w+dot(vb.xyz,p.xyz)); }
  #endif
  if(!on){ gl_Position=vec4(2.,2.,2.,1.); vEnds=vec4(0.); vDepth=vec3(0.); vLook=vec3(0.); return; }
  vec4 ca=projectionMatrix*va, cb=projectionMatrix*vb;
  vec2 sa=(ca.xy/ca.w*.5+.5)*uRes, sb=(cb.xy/cb.w*.5+.5)*uRes;
  float w=uWidth;
  if(uKind==1) w=topo>.5?uWidth*.75:inner>.5?uWidth*.8:uWidth+uGrow*k;
  if(uKind==2) w=uWidth+uGrow*.6*k;
  float h=w*uPx*.5;
  vec2 dir=sb-sa; float len=length(dir); dir=len>1e-6?dir/len:vec2(1.,0.);
  // A flat strip on the screen. Giving it the depth of the ends would bend its width between them.
  vec2 p=(position.x<.5?sa:sb)+(vec2(-dir.y,dir.x)*position.y+dir*(position.x*2.-1.))*(h+1.);
  gl_Position=vec4(p/uRes*2.-1.,0.,1.);
  vEnds=vec4(sa,sb)+uOrigin.xyxy; vDepth=vec3(ca.z/ca.w*.5+.5,cb.z/cb.w*.5+.5,h); vLook=vec3(k,topo,inner);
}`

export const LINE_FRAG = /* glsl */ `
${COMMON}
${SEEN}
uniform vec3 uColor; uniform float uOpacity, uOld, uRoom, uPx, uBehind; uniform int uKind;
flat varying vec4 vEnds; flat varying vec3 vDepth, vLook;
float seen(vec2 a, vec2 b, float t){
  a*=uRatio; b*=uRatio;
  vec2 ab=b-a; float len=length(ab); vec2 d=len>1e-4?ab/len:vec2(1.,0.), n=vec2(-d.y,d.x), c=a+ab*t;
  float z=mix(vDepth.x,vDepth.y,t), slope=(vDepth.y-vDepth.x)/max(len,1.);
  // A surface through the line falls away from it evenly to each side, however steep it is on the screen.
  // How steep is measured further out, where neither rounding to pixels nor something in front confuses it.
  // It must be the surface that is in the middle too: a floor may be steep while a wall in front hides the line.
  float px=pixelDepth(z), steep=0.;
  vec2 q=floor(c)+.5, o=q-c; float r0=deep(q)-slope*dot(o,d), x0=dot(o,n);
  for(int s=-1;s<2;s+=2){
    vec3 r, x;
    for(int i=0;i<3;i++){ vec2 q=floor(c+n*float(s)*(1.2+1.2*float(i)))+.5, o=q-c; r[i]=deep(q)-slope*dot(o,d); x[i]=dot(o,n); }
    float k1=(r.y-r.x)/(x.y-x.x), k2=(r.z-r.y)/(x.z-x.y), k=abs(k1)<abs(k2)?k1:k2;
    if(abs(r.x+k*(x0-x.x)-r0)<px+.4*abs(k)) steep=max(steep,abs(k));
  }
  float room=1.5*px+1.3*steep+3e-7;
  return smoothstep(-1.6*room,-room,r0-z);
}
vec3 srgb(vec3 c){ c=clamp(c,0.,1.); return mix(c*12.92,1.055*pow(c,vec3(1./2.4))-.055,step(.0031308,c)); }
void main(){
  vec2 a=vEnds.xy, b=vEnds.zw, ab=b-a, p=gl_FragCoord.xy;
  float t=clamp(dot(p-a,ab)/max(dot(ab,ab),1e-12),0.,1.), h=vDepth.z, k=vLook.x;
  float o=clamp(h-length(p-a-ab*t)+.5,0.,min(1.,2.*h));
  if(o<=0.) discard;
  vec3 c=uColor; o*=uOpacity;
  if(uKind==1){
    if(vLook.y>.5){ c=uTopoC; o*=.7; }
    else { c=uOld>.5?hot(uDel,k)*1.1:mix(mix(uAdd,vec3(1.),.55),vec3(1.),k*.5); o*=vLook.z>.5?.3*clamp(uRoom/(16.*uPx),0.,1.):.6+.4*k; }
  }
  if(uKind==2){ c=hot(uMod,k)*1.15; o*=mix(.25,1.,t)*clamp(uRoom/(12.*uPx),0.,1.); }
  o*=mix(uBehind,1.,seen(a,b,t));
  // The colours of the screen, already multiplied: these pixels go on top of the finished picture.
  gl_FragColor=vec4(srgb(c)*o,o);
}`

export const POINT_VERT = /* glsl */ `
${COMMON}
${SEEN}
attribute vec3 to; attribute float val; attribute float kind;
uniform vec2 uRes, uOrigin;
uniform float uPx, uSize, uMorph, uOld, uRoom, uBehind;
varying float vK, vKind, vR, vSeen;
#include <clipping_planes_pars_vertex>
float steep(vec2 q, vec2 d){ return least(deep(q+d*2.)-deep(q+d),deep(q+d*3.)-deep(q+d*2.)); }
void main(){
  vK=level(val); vKind=vK==0.?2.:kind;
  vec3 p=uOld>.5?mix(position,to,uMorph):to+(position-to)*uMorph*uWarp;
  vec4 mvPosition=modelViewMatrix*vec4(p,1.);
  gl_Position=projectionMatrix*mvPosition;
  float s=(vK==0.?uSize*.7:uSize*(.9+1.2*vK))*uPx; s=min(s,uRoom); vR=s*.5; gl_PointSize=s+2.;
  vec3 e=gl_Position.xyz/gl_Position.w*.5+.5;
  vec2 q=floor((e.xy*uRes+uOrigin)*uRatio)+.5;
  float room=1.5*pixelDepth(e.z)+1.3*max(max(steep(q,vec2(1.,0.)),steep(q,vec2(-1.,0.))),max(steep(q,vec2(0.,1.)),steep(q,vec2(0.,-1.))))+3e-7;
  vSeen=mix(uBehind,1.,smoothstep(-1.6*room,-room,deep(q)-e.z));
  if((vK==0.&&uTopo<.5)||vSeen<=0.) gl_Position=vec4(2.,2.,2.,1.);
  #include <clipping_planes_vertex>
}`

export const POINT_FRAG = /* glsl */ `
${COMMON}
uniform float uOld; varying float vK, vKind, vR, vSeen;
#include <clipping_planes_pars_fragment>
vec3 srgb(vec3 c){ c=clamp(c,0.,1.); return mix(c*12.92,1.055*pow(c,vec3(1./2.4))-.055,step(.0031308,c)); }
void main(){
  #include <clipping_planes_fragment>
  float r=length(gl_PointCoord-.5)*(vR*2.+2.); float a=clamp(vR-r+.5,0.,1.)*vSeen; if(a<.004) discard;
  vec3 c=vKind>1.5?uTopoC:vKind>.5?uMod:(uOld>.5?uDel:uAdd); c=hot(c,vK);
  c=mix(c,vec3(.02),smoothstep(vR*.62,vR*.8,r)*.75); c=mix(c,vec3(1.),(1.-smoothstep(0.,vR*.42,r))*.7*vK);
  gl_FragColor=vec4(srgb(c)*a,a);
}`

export const QUAD_VERT = /* glsl */ `varying vec2 vUv; void main(){ vUv=position.xy*.5+.5; gl_Position=vec4(position.xy,0.,1.); }`

export const AO_FRAG = /* glsl */ `
varying vec2 vUv; uniform sampler2D tDepth; uniform mat4 uProj, uInv; uniform vec4 uRect; uniform vec2 uTexel; uniform float uRadius, uFrame, uStrength; uniform int uN;
vec3 vp(vec2 uv){ float d=texture2D(tDepth,uv).r; vec2 q=(uv-uRect.xy)/uRect.zw; vec4 p=uInv*vec4(vec3(q,d)*2.-1.,1.); return p.xyz/p.w; }
float ign(vec2 p){ return fract(52.9829189*fract(dot(p,vec2(.06711056,.00583715)))); }
void main(){
  float d=texture2D(tDepth,vUv).r; if(d>=1.){ gl_FragColor=vec4(1.); return; }
  vec3 P=vp(vUv);
  vec3 r=vp(vUv+vec2(uTexel.x,0.))-P, l=P-vp(vUv-vec2(uTexel.x,0.)), u=vp(vUv+vec2(0.,uTexel.y))-P, b=P-vp(vUv-vec2(0.,uTexel.y));
  vec3 N=normalize(cross(abs(r.z)<abs(l.z)?r:l, abs(u.z)<abs(b.z)?u:b));
  float ph=ign(gl_FragCoord.xy+5.588*uFrame)*6.2831853, jr=fract(ign(gl_FragCoord.yx+3.3)+uFrame*.618034); float occ=0.;
  vec3 T=normalize(abs(N.y)<.9?cross(N,vec3(0.,1.,0.)):cross(N,vec3(1.,0.,0.))), B=cross(N,T);
  for(int i=0;i<uN;i++){
    float s=(float(i)+jr)/float(uN), a=ph+float(i)*2.3999632, z=sqrt(1.-s*.96), q=sqrt(s*.96); float len=uRadius*mix(.08,1.,fract(s*7.+jr)*fract(s*7.+jr));
    vec3 S=P+(T*cos(a)*q+B*sin(a)*q+N*z)*len+N*uRadius*.004;
    vec4 c=uProj*vec4(S,1.); vec2 uv=(c.xy/c.w*.5+.5); if(uv.x<0.||uv.y<0.||uv.x>1.||uv.y>1.) continue;
    float zs=vp(uv*uRect.zw+uRect.xy).z; float dz=zs-S.z; if(dz>uRadius*.01) occ+=smoothstep(0.,1.,uRadius/max(abs(P.z-zs),1e-9));
  }
  gl_FragColor=vec4(vec3(pow(clamp(1.-occ/float(uN),0.,1.),uStrength)),1.);
}`

export const COMP_FRAG = /* glsl */ `
varying vec2 vUv; uniform sampler2D tColor, tAO, tDepth, tPrev; uniform float uAO, uBlend; uniform vec2 uTexel;
float lin(float d){ return 1./max(1.-d,1e-7); }
void main(){
  vec4 c=texture2D(tColor,vUv);
  if(uAO>.5){
    float z=lin(texture2D(tDepth,vUv).r), s=0., w=0.;
    for(int x=-2;x<2;x++) for(int y=-2;y<2;y++){ vec2 uv=vUv+(vec2(x,y)+.5)*uTexel; float k=exp(-abs(lin(texture2D(tDepth,uv).r)-z)/z*60.)+1e-4; s+=texture2D(tAO,uv).r*k; w+=k; }
    c.rgb*=mix(1.,s/w,step(.001,c.a));
  }
  gl_FragColor=mix(texture2D(tPrev,vUv),c,uBlend);
}`

export const FINAL_FRAG = /* glsl */ `
varying vec2 vUv; uniform sampler2D tColor, tLines, tLines2; uniform vec2 uLines; uniform vec3 uBgA, uBgB; uniform float uExposure, uClear; uniform int uTone;
vec3 neutral(vec3 c){ float s=.8-.04, d=.15; float x=min(c.r,min(c.g,c.b)); float o=x<.08?x-6.25*x*x:.04; c-=o; float p=max(c.r,max(c.g,c.b)); if(p<s) return c; float n=1.-(1.-s)*(1.-s)/(p+(1.-s)-s); c*=n/p; float g=1.-1./(d*(p-n)+1.); return mix(c,vec3(n),g); }
vec3 aces(vec3 x){ x*=.8; return clamp((x*(2.51*x+.03))/(x*(2.43*x+.59)+.14),0.,1.); }
vec3 agx(vec3 v){ const mat3 m=mat3(.842479062253094,.0423282422610123,.0423756549057051,.0784335999999992,.878468636469772,.0784336,.0792237451477643,.0791661274605434,.879142973793104); const mat3 n=mat3(1.19687900512017,-.0528968517574562,-.0529716355144438,-.0980208811401368,1.15190312990417,-.0980434501171241,-.0990297440797205,-.0989611768448433,1.15107367264116);
  v=m*v; v=clamp((log2(max(v,1e-10))+12.47393)/16.5,0.,1.); vec3 a=v*v,b=a*a; v=15.5*b*a-40.14*b*v+31.96*b-6.868*a*v+.4298*a+.1191*v-.00232; return pow(max(n*v,0.),vec3(2.2)); }
vec3 srgb(vec3 c){ c=clamp(c,0.,1.); return mix(c*12.92,1.055*pow(c,vec3(1./2.4))-.055,step(.0031308,c)); }
float hash(vec2 p){ vec3 q=fract(vec3(p.xyx)*.1031); q+=dot(q,q.yzx+33.33); return fract((q.x+q.y)*q.z); }
void main(){
  vec4 c=texture2D(tColor,vUv); float a=clamp(c.a,0.,1.);
  vec3 x=c.rgb/max(a,1e-4)*uExposure; x=uTone==0?neutral(x):uTone==1?aces(x):uTone==2?agx(x):x;
  float d=length((vUv-vec2(.5,.56))*vec2(1.,.9)); vec3 bg=mix(uBgA,uBgB,smoothstep(.0,.85,d));
  vec3 o=srgb(x);
  // Lines are as fine as the screen, whatever the resolution of the surfaces below them.
  vec4 l=vec4(0.); ivec2 q=ivec2(gl_FragCoord.xy);
  if(uLines.x>0.) l+=texelFetch(tLines,q,0)*uLines.x; if(uLines.y>0.) l+=texelFetch(tLines2,q,0)*uLines.y;
  if(uClear>.5){ gl_FragColor=vec4(l.rgb+o*a*(1.-l.a),l.a+a*(1.-l.a)); return; }
  o=l.rgb+mix(bg,o,a)*(1.-l.a);
  o+=(hash(gl_FragCoord.xy)-.5)/255.;
  gl_FragColor=vec4(o,1.);
}`

export const GRID_FRAG = /* glsl */ `
varying vec3 vP; uniform float uStep, uFade, uGridOp; uniform vec3 uC, uCenter; uniform vec3 uX, uZ;
float ln(vec2 p, float s, float w){ vec2 q=p/s, f=vec2(length(vec2(dFdx(q.x),dFdy(q.x))),length(vec2(dFdx(q.y),dFdy(q.y)))); vec2 g=abs(fract(q-.5)-.5)/max(f,1e-6); vec2 k=1.-smoothstep(w-.5,w+.5,g); float fade=1.-smoothstep(.25,.6,max(f.x,f.y)); return max(k.x,k.y)*fade; }
void main(){
  vec2 p=vP.xz; float r=length(p-uCenter.xz)/uFade; float f=1.-smoothstep(.25,1.,r); if(f<=0.) discard;
  float a=ln(p,uStep,.5)*.22; a=max(a,ln(p,uStep*10.,.6)*.5); vec3 c=uC;
  vec2 w=vec2(length(vec2(dFdx(p.x),dFdy(p.x))),length(vec2(dFdx(p.y),dFdy(p.y)))); float ax=1.-smoothstep(.6,1.6,abs(p.y)/w.y), az=1.-smoothstep(.6,1.6,abs(p.x)/w.x);
  if(ax>0.){ c=mix(c,uX,ax); a=max(a,ax*.8); } if(az>0.){ c=mix(c,uZ,az); a=max(a,az*.8); }
  gl_FragColor=vec4(c,a*f*uGridOp);
}`
