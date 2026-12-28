const R=RNG(5),HZ=960,SX=1130;
g.fillStyle=vgrad(g,0,HZ,[[0,'#4a4fa6'],[.28,'#7d63b8'],[.52,'#c878b0'],[.74,'#f79490'],[.9,'#ffc184'],[1,'#ffe0a0']]);g.fillRect(0,0,W,HZ);
glow(g,SX,HZ-110,900,'#ffd27a',.75,2.4);
wisps(g,{y0:40,y1:560,fx:.0012,fy:.012,seed:21,th:.55,soft:.14,col:'#f08fc0',col2:'#ffb3c0',a:.72,slope:-.07});
const T=[[0,'#8f62ae'],[.0,'#b56fae'],[.22,'#e4869f'],[.42,'#ffb08e'],[.62,'#ffdcae']];
const sun=(x)=>[(SX-x)/1500,-.35,.45];
drawCloud(g,R,cumulus(R,{x:2060,y:HZ+20,w:1250,h:560,r:120,n:18,profile:t=>.95*Math.exp(-Math.pow((t-.1)/.36,2))+.35*Math.exp(-Math.pow((t+.6)/.25,2))}),{tones:T,light:[-.78,-.3,.42],haze:[HZ-330,HZ-20,'#ffca8e'],fade:[HZ-190,HZ-25],clip:HZ+4});
drawCloud(g,R,cumulus(R,{x:250,y:HZ+20,w:1050,h:330,r:90,n:16}),{tones:T,light:[.78,-.3,.42],haze:[HZ-260,HZ-20,'#ffca8e'],fade:[HZ-170,HZ-25],clip:HZ+4});
wisps(g,{y0:HZ-260,y1:HZ-10,fx:.0018,fy:.03,seed:63,th:.56,soft:.05,col:'#e98a9c',col2:'#d9789f',a:.75});
glow(g,SX,HZ-110,330,'#fff0b8',.9,2.2);g.fillStyle='#fffbe2';g.beginPath();g.arc(SX,HZ-110,62,0,7);g.fill();
// sea
g.fillStyle=vgrad(g,HZ,1330,[[0,'#ffc790'],[.12,'#f79d92'],[.45,'#b873ad'],[1,'#6a56a4']]);g.fillRect(0,HZ,W,H-HZ);
// headland
{const f=x=>HZ+3-150*sst(1900,2560,x)*(.75+.5*fbm(x*.006,3,3))-28*sst(1700,1950,x)*(.5+fbm(x*.01,9,3));g.fillStyle='#a4649f';g.beginPath();g.moveTo(1700,HZ+3);for(let x=1700;x<=W;x+=4)g.lineTo(x,f(x));g.lineTo(W,HZ+3);g.fill();
 const f2=x=>HZ+4-90*sst(500,0,x)*(.7+.6*fbm(x*.008,30,3));g.fillStyle='#b9709f';g.beginPath();g.moveTo(0,HZ+4);for(let x=0;x<=560;x+=4)g.lineTo(x,f2(x));g.lineTo(560,HZ+4);g.fill()}
for(let y=HZ+5;y<1330;){const t=(y-HZ)/370,h=1+t*4.5;const A=new Path2D(),B=new Path2D(),C=new Path2D();
 for(let i=0;i<70;i++){const x=R()*W,l=(10+90*R())*(.3+t);const d=Math.abs(x-SX)/(70+t*230);const p=Math.exp(-d*d);
  (R()<.5?A:B).ellipse(x,y,l,h*.5,0,0,7);(R()<.5?A:B).closePath()}
 for(let i=0;i<26;i++){let u=(R()+R()+R()-1.5)*.9;const x=SX+u*(110+t*260),l=(8+50*R())*(.35+t*.9);C.moveTo(x+l,y);C.ellipse(x,y+R()*4,l,h*.55,0,0,7)}
 g.globalAlpha=.32;g.fillStyle='#ffb79a';g.fill(A);g.globalAlpha=.25;g.fillStyle='#7f5aa8';g.fill(B);g.globalAlpha=.85-.35*t;g.fillStyle=t<.35?'#fff0bd':'#ffd9a4';g.fill(C);g.globalAlpha=1;y+=3+t*15}
glow(g,SX,HZ,520,'#ffdf9a',.35,2.4);
// little sailing boat
{g.save();g.translate(720,HZ+36);g.fillStyle='#5b3f7d';g.beginPath();g.moveTo(-26,0);g.lineTo(28,0);g.quadraticCurveTo(20,11,12,11);g.lineTo(-16,11);g.fill();g.fillStyle='#ffe3c0';g.beginPath();g.moveTo(2,-4);g.quadraticCurveTo(20,-24,3,-62);g.fill();g.fillStyle='#e79aa0';g.beginPath();g.moveTo(-2,-4);g.lineTo(-22,-4);g.quadraticCurveTo(-8,-26,-2,-54);g.fill();g.restore()}
const DK='#3b2f63',MD='#54437f',LT='#ffb48a',RIM='#ffd2a0';
const rect=(x,y,w,h,c)=>{g.fillStyle=c;g.fillRect(x,y,w,h)};
// embankment bushes behind platform
woods(g,R,x=>1296-34*fbm(x*.004,2,3)-60*sst(420,0,x)-70*sst(2100,2560,x),14,34,'#4c3f7c','#6b5192');
// platform
const PY=1296;
// fence behind
for(let x=40;x<W;x+=108){if(x>1440&&x<1960)continue;rect(x,PY-92,9,92,MD);rect(x,PY-92,3,92,x<SX?'#a77aa6':'#c98aa4')}
[[0,1440],[1960,2560]].forEach(([a,b])=>{rect(a,PY-84,b-a,7,MD);rect(a,PY-84,b-a,2.5,'#e8a0a0');rect(a,PY-48,b-a,6,MD);rect(a,PY-48,b-a,2,'#c98aa4')});
rect(0,PY,W,34,'#a9749f');rect(0,PY,W,7,'#ffc79c');rect(0,PY+13,W,7,'#f2c069');rect(0,PY+34,W,12,'#6a5090');
g.fillStyle=vgrad(g,PY+46,PY+130,[[0,'#4f3f7b'],[1,'#3f3368']]);g.fillRect(0,PY+46,W,90);
for(let x=60;x<W;x+=240)rect(x,PY+46,4,88,'#44376f');
// track bed
g.fillStyle=vgrad(g,PY+128,H,[[0,'#43366c'],[1,'#2c244f']]);g.fillRect(0,PY+128,W,H);
for(let i=0;i<1500;i++){const y=PY+134+R()*170;g.fillStyle=R()<.5?'#51427a':'#382d5e';g.beginPath();g.ellipse(R()*W,y,4+5*R(),2+2.4*R(),0,0,7);g.fill()}
for(let x=-20;x<W;x+=76){rect(x,PY+168,46,12,'#5d4777');rect(x,PY+168,46,3,'#8b6590')}
const rail=(y,h)=>{rect(0,y,W,h,'#5a4a86');rect(0,y,W,h*.35,'#ffc9a6');rect(0,y+h*.72,W,h*.28,'#2c244f')};rail(PY+156,14);rail(PY+206,20);
// foreground grass
for(let L=0;L<3;L++){const b=new Path2D();for(let i=0;i<620;i++){const x=R()*W;const e=.45+.9*fbm(x*.004+L*9,L,2)+.55*Math.pow(Math.abs(x/W-.5)*2,2);blade(b,x,H+8,(34+42*R())*e,(R()-.5)*34,2.6)}g.fillStyle=['#4b3c74','#3a2f60','#2a2249'][L];g.fill(b)}
// shelter
{const a=1450,b=1950,t=PY-262;rect(a+34,t+34,b-a-68,228,'#6b4f8c');
 // window looking through to the sea
 const wx=a+72,ww=b-a-144;g.fillStyle=vgrad(g,t+68,t+158,[[0,'#ffcf9a'],[1,'#f0968f']]);g.fillRect(wx,t+66,ww,94);g.fillStyle='#c57aa8';g.fillRect(wx,t+124,ww,36);
 for(let i=0;i<=3;i++)rect(wx+i*ww/3-4,t+62,8,102,DK);rect(wx-4,t+60,ww+8,7,DK);rect(wx-4,t+158,ww+8,8,DK);
 for(let y=t+176;y<PY;y+=22)rect(a+34,y,b-a-68,2,'#5c4480');
 rect(a+26,t+24,16,238,DK);rect(b-42,t+24,16,238,DK);rect(a+26,t+24,4,238,LT);
 g.fillStyle='#4a3a74';g.beginPath();g.moveTo(a-24,t+32);g.lineTo(a+18,t-18);g.lineTo(b-18,t-18);g.lineTo(b+24,t+32);g.fill();rect(a+18,t-20,b-a-36,5,RIM);rect(a-24,t+28,b-a+48,10,DK);
 g.strokeStyle='#5f4a8a';g.lineWidth=3;for(let i=1;i<14;i++){const u=i/14;g.beginPath();g.moveTo(lerp(a+18,b-18,u),t-14);g.lineTo(lerp(a-24,b+24,u),t+28);g.stroke()}
 // bench
 rect(a+90,PY-56,b-a-180,11,'#d88c86');rect(a+90,PY-45,b-a-180,4,DK);for(const x of[a+112,(a+b)/2-5,b-122])rect(x,PY-42,10,42,DK)}
// station name board (blank)
{const x=620;rect(x,PY-150,9,150,DK);rect(x+171,PY-150,9,150,DK);rect(x-12,PY-190,204,82,DK);rect(x-7,PY-185,194,72,'#fbe6cf');rect(x-7,PY-140,194,13,'#e58a86')}
// platform lamp
{const x=1330;glow(g,x-42,PY-334,120,'#fff0b8',.6,2);rect(x,PY-330,9,330,DK);rect(x,PY-330,3,330,LT);g.strokeStyle=DK;g.lineWidth=7;g.beginPath();g.moveTo(x+4,PY-322);g.quadraticCurveTo(x+4,PY-358,x-42,PY-354);g.stroke();g.fillStyle=DK;g.beginPath();g.moveTo(x-66,PY-338);g.quadraticCurveTo(x-42,PY-376,x-18,PY-338);g.fill();g.fillStyle='#fff3c4';g.beginPath();g.ellipse(x-42,PY-338,17,8,0,0,7);g.fill();}
// catenary poles and wires
for(const x of[330,2230]){rect(x,430,17,PY-430+140,DK);rect(x+(x<SX?13:0),430,4,PY-430+140,LT);rect(x-12,PY+118,41,24,DK);rect(x-12,PY+118,41,4,'#8b6590');rect(x-90,520,200,9,DK);rect(x-90,520,200,3,'#e8a0a0');g.strokeStyle=DK;g.lineWidth=5;g.beginPath();g.moveTo(x+8,455);g.lineTo(x-80,520);g.moveTo(x+8,455);g.lineTo(x+100,520);g.stroke();for(const k of[-80,100]){rect(x+k-4,528,9,20,'#ffe3c4')}}
const wire=(y,sag,w)=>{g.strokeStyle='rgba(59,47,99,.8)';g.lineWidth=w;g.beginPath();g.moveTo(-1570,y);for(const x of[-1570,330,2230])g.quadraticCurveTo(x+950,y+sag*2,x+1900,y);g.stroke()};wire(549,52,3);wire(440,34,2.5);
// waiting student from behind, looking out to sea
{g.save();g.translate(1010,PY+4);g.scale(1.5,1.5);
 g.fillStyle='#3a2c58';g.fillRect(-9,-34,7,33);g.fillRect(3,-34,7,33);g.fillStyle='#fbe3d0';g.fillRect(-9,-12,7,7);g.fillRect(3,-12,7,7);g.fillStyle='#2b2147';g.fillRect(-10,-5,9,5);g.fillRect(2,-5,9,5);
 g.fillStyle='#e9b7a4';g.fillRect(-9,-34,6.5,16);g.fillRect(3,-34,6.5,16);
 g.fillStyle='#46386f';g.beginPath();g.moveTo(-11,-62);g.lineTo(12,-62);g.lineTo(17,-30);g.lineTo(-16,-30);g.fill();g.strokeStyle='#33285a';g.lineWidth=1.3;for(let i=-2;i<3;i++){g.beginPath();g.moveTo(i*4,-60);g.lineTo(i*6,-31);g.stroke()}
 g.fillStyle='#f6dbd6';g.beginPath();g.moveTo(-13,-94);g.quadraticCurveTo(0,-100,14,-94);g.lineTo(13,-60);g.lineTo(-12,-60);g.fill();
 g.strokeStyle='#f0cfd0';g.lineWidth=6.5;g.lineCap='round';g.beginPath();g.moveTo(-12,-90);g.quadraticCurveTo(-18,-76,-16,-60);g.moveTo(13,-90);g.quadraticCurveTo(19,-76,16,-58);g.stroke();
 g.fillStyle='#4f4079';g.beginPath();g.moveTo(-12,-95);g.lineTo(13,-95);g.lineTo(11,-81);g.lineTo(-10,-81);g.fill();
 g.fillStyle='#8a4a5e';g.beginPath();g.roundRect(9,-56,22,17,3);g.fill();g.strokeStyle='#6d3a54';g.lineWidth=2;g.beginPath();g.arc(20,-56,6,Math.PI,0);g.stroke();
 g.fillStyle='#38294d';g.beginPath();g.ellipse(0,-109,12.5,13.5,0,0,7);g.fill();g.beginPath();g.moveTo(-12.5,-110);g.quadraticCurveTo(-15,-94,-10,-88);g.quadraticCurveTo(1,-84,11,-89);g.quadraticCurveTo(15,-96,12.5,-110);g.fill();
 g.strokeStyle='#ffc08f';g.lineWidth=2;g.beginPath();g.arc(0,-109,12.4,-1.5,.2);g.stroke();g.beginPath();g.moveTo(17.5,-80);g.lineTo(18.5,-62);g.stroke();g.restore()}
// gulls
g.strokeStyle='#fff0dc';g.lineWidth=3;g.lineCap='round';[[820,610,17],[900,650,12],[770,668,10]].forEach(([x,y,s])=>{g.beginPath();g.moveTo(x-s,y-s*.35);g.quadraticCurveTo(x-s*.4,y-s*.5,x,y);g.quadraticCurveTo(x+s*.4,y-s*.6,x+s,y-s*.45);g.stroke()});

