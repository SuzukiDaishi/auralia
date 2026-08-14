# 53. Spatial Render and Output Contract v1

**Status: NORMATIVE**

Runtime v1 returns channel-bed output only; direct object-audio export is FUTURE.

Canonical coordinates are right-handed:

```text
+X right
+Y up
-Z forward
meters
```

+Z is backward. Orientation quaternion is `(x,y,z,w)` from canonical local axes to world. Adapters MUST convert Unity/Unreal/etc axis/handedness explicitly.

Core evaluates AttenuationTable Gain/filter/control curves. Spatial panner/HRTF backend handles direction rendering and MUST NOT reapply distance gain.

Occlusion/obstruction are normalized controls. Rooms/Portals/geometry propagation are FUTURE.
