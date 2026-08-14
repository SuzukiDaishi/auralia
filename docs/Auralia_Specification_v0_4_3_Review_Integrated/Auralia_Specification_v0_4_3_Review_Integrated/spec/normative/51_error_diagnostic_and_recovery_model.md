# 51. Error, Diagnostic and Recovery Model

**Status: NORMATIVE**

## 1. Three severity classes

```text
Error
Warning
Info
```

Runtime errors also classify:

```text
Recoverable
InstanceFatal
RuntimeFatal
```

---

## 2. Recoverable examples

- missing optional callback consumer
- profiler overflow
- streaming transient starvation
- WASM effect fault with bypass
- external source fallback used

Rendering continues.

---

## 3. InstanceFatal

- media decode unrecoverable for required source
- missing required external source with Fail policy
- instrument plugin fault with no fallback

Affected instance/voice stops.
Runtime continues.

---

## 4. RuntimeFatal

Only invariant/corruption cases:
- internal table corruption after validated publication
- allocator/pool invariant violation
- impossible handle generation corruption

On RuntimeFatal:
- current render output MUST be zero-filled
- runtime enters Faulted state
- subsequent render calls return INTERNAL_ERROR and output silence
- host must destroy/recreate runtime

---

## 5. Diagnostic record

Required fields:

```text
severity
code u32
runtime_sample_time
ResourceId optional
RuntimeHandle optional
AuthoringId optional in debug build
message template id
numeric context fields
```

Free-form strings are optional and non-RT generated.

---

## 6. Build diagnostics

Compiler diagnostic:
- stable code string e.g. `AUR1007`
- source span
- AuthoringId when available
- severity
- fix-it edits optional

---

## 7. No silent fallback

Required semantic failures MUST generate a diagnostic.
Fallback behavior must be explicitly specified by property/policy.

---

## 8. Logging

Render Thread writes only fixed-size diagnostic records.
Human-readable formatting occurs later.

---

## 9. Error compatibility

New runtime versions may add error codes.
Unknown negative result to wrapper must be surfaced numerically rather than mapped to success.
