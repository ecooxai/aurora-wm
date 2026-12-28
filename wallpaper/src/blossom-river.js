const R=RNG(31),WL=1050;
const main=g;
{const g=layer();window.S=g;
g.fillStyle=vgrad(g,0,WL,[[0,'#7f9be0'],[.3,'#a9b4ec'],[.58,'#dcc6ee'],[.8,'#fbd8e2'],[1,'#fff0de']]);g.fillRect(0,0,W,H);
wisps(g,{y0:60,y1:640,fx:.0013,fy:.01,seed:8,th:.56,soft:.16,col:'#f3dcf4',col2:'#fff2f4',a:.55,slope:-.08});
glow(g,1330,WL-210,900,'#fff6df',.7,2.2);
const T=[[0,'#c3b8ea'],[.12,'#dccbf0'],[.36,'#f6dcea'],[.56,'#fff6f2']];
drawCloud(g,R,cumulus(R,{x:560,y:WL-120,w:1250,h:300,r:85,n:18}),{tones:T,light:[.5,-.7,.48],haze:[WL-380,WL-130,'#fbe2e6']});
drawCloud(g,R,cumulus(R,{x:2200,y:WL-120,w:1000,h:370,r:95,n:16}),{tones:T,haze:[WL-420,WL-130,'#fbe2e6']});
// misty mountains
const mt=(pk,base,top,bot,sd,mist)=>{const f=x=>{let y=base;for(const[a,h,w]of pk){const d=Math.abs(x-a)/w;y=Math.min(y,base-h*Math.pow(Math.max(0,1-d),1.25)-h*.05)}return y-26*(fbm(x*.008,sd,4)-.5)*2-7*(fbm(x*.05,sd,2)-.5)};ground(g,f,vgrad(g,base-pk[0][1],base,[[0,top],[1,bot]]));return f};
{const f=mt([[1330,430,760],[2150,190,520],[520,200,600]],WL-40,'#93a2dc','#e3cdea',3);
 // snow cap
 const c=layer(),pk=f(1330),im=c.createImageData(720,330);for(let j=0;j<330;j++)for(let i=0;i<720;i++){const x=970+i,y=pk-10+j,u=(x-1330)/(j+90);
  const a=sst(-3,3,105+190*(fbm(u*7+40,j*.007,4)-.5)*2.1+Math.abs(x-1330)*.12-j)*(Math.abs(x-1330)<255?1:0),k=(j*720+i)*4;im.data[k]=255;im.data[k+1]=248;im.data[k+2]=246;im.data[k+3]=255*a}c.putImageData(im,970,Math.round(pk-10));
 c.globalCompositeOperation='source-atop';c.fillStyle='#dcd6f4';c.beginPath();c.moveTo(1338,500);for(let y=500;y<900;y+=8)c.lineTo(1338+(y-590)*.12+16*Math.sin(y*.06)+9*Math.sin(y*.17),y);c.lineTo(1700,900);c.lineTo(1700,500);c.fill();
 c.globalCompositeOperation='destination-in';c.beginPath();c.moveTo(0,H);for(let x=0;x<=W;x+=3)c.lineTo(x,f(x));c.lineTo(W,H);c.fill();g.drawImage(c.canvas,0,0)}
mt([[300,260,700],[2420,250,640],[1700,110,420]],WL-10,'#a5a3dc','#f0d3e6',7);
mt([[-50,240,560],[2700,230,620],[880,105,420]],WL+5,'#9c9ad0','#f1cfe0',12);
g.fillStyle=vgrad(g,WL-130,WL,[[0,'rgba(255,240,236,0)'],[1,'rgba(255,240,236,.75)']]);g.fillRect(0,WL-130,W,130);
// far wood & far blossom row
woods(g,R,x=>WL-20-46*fbm(x*.004+2,3,3)*sst(180,620,Math.abs(x-1290))-6,8,17,'#b3aed6','#c6bce0');
woods(g,R,x=>WL-4-54*fbm(x*.005+22,3,3)*sst(260,700,Math.abs(x-1290))+14*(1-sst(200,420,Math.abs(x-1290))),10,22,'#efb3cd','#fad0df');
// banks
const bank=x=>WL-26*sst(300,560,Math.abs(x-1300))-14*sst(600,1300,Math.abs(x-1300));
g.fillStyle='#93c39c';g.beginPath();g.moveTo(0,WL+1);for(let x=0;x<=1000;x+=5)g.lineTo(x,bank(x));g.lineTo(1040,WL+1);g.fill();g.beginPath();g.moveTo(W,WL+1);for(let x=W;x>=1600;x-=5)g.lineTo(x,bank(x));g.lineTo(1560,WL+1);g.fill();
g.fillStyle='#b9dcae';for(const[a,b]of[[0,985],[1615,W]])for(let x=a;x<b;x+=5)g.fillRect(x,bank(x),5,6);
for(let i=0;i<2600;i++){const x=R()*W;if(x>990&&x<1610)continue;const b=bank(x),y=b+4+R()*(WL-b-8);g.fillStyle=['#7fb491','#a9d3a5','#86bb95'][i%3];g.beginPath();blade(g,x,y,7+6*R(),(R()-.5)*5,1.2);g.fill()}
g.fillStyle='#7aa88f';g.fillRect(0,WL-7,1020,8);g.fillRect(1580,WL-7,W,8);
// arched footbridge
{const a=985,b=1615,ar=x=>{const u=(x-a)/(b-a)*2-1;return WL-22-92*(1-u*u)};
 const path=(o1,o2,col)=>{g.fillStyle=col;g.beginPath();for(let x=a-26;x<=b+26;x+=5)g.lineTo(x,ar(clamp(x,a,b))+o1);for(let x=b+26;x>=a-26;x-=5)g.lineTo(x,ar(clamp(x,a,b))+o2);g.fill()};
 for(const x of[1130,1290,1450]){g.fillStyle='#8d4a62';g.fillRect(x+10,ar(x)+6,10,WL-ar(x)-6);g.fillStyle='#a8586c';g.fillRect(x-4,ar(x)+6,13,WL-ar(x)-6)}
 path(0,17,'#a34f66');path(-5,3,'#f0a19c');
 for(let x=a-20;x<=b+22;x+=48){const y=ar(clamp(x,a,b));g.fillStyle='#d9686f';g.fillRect(x-4,y-50,8,48);g.fillStyle='#8b4560';g.fillRect(x-5.5,y-56,11,7)}
 path(-48,-41,'#e0706f');path(-27,-22,'#d9686f');path(-49,-46.5,'#ffc0ae')}
// blossom trees on both banks
const PK=['#cf86ad','#e29bbd','#f0b3cd','#f9cbdc','#fde1e8','#fff4f3'];
const tree=(x,y,s,fl=1)=>{const B='#7d5a72';limb(g,[[x-3*s,y+3,30*s],[x,y-50*s,19*s],[x+14*s*fl,y-120*s,14*s],[x+4*s*fl,y-210*s,7*s]],B);limb(g,[[x+6*s*fl,y-84*s,13*s],[x+70*s*fl,y-140*s,8*s],[x+130*s*fl,y-175*s,4*s]],B);limb(g,[[x+4*s*fl,y-70*s,13*s],[x-60*s*fl,y-130*s,8*s],[x-120*s*fl,y-160*s,4*s]],B);
 const cl=[];for(let i=0;i<26;i++){const a=R()*6.283,q=Math.sqrt(R());const X=Math.cos(a)*q*165,Y=Math.sin(a)*q*92;cl.push({x:x+(X+8*fl)*s,y:y+(-215+Y+Math.abs(X)*.28)*s,r:(38+30*R()-q*8)*s,z:R()*50-Y*.3})}
 foliage(g,R,cl,{pal:PK,s:Math.max(5.2,6.6*s),dens:4.5,bias:.06,glob:.3,light:[x<1300?.5:-.5,-.8]})};
[[880,.62,1],[745,.78,-1],[565,.98,1],[335,1.2,-1],[70,1.45,1],[1705,.62,-1],[1850,.8,1],[2050,1,-1],[2290,1.22,1],[2540,1.5,-1]].forEach(([x,s,f])=>tree(x,bank(x)+5,s,f));
}
main.drawImage(S.canvas,0,0,W,WL,0,0,W,WL);
// water: mirrored scene, rippled row by row, softened with depth
{const c=layer();for(let y=WL;y<H;y++){const t=(y-WL)/(H-WL),k=(y-WL);const sy=WL-1-k*1.05-3*t*Math.sin(k*.35/(0.4+t*1.6));const dx=(1+4*t)*(Math.sin(k*.55/(.5+t*2))*.6+(noise(k*.21/(.4+t),3)-.5)*1.6);c.drawImage(S.canvas,0,clamp(sy,0,WL-1),W,1,dx-10,y,W+20,1)}
 g.filter='blur(2.2px)';g.drawImage(c.canvas,0,0);g.filter='none';
 g.fillStyle=vgrad(g,WL,H,[[0,'rgba(196,190,236,.18)'],[.5,'rgba(150,164,226,.42)'],[1,'rgba(112,138,214,.72)']]);g.fillRect(0,WL,W,H-WL);
 for(let y=WL+8;y<H;){const t=(y-WL)/(H-WL);const A=new Path2D(),B=new Path2D();for(let i=0;i<16;i++){const x=R()*W;if(fbm(x*.0016,y*.012,3)<.52||(x>2080&&y>1440&&y<1502))continue;const l=(20+130*R())*(.3+t);const p=R()<.55?A:B;p.moveTo(x+l,y);p.ellipse(x,y+R()*6,l,.8+2.2*t,0,0,7)}
  g.fillStyle='rgba(255,246,248,.5)';g.fill(A);g.fillStyle='rgba(128,140,210,.28)';g.fill(B);y+=5+20*t}
 g.fillStyle='rgba(255,250,246,.55)';g.fillRect(0,WL,W,2)}
// rowing boat
{g.save();g.translate(1300,1265);g.scale(1.25,1.25);g.fillStyle='rgba(150,92,130,.5)';g.beginPath();g.moveTo(-84,27);g.lineTo(80,27);g.quadraticCurveTo(108,44,124,66);g.quadraticCurveTo(0,50,-120,63);g.quadraticCurveTo(-104,42,-84,27);g.fill();g.restore()}
{g.save();g.translate(1300,1265);g.scale(1.25,1.25);g.fillStyle='rgba(84,84,150,.4)';g.beginPath();g.ellipse(0,27,96,6,0,0,7);g.fill();
 g.fillStyle='#6e4258';g.beginPath();g.moveTo(-128,-20);g.quadraticCurveTo(0,12,132,-24);g.quadraticCurveTo(0,-14,-128,-20);g.fill();
 g.fillStyle='#8f5865';g.beginPath();g.moveTo(-128,-20);g.quadraticCurveTo(0,-34,132,-24);g.quadraticCurveTo(20,16,-128,-20);g.fill();
 g.fillStyle='#e9b98f';for(const[x,w]of[[-56,24],[20,26]]){g.beginPath();g.moveTo(x-6,-25);g.lineTo(x+w-6,-26);g.lineTo(x+w+4,-6);g.lineTo(x+2,-6);g.fill()}
 g.fillStyle='#c97f72';g.beginPath();g.moveTo(-130,-21);g.quadraticCurveTo(0,6,134,-25);g.quadraticCurveTo(112,14,78,27);g.quadraticCurveTo(0,33,-82,26);g.quadraticCurveTo(-112,12,-130,-21);g.fill();
 g.fillStyle='#a8606a';g.beginPath();g.moveTo(-110,6);g.quadraticCurveTo(0,24,110,3);g.quadraticCurveTo(98,18,78,27);g.quadraticCurveTo(0,33,-82,26);g.quadraticCurveTo(-98,18,-110,6);g.fill();
 g.strokeStyle='#ffd9bd';g.lineWidth=4;g.beginPath();g.moveTo(-130,-21);g.quadraticCurveTo(0,6,134,-25);g.stroke();g.restore();
 g.strokeStyle='rgba(255,246,248,.75)';g.lineWidth=3;g.beginPath();g.moveTo(1150,1306);g.quadraticCurveTo(1300,1320,1460,1304);g.stroke()}
// petals on water and in the air
for(let i=0;i<420;i++){const y=WL+30+Math.pow(R(),.8)*(H-WL-30),x=R()*W,t=(y-WL)/550;if(fbm(x*.0025+7,y*.009,3)<.53||(x>2230&&y>1445&&y<1502))continue;if(Math.abs(x-1300)<185&&y>1225&&y<1310)continue;g.fillStyle=['#ffe6ee','#f9c4d8','#ffffff'][i%3];g.beginPath();g.ellipse(x,y,2+5.5*t,1.2+2.4*t,(R()-.5)*.6,0,7);g.fill()}
for(let i=0;i<46;i++){const x=R()*W,y=430+R()*900,s=6+6*R();g.fillStyle=i%2?'#ffd6e4':'#fff0f4';g.beginPath();leaf(g,x,y,s,R()*6);g.fill()}

