# 30. Spatial Audio and Acoustic Scene Model

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


## 1. 基本Entity

### Emitter

```text
position
orientation
velocity
radius/spread hint
game object id
```

### Listener

```text
position
orientation
velocity
output endpoint
```

複数ListenerはCore data model上許容する。

---

## 2. Source Spatial Properties

```text
2D / 3D
distance attenuation
cone
doppler
spread
focus
air absorption
listener routing
```

---

## 3. Attenuation Asset

Reusable asset:

```text
distance -> gain
distance -> LPF
distance -> HPF
distance -> reverb send
distance -> spread
```

Folder defaultで参照可能。

---

## 4. Spatial Backend

Core Event/Voiceは特定3D rendererへ依存しない。

```text
StereoPanner
VBAP
HRTF
Ambisonics
PlatformObjectAudio
WebCLAPSpatializer
CustomNative
```

Capabilities negotiationを行う。

---

## 5. Audio Object

Spatial backendがobject audio対応なら:

```text
object position
spread
metadata
priority
```

を保持してMaster stereo mix前にbackendへ渡せる構造を予約。

---

## 6. Occlusion / Obstruction

Auraliaは音響幾何計算を必ず自前で行う必要はない。

Gameから:

```text
occlusion 0..1
obstruction 0..1
```

を渡す基本APIを提供。

Property mappingはParameter systemで行う。

---

## 7. Acoustic Scene Optional Layer

高機能backendとして:

```text
Room
Portal
Geometry
Surface
Material
```

を導入可能。

---

## 8. Room

```text
id
transform/volume
reverb bus
wall transmission
priority
```

---

## 9. Portal

```text
room A
room B
transform
extent
open ratio
```

---

## 10. Propagation

高度モード:

```text
direct path
portal path
diffraction
transmission
room wet path
```

この計算をCore必須にせず`SpatialSceneProvider`として分離する。

---

## 11. Geometry

Game engineのPhysics/Navigation geometryを直接複製しないことも選べる。

Provider API:

```text
query_paths(emitter, listener)
query_occlusion(...)
query_room(...)
```

Unreal/Unity integrationが既存scene情報から供給可能。

---

## 12. Web

Browserでも基本Emitter/Listener/HRTFは動く。

Rooms/GeometryはCPU budgetに応じてoptional。

---

## 13. Spatial Profiler

3D View:

```text
Listener
Emitters
Rooms
Portals
Direct paths
Virtual positions
Voice state
Attenuation radius
```

クリックでAuthoring sourceへjump。

---

## 14. Design Decision

Auralia Core:
- Spatial properties
- Emitter/listener
- attenuation
- backend interface

Auralia Spatial Scene:
- rooms
- portals
- diffraction/reflection
- optional module

と分ける。