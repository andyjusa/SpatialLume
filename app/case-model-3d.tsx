"use client";

import { useEffect, useRef, useState } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import { RoundedBoxGeometry } from "three/examples/jsm/geometries/RoundedBoxGeometry.js";
import { CUBE_RAIN_MAX_COUNT, auroraCurtainSample3D, blackHoleSample3D, cubeRainInstanceCount, cubeRainSample3D, cubeRainState, helixBlend3D, lightningSample3D, meteorShowerSample3D, perlinBlend3D, plasmaOrbsSample3D, radialBlend3D, rainbowHue3D, vortexBlend3D, voxelWaveSample3D, waveBlend3D } from "./perlin-3d";

type Scale = { x:number; y:number };
type Transform = { x:number; y:number; scale:Scale; rotation:number; flipped:boolean; flipped_v:boolean; brightness:number; hidden:boolean };
type CaseComponent = { id:string; label:string; kind:string; width:number; height:number; led_count:number; led_coordinates:number[][]; channel:number; transform:Transform };
type CaseEffect = { name:string; color1:string; color2:string; background:string; speed:number; lightning_rate?:number; cube_rate?:number; brightness:number };
type ViewPreset = "front" | "photo" | "side";

type Props = {
  components: CaseComponent[];
  effect: CaseEffect;
  selectedId: string | null;
  live: boolean;
  onSelect: (id:string) => void;
};

type LedTarget = {
  material: THREE.MeshStandardMaterial;
  component: CaseComponent;
  phase: number;
  logicalIndex?: number;
  modelPosition: THREE.Vector3;
};

type Spinner = {
  group: THREE.Group;
  direction: number;
  speed: number;
};

type CameraApi = {
  setPreset: (preset:ViewPreset) => void;
};

type LiveState = {
  effect: CaseEffect;
  selectedId: string | null;
  live: boolean;
  onSelect: (id:string) => void;
  components: CaseComponent[];
};

const CASE_MM = { depth:476, width:230, height:450 } as const;
const JONSBO_MM = {
  "ZB-120": { length:120, face:120, thickness:28 },
  "ZB-240": { length:242, face:123, thickness:28 },
  "ZB-360": { length:362, face:123, thickness:28 },
} as const;
const JONSBO_SHARED_FAN_LED_COUNT = 8;
const NF2_LED_OFFSET = 1;

const CAMERA_PRESETS:Record<ViewPreset,{position:THREE.Vector3;target:THREE.Vector3}> = {
  front:{position:new THREE.Vector3(0,.15,9.2),target:new THREE.Vector3(0,-.05,0)},
  photo:{position:new THREE.Vector3(4,1.5,8.7),target:new THREE.Vector3(.05,-.08,0)},
  side:{position:new THREE.Vector3(8.2,.75,3.8),target:new THREE.Vector3(0,-.15,0)},
};

function roundedMesh(width:number,height:number,depth:number,material:THREE.Material,radius=.035) {
  const geometry=new RoundedBoxGeometry(width,height,depth,4,Math.min(radius,width*.18,height*.18,depth*.18));
  const mesh=new THREE.Mesh(geometry,material);
  mesh.castShadow=true;
  mesh.receiveShadow=true;
  return mesh;
}

function boxMesh(width:number,height:number,depth:number,material:THREE.Material) {
  const mesh=new THREE.Mesh(new THREE.BoxGeometry(width,height,depth),material);
  mesh.castShadow=true;
  mesh.receiveShadow=true;
  return mesh;
}

function makeCanvasTexture(width:number,height:number) {
  const canvas=document.createElement("canvas");
  canvas.width=width;
  canvas.height=height;
  const context=canvas.getContext("2d");
  if(!context) throw new Error("Canvas 2D context unavailable");
  const texture=new THREE.CanvasTexture(canvas);
  texture.colorSpace=THREE.SRGBColorSpace;
  texture.minFilter=THREE.LinearFilter;
  texture.magFilter=THREE.LinearFilter;
  return {canvas,context,texture};
}

function drawCaseDisplay(context:CanvasRenderingContext2D,width:number,height:number,effect:CaseEffect,live:boolean) {
  const gradient=context.createLinearGradient(0,0,width,height);
  gradient.addColorStop(0,"#03070a");
  gradient.addColorStop(.48,"#08131b");
  gradient.addColorStop(1,effect.background);
  context.fillStyle=gradient;
  context.fillRect(0,0,width,height);
  context.strokeStyle="#17262e";
  context.lineWidth=6;
  context.strokeRect(7,7,width-14,height-14);
  context.strokeStyle="#29404a";
  context.lineWidth=2;
  context.strokeRect(18,18,width-36,height-36);
  context.fillStyle="#e8f7fb";
  context.font="700 42px Arial";
  context.fillText("TL-M10 VISION",42,64);
  context.fillStyle=effect.color2;
  context.font="600 24px monospace";
  context.fillText(live?"RUST DIRECT  /  LIVE":"RUST DIRECT  /  PREVIEW",42,104);
  context.fillStyle="#91a7b3";
  context.font="500 21px monospace";
  context.fillText("CPU  31°C",42,154);
  context.fillText("PUMP  2025 RPM",245,154);
  context.fillStyle=effect.color1;
  for(let index=0;index<12;index+=1) context.fillRect(42+index*55,190,34,7);
}

function drawPumpDisplay(context:CanvasRenderingContext2D,size:number,effect:CaseEffect,live:boolean) {
  const gradient=context.createRadialGradient(size*.42,size*.33,8,size*.5,size*.5,size*.48);
  gradient.addColorStop(0,"#173042");
  gradient.addColorStop(.6,"#071018");
  gradient.addColorStop(1,"#020507");
  context.fillStyle=gradient;
  context.fillRect(0,0,size,size);
  context.strokeStyle=effect.color1;
  context.lineWidth=16;
  context.beginPath();
  context.arc(size/2,size/2,size*.43,0,Math.PI*2);
  context.stroke();
  context.fillStyle="#f1fbff";
  context.textAlign="center";
  context.font="700 116px Arial";
  context.fillText("31°",size/2,size*.55);
  context.fillStyle=effect.color2;
  context.font="600 30px monospace";
  context.fillText(live?"HYDROSHIFT  LIVE":"HYDROSHIFT",size/2,size*.68);
  context.textAlign="start";
}

function createTextPlane(text:string,width:number,height:number,color="#b8c6ce") {
  const display=makeCanvasTexture(1024,160);
  display.context.clearRect(0,0,1024,160);
  display.context.fillStyle=color;
  display.context.font="700 74px Arial";
  display.context.textAlign="center";
  display.context.textBaseline="middle";
  display.context.fillText(text,512,80);
  const material=new THREE.MeshBasicMaterial({map:display.texture,transparent:true,depthWrite:false,toneMapped:false});
  const plane=new THREE.Mesh(new THREE.PlaneGeometry(width,height),material);
  return plane;
}

function makeLedMaterial(component:CaseComponent,targets:LedTarget[],phase:number,logicalIndex?:number) {
  const material=new THREE.MeshStandardMaterial({
    color:"#7fefff",
    emissive:"#35e9ff",
    emissiveIntensity:2,
    roughness:.28,
    metalness:.05,
    transparent:true,
    opacity:.96,
  });
  targets.push({material,component,phase,logicalIndex,modelPosition:new THREE.Vector3()});
  return material;
}

function tagComponent(group:THREE.Group,component:CaseComponent) {
  group.userData.componentId=component.id;
  group.userData.componentLabel=component.label;
  return group;
}

function makeBladeGeometry(radius:number) {
  const shape=new THREE.Shape();
  shape.moveTo(radius*.13,-radius*.06);
  shape.bezierCurveTo(radius*.32,-radius*.17,radius*.78,-radius*.2,radius*.9,-radius*.02);
  shape.bezierCurveTo(radius*.84,radius*.2,radius*.45,radius*.36,radius*.17,radius*.2);
  shape.bezierCurveTo(radius*.09,radius*.12,radius*.08,0,radius*.13,-radius*.06);
  const geometry=new THREE.ExtrudeGeometry(shape,{depth:.045,bevelEnabled:true,bevelSize:.012,bevelThickness:.012,bevelSegments:2});
  geometry.translate(0,0,-.0225);
  return geometry;
}

function fanLedPoints(component:CaseComponent) {
  const coordinates=component.led_coordinates;
  const centerX=(component.width-1)/2;
  const centerY=(component.height-1)/2;
  const angle=component.transform.rotation/180*Math.PI;
  const cosine=Math.cos(angle);
  const sine=Math.sin(angle);
  const rotated=coordinates.map(([rawX,rawY])=>{
    const flippedX=component.transform.flipped?component.width-1-rawX:rawX;
    const flippedY=component.transform.flipped_v?component.height-1-rawY:rawY;
    const x=flippedX-centerX;
    const y=flippedY-centerY;
    return [x*cosine-y*sine,x*sine+y*cosine] as const;
  });
  const xs=rotated.map(([x])=>x);
  const ys=rotated.map(([,y])=>y);
  const minX=Math.min(...xs,0);
  const maxX=Math.max(...xs,1);
  const minY=Math.min(...ys,0);
  const maxY=Math.max(...ys,1);
  return rotated.map(([x,y])=>({x:(x-minX)/Math.max(.001,maxX-minX)-.5,y:.5-(y-minY)/Math.max(.001,maxY-minY)}));
}

function addRotor(
  parent:THREE.Group,
  x:number,
  y:number,
  radius:number,
  component:CaseComponent,
  ledTargets:LedTarget[],
  spinners:Spinner[],
  phase:number,
  borrowedIndices:number[],
) {
  const dark=new THREE.MeshStandardMaterial({color:"#070b10",roughness:.7,metalness:.35});
  const cavity=new THREE.Mesh(new THREE.CylinderGeometry(radius*1.03,radius*1.03,.07,64),dark);
  cavity.rotation.x=Math.PI/2;
  cavity.position.set(x,y,.168);
  cavity.receiveShadow=true;
  parent.add(cavity);

  const rotor=new THREE.Group();
  rotor.position.set(x,y,.225);
  const bladeGeometry=makeBladeGeometry(radius);
  for(let index=0;index<7;index+=1) {
    const bladeMaterial=makeLedMaterial(component,ledTargets,phase+.18+index*.035,borrowedIndices[index%borrowedIndices.length]);
    bladeMaterial.opacity=.72;
    bladeMaterial.roughness=.42;
    const blade=new THREE.Mesh(bladeGeometry,bladeMaterial);
    blade.rotation.z=index/7*Math.PI*2;
    blade.castShadow=true;
    rotor.add(blade);
  }
  for(let index=0;index<JONSBO_SHARED_FAN_LED_COUNT;index+=1) {
    const angle=index/JONSBO_SHARED_FAN_LED_COUNT*Math.PI*2;
    const emitterMaterial=makeLedMaterial(component,ledTargets,phase+.12+index*.025,borrowedIndices[index]);
    const emitter=new THREE.Mesh(new THREE.SphereGeometry(radius*.045,12,8),emitterMaterial);
    emitter.position.set(Math.cos(angle)*radius*.28,Math.sin(angle)*radius*.28,.026);
    rotor.add(emitter);
  }
  parent.add(rotor);
  spinners.push({group:rotor,direction:component.transform.flipped!==component.transform.flipped_v?-1:1,speed:1.7+phase*.12});

  const ringMaterial=makeLedMaterial(component,ledTargets,phase+.42,borrowedIndices[0]);
  const ring=new THREE.Mesh(new THREE.TorusGeometry(radius*.98,.025,10,72),ringMaterial);
  ring.position.set(x,y,.272);
  parent.add(ring);

  const hubMaterial=new THREE.MeshStandardMaterial({color:"#080b0f",roughness:.32,metalness:.72});
  const hub=new THREE.Mesh(new THREE.CylinderGeometry(radius*.2,radius*.22,.11,48),hubMaterial);
  hub.rotation.x=Math.PI/2;
  hub.position.set(x,y,.28);
  hub.castShadow=true;
  parent.add(hub);
  const hubRing=new THREE.Mesh(new THREE.TorusGeometry(radius*.215,.018,8,48),ringMaterial);
  hubRing.position.set(x,y,.342);
  parent.add(hubRing);
}

function addFanBank(
  scene:THREE.Scene,
  component:CaseComponent | undefined,
  config:{width:number;height:number;position:[number,number,number];axis:"x"|"y"|"z";rotors:Array<[number,number]>;phase:number;mirrorFace?:boolean;faceRotation?:number;faceFlipY?:boolean},
  ledTargets:LedTarget[],
  spinners:Spinner[],
) {
  if(!component||component.transform.hidden) return;
  const group=tagComponent(new THREE.Group(),component);
  const housingMaterial=new THREE.MeshStandardMaterial({color:"#080c11",roughness:.38,metalness:.68});
  const trimMaterial=new THREE.MeshStandardMaterial({color:"#263039",roughness:.32,metalness:.82});
  const housing=roundedMesh(config.width,config.height,.28,housingMaterial,.09);
  group.add(housing);
  const inset=roundedMesh(config.width-.08,config.height-.08,.06,trimMaterial,.07);
  inset.position.z=.145;
  group.add(inset);

  const ledPoints=fanLedPoints(component);
  config.rotors.forEach(([x,y],index)=>{
    const borrowedIndices=Array.from({length:JONSBO_SHARED_FAN_LED_COUNT},(_,sourceIndex)=>Math.min(component.led_count-1,sourceIndex));
    addRotor(group,x,y,Math.min(config.width/(config.rotors.length>1&&config.height<1.5?config.rotors.length:1),config.height/(config.rotors.length>1&&config.width<1.5?config.rotors.length:1))*.405,component,ledTargets,spinners,config.phase+index*.63,borrowedIndices);
  });

  const railMaterial=new THREE.MeshStandardMaterial({color:"#26333c",emissive:"#0d171d",emissiveIntensity:.45,roughness:.32,metalness:.18});
  const railDepth=config.axis==="y"?.13:.055;
  const railWidth=config.axis==="y"?.07:.035;
  const top=roundedMesh(config.width-.12,railWidth,railDepth,railMaterial,.016);
  top.position.set(0,config.height/2-.045,.185);
  const bottom=top.clone();
  bottom.position.y=-config.height/2+.045;
  const left=roundedMesh(railWidth,config.height-.12,railDepth,railMaterial,.016);
  left.position.set(-config.width/2+.045,0,.185);
  const right=left.clone();
  right.position.x=config.width/2-.045;
  group.add(top,bottom,left,right);

  const pointGeometry=new THREE.SphereGeometry(.033,12,8);
  ledPoints.forEach((point,logicalIndex)=>{
    const material=makeLedMaterial(component,ledTargets,config.phase+logicalIndex/Math.max(1,component.led_count),logicalIndex);
    const led=new THREE.Mesh(pointGeometry,material);
    led.position.set(point.x*(config.width-.13),point.y*(config.height-.13),.232);
    group.add(led);
  });

  const screwMaterial=new THREE.MeshStandardMaterial({color:"#05070a",roughness:.25,metalness:.9});
  for(const [x,y] of [[-1,-1],[-1,1],[1,-1],[1,1]] as const) {
    const screw=new THREE.Mesh(new THREE.CylinderGeometry(.038,.038,.035,20),screwMaterial);
    screw.rotation.x=Math.PI/2;
    screw.position.set(x*(config.width/2-.08),y*(config.height/2-.08),.205);
    group.add(screw);
  }
  const mount=new THREE.Group();
  group.rotation.z=config.faceRotation??0;
  group.scale.y=config.faceFlipY?-1:1;
  mount.add(group);
  if(config.axis==="y") mount.rotation.x=config.mirrorFace?Math.PI/2:-Math.PI/2;
  if(config.axis==="x") mount.rotation.y=Math.PI/2;
  mount.position.set(...config.position);
  scene.add(mount);
}

function addNf2RamCooler(
  scene:THREE.Scene,
  component:CaseComponent | undefined,
  targets:LedTarget[],
  spinners:Spinner[],
) {
  if(!component||component.transform.hidden) return;
  const group=tagComponent(new THREE.Group(),component);
  const shellMaterial=new THREE.MeshStandardMaterial({color:"#080c11",roughness:.42,metalness:.72});
  const grilleMaterial=new THREE.MeshStandardMaterial({color:"#18222a",roughness:.64,metalness:.38});
  const rotorMaterial=new THREE.MeshStandardMaterial({color:"#10161c",roughness:.58,metalness:.32});
  const hubMaterial=new THREE.MeshStandardMaterial({color:"#05080b",roughness:.3,metalness:.76});
  const shell=roundedMesh(.65,1.46,.281,shellMaterial,.055);
  group.add(shell);
  const face=roundedMesh(.58,1.34,.035,grilleMaterial,.045);
  face.position.z=.158;
  group.add(face);

  const bladeGeometry=makeBladeGeometry(.225);
  const emitterGeometry=new THREE.SphereGeometry(.035,14,10);
  [0,1].forEach(fanIndex=>{
    const y=fanIndex===0 ? .36 : -.36;
    const cavity=new THREE.Mesh(new THREE.CylinderGeometry(.255,.255,.052,56),hubMaterial);
    cavity.rotation.x=Math.PI/2;
    cavity.position.set(0,y,.19);
    group.add(cavity);

    const rotor=new THREE.Group();
    rotor.position.set(0,y,.225);
    for(let bladeIndex=0;bladeIndex<7;bladeIndex+=1) {
      const blade=new THREE.Mesh(bladeGeometry,rotorMaterial);
      blade.rotation.z=bladeIndex/7*Math.PI*2;
      rotor.add(blade);
    }
    group.add(rotor);
    const direction=component.transform.flipped!==component.transform.flipped_v?-1:1;
    spinners.push({group:rotor,direction,speed:3.1+fanIndex*.18});

    const hub=new THREE.Mesh(new THREE.CylinderGeometry(.07,.075,.065,32),hubMaterial);
    hub.rotation.x=Math.PI/2;
    hub.position.set(0,y,.265);
    group.add(hub);
    for(let ledIndex=0;ledIndex<component.led_count;ledIndex+=1) {
      const logicalIndex=(ledIndex+NF2_LED_OFFSET)%component.led_count;
      const angle=fanIndex===0
        ? -Math.PI/2+ledIndex/component.led_count*Math.PI*2
        : Math.PI/2-ledIndex/component.led_count*Math.PI*2;
      const material=makeLedMaterial(component,targets,4.8+logicalIndex*.12,logicalIndex);
      material.toneMapped=false;
      const emitter=new THREE.Mesh(emitterGeometry,material);
      emitter.position.set(Math.cos(angle)*.245,y+Math.sin(angle)*.245,.235);
      emitter.renderOrder=3;
      group.add(emitter);
      const arcLength=Math.PI*2/component.led_count*.86;
      const arc=new THREE.Mesh(new THREE.TorusGeometry(.246,.016,10,12,arcLength),material);
      arc.position.set(0,y,.225);
      arc.rotation.z=angle-arcLength/2;
      arc.renderOrder=2;
      group.add(arc);
    }
  });

  const divider=roundedMesh(.52,.035,.035,shellMaterial,.012);
  divider.position.z=.205;
  group.add(divider);
  const label=createTextPlane("JONSBO NF-2",.48,.065,"#81909a");
  label.position.set(0,-.67,.205);
  group.add(label);
  group.position.set(.57,.44,-.36);
  scene.add(group);
}

function addLedBar(
  scene:THREE.Scene,
  component:CaseComponent | undefined,
  position:[number,number,number],
  size:[number,number,number],
  normalAxis:0|1|2,
  physicalReverse:boolean,
  targets:LedTarget[],
  phase:number,
) {
  if(!component||component.transform.hidden) return;
  const group=tagComponent(new THREE.Group(),component);
  const housingMaterial=new THREE.MeshStandardMaterial({color:"#080b0f",roughness:.38,metalness:.78});
  const diffuserMaterial=new THREE.MeshStandardMaterial({color:"#1c3139",emissive:"#10242b",emissiveIntensity:.35,roughness:.35,metalness:.08});
  const axis=size.indexOf(Math.max(...size));
  const crossAxis=([0,1,2] as const).find(candidate=>candidate!==axis&&candidate!==normalAxis)??1;
  const housingSize:[number,number,number]=[...size];
  housingSize[axis]+=.07;
  housingSize[crossAxis]=Math.max(housingSize[crossAxis]+.055,.075);
  housingSize[normalAxis]=.035;
  const housing=roundedMesh(housingSize[0],housingSize[1],housingSize[2],housingMaterial,.02);
  housing.position.setComponent(normalAxis,-.032);
  const diffuserSize:[number,number,number]=[...size];
  diffuserSize[crossAxis]=Math.max(diffuserSize[crossAxis],.052);
  diffuserSize[normalAxis]=.018;
  const diffuser=roundedMesh(diffuserSize[0],diffuserSize[1],diffuserSize[2],diffuserMaterial,.012);
  diffuser.position.setComponent(normalAxis,-.005);
  group.add(housing,diffuser);
  const layoutReverse=axis===1?component.transform.flipped_v:component.transform.flipped;
  const reverse=layoutReverse!==physicalReverse;
  for(let logicalIndex=0;logicalIndex<component.led_count;logicalIndex+=1) {
    const raw=(logicalIndex+.5)/component.led_count;
    const progress=reverse?1-raw:raw;
    const segmentSize:[number,number,number]=[...size];
    segmentSize[axis]=size[axis]/component.led_count*.76;
    segmentSize[crossAxis]=Math.max(segmentSize[crossAxis],.058);
    segmentSize[normalAxis]=.026;
    const ledMaterial=makeLedMaterial(component,targets,phase+logicalIndex/component.led_count,logicalIndex);
    ledMaterial.toneMapped=false;
    const segment=roundedMesh(segmentSize[0],segmentSize[1],segmentSize[2],ledMaterial,.012);
    segment.position.set(0,0,0);
    segment.position.setComponent(axis,(progress-.5)*size[axis]);
    segment.position.setComponent(normalAxis,.018);
    segment.renderOrder=3;
    group.add(segment);
  }
  group.position.set(...position);
  scene.add(group);
}

function addLcdBorder(
  scene:THREE.Scene,
  component:CaseComponent | undefined,
  targets:LedTarget[],
) {
  if(!component||component.transform.hidden) return;
  const group=tagComponent(new THREE.Group(),component);
  const width=Math.max(1,component.width-1);
  const height=Math.max(1,component.height-1);
  const angle=component.transform.rotation/180*Math.PI;
  const cosine=Math.cos(angle);
  const sine=Math.sin(angle);
  component.led_coordinates.forEach(([rawX,rawY],logicalIndex)=>{
    const sourceX=component.transform.flipped?width-rawX:rawX;
    const sourceY=component.transform.flipped_v?height-rawY:rawY;
    const localX=(sourceX/width-.5)*2.5;
    const localY=(.5-sourceY/height)*.57;
    const horizontal=sourceY===0||sourceY===height;
    const material=makeLedMaterial(component,targets,5.6+logicalIndex/component.led_count,logicalIndex);
    material.toneMapped=false;
    const led=roundedMesh(horizontal?.132:.026,horizontal?.026:.07,.018,material,.009);
    led.position.set(localX*cosine-localY*sine,localX*sine+localY*cosine,0);
    led.renderOrder=6;
    group.add(led);
  });
  group.position.set(.73,-1.76,1.226);
  scene.add(group);
}

function addPerforatedPanel(scene:THREE.Scene) {
  const display=makeCanvasTexture(320,420);
  display.context.fillStyle="#090d12";
  display.context.fillRect(0,0,320,420);
  display.context.fillStyle="#2c3740";
  for(let y=12;y<410;y+=14) for(let x=12;x<310;x+=14) {
    display.context.beginPath();
    display.context.arc(x,y,3.2,0,Math.PI*2);
    display.context.fill();
  }
  const material=new THREE.MeshStandardMaterial({map:display.texture,color:"#76838b",roughness:.76,metalness:.25});
  const panel=new THREE.Mesh(new THREE.PlaneGeometry(.62,2.45),material);
  panel.position.set(-2.02,.18,-.78);
  scene.add(panel);
}

function addMotherboard(scene:THREE.Scene) {
  const boardMaterial=new THREE.MeshStandardMaterial({color:"#101820",roughness:.74,metalness:.22});
  const darkMetal=new THREE.MeshStandardMaterial({color:"#26313a",roughness:.35,metalness:.82});
  const lightMetal=new THREE.MeshStandardMaterial({color:"#53616a",roughness:.3,metalness:.9});
  const board=roundedMesh(2.25,2.4,.075,boardMaterial,.025);
  board.position.set(-.25,.15,-.7);
  scene.add(board);
  const add=(mesh:THREE.Mesh,x:number,y:number,z:number)=>{mesh.position.set(x,y,z);scene.add(mesh);};
  add(roundedMesh(.43,1.28,.13,darkMetal,.025),-1.05,.46,-.58);
  add(roundedMesh(1.05,.3,.14,darkMetal,.025),-.35,1.18,-.57);
  add(roundedMesh(.46,.8,.12,darkMetal,.025),-.73,.55,-.56);
  add(roundedMesh(.62,.62,.08,lightMetal,.018),-.18,.52,-.54);
  add(roundedMesh(1.05,.16,.11,darkMetal,.015),-.03,-.72,-.54);
  for(let index=0;index<4;index+=1) add(roundedMesh(.095,1.18,.11,index%2?lightMetal:darkMetal,.018),.48+index*.14,.45,-.53);
  for(let index=0;index<9;index+=1) add(boxMesh(.035,.035,.11,lightMetal),-.92+index*.2,-.98,-.52);
  const label=createTextPlane("TUF GAMING",.28,1.2,"#66747e");
  label.rotation.z=Math.PI/2;
  label.position.set(-1.18,.08,-.48);
  scene.add(label);
}

function addGpu(scene:THREE.Scene) {
  const shell=new THREE.MeshStandardMaterial({color:"#11171d",roughness:.34,metalness:.83});
  const fin=new THREE.MeshStandardMaterial({color:"#46535d",roughness:.24,metalness:.94});
  const body=roundedMesh(3.42,.52,.48,shell,.055);
  body.position.set(.05,-.67,.12);
  scene.add(body);
  for(let index=0;index<31;index+=1) {
    const blade=boxMesh(.025,.33,.5,fin);
    blade.position.set(-1.45+index*.094,-.65,.14);
    scene.add(blade);
  }
  const end=roundedMesh(.48,.72,.62,shell,.06);
  end.position.set(1.58,-.62,.12);
  scene.add(end);
  const label=createTextPlane("GEFORCE RTX",1.5,.19,"#a8b7bf");
  label.position.set(-.38,-.66,.39);
  scene.add(label);
  const powerCurve=new THREE.CatmullRomCurve3([
    new THREE.Vector3(.28,-.45,.34),new THREE.Vector3(.3,-.05,.55),new THREE.Vector3(.72,.2,.62),new THREE.Vector3(.92,.5,.25),
  ]);
  const cable=new THREE.Mesh(new THREE.TubeGeometry(powerCurve,48,.055,10,false),new THREE.MeshStandardMaterial({color:"#080b0f",roughness:.92,metalness:.04}));
  cable.castShadow=true;
  scene.add(cable);
}

function addRadiator(scene:THREE.Scene) {
  const frameMaterial=new THREE.MeshStandardMaterial({color:"#080b0e",roughness:.46,metalness:.78});
  const finMaterial=new THREE.MeshStandardMaterial({color:"#28323a",roughness:.38,metalness:.86});
  const radiator=roundedMesh(4,1.22,.24,frameMaterial,.055);
  radiator.rotation.x=-Math.PI/2;
  radiator.position.set(0,2.02,-.02);
  scene.add(radiator);
  for(let index=0;index<44;index+=1) {
    const fin=boxMesh(.045,.87,.025,finMaterial);
    fin.rotation.x=-Math.PI/2;
    fin.position.set(-1.84+index*.085,1.89,-.02);
    scene.add(fin);
  }
}

function addPumpAndTubes(
  scene:THREE.Scene,
  component:CaseComponent | undefined,
  targets:LedTarget[],
  effectRef:React.MutableRefObject<LiveState>,
) {
  if(!component||component.transform.hidden) return null;
  const group=tagComponent(new THREE.Group(),component);
  const shellMaterial=new THREE.MeshStandardMaterial({color:"#121920",roughness:.28,metalness:.86});
  const shell=new THREE.Mesh(new THREE.CylinderGeometry(.44,.44,.27,72),shellMaterial);
  shell.rotation.x=Math.PI/2;
  group.add(shell);
  const segmentAngle=Math.PI*2/component.led_count;
  for(let logicalIndex=0;logicalIndex<component.led_count;logicalIndex+=1) {
    const ledMaterial=makeLedMaterial(component,targets,4.4+logicalIndex/component.led_count,logicalIndex);
    const ringSegment=new THREE.Mesh(new THREE.TorusGeometry(.39,.035,10,6,segmentAngle*.88),ledMaterial);
    ringSegment.rotation.z=logicalIndex*segmentAngle+segmentAngle*.06;
    ringSegment.position.z=.16;
    group.add(ringSegment);
  }
  const display=makeCanvasTexture(512,512);
  drawPumpDisplay(display.context,512,effectRef.current.effect,effectRef.current.live);
  const screenMaterial=new THREE.MeshBasicMaterial({map:display.texture,toneMapped:false});
  const screen=new THREE.Mesh(new THREE.CircleGeometry(.33,72),screenMaterial);
  screen.position.z=.175;
  group.add(screen);
  group.position.set(-.42,.34,.47);
  scene.add(group);

  const tubeMaterial=new THREE.MeshStandardMaterial({color:"#07090c",roughness:.95,metalness:.02});
  const paths=[
    [new THREE.Vector3(-.24,.56,.37),new THREE.Vector3(.1,.93,.34),new THREE.Vector3(.96,1.4,.12),new THREE.Vector3(1.65,1.83,-.12)],
    [new THREE.Vector3(-.16,.45,.3),new THREE.Vector3(.24,.76,.22),new THREE.Vector3(1.08,1.28,.02),new THREE.Vector3(1.79,1.83,-.18)],
  ];
  for(const points of paths) {
    const curve=new THREE.CatmullRomCurve3(points);
    const tube=new THREE.Mesh(new THREE.TubeGeometry(curve,72,.055,12,false),tubeMaterial);
    tube.castShadow=true;
    scene.add(tube);
  }
  return {display,lastKey:""};
}

function addCaseBody(scene:THREE.Scene,effectRef:React.MutableRefObject<LiveState>) {
  const blackMetal=new THREE.MeshStandardMaterial({color:"#080b0f",roughness:.32,metalness:.88});
  const edgeMetal=new THREE.MeshStandardMaterial({color:"#202830",roughness:.28,metalness:.94});
  const innerMetal=new THREE.MeshStandardMaterial({color:"#111820",roughness:.55,metalness:.58});
  const glass=new THREE.MeshPhysicalMaterial({color:"#6a8796",roughness:.08,metalness:0,transparent:true,opacity:.14,transmission:.28,thickness:.025,depthWrite:false,side:THREE.DoubleSide});

  const add=(mesh:THREE.Mesh,x:number,y:number,z:number)=>{mesh.position.set(x,y,z);scene.add(mesh);};
  add(boxMesh(4.55,3.28,.055,innerMetal),0,.48,-1.03);
  add(boxMesh(4.48,3.32,.022,glass),-.03,.48,1.145);
  add(boxMesh(.022,3.32,2.02,glass),2.365,.48,.02);
  add(boxMesh(4.76,.15,2.3,blackMetal),0,2.2,0);
  add(boxMesh(4.76,.12,2.3,blackMetal),0,-1.28,0);
  add(boxMesh(.14,3.55,.15,edgeMetal),-2.31,.46,1.1);
  add(boxMesh(.14,3.55,.15,edgeMetal),2.31,.46,1.1);
  add(boxMesh(.15,3.55,.15,edgeMetal),2.31,.46,-1.1);
  add(boxMesh(4.76,.14,.15,edgeMetal),0,2.14,1.1);
  add(boxMesh(4.76,.14,.15,edgeMetal),0,-1.25,1.1);
  add(boxMesh(.15,.14,2.3,edgeMetal),2.31,2.14,0);
  add(boxMesh(.15,.14,2.3,edgeMetal),2.31,-1.25,0);

  const plinth=roundedMesh(4.76,.94,2.3,blackMetal,.05);
  plinth.position.set(0,-1.76,0);
  scene.add(plinth);
  add(boxMesh(4.52,.07,2.05,innerMetal),0,-1.31,0);
  add(roundedMesh(1.4,.58,.035,innerMetal,.02),-1.35,-1.77,1.175);
  for(const coords of [[-.82,-1.43],[.82,-1.43],[-1.9,-2.22],[1.9,-2.22]] as const) {
    const foot=roundedMesh(.58,.24,.65,blackMetal,.055);
    foot.position.set(coords[0],coords[1],0);
    if(coords[1]<-2) foot.position.z=.02;
    scene.add(foot);
  }

  const leftDecoMaterial=new THREE.MeshBasicMaterial({color:"#697681",toneMapped:false});
  const decoSegments=[
    [-1.78,-1.66,.72,.018],[-1.42,-1.86,.018,.38],[-1.05,-1.86,.72,.018],[-.7,-1.67,.018,.38],
  ] as const;
  for(const [x,y,w,h] of decoSegments) add(boxMesh(w,h,.018,leftDecoMaterial),x,y,1.2);

  const screenDisplay=makeCanvasTexture(1024,256);
  drawCaseDisplay(screenDisplay.context,1024,256,effectRef.current.effect,effectRef.current.live);
  const screenMaterial=new THREE.MeshBasicMaterial({map:screenDisplay.texture,toneMapped:false});
  const screen=new THREE.Mesh(new THREE.PlaneGeometry(2.58,.65),screenMaterial);
  screen.position.set(.73,-1.76,1.205);
  scene.add(screen);
  const bezel=roundedMesh(2.68,.73,.035,edgeMetal,.035);
  bezel.position.set(.73,-1.76,1.182);
  scene.add(bezel);
  screen.renderOrder=4;

  const portMaterial=new THREE.MeshStandardMaterial({color:"#202b33",roughness:.3,metalness:.82});
  for(let index=0;index<2;index+=1) add(roundedMesh(.17,.07,.04,portMaterial,.012),.08+index*.28,-1.3,1.19);
  add(new THREE.Mesh(new THREE.CylinderGeometry(.045,.045,.035,24),portMaterial),.67,-1.3,1.19);
  add(roundedMesh(.1,.06,.04,portMaterial,.025),.92,-1.3,1.19);
  add(roundedMesh(.22,.05,.04,portMaterial,.015),1.25,-1.3,1.19);
  return {display:screenDisplay,lastKey:""};
}

type CubeRainVisual = {
  mesh:THREE.InstancedMesh;
  dummy:THREE.Object3D;
  color:THREE.Color;
};

function addCubeRain(scene:THREE.Scene):CubeRainVisual {
  const geometry=new THREE.BoxGeometry(1,1,1);
  const material=new THREE.MeshPhysicalMaterial({
    color:"#ffffff",transparent:true,opacity:.3,roughness:.12,metalness:.08,
    transmission:.18,thickness:.08,depthWrite:false,vertexColors:true,
  });
  const mesh=new THREE.InstancedMesh(geometry,material,CUBE_RAIN_MAX_COUNT);
  mesh.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
  mesh.frustumCulled=false;
  mesh.renderOrder=5;
  mesh.visible=false;
  const dummy=new THREE.Object3D();
  const color=new THREE.Color();
  for(let index=0;index<CUBE_RAIN_MAX_COUNT;index+=1) {
    dummy.scale.setScalar(0);
    dummy.updateMatrix();
    mesh.setMatrixAt(index,dummy.matrix);
    mesh.setColorAt(index,color.set("#ffffff"));
  }
  scene.add(mesh);
  return {mesh,dummy,color};
}

function updateCubeRain(visual:CubeRainVisual,time:number,speed:number,rate:number,colorA:THREE.Color,colorB:THREE.Color) {
  const count=cubeRainInstanceCount(rate);
  for(let index=0;index<CUBE_RAIN_MAX_COUNT;index+=1) {
    const cube=index<count?cubeRainState(index,time,speed,rate):null;
    if(cube?.active) {
      visual.dummy.position.set(cube.x,cube.y,cube.z);
      visual.dummy.rotation.set(cube.rx,cube.ry,cube.rz);
      visual.dummy.scale.set(cube.sx*2,cube.sy*2,cube.sz*2);
      visual.color.copy(colorA).lerp(colorB,cube.tone).multiplyScalar(.55+cube.alpha*.45);
    } else {
      visual.dummy.position.set(0,-4,0);
      visual.dummy.rotation.set(0,0,0);
      visual.dummy.scale.setScalar(0);
      visual.color.setRGB(0,0,0);
    }
    visual.dummy.updateMatrix();
    visual.mesh.setMatrixAt(index,visual.dummy.matrix);
    visual.mesh.setColorAt(index,visual.color);
  }
  visual.mesh.instanceMatrix.needsUpdate=true;
  if(visual.mesh.instanceColor) visual.mesh.instanceColor.needsUpdate=true;
}

export function CaseModel3D({components,effect,selectedId,live,onSelect}:Props) {
  const containerRef=useRef<HTMLDivElement>(null);
  const canvasRef=useRef<HTMLCanvasElement>(null);
  const cameraApi=useRef<CameraApi|null>(null);
  const stateRef=useRef<LiveState>({effect,selectedId,live,onSelect,components});
  const [view,setView]=useState<ViewPreset>("photo");
  const [loading,setLoading]=useState(true);
  const [error,setError]=useState<string|null>(null);
  const sceneSignature=components.map(component=>`${component.id}:${component.label}:${component.kind}:${component.transform.hidden}:${component.transform.x}:${component.transform.y}`).join("|");

  useEffect(()=>{
    stateRef.current={effect,selectedId,live,onSelect,components};
  },[effect,selectedId,live,onSelect,components]);

  const chooseView=(preset:ViewPreset)=>{
    setView(preset);
    cameraApi.current?.setPreset(preset);
  };

  useEffect(()=>{
    const container=containerRef.current;
    const canvas=canvasRef.current;
    if(!container||!canvas||!sceneSignature) return;
    const sceneComponents=stateRef.current.components;
    let disposed=false;
    let frame=0;
    let renderer:THREE.WebGLRenderer|undefined;
    let controls:OrbitControls|undefined;
    const resize=()=>{};
    try {
      const scene=new THREE.Scene();
      scene.background=new THREE.Color("#05080c");
      scene.fog=new THREE.FogExp2("#05080c",.035);
      const camera=new THREE.PerspectiveCamera(34,1,.05,60);
      camera.position.copy(CAMERA_PRESETS.photo.position);
      renderer=new THREE.WebGLRenderer({canvas,antialias:true,alpha:false,powerPreference:"high-performance"});
      renderer.outputColorSpace=THREE.SRGBColorSpace;
      renderer.toneMapping=THREE.ACESFilmicToneMapping;
      renderer.toneMappingExposure=1.25;
      renderer.shadowMap.enabled=true;
      renderer.shadowMap.type=THREE.PCFShadowMap;

      controls=new OrbitControls(camera,canvas);
      controls.enableDamping=true;
      controls.dampingFactor=.075;
      controls.target.copy(CAMERA_PRESETS.photo.target);
      controls.minDistance=5.6;
      controls.maxDistance=14;
      controls.minPolarAngle=.55;
      controls.maxPolarAngle=2.05;
      controls.enablePan=false;

      let cameraGoal:{position:THREE.Vector3;target:THREE.Vector3}|null={
        position:CAMERA_PRESETS.photo.position.clone(),target:CAMERA_PRESETS.photo.target.clone(),
      };
      controls.addEventListener("start",()=>{cameraGoal=null;});
      cameraApi.current={setPreset(preset){cameraGoal={position:CAMERA_PRESETS[preset].position.clone(),target:CAMERA_PRESETS[preset].target.clone()};}};

      scene.add(new THREE.HemisphereLight(0xc8e9ff,0x090b0e,1.65));
      const keyLight=new THREE.DirectionalLight(0xe5f7ff,4.2);
      keyLight.position.set(5,7,8);
      keyLight.castShadow=true;
      keyLight.shadow.mapSize.set(2048,2048);
      keyLight.shadow.camera.left=-7;
      keyLight.shadow.camera.right=7;
      keyLight.shadow.camera.top=7;
      keyLight.shadow.camera.bottom=-7;
      scene.add(keyLight);
      const fillLight=new THREE.PointLight(0x35e9ff,9,10,2);
      fillLight.position.set(-3,1.8,4);
      scene.add(fillLight);
      const warmLight=new THREE.PointLight(0xff70d9,5,8,2);
      warmLight.position.set(3,-1,2);
      scene.add(warmLight);

      const floorMaterial=new THREE.MeshStandardMaterial({color:"#070a0e",roughness:.72,metalness:.38});
      const floor=new THREE.Mesh(new THREE.PlaneGeometry(18,18),floorMaterial);
      floor.rotation.x=-Math.PI/2;
      floor.position.y=-2.36;
      floor.receiveShadow=true;
      scene.add(floor);
      const grid=new THREE.GridHelper(18,36,0x223642,0x111a21);
      grid.position.y=-2.35;
      scene.add(grid);
      const cubeRain=addCubeRain(scene);

      const ledTargets:LedTarget[]=[];
      const spinners:Spinner[]=[];
      const caseDisplay=addCaseBody(scene,stateRef);
      addPerforatedPanel(scene);
      addMotherboard(scene);
      addGpu(scene);
      addRadiator(scene);

      const visible=sceneComponents.filter(component=>!component.transform.hidden);
      const fans=visible.filter(component=>component.kind.toLowerCase().includes("fan"));
      const zb360=fans.filter(component=>component.label.toLowerCase()==="zb-360").sort((a,b)=>a.transform.y-b.transform.y);
      const zb240=fans.find(component=>component.label.toLowerCase()==="zb-240");
      const zb120=fans.find(component=>component.label.toLowerCase()==="zb-120");
      const pump=visible.find(component=>component.id==="hydroshift-ii-led-ring");
      const lcdBorder=visible.find(component=>component.id==="tl-m10-lcd-border");
      addLcdBorder(scene,lcdBorder,ledTargets);
      addFanBank(scene,zb360[0],{width:3.62,height:1.23,position:[0,1.69,.08],axis:"y",rotors:[[-1.2,0],[0,0],[1.2,0]],phase:.2,mirrorFace:true,faceRotation:Math.PI},ledTargets,spinners);
      addFanBank(scene,zb360[1],{width:3.62,height:1.23,position:[0,-1.03,.2],axis:"y",rotors:[[-1.2,0],[0,0],[1.2,0]],phase:1.5,mirrorFace:false,faceRotation:Math.PI,faceFlipY:true},ledTargets,spinners);
      addFanBank(scene,zb240,{width:1.23,height:2.42,position:[1.67,.35,-.32],axis:"z",rotors:[[0,.605],[0,-.605]],phase:2.2,faceFlipY:true},ledTargets,spinners);
      addFanBank(scene,zb120,{width:1.2,height:1.2,position:[-1.98,.52,-.36],axis:"x",rotors:[[0,0]],phase:3.4,faceRotation:Math.PI*1.5,faceFlipY:true},ledTargets,spinners);
      const pumpDisplay=addPumpAndTubes(scene,pump,ledTargets,stateRef);

      const nf2=visible.find(component=>component.kind.toLowerCase().includes("strip")&&component.channel===5&&component.led_count===6);
      addNf2RamCooler(scene,nf2,ledTargets,spinners);
      const strips=visible.filter(component=>component.kind.toLowerCase().includes("strip")&&component.id!==nf2?.id).sort((a,b)=>a.transform.y-b.transform.y||a.transform.x-b.transform.x);
      const stripSlots:Array<{position:[number,number,number];size:[number,number,number];normalAxis:0|1|2;physicalReverse:boolean;phase:number}> = [
        {position:[0,2.105,1.19],size:[4.16,.035,.035],normalAxis:2,physicalReverse:true,phase:.1},
        {position:[2.395,2.105,0],size:[.035,.035,1.88],normalAxis:0,physicalReverse:false,phase:.6},
        {position:[-.95,1.08,-.43],size:[.17,.06,.035],normalAxis:2,physicalReverse:true,phase:1.2},
        {position:[-.68,1.08,-.43],size:[.17,.06,.035],normalAxis:2,physicalReverse:true,phase:1.8},
        {position:[.92,.25,-.43],size:[.055,.62,.035],normalAxis:2,physicalReverse:false,phase:3},
        {position:[-.72,-1.235,1.19],size:[2.75,.035,.035],normalAxis:2,physicalReverse:false,phase:3.6},
        {position:[2.395,-1.235,0],size:[.035,.035,1.84],normalAxis:0,physicalReverse:false,phase:4.2},
      ];
      stripSlots.forEach((slot,index)=>addLedBar(scene,strips[index],slot.position,slot.size,slot.normalAxis,slot.physicalReverse,ledTargets,slot.phase));

      // Freeze model-space LED coordinates before the fan blades start moving.
      // Duplicated Jonsbo/NF-2 emitters are averaged by logical address because
      // the physical controller sends the same color to every shared emitter.
      scene.updateMatrixWorld(true);
      const targetByMaterial=new Map<THREE.Material,LedTarget>(ledTargets.map(target=>[target.material,target]));
      const coordinateSamples=new Map<LedTarget,{sum:THREE.Vector3;count:number}>();
      const worldPoint=new THREE.Vector3();
      scene.traverse(object=>{
        const mesh=object as THREE.Mesh;
        const materials=Array.isArray(mesh.material)?mesh.material:mesh.material?[mesh.material]:[];
        for(const material of materials) {
          const target=targetByMaterial.get(material);
          if(!target) continue;
          mesh.getWorldPosition(worldPoint);
          const sample=coordinateSamples.get(target)??{sum:new THREE.Vector3(),count:0};
          sample.sum.add(worldPoint);
          sample.count+=1;
          coordinateSamples.set(target,sample);
        }
      });
      for(const target of ledTargets) {
        const sample=coordinateSamples.get(target);
        if(sample?.count) target.modelPosition.copy(sample.sum).multiplyScalar(1/sample.count);
        if(target.component.id==="hydroshift-ii-led-ring"&&target.logicalIndex!==undefined) {
          const angle=target.logicalIndex/target.component.led_count*Math.PI*2;
          target.modelPosition.set(-.42+Math.cos(angle)*.39,.34+Math.sin(angle)*.39,.63);
        }
      }
      const logicalGroups=new Map<string,LedTarget[]>();
      for(const target of ledTargets) {
        if(target.logicalIndex===undefined) continue;
        const key=`${target.component.id}:${target.logicalIndex}`;
        const group=logicalGroups.get(key)??[];
        group.push(target);
        logicalGroups.set(key,group);
      }
      for(const group of logicalGroups.values()) {
        const average=new THREE.Vector3();
        for(const target of group) average.add(target.modelPosition);
        average.multiplyScalar(1/group.length);
        for(const target of group) target.modelPosition.copy(average);
      }

      const raycaster=new THREE.Raycaster();
      const pointer=new THREE.Vector2();
      let pointerStart:{x:number;y:number}|null=null;
      const onPointerDown=(event:PointerEvent)=>{pointerStart={x:event.clientX,y:event.clientY};};
      const onPointerUp=(event:PointerEvent)=>{
        if(!pointerStart||Math.hypot(event.clientX-pointerStart.x,event.clientY-pointerStart.y)>5){pointerStart=null;return;}
        pointerStart=null;
        const bounds=canvas.getBoundingClientRect();
        pointer.x=(event.clientX-bounds.left)/bounds.width*2-1;
        pointer.y=-(event.clientY-bounds.top)/bounds.height*2+1;
        raycaster.setFromCamera(pointer,camera);
        const hits=raycaster.intersectObjects(scene.children,true);
        for(const hit of hits) {
          let node:THREE.Object3D|null=hit.object;
          while(node&&!node.userData.componentId) node=node.parent;
          if(node?.userData.componentId) {stateRef.current.onSelect(node.userData.componentId as string);break;}
        }
      };
      canvas.addEventListener("pointerdown",onPointerDown);
      canvas.addEventListener("pointerup",onPointerUp);

      const resizeObserver=new ResizeObserver(()=>{
        if(disposed||!renderer) return;
        const width=Math.max(1,container.clientWidth);
        const height=Math.max(1,container.clientHeight);
        renderer.setPixelRatio(Math.min(window.devicePixelRatio,2));
        renderer.setSize(width,height,false);
        camera.aspect=width/height;
        camera.updateProjectionMatrix();
      });
      resizeObserver.observe(container);
      const initialWidth=Math.max(1,container.clientWidth);
      const initialHeight=Math.max(1,container.clientHeight);
      renderer.setPixelRatio(Math.min(window.devicePixelRatio,2));
      renderer.setSize(initialWidth,initialHeight,false);
      camera.aspect=initialWidth/initialHeight;
      camera.updateProjectionMatrix();

      const colorA=new THREE.Color();
      const colorB=new THREE.Color();
      const colorBg=new THREE.Color();
      const animatedColor=new THREE.Color();
      const effectColor=new THREE.Color();
      let previousTime=performance.now();
      let screenKey="";
      const animate=(time=performance.now())=>{
        if(disposed||!renderer||!controls) return;
        const delta=Math.min((time-previousTime)/1000,.04);
        previousTime=time;
        const elapsed=time/1000;
        const current=stateRef.current;
        colorA.set(current.effect.color1);
        colorB.set(current.effect.color2);
        colorBg.set(current.effect.background);
        cubeRain.mesh.visible=current.effect.name==="cube-rain-3d";
        if(cubeRain.mesh.visible) updateCubeRain(cubeRain,elapsed,current.effect.speed,current.effect.cube_rate??100,colorA,colorB);
        for(const spinner of spinners) spinner.group.rotation.z+=delta*spinner.speed*spinner.direction;
        for(const target of ledTargets) {
          const latest=current.components.find(component=>component.id===target.component.id)??target.component;
          let outputLevel=1;
          if(current.effect.name==="rainbow-3d") {
            const sample=rainbowHue3D(target.modelPosition.x,target.modelPosition.y,target.modelPosition.z,elapsed,current.effect.speed);
            animatedColor.setHSL(sample.hue,1,sample.lightness);
          } else if(current.effect.name==="cube-rain-3d") {
            const sample=cubeRainSample3D(target.modelPosition.x,target.modelPosition.y,target.modelPosition.z,elapsed,current.effect.speed,current.effect.cube_rate??100);
            effectColor.copy(colorA).lerp(colorB,sample.tone);
            animatedColor.copy(colorBg).lerp(effectColor,Math.min(1,sample.energy*1.35));
            outputLevel=Math.max(.03,Math.min(1,sample.energy));
          } else if(["plasma-orbs-3d","meteor-shower-3d","voxel-wave-3d","aurora-curtain-3d","black-hole-3d"].includes(current.effect.name)) {
            const position=target.modelPosition;
            const sample=current.effect.name==="plasma-orbs-3d"
              ?plasmaOrbsSample3D(position.x,position.y,position.z,elapsed,current.effect.speed)
              :current.effect.name==="meteor-shower-3d"
                ?meteorShowerSample3D(position.x,position.y,position.z,elapsed,current.effect.speed)
                :current.effect.name==="voxel-wave-3d"
                  ?voxelWaveSample3D(position.x,position.y,position.z,elapsed,current.effect.speed)
                  :current.effect.name==="aurora-curtain-3d"
                    ?auroraCurtainSample3D(position.x,position.y,position.z,elapsed,current.effect.speed)
                    :blackHoleSample3D(position.x,position.y,position.z,elapsed,current.effect.speed);
            effectColor.copy(colorA).lerp(colorB,sample.tone);
            animatedColor.copy(colorBg).lerp(effectColor,Math.min(1,sample.energy));
            outputLevel=Math.max(.03,Math.min(1,sample.energy));
          } else if(current.effect.name==="lightning-3d") {
            const sample=lightningSample3D(target.modelPosition.x,target.modelPosition.y,target.modelPosition.z,elapsed,current.effect.speed,current.effect.lightning_rate??48);
            animatedColor.copy(colorBg).lerp(colorB,Math.min(1,sample.glow*.82+sample.flash*.006)).lerp(colorA,sample.core);
            outputLevel=Math.max(.02,Math.min(1,sample.core*.94+sample.glow*.42+sample.flash*.006));
          } else if(["perlin-3d","wave-3d","radial-3d","helix-3d","vortex-3d"].includes(current.effect.name)) {
            const blend=current.effect.name==="wave-3d"
              ?waveBlend3D(target.modelPosition.x,target.modelPosition.y,target.modelPosition.z,elapsed,current.effect.speed)
              :current.effect.name==="radial-3d"
                ?radialBlend3D(target.modelPosition.x,target.modelPosition.y,target.modelPosition.z,elapsed,current.effect.speed)
                :current.effect.name==="helix-3d"
                  ?helixBlend3D(target.modelPosition.x,target.modelPosition.y,target.modelPosition.z,elapsed,current.effect.speed)
                  :current.effect.name==="vortex-3d"
                    ?vortexBlend3D(target.modelPosition.x,target.modelPosition.y,target.modelPosition.z,elapsed,current.effect.speed)
                    :perlinBlend3D(target.modelPosition.x,target.modelPosition.y,target.modelPosition.z,elapsed,current.effect.speed);
            animatedColor.copy(colorA).lerp(colorB,blend);
          } else animatedColor.copy(colorA);
          const brightness=Math.max(.03,current.effect.brightness/100)*Math.max(.05,latest.transform.brightness/100)*outputLevel;
          const selected=current.selectedId===target.component.id;
          target.material.color.copy(animatedColor).multiplyScalar(.55);
          target.material.emissive.copy(animatedColor);
          target.material.emissiveIntensity=brightness*(selected?5.2:2.7);
          target.material.opacity=.42+brightness*.55;
        }
        const nextScreenKey=`${current.effect.color1}|${current.effect.color2}|${current.effect.background}|${current.live}`;
        if(nextScreenKey!==screenKey) {
          screenKey=nextScreenKey;
          drawCaseDisplay(caseDisplay.display.context,1024,256,current.effect,current.live);
          caseDisplay.display.texture.needsUpdate=true;
          if(pumpDisplay) {
            drawPumpDisplay(pumpDisplay.display.context,512,current.effect,current.live);
            pumpDisplay.display.texture.needsUpdate=true;
          }
        }
        if(cameraGoal) {
          camera.position.lerp(cameraGoal.position,.085);
          controls.target.lerp(cameraGoal.target,.085);
          if(camera.position.distanceTo(cameraGoal.position)<.01) cameraGoal=null;
        }
        controls.update();
        renderer.render(scene,camera);
        frame=requestAnimationFrame(animate);
      };
      renderer.render(scene,camera);
      frame=requestAnimationFrame(()=>{
        if(disposed) return;
        setLoading(false);
        setError(null);
        animate();
      });

      return ()=>{
        disposed=true;
        cancelAnimationFrame(frame);
        resizeObserver.disconnect();
        canvas.removeEventListener("pointerdown",onPointerDown);
        canvas.removeEventListener("pointerup",onPointerUp);
        controls?.dispose();
        cameraApi.current=null;
        scene.traverse(object=>{
          const mesh=object as THREE.Mesh;
          mesh.geometry?.dispose();
          const materials=Array.isArray(mesh.material)?mesh.material:mesh.material?[mesh.material]:[];
          for(const material of materials) {
            const mapped=material as THREE.Material&{map?:THREE.Texture|null};
            mapped.map?.dispose();
            material.dispose();
          }
        });
        renderer?.dispose();
      };
    } catch(reason) {
      const message=reason instanceof Error?reason.message:"WebGL renderer unavailable";
      requestAnimationFrame(()=>{
        if(disposed) return;
        setLoading(false);
        setError(message);
      });
      renderer?.dispose();
      return resize;
    }
  },[sceneSignature]);

  return <div className={`case3d-shell case3d-webgl-shell effect-${effect.name}`}>
    <div className="case3d-toolbar" aria-label="3D 케이스 시점">
      <div><strong>TL-M10 VISION · TRUE 3D</strong><span>{CASE_MM.depth}×{CASE_MM.width}×{CASE_MM.height} mm · JONSBO {JONSBO_MM["ZB-120"].length}/{JONSBO_MM["ZB-240"].length}/{JONSBO_MM["ZB-360"].length} mm · HydroShift II 400×122×24 mm</span></div>
      <div className="case3d-render-badge"><i/>WEBGL</div>
      <div className="case3d-view-buttons">
        <button type="button" className={view==="front"?"active":""} onClick={()=>chooseView("front")}>강화유리</button>
        <button type="button" className={view==="photo"?"active":""} onClick={()=>chooseView("photo")}>실물뷰</button>
        <button type="button" className={view==="side"?"active":""} onClick={()=>chooseView("side")}>전면</button>
      </div>
    </div>
    <div ref={containerRef} className="case3d-viewport case3d-webgl" aria-label="실제 깊이와 부품 형상을 가진 TL-M10 VISION WebGL 3D 모델">
      <canvas ref={canvasRef} className="case3d-webgl-canvas" role="img" aria-label="회전 가능한 TL-M10 VISION 3D 케이스"/>
      {loading&&<div className="case3d-loading"><i/><span>3D 모델 구성 중</span></div>}
      {error&&<div className="case3d-webgl-error"><b>3D 가속을 시작하지 못했습니다</b><span>{error}</span></div>}
      <div className="case3d-dimension-tag"><b>실측 스케일</b><span>팬·라디에이터·펌프·케이스 깊이 적용</span></div>
      <span className="case3d-drag-hint">드래그 회전 · 휠 확대 · 부품 클릭</span>
    </div>
  </div>;
}
