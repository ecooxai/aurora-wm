const R=RNG(18);
g.fillStyle=vgrad(g,0,1150,[[0,'#0f1a4a'],[.35,'#1d2f74'],[.65,'#3a4d9c'],[.88,'#7a77bd'],[1,'#b592c4']]);g.fillRect(0,0,W,H);
// milky band
{const w=W/2,h=600,c=document.createElement('canvas');c.width=w;c.height=h;const q=c.getContext('2d'),im=q.createImageData(w,h);for(let j=0;j<h;j++)for(let i=0;i<w;i++){const x=i*2,y=j*2,d=(y-(1050-x*.42))/250;const a=Math.exp(-d*d)*(.25+.75*sst(.32,.72,fbm(x*.004,y*.004,4)));const k=(j*w+i)*4;im.data[k]=128;im.data[k+1]=140;im.data[k+2]=226;im.data[k+3]=95*a}q.putImageData(im,0,0);g.drawImage(c,0,0,W,h*2)}
for(let i=0;i<1900;i++){const x=R()*W,y=Math.pow(R(),1.25)*980;const d=Math.abs(y-(1050-x*.42))/300;if(R()>.4+.6*Math.exp(-d*d))continue;const s=.7+1.5*Math.pow(R(),4);g.fillStyle=`rgba(${R()<.2?'255,232,205':'232,240,255'},${(.35+.6*R())*(1-sst(650,980,y))})`;g.beginPath();g.arc(x,y,s,0,7);g.fill()}
for(const[x,y,s]of[[720,300,13],[1010,180,10],[1960,250,11],[2240,520,12],[420,560,10],[1240,470,9],[1840,640,8],[2420,150,9],[560,140,8]]){glow(g,x,y,s*3,'#cfe0ff',.45);g.fillStyle='#ffffff';g.beginPath();for(let k=0;k<8;k++){const a=k*Math.PI/4,r=k%2?s*.13:s;g.lineTo(x+Math.cos(a)*r,y+Math.sin(a)*r)}g.fill()}
// shooting star
{const l=g.createLinearGradient(1130,330,870,420);l.addColorStop(0,'rgba(255,255,255,0)');l.addColorStop(1,'rgba(255,255,255,.95)');g.fillStyle=l;g.beginPath();g.moveTo(1130,330);g.lineTo(869,418);g.lineTo(871,422.5);g.fill()}
// moon
{const x=1580,y=330,r=92;glow(g,x+8,y+6,760,'#9db4ff',.34,2);glow(g,x+30,y+20,260,'#dfe0ff',.16,1.5);const m=layer();m.fillStyle='#fff6d6';m.beginPath();m.arc(x,y,r,0,7);m.fill();m.globalCompositeOperation='destination-out';m.beginPath();m.arc(x-42,y-26,r*.88,0,7);m.fill();g.drawImage(m.canvas,0,0)}
// moonlit clouds low over the hills
const T=[[0,'#4c589f'],[.16,'#5b67ae'],[.42,'#747cbf'],[.64,'#a09fd4']];
drawCloud(g,R,cumulus(R,{x:2230,y:1010,w:1050,h:300,r:85,n:16}),{tones:T,haze:[760,1010,'#9086c2'],light:[-.35,-.8,.45]});
drawCloud(g,R,cumulus(R,{x:380,y:1010,w:1250,h:240,r:75,n:18}),{tones:T,haze:[800,1010,'#9086c2'],light:[.5,-.7,.45]});
const peaks=(pk,b,sd,a)=>x=>{let y=b;for(const[c,h,w]of pk){const d=Math.abs(x-c+50*(noise(x*.004,sd)-.5))/w;y=Math.min(y,b-h*Math.pow(Math.max(0,1-d),1.2))}return y-a*fbm(x*.005,sd,5)};
ground(g,peaks([[820,190,620],[1330,110,460],[1900,170,640],[170,120,460]],1010,41,60),vgrad(g,800,1020,[[0,'#4d5aa6'],[1,'#8480c0']]));
ground(g,peaks([[300,90,620],[1240,60,520],[2350,130,760]],1050,58,60),vgrad(g,890,1060,[[0,'#3c4a94'],[1,'#6167ae']]));
woods(g,R,x=>1050-36*fbm(x*.003,5,3)-60*sst(700,0,x)-60*sst(1900,2560,x),9,20,'#2c3a7e','#3a4a92');
// town ground
const gy=(x,k)=>1070+k*62+(k*10+14)*Math.pow((x-1280)/1280,2)*-3.2;
const WARM=['#ffd98a','#ffc66b','#ffe9b0'],WALL=['#4a5799','#54599f','#434f91','#5c5c9f'],WS=['#38427f','#3f4486','#323c78','#45447f'],ROOF=['#5a6bb8','#6a69b5','#4d63a8','#7467ad'],RD=['#2d3a78','#353a7c','#28366f','#3a377a'];
let lights=[];
function house(x,y,s,o){const i=(R()*4)|0,w=(62+34*R())*s,h=(40+26*R())*s,rh=(26+16*R())*s,d=(48+50*R())*s*(o||1);const two=R()<.4;const H2=two?h*1.6:h;
 // long side wall and roof
 const sx=x+w/2,dir=1;g.fillStyle=WS[i];g.fillRect(sx,y-H2,d,H2);g.fillStyle=WALL[i];g.beginPath();g.moveTo(x-w/2,y);g.lineTo(x-w/2,y-H2);g.lineTo(x,y-H2-rh);g.lineTo(x+w/2,y-H2);g.lineTo(x+w/2,y);g.fill();
 const e=5*s;g.fillStyle=RD[i];g.beginPath();g.moveTo(x,y-H2-rh-e);g.lineTo(x+d,y-H2-rh-e);g.lineTo(sx+d+e*1.6,y-H2+e);g.lineTo(sx+e*1.4,y-H2+e);g.fill();
 g.strokeStyle='rgba(120,135,205,.25)';g.lineWidth=Math.max(1,1.2*s);g.beginPath();for(let u=.25;u<1;u+=.25){g.moveTo(lerp(x,sx+e,u),lerp(y-H2-rh-e,y-H2+e,u));g.lineTo(lerp(x+d,sx+d+e,u),lerp(y-H2-rh-e,y-H2+e,u))}g.stroke();
 g.strokeStyle=ROOF[i];g.lineWidth=5.5*s;g.lineJoin='miter';g.beginPath();g.moveTo(x-w/2-e*1.4,y-H2+e);g.lineTo(x,y-H2-rh-e*.4);g.lineTo(sx+e*1.4,y-H2+e);g.stroke();g.strokeStyle='#a9b4ea';g.lineWidth=1.8*s;g.beginPath();g.moveTo(x,y-H2-rh-e*.9);g.lineTo(x+d,y-H2-rh-e*.9);g.stroke();
 if(R()<.4){g.fillStyle=RD[i];g.fillRect(x+d*.55,y-H2-rh-20*s,10*s,20*s);g.fillStyle='#8d99d8';g.fillRect(x+d*.55-1.5*s,y-H2-rh-22*s,13*s,4*s)}
 const win=(X,Y,a,b)=>{const on=R()<.72;const c=on?WARM[(R()*3)|0]:'#2a3470';g.fillStyle=c;g.fillRect(X,Y,a,b);if(on)lights.push([X+a/2,Y+b/2,s]);if(s>.75){g.fillStyle=on?'#a8764f':'#3b4688';g.fillRect(X+a/2-s*.8,Y,1.6*s,b);g.fillRect(X,Y+b/2-s*.8,a,1.6*s)}};
 const a=13*s,b=15*s;for(let f=0;f<(two?2:1);f++){const Y=y-H2+9*s+f*h*.8;win(x-w*.27-a/2,Y,a,b);win(x+w*.27-a/2,Y,a,b);const n=Math.floor(d/(26*s));for(let k=0;k<n;k++)win(sx+(k+.5)*d/n-a*.42,Y,a*.85,b)}}
function crown(x,y,s){const k=['#1f2f6c','#243675','#1b2963'][(R()*3)|0];g.fillStyle=k;g.beginPath();for(let i=0;i<7;i++){const X=x+(R()-.5)*46*s,Y=y-(16+34*R())*s,r=(15+9*R())*s;g.moveTo(X+r,Y);g.arc(X,Y,r,0,7)}g.fill();g.fillStyle='#2d4080';g.beginPath();for(let i=0;i<4;i++){const X=x+(R()-.6)*34*s,Y=y-(34+18*R())*s,r=(7+4*R())*s;g.moveTo(X+r,Y);g.arc(X,Y,r,0,7)}g.fill()}
for(let k=0;k<5;k++){const s=.5+k*.2;g.fillStyle=['#35438a','#303d82','#2a377a','#253172','#202b69'][k];g.beginPath();g.moveTo(0,H);for(let x=0;x<=W;x+=8)g.lineTo(x,gy(x,k)-6);g.lineTo(W,H);g.fill();
 for(let x=-60+R()*60;x<W+60;){if(k==2&&Math.abs(x-1180)<100){x=1290;continue}
  if(R()<.24){crown(x,gy(x,k)+3,s*1.15);x+=58*s}else{house(x,gy(x,k),s);x+=(128+62*R())*s}
  if(R()<.35)crown(x-22*s,gy(x,k)+5,s*.8)}
 if(k==2){// clock tower
  const x=1180,y=gy(x,2),w=66;g.fillStyle='#5a64a8';g.fillRect(x-w/2,y-270,w,270);g.fillStyle='#3d478a';g.fillRect(x+4,y-270,w/2-4,270);g.fillStyle='#8d99d8';g.fillRect(x-w/2-7,y-276,w+14,9);g.fillRect(x-w/2-4,y-168,w+8,6);g.fillStyle='#2d3a78';g.beginPath();g.moveTo(x-w/2-9,y-276);g.lineTo(x,y-385);g.lineTo(x+w/2+9,y-276);g.fill();g.fillStyle='#6a78c4';g.beginPath();g.moveTo(x-w/2-9,y-276);g.lineTo(x,y-385);g.lineTo(x-6,y-276);g.fill();g.fillStyle='#a9b4ea';g.fillRect(x-1.5,y-412,3,30);
  g.fillStyle='#fff0bd';g.beginPath();g.arc(x,y-222,22,0,7);g.fill();g.strokeStyle='#5b4a78';g.lineWidth=3;g.stroke();g.beginPath();g.moveTo(x,y-237);g.lineTo(x,y-222);g.lineTo(x+10,y-216);g.stroke();lights.push([x,y-222,2.6]);
  for(const Y of[-140,-84]){g.fillStyle='#ffd98a';g.beginPath();g.roundRect(x-8,y+Y,16,30,[8,8,0,0]);g.fill();lights.push([x,y+Y+15,.9])}}
 g.globalCompositeOperation='lighter';for(const[x,y,s]of lights)glow(g,x,y,26*s,'#ff9d45',.17,2);g.globalCompositeOperation='source-over';lights=[];
}
ground(g,x=>gy(x,4)-16,'#1c2861');
for(let x=-40;x<W+40;x+=34+44*R())crown(x,gy(x,4)+16+8*R(),1+.35*R());
// viewing hill
const hf=x=>1445-115*Math.exp(-Math.pow((x-900)/620,2))-190*Math.pow(Math.abs(x-1280)/1280,2.4)+6*Math.sin(x*.008);
ground(g,hf,vgrad(g,1300,H,[[0,'#1d2a66'],[1,'#0f1742']]));
for(let y=1220;y<H+40;){const t=clamp((y-1310)/290),h=14+26*t;const B=[0,1,2].map(()=>new Path2D());for(let x=0;x<W;x+=h*.5*(.5+R())){const yy=y+R()*9;if(yy<hf(x)+2)continue;const n=fbm(x*.0025,yy*.008,3);blade(B[clamp(Math.floor((n-.3)/.4*3),0,2)],x,yy,h*(.7+.6*R()),(R()-.3)*h*.5,1.7+t)}['#16205a','#1d2b69','#27387c'].forEach((c,k)=>{g.fillStyle=lerp?css(mix(c,'#0d1440',t*.45)):c;g.fill(B[k])});y+=h*.36}
// two friends and a cat sitting on the hill
{const x=1080,y=hf(1080)+10;const sit=(X,s,hair,top,long)=>{g.save();g.translate(X,y);g.scale(s,s);g.fillStyle='#1a2458';g.beginPath();g.ellipse(0,-9,25,13,0,0,7);g.fill();g.fillStyle=top;g.beginPath();g.moveTo(-19,-4);g.quadraticCurveTo(-23,-50,-9,-56);g.lineTo(9,-56);g.quadraticCurveTo(23,-50,19,-4);g.fill();g.strokeStyle='#8f9ee0';g.lineWidth=2;g.beginPath();g.moveTo(10,-56);g.quadraticCurveTo(22,-50,19.5,-8);g.stroke();
  g.fillStyle=hair;g.beginPath();g.ellipse(0,-73,14.5,15.5,0,0,7);g.fill();if(long){g.beginPath();g.moveTo(-14,-75);g.quadraticCurveTo(-18,-44,-10,-32);g.quadraticCurveTo(2,-28,11,-33);g.quadraticCurveTo(18,-50,14,-75);g.fill()}else{g.fillRect(-5,-62,10,8)}g.strokeStyle='#a9b7f2';g.beginPath();g.arc(0,-73,14,-1.35,.25);g.stroke();g.restore()};
 sit(x-34,1.15,'#131a45','#3d4c96',true);sit(x+34,1.25,'#10163c','#54539c',false);
 g.save();g.translate(x+104,y+2);g.fillStyle='#10163c';g.beginPath();g.moveTo(-13,0);g.quadraticCurveTo(-13,-26,-4,-32);g.lineTo(6,-32);g.quadraticCurveTo(15,-22,14,0);g.fill();g.beginPath();g.arc(1,-39,10,0,7);g.fill();g.beginPath();g.moveTo(-8,-44);g.lineTo(-7,-56);g.lineTo(0,-48);g.lineTo(3,-48);g.lineTo(9,-56);g.lineTo(10,-43);g.fill();g.strokeStyle='#10163c';g.lineWidth=5;g.lineCap='round';g.beginPath();g.moveTo(12,-4);g.quadraticCurveTo(32,0,30,-16);g.stroke();g.strokeStyle='#8f9ee0';g.lineWidth=1.6;g.beginPath();g.arc(1,-39,9.4,-.6,.6);g.stroke();g.restore();
 const b=new Path2D();for(let i=0;i<120;i++){const X=x-90+R()*230;blade(b,X,hf(X)+20,14+11*R(),(R()-.3)*9,1.5)}g.fillStyle='#1d2b69';g.fill(b)}

