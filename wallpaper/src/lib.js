// Shared painting helpers. Everything is seeded, so renders are reproducible.
const W=2560,H=1600;
const cv=document.createElement('canvas');cv.width=W;cv.height=H;document.body.appendChild(cv);
const g=cv.getContext('2d');
function RNG(a){return()=>{a|=0;a=a+0x6D2B79F5|0;let t=Math.imul(a^a>>>15,1|a);t=t+Math.imul(t^t>>>7,61|t)^t;return((t^t>>>14)>>>0)/4294967296}}
const P=new Float32Array(65536);{const r=RNG(77);for(let i=0;i<65536;i++)P[i]=r()}
function noise(x,y){const xi=Math.floor(x),yi=Math.floor(y);let u=x-xi,v=y-yi;u=u*u*(3-2*u);v=v*v*(3-2*v);
 const h=(a,b)=>P[((a&255)+((b&255)<<8))];
 const a=h(xi,yi),b=h(xi+1,yi),c=h(xi,yi+1),d=h(xi+1,yi+1);return a+(b-a)*u+(c-a)*v+(a-b-c+d)*u*v}
function fbm(x,y,o=4){let s=0,a=.5,n=0;for(let i=0;i<o;i++){s+=a*noise(x,y);n+=a;a*=.5;x=x*2.03+17;y=y*2.03+31}return s/n}
const clamp=(x,a=0,b=1)=>x<a?a:x>b?b:x, lerp=(a,b,t)=>a+(b-a)*t;
const sst=(a,b,x)=>{x=clamp((x-a)/(b-a));return x*x*(3-2*x)};
const rgb=h=>[parseInt(h.slice(1,3),16),parseInt(h.slice(3,5),16),parseInt(h.slice(5,7),16)];
const css=(c,a=1)=>`rgba(${c[0]|0},${c[1]|0},${c[2]|0},${a})`;
const mix=(a,b,t)=>{a=typeof a=='string'?rgb(a):a;b=typeof b=='string'?rgb(b):b;return[lerp(a[0],b[0],t),lerp(a[1],b[1],t),lerp(a[2],b[2],t)]};
function layer(){const c=document.createElement('canvas');c.width=W;c.height=H;return c.getContext('2d')}
function vgrad(c,y0,y1,stops){const l=c.createLinearGradient(0,y0,0,y1);stops.forEach(([p,k])=>l.addColorStop(p,k));return l}
function glow(c,x,y,r,col,a,pw=2){const l=c.createRadialGradient(x,y,0,x,y,r),k=rgb(col);for(let i=0;i<=12;i++)l.addColorStop(i/12,css(k,a*Math.pow(1-i/12,pw)));c.fillStyle=l;c.fillRect(x-r,y-r,2*r,2*r)}
// ---- cumulus: shaded union of spheres, warped by noise, quantised to cel tones
function cumulus(R,o){const L=[],n=o.n||26;
 for(let i=0;i<n;i++){const t=(i+.5)/n*2-1+(R()-.5)*.12;
  const prof=o.profile?o.profile(t):Math.pow(Math.max(0,1-Math.pow(Math.abs(t),1.7)),.8);
  const h=o.h*prof*(.82+.3*R());const m=1+Math.round(h/(o.r*1.05));
  for(let j=0;j<m;j++){const u=(j+.6*R())/m;const r=o.r*(.62+.6*R())*(1-.32*u)*(.55+.45*prof);
   L.push({x:o.x+t*o.w/2+(R()-.5)*o.r*.5,y:o.y-h*u+r*.25,r,z:(1-u)*o.r*1.1+R()*o.r*.5})}}
 return L}
function drawCloud(c,R,lobes,o){
 const S=2;const pu=[];
 for(const l of lobes){pu.push([l.x,l.y,l.r,l.z,0,0,0,0]);
  const n1=o.n1||15;for(let i=0;i<n1;i++){const a=R()*6.283,q=Math.sqrt(R())*.98;let dx=Math.cos(a)*q,dy=Math.sin(a)*q;if(dy>.35)dy-=.6;
   const r=l.r*(.24+.24*R()),nz=Math.sqrt(Math.max(0,1-dx*dx-dy*dy));const x=l.x+dx*l.r,y=l.y+dy*l.r,z=l.z+nz*l.r*.85-r*.2;
   pu.push([x,y,r,z,dx,dy,0,0]);
   const n2=o.n2??4;for(let k=0;k<n2;k++){const b=R()*6.283,qq=.6+.4*R(),ex=Math.cos(b)*qq,ey=Math.sin(b)*qq-.1;const rr=r*(.24+.25*R());
    pu.push([x+ex*r,y+ey*r,rr,z+Math.sqrt(Math.max(0,1-qq*qq))*r*.8,dx*.7+ex*.45,dy*.7+ey*.45,0,0])}}}
 let x0=1e9,y0=1e9,x1=-1e9,y1=-1e9;for(const p of pu){x0=Math.min(x0,p[0]-p[2]);x1=Math.max(x1,p[0]+p[2]);y0=Math.min(y0,p[1]-p[2]);y1=Math.max(y1,p[1]+p[2])}
 x0=Math.max(-20,Math.floor(x0-24));y0=Math.max(-20,Math.floor(y0-24));x1=Math.min(W+20,Math.ceil(x1+24));y1=Math.min(o.clip??H,Math.ceil(y1+24));
 const w=(x1-x0)*S,h=(y1-y0)*S;if(w<=0||h<=0)return;
 const Z=new Float32Array(w*h).fill(-1e9),SH=new Float32Array(w*h),wx=new Float32Array(w*h),wy=new Float32Array(w*h);
 const A=o.warp??16,f=o.wf??.019;
 for(let j=0;j<h;j++)for(let i=0;i<w;i++){const x=x0+i/S,y=y0+j/S,k=j*w+i;wx[k]=x+(fbm(x*f,y*f,o.wo??3)-.5)*A*2;wy[k]=y+(fbm(x*f+91,y*f+47,o.wo??3)-.5)*A*2}
 const [lx,ly,lz]=o.light||[-.5,-.72,.48];
 for(const [px,py,r,z,nx,ny] of pu){const m=r+A+2;
  const i0=Math.max(0,((px-m-x0)*S)|0),i1=Math.min(w,((px+m-x0)*S)|0),j0=Math.max(0,((py-m-y0)*S)|0),j1=Math.min(h,((py+m-y0)*S)|0);
  for(let j=j0;j<j1;j++)for(let i=i0;i<i1;i++){const k=j*w+i,dx=(wx[k]-px)/r,dy=(wy[k]-py)/r,d=dx*dx+dy*dy;if(d>=1)continue;
   const q=Math.sqrt(1-d),zz=z+q*r;if(zz>Z[k]){Z[k]=zz;
    const ax=dx*.36+nx*.68,ay=dy*.36+ny*.68,az=q*.42+Math.sqrt(Math.max(0,1-nx*nx-ny*ny))*.5;SH[k]=ax*lx+ay*ly+az*lz}}}
 const cc=document.createElement('canvas');cc.width=w;cc.height=h;const q=cc.getContext('2d'),im=q.createImageData(w,h),d=im.data;
 const T=o.tones.map(([t,k])=>[t,rgb(k)]),e=o.edge??.035;
 for(let j=0;j<h;j++){const y=y0+j/S;const v=o.vert?o.vert(y):0;const fa=o.fade?1-sst(o.fade[0],o.fade[1],y):1;
  for(let i=0;i<w;i++){const k=j*w+i;if(Z[k]<-1e8)continue;const x=x0+i/S;const s=SH[k]+v+(fbm(x*.012,y*.016,3)-.5)*(o.mott??.3);
   let c0=T[0][1],r=c0[0],gg=c0[1],b=c0[2];for(let t=1;t<T.length;t++){const a=sst(T[t][0]-e,T[t][0]+e,s);if(a<=0)break;const K=T[t][1];r=lerp(r,K[0],a);gg=lerp(gg,K[1],a);b=lerp(b,K[2],a)}
   if(o.haze){const a=sst(o.haze[0],o.haze[1],y),K=o.hz||(o.hz=rgb(o.haze[2]));r=lerp(r,K[0],a);gg=lerp(gg,K[1],a);b=lerp(b,K[2],a)}
   d[k*4]=r;d[k*4+1]=gg;d[k*4+2]=b;d[k*4+3]=255*fa*(o.alpha??1)}}
 q.putImageData(im,0,0);c.drawImage(cc,x0,y0,w/S,h/S)}
// thin wispy cloud streaks from stretched noise
function wisps(c,o){const cc=document.createElement('canvas');const w=W,h=o.y1-o.y0;cc.width=w;cc.height=h;const q=cc.getContext('2d'),im=q.createImageData(w,h),d=im.data,K=rgb(o.col),K2=rgb(o.col2||o.col);
 for(let j=0;j<h;j++){const y=o.y0+j,v=Math.sin(Math.PI*j/h);for(let x=0;x<w;x++){const wv=(fbm(x*.003+o.seed,y*.004,3)-.5)*90;
  const n=fbm(x*o.fx+o.seed,(y+wv+x*(o.slope||0))*o.fy,5),t=(o.th??.58)+(1-v)*.25;const a=sst(t,t+(o.soft??.05),n);if(a<=0)continue;const u=sst(t+.03,t+.12,n);
  const k=(j*w+x)*4;d[k]=lerp(K[0],K2[0],u);d[k+1]=lerp(K[1],K2[1],u);d[k+2]=lerp(K[2],K2[2],u);d[k+3]=255*a*(o.a??1)}}
 q.putImageData(im,0,0);c.drawImage(cc,0,o.y0)}
// ---- foliage
function leaf(c,x,y,s,a){const ca=Math.cos(a)*s,sa=Math.sin(a)*s;c.moveTo(x-ca,y-sa);c.quadraticCurveTo(x-sa*.85,y+ca*.85,x+ca,y+sa);c.quadraticCurveTo(x+sa*.85,y-ca*.85,x-ca,y-sa)}
// clumps [{x,y,r}], pal dark->light
function foliage(c,R,cl,o){const pal=o.pal,s=o.s,[lx,ly]=o.light||[-.55,-.8];let mx=0,my=0,mr=1;cl.forEach(p=>{mx+=p.x/cl.length;my+=p.y/cl.length});cl.forEach(p=>mr=Math.max(mr,Math.hypot(p.x-mx,p.y-my)));
 // solid cores first
 for(const p of cl){c.fillStyle=pal[0];c.beginPath();for(let i=0;i<=24;i++){const a=i/24*6.283,r=p.r*(.5+.2*fbm(p.x+Math.cos(a)*2,p.y+Math.sin(a)*2,2));c.lineTo(p.x+Math.cos(a)*r,p.y+Math.sin(a)*r*.85)}c.fill()}
 const order=cl.slice().sort((a,b)=>(b.z??0)-(a.z??0)||a.y-b.y);
 for(const p of order){const n=Math.min(9000,(o.dens??7)*p.r*p.r/(s*s));const B=pal.map(()=>[]);
  const glob=((p.x-mx)*lx+(p.y-my)*ly)/mr;
  for(let i=0;i<n;i++){const a=R()*6.283,q=Math.pow(R(),.5)*(.8+.5*noise(a*2.6+p.x,p.y))*(R()<.1?1.12:1),dx=Math.cos(a)*q,dy=Math.sin(a)*q*.82;
   const x=p.x+dx*p.r,y=p.y+dy*p.r;const l=(dx*lx+dy*ly)*.6+glob*(o.glob??.34)+(fbm(x*.022,y*.022,2)-.5)*.55+(R()-.5)*.2+(o.bias||0);
   const k=clamp(Math.floor((l+.62)/1.24*pal.length),0,pal.length-1);B[k].push([x,y,s*(.65+.6*R()),a+(R()-.5)*2.2])}
  B.forEach((b,k)=>{if(!b.length)return;c.fillStyle=pal[k];for(let i=0;i<b.length;i+=30){c.beginPath();b.slice(i,i+30).forEach(v=>leaf(c,...v));c.fill()}})}}
// tapered branch as polygon through points [x,y,w]
function limb(c,pts,col){const n=pts.length,L=[],Q=[];for(let i=0;i<n;i++){const a=pts[Math.max(0,i-1)],b=pts[Math.min(n-1,i+1)],d=Math.hypot(b[0]-a[0],b[1]-a[1])||1,nx=-(b[1]-a[1])/d,ny=(b[0]-a[0])/d,w=pts[i][2]/2;L.push([pts[i][0]+nx*w,pts[i][1]+ny*w]);Q.push([pts[i][0]-nx*w,pts[i][1]-ny*w])}
 const sm=(p,first)=>{first?c.moveTo(...p[0]):c.lineTo(...p[0]);for(let i=1;i<p.length-1;i++){const m=i==p.length-2?p[i+1]:[(p[i][0]+p[i+1][0])/2,(p[i][1]+p[i+1][1])/2];c.quadraticCurveTo(p[i][0],p[i][1],m[0],m[1])}if(p.length==2)c.lineTo(...p[1])};
 c.fillStyle=col;c.beginPath();sm(L,true);sm(Q.reverse(),false);c.closePath();c.fill()}
// ground filled below fn(x)
function ground(c,fn,fill,yb=H){c.fillStyle=fill;c.beginPath();c.moveTo(-5,yb+5);for(let x=-5;x<=W+5;x+=4)c.lineTo(x,fn(x));c.lineTo(W+5,yb+5);c.fill()}
function blade(c,x,y,h,b,w){c.moveTo(x-w,y);c.quadraticCurveTo(x-w*.3+b*.3,y-h*.6,x+b,y-h);c.quadraticCurveTo(x+w+b*.3,y-h*.55,x+w,y)}
// distant woods: overlapping rounded crowns along fn(x), with lit caps
function woods(c,R,fn,r0,r1,fill,lit){const p=new Path2D(),q=new Path2D(),T=[];for(let x=-40;x<W+40;){const k=.55+.9*noise(x*.006,r0);const r=lerp(r0,r1,R())*k;T.push([x,fn(x),r]);x+=r*(.55+.5*R())}
 for(const [x,y,r] of T){for(let i=0;i<5;i++){const a=Math.PI*(1.05+.9*i/4),rr=r*(.42+.2*R()),X=x+Math.cos(a)*r*.6,Y=y+Math.sin(a)*r*.7;p.moveTo(X+rr,Y);p.arc(X,Y,rr,0,7);if(lit&&i<3){q.moveTo(X-rr*.15+rr*.6,Y-rr*.3);q.arc(X-rr*.15,Y-rr*.3,rr*.6,0,7)}}}
 c.fillStyle=fill;c.beginPath();c.moveTo(-5,H);for(let x=-5;x<=W+5;x+=6)c.lineTo(x,fn(x)-r0*.3);c.lineTo(W+5,H);c.fill();c.fill(p);if(lit){c.fillStyle=lit;c.fill(q)}}

// jagged mountain range with lit left faces
function range(c,seed,base,amp,sc,fill,lit){const f=x=>{const r=1-Math.abs(2*fbm(x*sc+seed,seed,2)-1)*2.2;return base-amp*clamp(r,0,1)*.8-amp*.3*fbm(x*sc*5,seed+3,3)};ground(c,f,fill);
 if(lit){c.fillStyle=lit;for(let x=0;x<W;x+=4){if(f(x)<=f(x-28)&&f(x)<f(x+28)&&f(x)<base-amp*.45){const h=(base-f(x))*.75;c.beginPath();c.moveTo(x,f(x));let X=x,k=0;const pts=[];for(let u=0;u<=1;u+=.1){pts.push([x-h*1.1*u,Math.max(f(x-h*1.1*u),0)])}pts.forEach(p=>c.lineTo(...p));for(let u=1;u>=0;u-=.125){k++;c.lineTo(x-h*1.1*u+(k%2?h*.22*u:0)+h*.1*Math.sin(u*9),f(x)+h*(1-(1-u))*(.55+.4*u))}c.fill();x+=60}}}
 return f}

// author line, bottom right; kept above the strip a 16:9 crop removes
