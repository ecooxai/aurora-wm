const R=RNG(12);
g.fillStyle=vgrad(g,0,1200,[[0,'#2478d8'],[.35,'#3f9cec'],[.7,'#7cc8f8'],[1,'#c4ecfb']]);g.fillRect(0,0,W,H);
wisps(g,{y0:60,y1:620,fx:.0016,fy:.011,seed:5,th:.6,soft:.2,col:'#a5daf9',a:.3,slope:.1});
const tones=[[0,'#8fc3ee'],[.1,'#aed8f6'],[.36,'#d3ecfc'],[.56,'#ffffff']];
drawCloud(g,R,cumulus(R,{x:2130,y:1130,w:1300,h:430,r:95,n:20}),{tones,warp:13,haze:[850,1150,'#c4ecfb'],n2:4});
drawCloud(g,R,cumulus(R,{x:330,y:1130,w:1250,h:280,r:80,n:20}),{tones,warp:12,haze:[880,1150,'#c4ecfb'],n2:4});
drawCloud(g,R,cumulus(R,{x:1230,y:1150,w:1500,h:830,r:140,n:20,profile:t=>Math.max(0,.98*Math.exp(-Math.pow((t+.08)/.33,2))+.42*Math.exp(-Math.pow((t-.5)/.3,2))+.36*Math.exp(-Math.pow((t+.62)/.26,2)))}),{tones,warp:18,haze:[800,1180,'#c4ecfb']});
// far ranges
const far=x=>1075-70*fbm(x*.0018+3,1,4)-50*fbm(x*.0009,8,2);
range(g,5,1110,150,.0021,vgrad(g,960,1130,[[0,'#7db4de'],[1,'#b4e0ee']]));
ground(g,x=>1130-75*fbm(x*.0022+9,4,4),vgrad(g,1030,1220,[[0,'#6fb3c0'],[1,'#a5dcc8']]));
woods(g,R,x=>1160-55*fbm(x*.002+4,2,3),13,22,vgrad(g,1080,1240,[[0,'#5aa98f'],[1,'#8fd49a']]),'#72bd9a');
woods(g,R,x=>1225-60*fbm(x*.0016+14,6,3)-70*sst(500,0,x)-50*sst(2050,2560,x),20,36,vgrad(g,1120,1320,[[0,'#3a9270'],[1,'#74c47a']]),'#58ad76');
// meadow hills
function meadow(fn,o){ground(g,fn,vgrad(g,o.y0,o.y1,o.base));
 for(let y=o.y0;y<H+60;){const t=clamp((y-o.y0)/(H-o.y0)),h=lerp(o.h0,o.h1,t),st=h*.33;const B=o.pal.map(()=>new Path2D());
  for(let x=-10;x<W+10;x+=h*.42*(.6+.8*R())){const yy=y+(R()-.5)*st*2;if(yy<fn(x)+h*.1)continue;
   const n=fbm(x*.0022+o.seed,yy*.007,3)*.75+fbm(x*.012,yy*.03+o.seed,2)*.25;const sh=o.shade?o.shade(x,yy):0;
   const k=clamp(Math.floor((n-.28-sh)/.46*o.pal.length),0,o.pal.length-1);blade(B[k],x,yy,h*(.7+.6*R()),(R()-.25)*h*.5,h*.055+.5)}
  B.forEach((b,k)=>{g.fillStyle=o.pal[k];g.fill(b)});y+=st}
}
const h2=x=>1290-90*Math.exp(-Math.pow((x-350)/700,2))+30*Math.sin(x*.002+1);
meadow(h2,{y0:1190,y1:1500,base:[[0,'#8fdc74'],[1,'#5cb95a']],h0:7,h1:26,seed:3,pal:['#6cc562','#7dd068','#8fda70','#a5e67c']});
const h1=x=>1500-320*Math.exp(-Math.pow((x-1500)/780,2))-60*Math.exp(-Math.pow((x-2500)/500,2))+8*Math.sin(x*.006);
const TX=1560,TY=h1(1560);
const shade=(x,y)=>{const a=(x-(TX+130))/270,b=(y-(TY+48))/42;return .6*(1-sst(.75,1.05,Math.hypot(a,b)+(noise(x*.03,y*.06)-.5)*.35))};
meadow(h1,{y0:1170,y1:1620,base:[[0,'#7ed25c'],[1,'#3a9a48']],h0:12,h1:48,seed:7,shade,pal:['#3f9f4a','#4fb04f','#62c056','#7ace5c','#98dd68']});
// tree
limb(g,[[TX-4,TY+22,58],[TX-2,TY-30,36],[TX+8,TY-120,30],[TX-4,TY-220,24],[TX+6,TY-330,14]],'#5b4038');
limb(g,[[TX+4,TY-110,22],[TX+60,TY-180,15],[TX+130,TY-240,8]],'#5b4038');limb(g,[[TX+4,TY-130,20],[TX-60,TY-200,14],[TX-140,TY-245,7]],'#5b4038');
limb(g,[[TX-20,TY+20,12],[TX-10,TY-30,9],[TX-2,TY-120,8],[TX-10,TY-200,5]],'#8d6a55');
const cl=[];for(let i=0;i<46;i++){const a=R()*6.283,q=Math.sqrt(R());const x=Math.cos(a)*q*225,y=Math.sin(a)*q*150;cl.push({x:TX+x+10,y:TY-345+y+Math.abs(x)*.14,r:50+36*R()-q*12,z:-y*.2+R()*60})}
foliage(g,R,cl,{pal:['#1d6b4a','#2a8350','#3f9d52','#66b955','#8ccd5a','#b4e06c'],s:6.6,dens:5,bias:-.07});
// girl under the tree, seen from behind, looking to the clouds
{const x=TX-190,y=h1(TX-190)+16;g.save();g.translate(x,y);g.scale(1.25,1.25);
 g.fillStyle='#f2c9ac';g.fillRect(-7,-24,5,22);g.fillRect(2,-24,5,22);g.fillStyle='#7a4a3a';g.fillRect(-8,-4,7,5);g.fillRect(1,-4,7,5);
 g.fillStyle='#ffffff';g.beginPath();g.moveTo(-8,-68);g.quadraticCurveTo(-9,-50,-17,-20);g.quadraticCurveTo(4,-13,23,-22);g.quadraticCurveTo(10,-48,8,-68);g.fill();
 g.fillStyle='#cfe2f4';g.beginPath();g.moveTo(3,-60);g.quadraticCurveTo(6,-40,8,-17);g.quadraticCurveTo(16,-18,23,-22);g.quadraticCurveTo(10,-48,8,-68);g.fill();
 g.strokeStyle='#f2c9ac';g.lineWidth=4.5;g.lineCap='round';g.beginPath();g.moveTo(-8,-64);g.quadraticCurveTo(-15,-52,-13,-40);g.moveTo(8,-64);g.quadraticCurveTo(18,-72,13,-86);g.stroke();
 g.fillStyle='#4a332f';g.beginPath();g.moveTo(-9,-84);g.quadraticCurveTo(-12,-62,-7,-50);g.quadraticCurveTo(4,-46,14,-52);g.quadraticCurveTo(9,-66,9,-84);g.fill();
 g.fillStyle='#f3d58c';g.beginPath();g.ellipse(0,-86,19,5.5,-.08,0,7);g.fill();g.beginPath();g.ellipse(0,-91,10,9,0,Math.PI,0);g.fill();g.fillRect(-10,-91.5,20,5);g.fillStyle='#e0685e';g.fillRect(-10,-90,20,3.6);g.restore()}
// front grass over feet, flowers
{const b=new Path2D();for(let i=0;i<70;i++){const x=TX-240+R()*330;blade(b,x,h1(x)+24,14+12*R(),(R()-.3)*10,1.3)}g.fillStyle='#62c056';g.fill(b)}
for(let i=0;i<330;i++){const x=R()*W,y0=h1(x)+30,y=y0+Math.pow(R(),.8)*(H-y0);if(fbm(x*.004+40,y*.01,2)<.52||(x>2230&&y>1445&&y<1502))continue;const s=lerp(2,6,(y-1180)/420);g.fillStyle=R()<.75?'#ffffff':'#ffe27a';g.beginPath();for(let k=0;k<5;k++){const a=k*1.257;g.moveTo(x,y);g.ellipse(x+Math.cos(a)*s*.7,y+Math.sin(a)*s*.45,s*.55,s*.42,a,0,7)}g.fill();g.fillStyle='#f6b73c';g.beginPath();g.ellipse(x,y,s*.35,s*.28,0,0,7);g.fill()}
// birds
g.strokeStyle='#ffffff';g.lineWidth=3;g.lineCap='round';[[1890,470,16],[1950,505,12],[1850,535,10]].forEach(([x,y,s])=>{g.beginPath();g.moveTo(x-s,y-s*.35);g.quadraticCurveTo(x-s*.4,y-s*.5,x,y);g.quadraticCurveTo(x+s*.4,y-s*.6,x+s,y-s*.45);g.stroke()});

