<div align="center">
  <img src="public/favicon.svg" width="88" alt="SpatialLume logo" />
  <h1>SpatialLume</h1>
  <p><strong>Standalone spatial RGB &amp; LCD controller powered by Rust.</strong></p>
  <p>SignalRGB와 L-Connect 없이, 실제 PC의 조명·LCD·펌프를 하나의 3D 공간에서 제어합니다.</p>

  <img alt="Rust" src="https://img.shields.io/badge/core-Rust-111827?style=flat-square&logo=rust&logoColor=white" />
  <img alt="Windows" src="https://img.shields.io/badge/platform-Windows-111827?style=flat-square&logo=windows11&logoColor=4CC9F0" />
  <img alt="20 FPS" src="https://img.shields.io/badge/output-20_FPS-111827?style=flat-square&logoColor=white" />
  <img alt="Local first" src="https://img.shields.io/badge/network-local_first-111827?style=flat-square&logoColor=white" />
</div>

<br />

![SpatialLume desktop console](artifacts/spatiallume-desktop.png)

SpatialLume는 이 PC의 실제 XYZ LED 좌표를 바탕으로 효과를 계산하고, Rust 백엔드가 USB/HID 장치와 두 LCD에 직접 출력하는 개인용 통합 컨트롤러입니다. SignalRGB에서 한 번 옮겨 온 레이아웃은 로컬 데이터로 보존되며, 실행 중 SignalRGB나 L-Connect의 설치 파일·프로세스·API에 의존하지 않습니다.

## 핵심 기능

- **실제 3D 공간 엔진** — 케이스, 팬, 스트립, 키보드와 마우스를 하나의 좌표계에서 샘플링합니다.
- **13개 공간 효과** — Prism Rainbow, Cube Rain, Random Storm, Plasma Orbs, Meteor Shower, Aurora, Black Hole, Voxel Wave, Nova Vortex, Perlin Blend, Plane Wave, Radial Pulse, Double Helix.
- **20 FPS 직접 출력** — RGB와 TL-M10 / HydroShift LCD 렌더링을 일정한 프레임 속도로 운용합니다.
- **LCD 스튜디오** — 센서, 시계, 펌프 RPM과 현재 효과를 다양한 원형·와이드 스타일로 조합합니다.
- **하드웨어 센서 연동** — Rust에서 CPU·메모리·NVIDIA GPU 상태를 읽어 LCD에 반영합니다.
- **반응형 로컬 콘솔** — 데스크톱과 모바일에서 같은 LAN 주소로 제어할 수 있습니다.
- **Windows 자동 시작** — 로그인 뒤 백엔드와 웹 콘솔을 자동으로 올리는 실행 구성을 포함합니다.

<details>
  <summary><strong>모바일 UI 보기</strong></summary>
  <br />
  <p align="center"><img src="artifacts/spatiallume-mobile.png" width="430" alt="SpatialLume mobile console" /></p>
</details>

## 이 빌드의 하드웨어

| 영역 | 장치 | 제어 범위 |
|---|---|---|
| RGB 허브 | Nollie16v3 | JONSBO 팬·스트립 채널 직접 출력 |
| 메인보드 | ASUS TUF GAMING B850M-PLUS WIFI | Aura 및 온보드/헤더 조명 |
| 입력 장치 | Logitech G715 / G502 X PLUS | 키별·영역별 HID 조명 |
| 케이스 LCD | Thermalright TL-M10 VISION | 1920 × 462 와이드 LCD, 20 FPS |
| 수냉 | Lian Li HydroShift II LCD-C 360N | 480 × 480 원형 LCD, 24 LED 펌프 링, 펌프 제어 |
| 팬·RAM 영역 | JONSBO ZB-120 / ZB-240 / ZB-360 / NF-2 | 실제 설치 방향, 미러·플립, 공유 LED 매핑 |

## 구조

```mermaid
flowchart LR
  UI["Responsive Web UI"] --> API["Rust API · :8765"]
  API --> SPACE["3D spatial engine · 20 FPS"]
  API --> LCD["LCD compositor · 20 FPS"]
  SENSOR["CPU · RAM · NVIDIA sensors"] --> LCD
  SPACE --> HUB["Nollie16v3"]
  SPACE --> AURA["ASUS Aura"]
  SPACE --> HID["Logitech HID++"]
  SPACE --> RING["HydroShift pump ring"]
  LCD --> TLM10["TL-M10 VISION"]
  LCD --> HYDRO["HydroShift round LCD"]
```

웹 UI는 레이아웃과 효과를 편집하고, Rust 백엔드는 저장된 3D 좌표에서 각 LED의 색을 계산해 장치별 프로토콜로 변환합니다. LCD 합성기도 같은 효과 색상과 로컬 센서를 공유하므로 조명과 화면이 한 장면처럼 움직입니다.

## 시작하기

### 요구 사항

- Windows 11
- Rust stable
- Node.js 22 이상과 pnpm
- 지원 장치가 USB에 연결된 상태

### 빌드 및 실행

```powershell
pnpm install
cargo build --release --manifest-path native/Cargo.toml
powershell -ExecutionPolicy Bypass -File .\start.ps1
```

실행 후 이 PC에서는 [http://localhost:3000](http://localhost:3000), 같은 로컬 네트워크에서는 `http://<PC의 IPv4>:3000`으로 접속합니다. Rust API는 `8765` 포트를 사용합니다.

### 검증

```powershell
cargo test --manifest-path native/Cargo.toml
pnpm test
```

## 로컬 설정

| 파일 | 내용 |
|---|---|
| `data/layout.json` | 3D 좌표, 크기, 회전, 미러/플립과 LED 순서 |
| `data/hardware.json` | 실제 장치와 채널 매핑 |
| `data/effect.json` | 현재 공간 효과와 색상·속도 파라미터 |
| `data/lcd-profiles.json` | 두 LCD의 스타일, 정보 항목과 강조색 |

> [!CAUTION]
> 이 저장소의 레이아웃과 장치 매핑은 특정 PC를 기준으로 만들어졌습니다. 다른 시스템에서 `--live`를 사용하기 전 VID/PID, 채널, LED 수와 LCD 해상도를 반드시 확인하세요. 동일 장치를 잡고 있는 다른 RGB/LCD 프로그램과 동시에 실행하지 마세요.

## 독립성

SignalRGB 레이아웃 가져오기는 최초 마이그레이션용 도구일 뿐입니다. 정상 운용 시 SpatialLume는 저장된 JSON 레이아웃과 자체 Rust 장치 드라이버만 사용합니다. L-Connect 역시 런타임 요구 사항이 아닙니다.

## 서드파티 고지

HydroShift LCD 전송에는 프로젝트에 고정된 TinyUZ 실행 파일을 사용합니다. 관련 라이선스와 고지는 [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md)에 정리되어 있습니다. 이 저장소 자체는 개인 하드웨어용 비공개 프로젝트이며 별도의 오픈 소스 라이선스를 부여하지 않습니다.
