"use client";
import { useCallback, useEffect, useMemo, useState } from "react";
import { CaseModel3D } from "./case-model-3d";
import { apiFetch } from "../src/desktop-api";

const API = "/api";

type Scale = { x: number; y: number };
type Transform = { x:number; y:number; scale:Scale; rotation:number; flipped:boolean; flipped_v:boolean; brightness:number; hidden:boolean };
type Device = { id:string; name:string; kind:string; active:boolean; transform:Transform };
type Component = { id:string; label:string; product_name:string; brand:string; kind:string; channel:number; width:number; height:number; led_count:number; led_coordinates:number[][]; transform:Transform };
type Layout = { name:string; brightness:number; canvas_width:number; canvas_height:number; led_count:number; devices:Device[]; components:Component[] };
type Probe = { backend:string; connected:boolean; count:number; detail:string };
type LcdTarget = "thermalright"|"hydroshift";
type LcdStyle = "telemetry"|"minimal"|"orbit"|"ambient"|"gauge"|"terminal"|"split"|"waveform"|"aida-core"|"race-dash"|"neon-grid"|"industrial"|"cyberpunk"|"thermal-rings"|"spectrum"|"blueprint"|"stealth"|"hex-monitor";
type LcdInfo = "clock"|"date"|"pump_rpm"|"effect"|"cpu_load"|"memory"|"gpu_temp"|"gpu_load"|"gpu_vram"|"controller_fps";
type LcdProfile = { style:LcdStyle; primary_info:LcdInfo; secondary_info:LcdInfo; tertiary_info:LcdInfo; accent:string; follow_effect:boolean };
type LcdOutput = { connected:boolean; model:string; resolution:number[]; last_refresh:number|null; last_error:string|null; last_frame_bytes?:number; source:"generated"|"custom"; rotation:number; brightness?:number; profile?:LcdProfile; auto_refresh_seconds?:number; target_fps?:number; measured_fps?:number };
type Controls = { pump_rpm:number; hydro_lcd_brightness:number; hydro_rotation:number; hydro_ring_mode:"layout"|"rainbow"; thermalright_rotation:number; hydroshift_connected:boolean; applied:boolean };
type DirectControl = { running:boolean; last_error:string|null; logitech_mapped:string[]; frames_rendered:number; target_fps:number; measured_fps:number; logitech_target_fps:number };
type Status = { service:string; mode:string; takeover_ready:boolean; takeover_blockers:string[]; other_controllers:string[]; led_count:number; hardware:Record<string,Probe>; lcd:Record<string,LcdOutput>; controls:Controls; direct_control:DirectControl };
type Effect = { name:"rainbow-3d"|"perlin-3d"|"wave-3d"|"radial-3d"|"helix-3d"|"vortex-3d"|"plasma-orbs-3d"|"meteor-shower-3d"|"voxel-wave-3d"|"aurora-curtain-3d"|"black-hole-3d"|"lightning-3d"|"cube-rain-3d"; color1:string; color2:string; background:string; speed:number; lightning_rate:number; cube_rate:number; brightness:number };
type ColorPreset = { id:string; label:string; color1:string; color2:string; background:string };
type LayoutItem = (Device & { itemType:"device" }) | (Component & { itemType:"component" });

const defaultEffect: Effect = { name:"rainbow-3d", color1:"#FF3355", color2:"#35E9FF", background:"#05030C", speed:6, lightning_rate:48, cube_rate:100, brightness:100 };
const colorPresets:ColorPreset[] = [
  {id:"aurora",label:"AURORA",color1:"#5DFFB0",color2:"#7C3CFF",background:"#020713"},
  {id:"sakura",label:"CYBER SAKURA",color1:"#FF3CAC",color2:"#36E4FF",background:"#080310"},
  {id:"solar",label:"SOLAR FLARE",color1:"#FF5A1F",color2:"#FFD166",background:"#100300"},
  {id:"arctic",label:"ARCTIC",color1:"#DDFBFF",color2:"#4B7BFF",background:"#010614"},
  {id:"toxic",label:"TOXIC GRAPE",color1:"#B7FF2A",color2:"#A11CFF",background:"#050308"},
  {id:"ocean",label:"OCEAN PULSE",color1:"#00E5FF",color2:"#0066FF",background:"#000817"},
  {id:"ember",label:"EMBER ICE",color1:"#FF3B30",color2:"#54D6FF",background:"#090306"},
  {id:"orchid",label:"MOON ORCHID",color1:"#E8DDFF",color2:"#8A4DFF",background:"#04020A"},
  {id:"mint",label:"MINT ROSE",color1:"#42FFC6",color2:"#FF5A8A",background:"#05070A"},
  {id:"gold",label:"GOLD TEAL",color1:"#FFC857",color2:"#00C2A8",background:"#080602"},
];
const defaultControls: Controls = { pump_rpm:2025, hydro_lcd_brightness:255, hydro_rotation:0, hydro_ring_mode:"rainbow", thermalright_rotation:180, hydroshift_connected:false, applied:false };
const defaultLcdProfiles:Record<LcdTarget,LcdProfile> = {
  thermalright:{style:"telemetry",primary_info:"cpu_load",secondary_info:"gpu_temp",tertiary_info:"pump_rpm",accent:"#00E8FF",follow_effect:true},
  hydroshift:{style:"orbit",primary_info:"pump_rpm",secondary_info:"gpu_temp",tertiary_info:"clock",accent:"#FF36D1",follow_effect:true},
};
const lcdStyles:{value:LcdStyle;label:string}[] = [
  {value:"telemetry",label:"Telemetry Grid"},
  {value:"minimal",label:"Minimal"},
  {value:"orbit",label:"Orbit"},
  {value:"ambient",label:"RGB Ambient"},
  {value:"gauge",label:"Arc Gauge"},
  {value:"terminal",label:"System Terminal"},
  {value:"split",label:"Split Cards"},
  {value:"waveform",label:"Waveform Monitor"},
  {value:"aida-core",label:"AIDA Core"},
  {value:"race-dash",label:"Race Dashboard"},
  {value:"neon-grid",label:"Neon Grid"},
  {value:"industrial",label:"Industrial Array"},
  {value:"cyberpunk",label:"Cyberpunk HUD"},
  {value:"thermal-rings",label:"Thermal Rings"},
  {value:"spectrum",label:"Spectrum Bars"},
  {value:"blueprint",label:"Blueprint"},
  {value:"stealth",label:"Stealth Monitor"},
  {value:"hex-monitor",label:"Hex Monitor"},
];
const lcdInfoOptions:{value:LcdInfo;label:string}[] = [
  {value:"clock",label:"현재 시간"},
  {value:"date",label:"날짜"},
  {value:"pump_rpm",label:"펌프 RPM"},
  {value:"effect",label:"RGB 효과"},
  {value:"cpu_load",label:"CPU 사용률"},
  {value:"memory",label:"메모리 사용률"},
  {value:"gpu_temp",label:"GPU 온도"},
  {value:"gpu_load",label:"GPU 사용률"},
  {value:"gpu_vram",label:"GPU VRAM"},
  {value:"controller_fps",label:"RGB 엔진 FPS"},
];

function isComponent(item: LayoutItem): item is Component & { itemType:"component" } { return item.itemType === "component"; }
function isNf2(item:Component) { return item.channel===5&&item.led_count===6&&item.kind.toLowerCase().includes("strip"); }
function itemName(item: LayoutItem) { return isComponent(item) ? isNf2(item)?"JONSBO NF-2":item.label : item.name; }

function Icon({ name }: { name:"grid"|"spark"|"screen"|"lock"|"refresh" }) {
  const paths = {
    grid:<><rect x="3" y="3" width="7" height="7"/><rect x="14" y="3" width="7" height="7"/><rect x="3" y="14" width="7" height="7"/><rect x="14" y="14" width="7" height="7"/></>,
    spark:<><path d="m12 3-1.2 4.8L6 9l4.8 1.2L12 15l1.2-4.8L18 9l-4.8-1.2L12 3Z"/><path d="m5 15-.7 2.3L2 18l2.3.7L5 21l.7-2.3L8 18l-2.3-.7L5 15Z"/></>,
    screen:<><rect x="3" y="4" width="18" height="14" rx="2"/><path d="M8 21h8M12 18v3"/></>,
    lock:<><rect x="5" y="10" width="14" height="11" rx="2"/><path d="M8 10V7a4 4 0 0 1 8 0v3"/></>,
    refresh:<><path d="M20 7v5h-5"/><path d="M4 17v-5h5"/><path d="M6.1 9A7 7 0 0 1 18.5 6L20 8M4 16l1.5 2A7 7 0 0 0 18 15"/></>,
  };
  return <svg className="icon" viewBox="0 0 24 24" aria-hidden="true">{paths[name]}</svg>;
}

function backendClass(probe:Probe|undefined) { return probe?.connected ? "backend-ready" : "backend-pending"; }
function backendLabel(probe:Probe|undefined) { return probe?.connected ? "FOUND" : "WAIT"; }

function LcdProfileEditor({target,title,resolution,round,output,probe,profile,busy,live,onProfile,onUpload,onGenerated,onRefresh}:{
  target:LcdTarget; title:string; resolution:string; round?:boolean; output:LcdOutput|undefined; probe:Probe|undefined; profile:LcdProfile; busy:string|null; live:boolean;
  onProfile:(target:LcdTarget,patch:Partial<LcdProfile>)=>void; onUpload:(target:LcdTarget,file:File|undefined)=>void; onGenerated:(target:LcdTarget)=>void; onRefresh:(target:LcdTarget)=>void;
}) {
  const previewKey=encodeURIComponent(`${output?.source??"generated"}-${output?.last_refresh??0}-${JSON.stringify(profile)}`);
  const [previewSource,setPreviewSource]=useState("");
  useEffect(()=>{
    let active=true;
    void apiFetch(`${API}/lcd/${target}/preview?v=${previewKey}`)
      .then((response)=>response.ok?response.dataUrl():Promise.reject(new Error("preview unavailable")))
      .then((source)=>{if(active)setPreviewSource(source);})
      .catch(()=>{if(active)setPreviewSource("");});
    return()=>{active=false;};
  },[previewKey,target]);
  const cadence = output?.target_fps
    ? `${(output.measured_fps??0).toFixed(1)} / ${output.target_fps.toFixed(0)} FPS`
    : `AUTO ${output?.auto_refresh_seconds??30}s`;
  return <article className={`lcd-editor ${round?"round":"wide"}`}>
    <div className="lcd-editor-heading"><div><strong>{title}</strong><small>{resolution} · {output?.source==="custom"?`CUSTOM IMAGE · ${cadence}`:`${profile.style.toUpperCase()} · ${cadence}`}</small></div><span className={backendClass(probe)}>{output?.connected?"LIVE":backendLabel(probe)}</span></div>
    <div className={`lcd-live-preview ${round?"round":"wide"}`}>{previewSource?<img src={previewSource} alt={`${title} LCD 미리보기`}/>:<span>PREVIEW</span>}</div>
    <div className="lcd-profile-grid">
      <label className="lcd-style-field"><span>스타일</span><select value={profile.style} onChange={(event)=>onProfile(target,{style:event.target.value as LcdStyle})}>{lcdStyles.map((item)=><option key={item.value} value={item.value}>{item.label}</option>)}</select></label>
      {(["primary_info","secondary_info","tertiary_info"] as const).map((key,index)=><label key={key}><span>정보 {index+1}</span><select value={profile[key]} onChange={(event)=>onProfile(target,{[key]:event.target.value as LcdInfo})}>{lcdInfoOptions.map((item)=><option key={item.value} value={item.value}>{item.label}</option>)}</select></label>)}
      <label className="lcd-accent-field"><span>강조색</span><input type="color" value={profile.accent} disabled={profile.follow_effect} onChange={(event)=>onProfile(target,{accent:event.target.value})}/></label>
      <label className="lcd-follow"><span><b>RGB 색상 연동</b><small>현재 3D 효과의 색을 사용</small></span><input type="checkbox" checked={profile.follow_effect} onChange={(event)=>onProfile(target,{follow_effect:event.target.checked})}/></label>
    </div>
    <div className="lcd-editor-actions"><label>IMAGE<input type="file" accept="image/*" onChange={(event)=>onUpload(target,event.target.files?.[0])}/></label><button onClick={()=>onGenerated(target)}>GENERATED</button><button className="primary" onClick={()=>onRefresh(target)} disabled={!live||busy!==null}>{busy===target?"SENDING":"UPDATE"}</button></div>
  </article>;
}

export function RgbConsole() {
  const [layout,setLayout] = useState<Layout|null>(null);
  const [status,setStatus] = useState<Status|null>(null);
  const [effect,setEffect] = useState<Effect>(defaultEffect);
  const [selectedId,setSelectedId] = useState<string|null>(null);
  const [error,setError] = useState<string|null>(null);
  const [saving,setSaving] = useState(false);
  const [lcdBusy,setLcdBusy] = useState<string|null>(null);
  const [controls,setControls] = useState<Controls>(defaultControls);
  const [lcdProfiles,setLcdProfiles] = useState<Record<LcdTarget,LcdProfile>>(defaultLcdProfiles);
  const [liveBusy,setLiveBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      const [lr,sr,er] = await Promise.all([apiFetch(`${API}/layout`),apiFetch(`${API}/status`),apiFetch(`${API}/effect`)]);
      if (!lr.ok || !sr.ok || !er.ok) throw new Error();
      const next = await lr.json() as Layout;
      setLayout(next);
      const nextStatus=await sr.json() as Status;
      setStatus(nextStatus);
      setControls(nextStatus.controls??defaultControls);
      setLcdProfiles((current)=>({
        thermalright:nextStatus.lcd?.thermalright?.profile??current.thermalright,
        hydroshift:nextStatus.lcd?.hydroshift?.profile??current.hydroshift,
      }));
      setEffect(await er.json() as Effect);
      setSelectedId((current) => current ?? next.components[0]?.id ?? next.devices[0]?.id ?? null);
      setError(null);
    } catch { setError("SpatialLume Rust 코어를 불러올 수 없습니다. 앱을 다시 시작해 주세요."); }
  },[]);

  useEffect(() => { const initial=window.setTimeout(() => void load(),0); const timer=window.setInterval(() => void load(),8000); return () => { window.clearTimeout(initial); window.clearInterval(timer); }; },[load]);

  const items = useMemo<LayoutItem[]>(() => layout ? [
    ...layout.devices.map((item) => ({...item,itemType:"device" as const})),
    ...layout.components.map((item) => ({...item,itemType:"component" as const})),
  ] : [],[layout]);
  const selected = items.find((item) => item.id === selectedId) ?? null;

  const updateLocal = useCallback((id:string,changes:Partial<Transform>&{scale?:Scale}) => {
    setLayout((current) => {
      if (!current) return current;
      const apply = <T extends Device|Component>(item:T):T => item.id === id ? {...item,transform:{...item.transform,...changes,scale:changes.scale ?? item.transform.scale}} : item;
      return {...current,devices:current.devices.map(apply),components:current.components.map(apply)};
    });
  },[]);

  const saveTransform = useCallback(async (id:string,transform:Transform) => {
    setSaving(true);
    try {
      const response=await apiFetch(`${API}/layout/items/${encodeURIComponent(id)}`,{method:"PATCH",headers:{"Content-Type":"application/json"},body:JSON.stringify({x:transform.x,y:transform.y,scale_x:transform.scale.x,scale_y:transform.scale.y,rotation:transform.rotation,brightness:transform.brightness,hidden:transform.hidden,flipped:transform.flipped,flipped_v:transform.flipped_v})});
      if (!response.ok) throw new Error();
      setError(null);
    } catch { setError("레이아웃 저장에 실패했습니다."); } finally { setSaving(false); }
  },[]);

  const setSelectedNumber=(key:"x"|"y"|"rotation"|"brightness",value:number) => { if (selected) updateLocal(selected.id,{[key]:value}); };
  const setSelectedBoolean=(key:"hidden"|"flipped"|"flipped_v",value:boolean) => {
    if (!selected) return;
    const next={...selected.transform,[key]:value};
    updateLocal(selected.id,{[key]:value});
    void saveTransform(selected.id,next);
  };
  const commitSelected=() => { const latest=items.find((item) => item.id===selectedId); if (latest) void saveTransform(latest.id,latest.transform); };
  const commitEffect=async (next:Effect) => { setEffect(next); try { const response=await apiFetch(`${API}/effect`,{method:"PUT",headers:{"Content-Type":"application/json"},body:JSON.stringify(next)}); if (!response.ok) throw new Error(); setError(null); } catch { setError("효과 저장에 실패했습니다."); } };
  const applySample=async (patternId:string) => { try { const response=await apiFetch(`${API}/patterns/${patternId}`,{method:"POST"}); if (!response.ok) throw new Error(); setEffect(await response.json() as Effect); setError(null); } catch { setError("샘플 패턴을 적용하지 못했습니다."); } };
  const refreshLcd=async (target:"thermalright"|"hydroshift") => {
    setLcdBusy(target);
    try {
      const response=await apiFetch(`${API}/lcd/${target}/refresh`,{method:"POST"});
      if (!response.ok) { const body=await response.json().catch(()=>null) as {detail?:string}|null; throw new Error(body?.detail??"LCD refresh failed"); }
      await load();
      setError(null);
    } catch (reason) { setError(reason instanceof Error ? reason.message : "LCD 갱신에 실패했습니다."); }
    finally { setLcdBusy(null); }
  };
  const commitControls=async (patch:Partial<Controls>) => {
    const next={...controls,...patch}; setControls(next); setSaving(true);
    try {
      const response=await apiFetch(`${API}/controls`,{method:"PUT",headers:{"Content-Type":"application/json"},body:JSON.stringify(patch)});
      if (!response.ok) { const body=await response.json().catch(()=>null) as {detail?:string}|null; throw new Error(body?.detail??"장치 설정 실패"); }
      setControls(await response.json() as Controls); setError(null);
    } catch (reason) { setError(reason instanceof Error?reason.message:"장치 설정에 실패했습니다."); }
    finally { setSaving(false); }
  };
  const uploadLcd=async (target:"thermalright"|"hydroshift",file:File|undefined) => {
    if (!file) return; setLcdBusy(target);
    try {
      const response=await apiFetch(`${API}/lcd/${target}/image`,{method:"POST",headers:{"Content-Type":file.type||"application/octet-stream"},body:file});
      if (!response.ok) { const body=await response.json().catch(()=>null) as {detail?:string}|null; throw new Error(body?.detail??"이미지 전송 실패"); }
      await load(); setError(null);
    } catch (reason) { setError(reason instanceof Error?reason.message:"LCD 이미지 전송에 실패했습니다."); }
    finally { setLcdBusy(null); }
  };
  const selectGeneratedLcd=async (target:LcdTarget) => {
    setLcdBusy(target);
    try { const response=await apiFetch(`${API}/lcd/${target}/sample`,{method:"POST"}); if(!response.ok) throw new Error(); await load(); setError(null); }
    catch { setError("생성형 LCD 화면으로 전환하지 못했습니다."); }
    finally { setLcdBusy(null); }
  };
  const commitLcdProfile=async (target:LcdTarget,patch:Partial<LcdProfile>) => {
    const next={...lcdProfiles[target],...patch};
    setLcdProfiles((current)=>({...current,[target]:next}));
    setLcdBusy(target);
    try {
      const response=await apiFetch(`${API}/lcd/${target}/profile`,{method:"PUT",headers:{"Content-Type":"application/json"},body:JSON.stringify(patch)});
      const body=await response.json().catch(()=>null) as {detail?:string;profile?:LcdProfile}|null;
      if(!response.ok) throw new Error(body?.detail??"LCD profile failed");
      if(body?.profile) setLcdProfiles((current)=>({...current,[target]:body.profile!}));
      await load(); setError(null);
    } catch(reason) { setError(reason instanceof Error?reason.message:"LCD 프로필 저장에 실패했습니다."); }
    finally { setLcdBusy(null); }
  };
  const toggleLive=async () => {
    setLiveBusy(true);
    try {
      const endpoint=status?.mode==="live"?"release":"takeover";
      const response=await apiFetch(`${API}/${endpoint}`,{method:"POST"});
      if(!response.ok){const body=await response.json().catch(()=>null) as {detail?:string}|null;throw new Error(body?.detail??"실장치 전환 실패");}
      await load(); setError(null);
    } catch(reason){setError(reason instanceof Error?reason.message:"실장치 전환에 실패했습니다.");}
    finally{setLiveBusy(false);}
  };

  const hydro=status?.hardware?.hydroshift;
  const thermal=status?.hardware?.thermalright;
  const hydroOutput=status?.lcd?.hydroshift;
  const thermalOutput=status?.lcd?.thermalright;
  const readyBackends=Object.values(status?.hardware ?? {}).filter((item)=>item.connected).length;
  const spatialEffect=effect.name.endsWith("-3d");

  return <main className="console-shell">
    <header className="topbar"><div className="brand-mark"><span>S</span></div><div className="brand-copy"><strong>SpatialLume</strong><span>TAURI · SPATIAL RGB · LCD CONTROL</span></div><div className="topbar-spacer"/><div className="connection"><span className={status?"dot online":"dot"}/> RUST CORE {status?"ONLINE":"OFFLINE"}</div><div className="mode-pill">{status?.mode==="live"?"LIVE":"PREVIEW MODE"}</div></header>
    {error&&<div className="error-banner">{error}</div>}
    <div className="workspace spatial-workspace">
      <section className="stage-panel panel">
        <div className="stage-header"><div><span className="eyebrow">UNIFIED MODEL SPACE</span><h1>TL-M10 VISION · SPATIAL RGB</h1><p>실제 케이스의 XYZ 좌표에 모든 LED와 효과를 함께 투영합니다.</p></div><div className="canvas-stat"><strong>{layout?.components.reduce((sum,item)=>sum+item.led_count,0)??0} LED</strong><span>3D 실장 모델 · Rust LIVE</span></div></div>
        <CaseModel3D components={layout?.components??[]} effect={effect} selectedId={selectedId} live={status?.mode==="live"} onSelect={setSelectedId}/>
        <div className="stage-footer"><span><i className="legend-led magenta"/> PRIMARY</span><span><i className="legend-led cyan"/> SECONDARY</span><span><i className="legend-layer"/> XYZ MODEL SPACE</span><span className="stage-note">3D 모델의 실제 위치와 방향을 기준으로 모든 LED를 계산</span></div>
      </section>

      <aside className="right-panel">
        <section className="panel inspector"><div className="panel-title"><Icon name="grid"/><div><span>3D 선택 항목</span><small>{selected?itemName(selected):"NONE"}</small></div></div>{selected?<div className="inspector-body"><div className="field-grid">{(["x","y"] as const).map((key)=><label key={key}><span>{key.toUpperCase()}</span><input type="number" value={selected.transform[key]} onChange={(e)=>setSelectedNumber(key,Number(e.target.value))} onBlur={commitSelected}/></label>)}<label><span>회전</span><input type="number" step="90" value={selected.transform.rotation} onChange={(e)=>setSelectedNumber("rotation",Number(e.target.value))} onBlur={commitSelected}/></label><label><span>밝기</span><input type="number" min="0" max="100" value={selected.transform.brightness} onChange={(e)=>setSelectedNumber("brightness",Number(e.target.value))} onBlur={commitSelected}/></label></div><label className="toggle-row"><span><strong>좌우 반전</strong><small>장치 X축 반전</small></span><input type="checkbox" checked={selected.transform.flipped} onChange={(e)=>setSelectedBoolean("flipped",e.target.checked)}/></label><label className="toggle-row compact"><span><strong>상하 반전</strong><small>장치 Y축 반전</small></span><input type="checkbox" checked={selected.transform.flipped_v} onChange={(e)=>setSelectedBoolean("flipped_v",e.target.checked)}/></label><label className="toggle-row compact"><span><strong>3D 출력 포함</strong><small>실장 LED 효과에 포함</small></span><input type="checkbox" checked={!selected.transform.hidden} onChange={(e)=>setSelectedBoolean("hidden",!e.target.checked)}/></label></div>:<div className="empty">3D 모델에서 부품을 선택하세요.</div>}</section>

        <section className="panel effect-panel"><div className="panel-title"><Icon name="spark"/><div><span>RGB 효과</span><small>{spatialEffect?"MODEL SPACE · XYZ":"GLOBAL OUTPUT"}</small></div></div><div className="effect-body">
          <div className="pattern-heading"><span>3D MODEL SPACE</span><small>실제 XYZ 위치 기반</small></div>
          <div className="spatial-sample-grid"><button className="sample-rainbow3d" onClick={()=>void applySample("rainbow-3d")}><b>PRISM</b><span>회전하는 입체 무지개</span></button><button className="sample-cubes" onClick={()=>void applySample("cube-rain-3d")}><b>CUBES</b><span>가변 밀도 큐브 낙하</span></button><button className="sample-lightning" onClick={()=>void applySample("lightning-3d")}><b>FLASH</b><span>무작위 공간 번개</span></button><button className="sample-plasma" onClick={()=>void applySample("plasma-orbs-3d")}><b>PLASMA</b><span>공간을 떠도는 발광 구체</span></button><button className="sample-meteor" onClick={()=>void applySample("meteor-shower-3d")}><b>METEOR</b><span>대각선 유성우 궤적</span></button><button className="sample-aurora" onClick={()=>void applySample("aurora-curtain-3d")}><b>AURORA</b><span>흐르는 빛의 커튼</span></button><button className="sample-blackhole" onClick={()=>void applySample("black-hole-3d")}><b>BLACK HOLE</b><span>암흑 중심 흡적 원반</span></button><button className="sample-voxel" onClick={()=>void applySample("voxel-wave-3d")}><b>VOXEL</b><span>격자형 공간 파동</span></button><button className="sample-vortex" onClick={()=>void applySample("vortex-3d")}><b>NOVA</b><span>회오리 충격파</span></button><button className="sample-perlin" onClick={()=>void applySample("perlin-3d")}><b>PERLIN</b><span>유기적 혼합</span></button><button className="sample-wave" onClick={()=>void applySample("wave-3d")}><b>WAVE</b><span>대각 파동</span></button><button className="sample-radial" onClick={()=>void applySample("radial-3d")}><b>PULSE</b><span>공간 동심원</span></button><button className="sample-helix" onClick={()=>void applySample("helix-3d")}><b>HELIX</b><span>회전 나선</span></button></div>
          <label className="wide-field"><span>효과</span><select value={effect.name} onChange={(e)=>void commitEffect({...effect,name:e.target.value as Effect["name"]})}><option value="rainbow-3d">Prism Rainbow</option><option value="cube-rain-3d">Translucent Cube Rain</option><option value="lightning-3d">Random Storm Flash</option><option value="plasma-orbs-3d">Plasma Orbs</option><option value="meteor-shower-3d">Meteor Shower</option><option value="aurora-curtain-3d">Aurora Curtain</option><option value="black-hole-3d">Black Hole</option><option value="voxel-wave-3d">Voxel Wave</option><option value="vortex-3d">Nova Vortex</option><option value="perlin-3d">Perlin Blend</option><option value="wave-3d">Plane Wave</option><option value="radial-3d">Radial Pulse</option><option value="helix-3d">Double Helix</option></select></label>
          <div className="pattern-heading compact"><span>COLOR PRESETS</span><small>현재 효과에 즉시 적용</small></div>
          <div className="color-preset-grid">{colorPresets.map((preset)=>{const active=effect.color1.toUpperCase()===preset.color1&&effect.color2.toUpperCase()===preset.color2&&effect.background.toUpperCase()===preset.background;return <button type="button" key={preset.id} className={active?"active":""} aria-label={`${preset.label} 색상 적용`} onClick={()=>void commitEffect({...effect,color1:preset.color1,color2:preset.color2,background:preset.background})}><span className="preset-swatches"><i style={{background:preset.color1,boxShadow:`0 0 10px ${preset.color1}`}}/><i style={{background:preset.color2,boxShadow:`0 0 10px ${preset.color2}`}}/><i style={{background:preset.background}}/></span><b>{preset.label}</b></button>;})}</div>
          <div className="color-row">{["color1","color2","background"].map((key)=><label key={key}><input type="color" value={effect[key as keyof Effect] as string} onChange={(e)=>void commitEffect({...effect,[key]:e.target.value})}/><span>{key==="background"?"BG":key.slice(-1)}</span></label>)}</div>{effect.name==="cube-rain-3d"&&<label className="range-row cube-rate-row"><span>박스 생성량 <b>{effect.cube_rate??100}개/초</b></span><input aria-label="초당 큐브 생성량" type="range" min="10" max="200" step="10" value={effect.cube_rate??100} onChange={(e)=>setEffect({...effect,cube_rate:Number(e.target.value)})} onPointerUp={(e)=>void commitEffect({...effect,cube_rate:Number((e.target as HTMLInputElement).value)})} onBlur={(e)=>void commitEffect({...effect,cube_rate:Number(e.target.value)})}/></label>}{effect.name==="lightning-3d"&&<label className="range-row lightning-rate-row"><span>번개 빈도 <b>{effect.lightning_rate??48}회/분</b></span><input aria-label="분당 번개 횟수" type="range" min="6" max="120" step="6" value={effect.lightning_rate??48} onChange={(e)=>setEffect({...effect,lightning_rate:Number(e.target.value)})} onPointerUp={(e)=>void commitEffect({...effect,lightning_rate:Number((e.target as HTMLInputElement).value)})} onBlur={(e)=>void commitEffect({...effect,lightning_rate:Number(e.target.value)})}/></label>}<label className="range-row"><span>{effect.name==="lightning-3d"?"섬광 속도":"속도"} <b>{effect.speed.toFixed(1)}</b></span><input type="range" min="0" max="20" step=".5" value={effect.speed} onChange={(e)=>setEffect({...effect,speed:Number(e.target.value)})} onPointerUp={(e)=>void commitEffect({...effect,speed:Number((e.target as HTMLInputElement).value)})}/></label><label className="range-row"><span>전체 밝기 <b>{effect.brightness}%</b></span><input type="range" min="0" max="100" value={effect.brightness} onChange={(e)=>setEffect({...effect,brightness:Number(e.target.value)})} onPointerUp={(e)=>void commitEffect({...effect,brightness:Number((e.target as HTMLInputElement).value)})}/></label>
        </div></section>

        <section className="panel lcd-panel"><div className="panel-title"><Icon name="screen"/><div><span>LCD 스튜디오 · 펌프 제어</span><small>STYLE · TELEMETRY · DIRECT USB</small></div></div><div className="lcd-studio-list"><LcdProfileEditor target="thermalright" title="Thermalright TL-M10 Vision" resolution="1920×462" output={thermalOutput} probe={thermal} profile={lcdProfiles.thermalright} busy={lcdBusy} live={status?.mode==="live"} onProfile={(target,patch)=>void commitLcdProfile(target,patch)} onUpload={(target,file)=>void uploadLcd(target,file)} onGenerated={(target)=>void selectGeneratedLcd(target)} onRefresh={(target)=>void refreshLcd(target)}/><LcdProfileEditor target="hydroshift" title="Lian Li HydroShift II" resolution="480×480 ROUND" round output={hydroOutput} probe={hydro} profile={lcdProfiles.hydroshift} busy={lcdBusy} live={status?.mode==="live"} onProfile={(target,patch)=>void commitLcdProfile(target,patch)} onUpload={(target,file)=>void uploadLcd(target,file)} onGenerated={(target)=>void selectGeneratedLcd(target)} onRefresh={(target)=>void refreshLcd(target)}/></div><div className="control-grid"><label><span>펌프 <b>{controls.pump_rpm} RPM</b></span><input type="range" min="1600" max="2450" step="25" value={controls.pump_rpm} onChange={(e)=>setControls({...controls,pump_rpm:Number(e.target.value)})} onPointerUp={(e)=>void commitControls({pump_rpm:Number((e.target as HTMLInputElement).value)})} onBlur={(e)=>void commitControls({pump_rpm:Number(e.target.value)})}/></label><label><span>H2 LCD 밝기 <b>{Math.round(controls.hydro_lcd_brightness/255*100)}%</b></span><input type="range" min="0" max="255" value={controls.hydro_lcd_brightness} onChange={(e)=>setControls({...controls,hydro_lcd_brightness:Number(e.target.value)})} onPointerUp={(e)=>void commitControls({hydro_lcd_brightness:Number((e.target as HTMLInputElement).value)})} onBlur={(e)=>void commitControls({hydro_lcd_brightness:Number(e.target.value)})}/></label><label><span>H2 링 재생</span><select value={controls.hydro_ring_mode} onChange={(e)=>void commitControls({hydro_ring_mode:e.target.value as Controls["hydro_ring_mode"]})}><option value="rainbow">장치 무지개</option><option value="layout">3D 효과 색상</option></select></label><label><span>H2 회전</span><select value={controls.hydro_rotation} onChange={(e)=>void commitControls({hydro_rotation:Number(e.target.value)})}><option value="0">0°</option><option value="1">90°</option><option value="2">180°</option><option value="3">270°</option></select></label><label><span>TL-M10 회전</span><select value={controls.thermalright_rotation} onChange={(e)=>void commitControls({thermalright_rotation:Number(e.target.value)})}><option value="0">0°</option><option value="90">90°</option><option value="180">180°</option><option value="270">270°</option></select></label></div></section>
        <section className={`takeover-card ${status?.mode==="live"?"live":""}`}><Icon name={status?.mode==="live"?"refresh":"lock"}/><div><strong>{status?.mode==="live"?"Rust 실장치 제어 중":"실장치 제어 대기"}</strong><small>{status?.mode==="live"?(status?.takeover_blockers?.length?status.takeover_blockers.join(" · "):"모든 직접 백엔드 정상"):(status?.takeover_blockers?.join(" · ")||"전환 준비 완료")}</small></div><button onClick={()=>void toggleLive()} disabled={liveBusy||(!status?.takeover_ready&&status?.mode!=="live")}>{liveBusy?"WAIT":status?.mode==="live"?"RELEASE":"TAKE OVER"}</button></section>
      </aside>
    </div>
    <footer className="statusbar"><span><i/> {layout?.led_count??0} LED MODEL</span><span>RGB {status?.direct_control?.measured_fps?.toFixed(1)??"0.0"} / {status?.direct_control?.target_fps??20} FPS</span><span>DIRECT BACKENDS · {readyBackends}/5 FOUND</span><span>OTHER CONTROLLERS · {status?.other_controllers?.length??0}</span><span className="status-spacer"/><span>{saving?"SAVING…":"ALL CHANGES LOCAL"}</span></footer>
  </main>;
}
