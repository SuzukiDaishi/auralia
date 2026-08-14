# 68. Attenuation and Audibility Curve Contract v1

**Status: NORMATIVE**

AttenuationTable body: `records[]` with ResourceId, min/max distance in integer millimeters, Gain/LPF/HPF/Spread/ReverbSend/PriorityOffset curves and optional Cone.

Curve points are strictly increasing `[distance_mm,value]`; interpolation Linear or Step; outside clamps endpoints. Gain curve is required for 3D attenuation. Missing LPF=20kHz, HPF=0Hz, reverb offset=0dB, priority offset=0.

For voice scoring, Gain values are also stored/evaluated in signed Q8 dB. Between two points:

```text
gain_q8 = y0 + round_half_away_from_zero((d-x0)*(y1-y0)/(x1-x0))
```

using at least signed 64-bit arithmetic.

Cone: enabled, inner/outer angle in milli-degrees, outer gain dB, outer LPF Hz. `0<=inner<=outer<=360000`, linear interpolation between angles.

Studio must expose gain curve, optional filter/spread/send/priority curves, distance scrub and 3D audition.
