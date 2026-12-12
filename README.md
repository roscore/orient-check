# orient-check · 출력 전 방향 검사기

FDM 3D 프린터로 출력하기 **전에** 모델을 어느 방향으로 놓을지 점검하는 브라우저 도구입니다. Rust로 작성해 WebAssembly로 빌드했고, 모든 계산은 내 브라우저 안에서만 일어납니다.

STL 또는 3MF 파일을 올리면 **큰 판정 하나**(출력 가능 / 위험 / 실패 예상), **이유 하나**, **고치는 방법 하나**를 먼저 보여 주고, 그 아래에 세부 수치를 보여 줍니다. 더 나은 방향 상위 3개는 카드로 추천하며, 클릭하면 바로 적용됩니다.

> **정직한 안내** — 이 도구는 슬라이서가 아니라 **휴리스틱 사전 점검기**입니다. 삼각형 메쉬의 모양만 보고 계산하며 프린터, 필라멘트, 베드 접착력, 서포트 설정은 모릅니다. "출력 가능"이 성공을 보장하지 않고 "실패 예상"이 실패를 보장하지도 않습니다. 최종 판단은 슬라이서 미리보기와 출력 경험으로 하세요.

## 만든 이유

R28이라는 부품을 앞쪽 끝이 베드에 약 0.1 mm²만 닿은 채 49 mm 높이로 세워서 출력했다가 그 끝에서 실패했습니다. 눈으로는 알아채기 어려운 이런 방향 실수를 출력 전에 숫자로 알려 주는 것이 목표입니다. 샘플 "R28형 · 뾰족한 끝으로 선 부품"이 이 상황을 코드로 재현합니다(실제 부품 파일이 아니라 원뿔 모양의 생성 메쉬입니다).

## 기능

- STL(바이너리·ASCII)과 3MF 불러오기: 화면에 끌어다 놓거나 파일 선택. 코드로 생성한 샘플 6종(정육면체, 서 있는 막대, 납작한 판, 얇은 벽, R28형, L자 브래킷)
- WebGL2 3D 보기: 마우스와 터치로 회전, 이동, 확대/축소. 모델은 항상 베드(z = 0) 위에 놓입니다
- 방향 바꾸기: X/Y/Z ±90° 버튼, ±45° 미세 슬라이더, "이 면을 아래로"(면을 클릭)
- 판정과 네 가지 지표: 베드 접촉 면적, 전도 위험, 오버행·서포트 추정, 얇은 영역
- 후보 방향 약 400개를 평가해 상위 3개를 추천. 큰 모델(약 20만 삼각형)도 진행률을 보여 주며 화면이 멈추지 않습니다
- "A로 고정": 지금 방향을 A로 저장해 두고 나중 방향과 비교표로 비교
- "PNG 저장": 3D 화면과 판정·수치 카드를 한 장의 이미지로 저장(브라우저 안에서 만든 파일을 바로 내려받음)
- 한국어 기본, English 전환 버튼. 어두운 테마. 휴대폰에서는 아래에서 올라오는 시트 화면
- 단위는 mm. 삼각형 수, 크기(바운딩 박스), 부피를 표시합니다

## 사용법

1. **파일 열기** 버튼이나 끌어다 놓기로 STL/3MF를 엽니다. 파일이 없으면 **샘플**부터 눌러 보세요.
2. 오른쪽 패널(휴대폰에서는 아래 시트) 맨 위의 **판정 카드**를 읽습니다. 판정, 이유, 고치는 법 순서입니다. 추천이 있으면 카드 안의 **추천 1 적용** 버튼으로 바로 돌릴 수 있습니다.
3. **결과** 탭에는 세부 수치가, **방향** 탭에는 추천 방향 상위 3개와 회전 도구가, **설정** 탭에는 기준값이 있습니다.
4. 3D 화면 아래의 범례(베드 접촉 초록, 오버행 빨강, 얇은 영역 노랑)를 눌러 색 표시를 켜고 끌 수 있습니다.
5. **방향** 탭에서 90° 버튼, 슬라이더, "이 면을 아래로"로 직접 돌려 보거나 추천 카드의 **적용**을 누릅니다. "이 면을 아래로"는 버튼을 누른 뒤 모델의 면을 클릭하면 그 면이 베드에 놓이고, Esc로 취소합니다.
6. 마음에 드는 방향에서 **A로 고정**을 누르면 이후 방향과 비교표(판정, 점수, 접촉 면적, 높이, 전도 비율, 무게중심, 오버행, 서포트, 얇은 영역)를 보여 줍니다.
7. **PNG 저장**으로 결과 이미지를 내려받습니다.

화면 조작: 왼쪽 드래그 회전, 오른쪽·가운데 드래그 또는 Shift/Ctrl 드래그 이동, 휠 확대/축소. 터치는 한 손가락 회전, 두 손가락 모으기/벌리기 확대/축소입니다.

주소 끝의 해시로 시작 상태를 정할 수 있습니다: `#lang=en` (언어), `#sample=r28` (샘플: `cube` `rod` `plate` `wall` `r28` `bracket`), `#tab=orient` (`result` `orient` `settings`), `#sheet=1` (휴대폰에서 시트 펼치기). 예: `#lang=en&sample=rod&tab=orient`

**설정** 탭의 기준값: 노즐 폭 0.2 / 0.4 / 0.6 mm, 베드 접촉 허용 오차(기본 0.05 mm, 0.01–0.3), 오버행 임계각(기본 45°, 20–70°).

## 지표는 어떻게 계산하나

모델은 먼저 베드 위(가장 낮은 점이 z = 0)로 내려놓고 계산합니다. 모든 길이는 mm입니다.

### 1. 베드 접촉 면적

법선이 정확히 아래쪽에서 **10° 이내**이고 세 꼭짓점이 모두 가장 낮은 점에서 **허용 오차(기본 0.05 mm) 이내**인 삼각형의 면적을 모두 더합니다. 이 삼각형은 초록색으로 표시됩니다. 접촉 점들의 볼록 껍질이 모델의 "발자국"이 됩니다.

- 접촉이 없거나 접촉 면적이 1 mm² 미만인데 높이가 2 mm를 넘으면 **실패 예상**
- 높이가 5 mm를 넘을 때 (접촉 면적 ÷ 높이²) 가 0.003 미만이면 **위험**, 0.0005 미만이면 **실패 예상**
- 예: R28형이 뾰족한 끝으로 서면 0.10 mm², 높이 49 mm이므로 **실패 예상**

### 2. 전도 위험

- **높이 ÷ 발자국의 최소 폭**: 발자국 볼록 껍질을 감싸는 가장 좁은 띠의 폭으로 높이를 나눕니다. 8 이상이면 **위험**, 30 이상이면 **실패 예상**
- **무게중심 확인**: 무게중심을 베드에 수직으로 투영한 점이 발자국 안에 있는지 봅니다. 밖이면 **위험**(세워 둘 수 없는 자세). 안이면 넘어지기까지 기울일 수 있는 각도(= atan(여유 거리 ÷ 무게중심 높이))를 보여 줍니다
- 무게중심은 밀도가 균일하다고 가정하며 닫힌 메쉬는 부피 기준, 열린 메쉬는 면적 기준입니다

### 3. 오버행과 서포트 추정

아래를 향한 삼각형 중 수직면에서 **임계각(기본 45°)보다 더** 눕는 면을 오버행(빨강)으로 칩니다. 수평 천장은 90°, 수직 벽은 0°입니다. 오버행 삼각형마다 "그 아래의 기둥" 부피(수평 투영 면적 × 평균 높이)를 더해 서포트 부피로 추정하고, 모델 부피에 대한 백분율로 보여 줍니다. 35% 이상이면 **위험**, 300% 이상이면 **실패 예상**입니다.

한계: 모델 자신의 몸체가 아래에 있어도 기둥을 베드까지 세우므로 서포트를 **과대 추정**할 수 있습니다. 브리지(수평 다리) 구간, 서포트 접촉면의 품질, 서포트 패턴은 계산하지 않습니다.

### 4. 얇은 영역 (근사)

모델을 최대 약 100개 높이에서 수평으로 자르고, 단면의 각 선분에서 안쪽으로 **노즐 폭 길이의 짧은 광선**을 여러 개 쏩니다. 그 거리 안에서 반대편 표면을 만나면 그 벽은 노즐보다 얇다고 보고 두 삼각형을 노랑으로 표시합니다. 표면적 중 노랑의 비율이 5% 이상이면 **위험**, 50% 이상이면 **실패 예상**입니다.

한계: 이것은 **근사**입니다. XY 평면 안의 두께만 보며 층 방향(Z)의 두께, 즉 얇은 납작한 판이나 얇은 지붕은 검사하지 않습니다. 열려 있거나 자기 교차하는 메쉬에서는 오탐과 미탐이 모두 생길 수 있습니다. 슬라이서가 실제로 만드는 벽 수, 갭 채움, 압출 폭 보정과는 무관합니다.

### 최종 판정

위 항목에서 나온 문제 중 **가장 심각한 것 하나**가 판정, 이유, 고치는 법이 됩니다. 심각도가 같으면 더 근본적인 문제가 먼저입니다(베드 접촉, 전도 위험, 기반 면적 비율, 무게중심, 서포트, 얇은 영역 순). 문제가 없으면 "출력 가능"입니다. 임계값은 `src/analysis.rs` 위쪽에 상수로 모여 있습니다.

### 추천 방향

- 후보: 큰 면의 법선(최대 24개), 여섯 축 방향, 구 위의 피보나치 점 400개(약 10° 간격)
- 비용: 전도 위험, 베드 접촉, 서포트 부피, 오버행 면적, 얇은 영역, 높이, 무게중심을 가중해 합산합니다. 화면의 **점수**는 100 × exp(−0.9 × 비용)이며 높을수록 좋습니다(서 있는 막대는 약 35점)
- 4만 삼각형을 넘는 모델은 약 1만 6천 개로 줄인 복사본으로 먼저 훑고, 상위 후보 열두 개를 전체 메쉬와 얇은 영역 검사로 다시 확인합니다
- 서로 8° 이상 다른 방향만 카드로 보여 줍니다. 대칭이라 수치가 똑같은 면은 "추천 N과 같은 수치"라고 표시합니다

## 한계

- 슬라이서가 아닙니다. 층 높이, 서포트 종류, 브림/라프트, 재질, 냉각, 가속도, 베드 접착력은 모릅니다
- 가공 후 강도(층 방향 이방성), 표면 품질, 치수 정확도, 구멍/브리지 처리는 평가하지 않습니다
- 메쉬가 닫혀 있지 않으면 부피, 무게중심, 서포트 비율이 덜 정확합니다. STL은 단위 정보가 없어 mm로 간주합니다. 3MF의 단위 선언은 mm로 환산합니다
- 3MF는 build 항목, 컴포넌트(외부 모델 파트 포함), 변환 행렬을 읽으며, 압축은 저장/deflate만 지원합니다(암호화, ZIP64 제외). 모든 build 항목을 합쳐 하나의 모델로 봅니다
- 수치는 참고용입니다. 최종 결정 전에 슬라이서 미리보기를 확인하세요

## 개인정보와 네트워크

- 파일은 업로드되지 않습니다. 분석, 3D 렌더링, PNG 만들기가 모두 브라우저 안에서 일어납니다
- 실행 중 네트워크 요청이 없습니다. 분석 도구, 추적기, CDN, 외부 글꼴이 없습니다
- 페이지의 CSP는 `default-src 'none'` 에 `connect-src 'self'` 로 외부 연결을 막습니다
- PNG는 브라우저에서 만든 blob을 로컬로 내려받습니다
- 저장소에는 직접 작성한 코드와 코드로 생성한 샘플 메쉬만 있고 사용자 모델 파일은 없습니다. `bash tools/privacy_check.sh` 가 추적 파일에서 개인 정보, 사설 주소, 토큰, 외부 URL을 검사합니다

## 빌드와 개발

필요한 것: Rust(stable), `wasm32-unknown-unknown` 타깃, Trunk.

```sh
rustup target add wasm32-unknown-unknown
cargo install trunk --locked

cargo test                    # 순수 로직 단위 테스트(호스트에서 실행)
trunk serve                   # 개발 서버. 출력되는 주소 뒤에 /orient-check/ 를 붙여 엽니다
trunk build --release         # dist/ 에 배포용 결과물 생성
bash tools/privacy_check.sh   # 공개 전 점검
```

`Trunk.toml` 의 `public_url` 은 `/orient-check/` 입니다. 다른 경로에 올리려면 `trunk build --release --public-url /경로/` 로 바꿔 빌드하세요. `.github/workflows/pages.yml` 은 main 브랜치에서 테스트, 개인정보 점검, 빌드를 한 뒤 GitHub Pages 배포 액션으로 올립니다(원격 저장소에서 Pages를 직접 켜야 동작합니다).

구성: 분석 로직은 호스트에서 테스트되는 순수 모듈이고 `src/web/` 의 브라우저 코드만 wasm 대상에서 컴파일됩니다.

| 모듈 | 역할 |
| --- | --- |
| `math`, `mesh` | 벡터/행렬, 메쉬 정리(용접, 부피, 무게중심, 닫힘 판정) |
| `stl`, `zip`, `threemf`, `import` | STL, 작은 ZIP 해석기(저장/deflate), 3MF, 형식 판별 |
| `analysis`, `thin`, `search` | 접촉·전도·오버행 지표와 판정, 얇은 영역, 방향 추천 |
| `samples`, `camera`, `i18n` | 생성 샘플, 궤도 카메라, 한국어/영어 문구 |
| `web/` | DOM, WebGL2 렌더러, 입력, PNG 내보내기, 화면 갱신 |

## 라이선스

MIT. 자세한 내용은 `LICENSE` 파일을 보세요.

---

# orient-check · pre-print orientation checker

A browser tool that checks which way up a model should be placed **before** you print it on an FDM 3D printer. It is written in Rust, built to WebAssembly, and everything is computed inside your browser.

Open an STL or 3MF file and you first get **one big verdict** (Printable / Risky / Likely fail), **one reason** and **one fix**, with the detailed numbers below. The three best alternative orientations are offered as cards that apply with one click.

> **Honest fidelity** — this is a **heuristic pre-print check, not a slicer**. It only looks at the shape of the triangle mesh and knows nothing about your printer, filament, bed adhesion or support settings. "Printable" does not promise success and "Likely fail" does not promise failure. Make the final call with your slicer preview and experience.

## Why

A part called R28 was printed standing on a point that touched the bed with only about 0.1 mm², 49 mm tall, and it failed at that end. The goal is to flag this kind of mistake, which is hard to see by eye, with numbers before printing. The sample "R28-like, standing on a point" recreates the situation with generated code (a cone-shaped generated mesh, not the real part file).

## Features

- Load STL (binary and ASCII) and 3MF by drag and drop or file picker. Six samples generated by code (cube, standing rod, flat plate, thin wall, R28-like, L-bracket)
- WebGL2 view with orbit, pan and zoom by mouse and touch. The model always rests on the bed (z = 0)
- Change the orientation with X/Y/Z ±90° buttons, ±45° fine sliders, or "lay this face down" (click a face)
- A verdict plus four measurements: bed contact area, tip-over risk, overhang and support estimate, thin regions
- About 400 candidate orientations are evaluated and the top 3 recommended. Even big models (about 200k triangles) stay responsive and show progress
- "Pin as A": keep the current orientation as A and compare it with a later one in a table
- "Save PNG": the 3D view plus a verdict and numbers card as one image (a blob created in the browser and downloaded locally)
- Korean by default with an English toggle, dark theme, and a bottom sheet layout on phones
- Units are mm. Triangle count, bounding box size and volume are shown

## How to use

1. Open an STL/3MF with **Open file** or by dropping it on the page. With no file at hand, try a **Sample** first.
2. Read the **verdict card** at the top of the right panel (the bottom sheet on phones): verdict, reason, fix. When a recommendation exists, the **Apply pick 1** button in the card rotates the model straight away.
3. The **Results** tab has the details, the **Orient** tab has the top 3 recommendations and the rotation tools, and the **Settings** tab has the thresholds.
4. The legend under the 3D view (bed contact green, overhang red, thin regions yellow) toggles each colour overlay.
5. In the **Orient** tab rotate with the 90° buttons, the sliders or "lay this face down", or press **Apply** on a recommendation card. For "lay this face down" press the button, then click a face of the model; that face goes onto the bed. Esc cancels.
6. At an orientation you like, press **Pin as A**. Later orientations are then compared with it in a table (verdict, score, contact area, height, tip ratio, centre of mass, overhang, support, thin regions).
7. **Save PNG** downloads the result image.

View controls: left drag orbits, right or middle drag (or Shift/Ctrl drag) pans, the wheel zooms. On touch screens one finger orbits and pinching zooms.

The address hash sets the start state: `#lang=en` (language), `#sample=r28` (samples: `cube` `rod` `plate` `wall` `r28` `bracket`), `#tab=orient` (`result` `orient` `settings`), `#sheet=1` (open the sheet on phones). Example: `#lang=en&sample=rod&tab=orient`

Thresholds in the **Settings** tab: nozzle width 0.2 / 0.4 / 0.6 mm, bed contact tolerance (default 0.05 mm, 0.01–0.3), overhang critical angle (default 45°, 20–70°).

## How each measurement is computed

The model is first dropped onto the bed (its lowest point at z = 0). All lengths are in mm.

### 1. Bed contact area

The areas of all triangles whose normal points within **10°** of straight down and whose three vertices all lie within the **tolerance (default 0.05 mm)** of the lowest point are added up. These triangles are drawn green. The convex hull of the contact points is the part's footprint.

- No contact, or less than 1 mm² of contact while taller than 2 mm: **Likely fail**
- Taller than 5 mm and (contact area ÷ height²) below 0.003: **Risky**; below 0.0005: **Likely fail**
- Example: the R28-like part on its point has 0.10 mm² at 49 mm tall, so **Likely fail**

### 2. Tip-over risk

- **Height ÷ narrowest footprint width**: the height divided by the width of the narrowest strip that encloses the footprint hull. 8 or more is **Risky**, 30 or more is **Likely fail**
- **Centre of mass check**: is the centre of mass, projected straight down onto the bed, inside the footprint? If not, **Risky** (the pose cannot stand). If it is, the tilt angle until it tips (= atan(margin ÷ centre of mass height)) is shown
- The centre of mass assumes uniform density: volume-based for closed meshes, area-based for open ones

### 3. Overhang and support estimate

Downward-facing triangles that lean **more than the critical angle (default 45°)** away from vertical count as overhang (red). A horizontal ceiling is 90°, a vertical wall 0°. For every overhang triangle the volume of the "column below it" (horizontally projected area × mean height) is added up as the support volume and shown as a percentage of the part volume. 35% or more is **Risky**, 300% or more is **Likely fail**.

Limits: columns are drawn down to the bed even when the part's own body is underneath, so support can be **overestimated**. Bridges, the quality of the support contact surface and support patterns are not modelled.

### 4. Thin regions (an approximation)

The part is sliced horizontally at up to about 100 heights. From each segment of a cross-section, several **short rays one nozzle width long** are shot inwards. If a ray meets the opposite surface within that distance, the wall is considered thinner than the nozzle there and both triangles are drawn yellow. If 5% or more of the surface area is yellow the result is **Risky**; 50% or more is **Likely fail**.

Limits: this is an **approximation**. It only measures thickness in the XY plane. Thickness along the layer direction (Z), such as a thin flat plate or a thin roof, is not examined. Open or self-intersecting meshes can give both false positives and false negatives. It does not know how your slicer would build walls, fill gaps or compensate extrusion width.

### The final verdict

Of all the problems found, **the single most severe one** becomes the verdict, the reason and the fix. Equal severities are ordered by how fundamental they are (bed contact, tip-over, base-area ratio, centre of mass, support, thin regions). With no problem the verdict is "Printable". The thresholds are constants at the top of `src/analysis.rs`.

### Recommended orientations

- Candidates: normals of the large faces (up to 24), the six axes, and 400 Fibonacci points on the sphere (about 10° apart)
- Cost: a weighted sum of tip-over risk, bed contact, support volume, overhang area, thin regions, height and centre of mass. The on-screen **score** is 100 × exp(−0.9 × cost); higher is better (a standing rod scores about 35)
- Models above 40k triangles are first scanned on a reduced copy of about 16k triangles, then the best twelve candidates are re-checked on the full mesh including the thin-region pass
- Only orientations at least 8° apart become cards. A symmetric face with identical numbers is tagged "Same numbers as pick N"

## Limits

- It is not a slicer. It knows nothing about layer height, support type, brim/raft, material, cooling, acceleration or bed adhesion
- Strength after printing (layer anisotropy), surface quality, dimensional accuracy, holes and bridging are not evaluated
- If the mesh is not closed, volume, centre of mass and support share are less accurate. STL has no unit information and is read as mm; 3MF unit declarations are converted to mm
- 3MF import reads build items, components (including external model parts) and transforms; compression is stored/deflate only (no encryption, no ZIP64). All build items are merged into one model
- The numbers are a guide. Check your slicer preview before deciding

## Privacy and network

- Files are never uploaded. Analysis, 3D rendering and PNG creation all happen in the browser
- There are no network requests while it runs: no analytics, trackers, CDNs or external fonts
- The page's CSP uses `default-src 'none'` with `connect-src 'self'` so it cannot connect anywhere else
- The PNG is a blob made in the browser and downloaded locally
- The repository holds only original code and procedurally generated sample meshes, never user model files. `bash tools/privacy_check.sh` scans the tracked files for personal data, private addresses, tokens and external URLs

## Build and develop

You need Rust (stable), the `wasm32-unknown-unknown` target, and Trunk.

```sh
rustup target add wasm32-unknown-unknown
cargo install trunk --locked

cargo test                    # unit tests of the pure logic (run on the host)
trunk serve                   # dev server; open the printed address followed by /orient-check/
trunk build --release         # release build into dist/
bash tools/privacy_check.sh   # pre-publication check
```

`public_url` in `Trunk.toml` is `/orient-check/`. To host it under another path build with `trunk build --release --public-url /path/`. `.github/workflows/pages.yml` tests, runs the privacy check, builds and deploys with the GitHub Pages actions on the main branch (it only works once Pages is enabled in the remote repository's settings).

Layout: the analysis logic is pure modules tested on the host, and only the browser code in `src/web/` is compiled for wasm.

| Module | Role |
| --- | --- |
| `math`, `mesh` | vectors/matrices, mesh preparation (welding, volume, centre of mass, closedness) |
| `stl`, `zip`, `threemf`, `import` | STL, a small ZIP reader (stored/deflate), 3MF, format sniffing |
| `analysis`, `thin`, `search` | contact, tip-over and overhang metrics with the verdict, thin regions, orientation search |
| `samples`, `camera`, `i18n` | generated samples, orbit camera, Korean/English strings |
| `web/` | DOM, WebGL2 renderer, input, PNG export, screen updates |

## License

MIT. See the `LICENSE` file.
