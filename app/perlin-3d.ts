const BASE_PERMUTATION = [
  151,160,137,91,90,15,131,13,201,95,96,53,194,233,7,225,
  140,36,103,30,69,142,8,99,37,240,21,10,23,190,6,148,
  247,120,234,75,0,26,197,62,94,252,219,203,117,35,11,32,
  57,177,33,88,237,149,56,87,174,20,125,136,171,168,68,175,
  74,165,71,134,139,48,27,166,77,146,158,231,83,111,229,122,
  60,211,133,230,220,105,92,41,55,46,245,40,244,102,143,54,
  65,25,63,161,1,216,80,73,209,76,132,187,208,89,18,169,
  200,196,135,130,116,188,159,86,164,100,109,198,173,186,3,64,
  52,217,226,250,124,123,5,202,38,147,118,126,255,82,85,212,
  207,206,59,227,47,16,58,17,182,189,28,42,223,183,170,213,
  119,248,152,2,44,154,163,70,221,153,101,155,167,43,172,9,
  129,22,39,253,19,98,108,110,79,113,224,232,178,185,112,104,
  218,246,97,228,251,34,242,193,238,210,144,12,191,179,162,241,
  81,51,145,235,249,14,239,107,49,192,214,31,181,199,106,157,
  184,84,204,176,115,121,50,45,127,4,150,254,138,236,205,93,
  222,114,67,29,24,72,243,141,128,195,78,66,215,61,156,180,
] as const;
const PERMUTATION = [...BASE_PERMUTATION,...BASE_PERMUTATION];

const fade=(value:number)=>value*value*value*(value*(value*6-15)+10);
const lerp=(start:number,end:number,amount:number)=>start+(end-start)*amount;
function gradient(hashValue:number,x:number,y:number,z:number) {
  const value=hashValue&15;
  const first=value<8?x:y;
  const second=value<4?y:(value===12||value===14?x:z);
  return ((value&1)?-first:first)+((value&2)?-second:second);
}

export function perlin3(x:number,y:number,z:number) {
  const floorX=Math.floor(x),floorY=Math.floor(y),floorZ=Math.floor(z);
  const unitX=floorX&255,unitY=floorY&255,unitZ=floorZ&255;
  x-=floorX;y-=floorY;z-=floorZ;
  const u=fade(x),v=fade(y),w=fade(z);
  const a=PERMUTATION[unitX]+unitY;
  const aa=PERMUTATION[a]+unitZ,ab=PERMUTATION[a+1]+unitZ;
  const b=PERMUTATION[unitX+1]+unitY;
  const ba=PERMUTATION[b]+unitZ,bb=PERMUTATION[b+1]+unitZ;
  return lerp(
    lerp(
      lerp(gradient(PERMUTATION[aa],x,y,z),gradient(PERMUTATION[ba],x-1,y,z),u),
      lerp(gradient(PERMUTATION[ab],x,y-1,z),gradient(PERMUTATION[bb],x-1,y-1,z),u),v,
    ),
    lerp(
      lerp(gradient(PERMUTATION[aa+1],x,y,z-1),gradient(PERMUTATION[ba+1],x-1,y,z-1),u),
      lerp(gradient(PERMUTATION[ab+1],x,y-1,z-1),gradient(PERMUTATION[bb+1],x-1,y-1,z-1),u),v,
    ),w,
  );
}

function fractalPerlin3(x:number,y:number,z:number) {
  let total=0,amplitude=.58,normalizer=0,frequency=1;
  for(let octave=0;octave<3;octave+=1) {
    total+=perlin3(x*frequency,y*frequency,z*frequency)*amplitude;
    normalizer+=amplitude;
    amplitude*=.5;
    frequency*=2.03;
  }
  return total/normalizer;
}

export function perlinBlend3D(x:number,y:number,z:number,time:number,speed:number) {
  const drift=time*Math.max(.01,speed/12);
  const noise=fractalPerlin3(
    x*.72+drift*.31,
    y*.72-drift*.19,
    z*.72+drift*.23,
  );
  const amount=Math.max(0,Math.min(1,noise*.72+.5));
  return amount*amount*(3-2*amount);
}

const smoothAmount=(value:number)=>{
  const amount=Math.max(0,Math.min(1,value));
  return amount*amount*(3-2*amount);
};

export function rainbowHue3D(x:number,y:number,z:number,time:number,speed:number) {
  const rate=Math.max(.01,speed/12);
  const phase=time*rate*Math.PI*2;
  const axis=[Math.cos(phase),.62+Math.sin(phase*2)*.28,Math.sin(phase)];
  const length=Math.hypot(axis[0],axis[1],axis[2]);
  const projection=x*axis[0]/length+y*axis[1]/length+z*axis[2]/length;
  const spiral=Math.atan2(z,x)/(Math.PI*2);
  const hue=projection*.16+spiral*.28-phase/(Math.PI*2);
  return {hue:(hue%1+1)%1,lightness:.5+Math.sin(projection*3.1-phase*2)*.04};
}

export function waveBlend3D(x:number,y:number,z:number,time:number,speed:number) {
  const rate=Math.max(.01,speed/12);
  const phase=x*1.65+y*.78+z*1.18-time*rate*6;
  return smoothAmount((Math.sin(phase)+1)/2);
}

export function radialBlend3D(x:number,y:number,z:number,time:number,speed:number) {
  const rate=Math.max(.01,speed/12);
  const drift=time*rate;
  const centerX=Math.sin(drift*1.4)*.38;
  const centerY=Math.cos(drift*1.1)*.24;
  const centerZ=Math.sin(drift*.9)*.32;
  const radius=Math.sqrt(
    (x-centerX)**2+((y-centerY)*1.05)**2+((z-centerZ)*.82)**2,
  );
  return smoothAmount((Math.sin(radius*3.55-time*rate*7)+1)/2);
}

export function helixBlend3D(x:number,y:number,z:number,time:number,speed:number) {
  const rate=Math.max(.01,speed/12);
  const angle=Math.atan2(z,x);
  const radius=Math.sqrt(x*x+z*z);
  const phase=angle*2+y*2.35+radius*.45-time*rate*7;
  return smoothAmount((Math.sin(phase)+1)/2);
}

export function vortexBlend3D(x:number,y:number,z:number,time:number,speed:number) {
  const rate=Math.max(.01,speed/12);
  const angle=Math.atan2(z,x);
  const radius=Math.sqrt(x*x+z*z);
  const timePhase=time*rate;
  const corkscrew=Math.sin(angle*3+radius*2.15+y*1.45-timePhase*8);
  const shockwave=Math.sin(radius*4.2-y*.72+timePhase*4);
  return smoothAmount((corkscrew+1)*.36+(shockwave+1)*.14);
}

export function plasmaOrbsSample3D(x:number,y:number,z:number,time:number,speed:number) {
  const rate=Math.max(.01,speed/12),phase=time*rate;
  let energy=0,tone=.5;
  for(let index=0;index<5;index+=1) {
    const angle=phase*(.72+index*.11)+index*1.256637;
    const center=[Math.sin(angle*1.13)*(1.5+index*.08),Math.cos(angle*.83+index*.71)*1.34,Math.sin(angle*1.37+index*.43)*.84];
    const distanceSquared=(x-center[0])**2+(y-center[1])**2+((z-center[2])*1.15)**2;
    const weight=Math.exp(-distanceSquared*1.72);
    if(weight>energy) {
      energy=weight;
      const base=index%2===0?0:1;
      tone=Math.max(0,Math.min(1,base+Math.sin(Math.sqrt(distanceSquared)*8-phase*3)*.12));
    }
  }
  return {energy:Math.min(1,energy),tone};
}

export function meteorShowerSample3D(x:number,y:number,z:number,time:number,speed:number) {
  const travelRate=.22+Math.max(0,Math.min(20,speed))*.055;
  const tail=[.779,.608,.158];
  let energy=0,tone=.5;
  for(let index=0;index<18;index+=1) {
    const progress=(time*travelRate+index/18+spatialRandom(index,0xc2b2ae35)*.18)%1;
    const head=[
      2.9-progress*6.15+(spatialRandom(index,0x27d4eb2f)-.5)*.7,
      2.45-progress*4.95+(spatialRandom(index,0x165667b1)-.5)*.52,
      -1.18+spatialRandom(index,0x85ebca6b)*2.36+progress*.42,
    ];
    const delta=[x-head[0],y-head[1],z-head[2]];
    const along=delta[0]*tail[0]+delta[1]*tail[1]+delta[2]*tail[2];
    if(along<-.1||along>1.65) continue;
    const distanceSquared=delta[0]**2+delta[1]**2+delta[2]**2;
    const perpendicularSquared=Math.max(0,distanceSquared-along**2);
    const weight=Math.exp(-perpendicularSquared*38)*Math.exp(-Math.max(0,along)*1.85);
    if(weight>energy) {
      energy=weight;
      tone=spatialRandom(index,0x9e3779b9)<.52?0:1;
    }
  }
  return {energy:Math.min(1,energy),tone};
}

export function voxelWaveSample3D(x:number,y:number,z:number,time:number,speed:number) {
  const rate=Math.max(.01,speed/12);
  const cellX=Math.floor((x+2.8)/.46),cellY=Math.floor((y+2.2)/.46),cellZ=Math.floor((z+1.4)/.46);
  const wave=(Math.sin(cellX*.67+cellY*.91+cellZ*1.13-time*rate*5)+1)*.5;
  return {energy:.32+.68*Math.max(0,Math.min(1,1-Math.abs(wave-.5)*2)),tone:wave>.52?1:0};
}

export function auroraCurtainSample3D(x:number,y:number,z:number,time:number,speed:number) {
  const rate=Math.max(.01,speed/12),drift=time*rate;
  const noise=(Math.sin(x*.77+drift*.17)*Math.cos(z*1.13-drift*.13)+Math.sin(y*.61+x*.33+drift*.29)*.5)/1.5;
  const ribbon=Math.max(0,Math.sin(x*1.35+z*2.1+noise*2.2-drift*2.5));
  const vertical=Math.max(0,Math.min(1,.62+Math.cos(y*.65+noise)*.38));
  return {
    energy:Math.min(1,.06+ribbon**3*.94*vertical),
    tone:Math.max(0,Math.min(1,Math.sin(z*2.4+y*.45+drift*1.7+noise)*.5+.5)),
  };
}

export function blackHoleSample3D(x:number,y:number,z:number,time:number,speed:number) {
  const rate=Math.max(.01,speed/12),phase=time*rate;
  const center=[Math.sin(phase*.47)*.28,Math.cos(phase*.31)*.14,Math.sin(phase*.39)*.18];
  const dx=x-center[0],dy=y-center[1],dz=z-center[2];
  const radius=Math.hypot(dx,dz),angle=Math.atan2(dz,dx);
  const spiral=Math.sin(angle*4-radius*5.2-phase*6)*.5+.5;
  const disk=Math.exp(-Math.abs(dy)*3.4)*Math.exp(-Math.abs(radius-1.02)*1.65);
  const horizon=Math.max(0,Math.min(1,(radius-.28)/.34));
  const outerGlow=Math.exp(-(((radius-1.72)/.46)**2))*.13;
  return {
    energy:Math.min(1,disk*(.2+spiral*.8)*horizon+outerGlow),
    tone:Math.max(0,Math.min(1,spiral*.84+Math.min(.16,radius*.1))),
  };
}

export function lightningSample3D(x:number,y:number,z:number,time:number,speed:number,lightningRate=48) {
  const interval=60/Math.max(6,Math.min(120,lightningRate));
  const clock=time/interval;
  const localTime=(clock-Math.floor(clock))*interval;
  const pulseTime=localTime*(.65+Math.max(0,Math.min(20,speed))*.035);
  const strikeId=Math.max(0,Math.floor(clock))>>>0;
  const center=[
    -2.45+spatialRandom(strikeId,0xb5297a4d)*4.9,
    -1.7+spatialRandom(strikeId,0x68e31da4)*3.4,
    -1.1+spatialRandom(strikeId,0x1b56c4e9)*2.2,
  ];
  const azimuth=spatialRandom(strikeId,0x9e3779b9)*Math.PI*2;
  const elevation=(spatialRandom(strikeId,0x243f6a88)*2-1)*.9;
  const direction=[Math.cos(azimuth)*Math.cos(elevation),Math.sin(elevation),Math.sin(azimuth)*Math.cos(elevation)];
  const delta=[x-center[0],y-center[1],z-center[2]];
  const along=delta[0]*direction[0]+delta[1]*direction[1]+delta[2]*direction[2];
  const distanceSquared=delta[0]**2+delta[1]**2+delta[2]**2;
  const perpendicularSquared=Math.max(0,distanceSquared-along**2);
  const length=1.05+spatialRandom(strikeId,0xb7e15163)*.55;
  const radius=.5+spatialRandom(strikeId,0xa4093822)*.3;
  const distance=Math.sqrt((along/length)**2+perpendicularSquared/(radius*radius));
  const cloud=Math.exp(-(distance**2)*1.25);
  const seed=spatialRandom(strikeId,0xdeadbeef);
  const texture=(Math.sin(delta[0]*5.7+delta[1]*3.1+seed*9)*Math.cos(delta[2]*6.3-delta[1]*4.4+seed*5)+1)*.5;
  const patch=cloud*(.48+texture*.52);
  const flash=Math.min(1,
    Math.exp(-(((pulseTime-.045)/.026)**2))
    +Math.exp(-(((pulseTime-.145)/.04)**2))*.78
    +Math.exp(-(((pulseTime-.285)/.055)**2))*.3,
  );
  return {
    core:Math.min(1,Math.max(0,patch*1.55-.16)*flash),
    glow:Math.min(1,cloud*(.35+texture*.25)*flash),
    flash,
  };
}

export const CUBE_RAIN_MAX_COUNT=800;
const CUBE_RAIN_LOOP=4;

export function cubeRainInstanceCount(rate:number) {
  return Math.round(Math.max(10,Math.min(200,rate))*CUBE_RAIN_LOOP);
}

function spatialRandom(index:number,salt:number) {
  let value=(index^salt)>>>0;
  value=(value^(value>>>16))>>>0;
  value=Math.imul(value,0x7feb352d)>>>0;
  value=(value^(value>>>15))>>>0;
  value=Math.imul(value,0x846ca68b)>>>0;
  value=(value^(value>>>16))>>>0;
  return value/0xffffffff;
}

export function cubeRainState(index:number,time:number,speed:number,rate=100) {
  const localTime=((time%CUBE_RAIN_LOOP)+CUBE_RAIN_LOOP)%CUBE_RAIN_LOOP;
  const spawnRate=Math.max(10,Math.min(200,rate));
  const spawnTime=index/spawnRate;
  const age=(localTime-spawnTime+CUBE_RAIN_LOOP)%CUBE_RAIN_LOOP;
  const fallScale=.7+Math.max(0,Math.min(20,speed))*.09;
  const x=-2.6+spatialRandom(index,0xa341316c)*5.2;
  const z=-1.2+spatialRandom(index,0xc8013ea4)*2.4;
  const startY=2.55+spatialRandom(index,0xad90777d)*.42;
  const fallSpeed=(1.3+spatialRandom(index,0x7e95761e)*.6)*fallScale;
  const y=startY-age*fallSpeed-age*age*.16;
  const sx=.055+spatialRandom(index,0x9e3779b9)*.15;
  const sy=.055+spatialRandom(index,0x243f6a88)*.2;
  const sz=.055+spatialRandom(index,0xb7e15163)*.15;
  const fadeIn=Math.min(1,age/.1);
  const fadeOut=Math.min(1,(3.15-age)/.35);
  return {
    active:age<=3.15&&y>=-2.48,
    age,x,y,z,sx,sy,sz,
    rx:spatialRandom(index,0x13198a2e)*Math.PI*2+age*(.5+spatialRandom(index,0x03707344)*1.4)*fallScale,
    ry:spatialRandom(index,0xa4093822)*Math.PI*2+age*(.4+spatialRandom(index,0x299f31d0)*1.2)*fallScale,
    rz:spatialRandom(index,0x082efa98)*Math.PI*2+age*(.3+spatialRandom(index,0xec4e6c89)*1.1)*fallScale,
    tone:spatialRandom(index,0xdeadbeef)<.5?0:1,
    alpha:Math.max(0,fadeIn*fadeOut),
  };
}

export function cubeRainSample3D(x:number,y:number,z:number,time:number,speed:number,rate=100) {
  let energy=0,dominantTone=.5;
  const count=cubeRainInstanceCount(rate);
  for(let index=0;index<count;index+=1) {
    const cube=cubeRainState(index,time,speed,rate);
    if(!cube.active) continue;
    const dx=Math.max(0,Math.abs(x-cube.x)-cube.sx*1.7);
    const dy=Math.max(0,Math.abs(y-cube.y)-cube.sy*1.7);
    const dz=Math.max(0,Math.abs(z-cube.z)-cube.sz*1.7);
    const distance=Math.hypot(dx,dy,dz);
    const weight=(Math.exp(-distance*11)*.95+Math.exp(-distance*3.5)*.05)*cube.alpha;
    if(weight>energy) {
      energy=weight;
      dominantTone=cube.tone;
    }
  }
  return {energy:Math.min(1,energy),tone:dominantTone};
}
