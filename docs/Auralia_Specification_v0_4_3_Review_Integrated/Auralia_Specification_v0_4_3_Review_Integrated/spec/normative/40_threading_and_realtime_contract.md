# 40. Threading and Real-Time Contract

**Status: NORMATIVE**

## 1. Thread roles

Auralia defines four logical thread roles:

```text
Control Thread(s)
Render Thread
I/O Scheduler/Worker Thread(s)
Profiler/Callback Consumer Thread
```

The host MAY map multiple logical roles to the same OS thread except Render Thread restrictions MUST hold.

---

## 2. Render Thread

The Render Thread is the thread currently executing `auralia_runtime_render`.

While inside render:

MUST NOT:
- allocate/free general heap memory
- perform file/network I/O
- acquire blocking mutex/semaphore
- wait on condition variables
- instantiate/compile WASM modules
- load/unload Banks
- execute arbitrary host callbacks
- perform synchronous logging

MAY:
- use preallocated pools
- use lock-free queues
- read immutable Bank data
- modify render-owned runtime state
- write fixed-size profiler events to a lock-free ring

---

## 3. Public API calling rules

Unless otherwise specified:

- control APIs are thread-safe from any NON-render thread
- control APIs MUST NOT block on the Render Thread
- `auralia_runtime_render` MUST be called by at most one thread at a time
- calling control APIs recursively from a callback dispatched by Auralia is allowed if not on Render Thread

---

## 4. Command Queue

Control changes are serialized into a bounded MPSC command ring.

Configuration:

```text
command_queue_capacity >= 1024
```

Capacity is fixed after Runtime creation.

When full:

```text
API returns AURALIA_E_QUEUE_FULL
```

Rules:
- MUST NOT block
- MUST NOT overwrite old commands
- MUST NOT silently drop
- caller MAY retry later

---

## 5. Command publication

An immediate command is defined as:

> Apply at sample offset zero of the next render block that begins after the command becomes visible to the Render Thread.

A scheduled command uses absolute RuntimeSampleTime.

---

## 6. Bank loading

Bank parsing, decompression, WASM validation and media preparation MUST occur outside Render Thread.

Publishing a fully prepared Bank into the runtime occurs atomically at a render block boundary.

---

## 7. Callback delivery

Runtime/user callbacks are NEVER invoked directly on Render Thread.

Render Thread writes callback records to a bounded SPSC/MPSC callback ring.

The host calls:

```text
auralia_runtime_dispatch_callbacks()
```

on a non-render thread.

Callback overflow:
- callback ring MUST reserve capacity configured at Runtime creation
- if full, the runtime records `CALLBACK_QUEUE_OVERFLOW`
- non-critical user callbacks MAY be dropped
- lifecycle completion records MUST NOT be dropped; capacity/reuse rules are defined by the Prepared/critical-callback section below

---

## 8. Profiler ring

Profiler data may be dropped if its ring is full.
Dropping profiler data MUST NOT alter audio/control semantics.

---

## 9. Memory pools

At Runtime creation, implementation MUST preallocate or establish bounded pools for:

```text
Event Instances
Logical Voices
Physical Voices
Actions
Snapshot handles
Render graph scratch
Command records
Callback records
```

Pool exhaustion returns or records `RESOURCE_EXHAUSTED`.
The Render Thread MUST NOT grow these pools.

---

## 10. Destruction

`auralia_runtime_destroy` MUST be called when no Render Thread call is active.
Destroy is a control-thread blocking operation and may join internal I/O workers.


## Prepared instance ownership

`event_create()` allocates a control-thread-owned PreparedInstance. Before start, instance parameters and ExternalSource bindings mutate this prepared record under a non-RT control lock and do not consume CommandQueue entries.

`event_start()` atomically seals the complete prepared state and enqueues **one** StartEvent command. If the queue is full, start returns QUEUE_FULL and the instance remains Prepared/editable; no partial bind/start reaches Render Thread.

Critical lifecycle callback capacity is configurable. Handles awaiting mandatory terminal callback acknowledgement are not reused; capacity MUST be at least `max_event_instances + max_snapshot_instances + max_bank_handles`.
