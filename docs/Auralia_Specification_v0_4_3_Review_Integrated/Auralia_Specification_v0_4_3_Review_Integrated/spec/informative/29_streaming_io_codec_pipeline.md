# 29. Streaming, File I/O and Codec Pipeline

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


## 1. StreamingをRuntimeの第一級Subsystemにする

Media Residency:

```text
Resident
Stream
Prefetch
OnDemand
External
```

---

## 2. Prefetch

Music/dialogueなど:

```text
prefetch 250ms
stream remainder
```

再生開始遅延を抑える。

Bankにはprefetch部分をinlineし、
stream部分を別chunk/外部mediaへ置ける。

Standalone 1-fileでもchunk random accessで可能。

---

## 3. I/O Abstraction

Runtime CoreはOS file APIを直接知らない。

```text
open(resource)
read(offset, size)
read_async(offset, size)
cancel(request)
close()
```

Host backend:

- local file
- memory
- HTTP Range
- game package
- encrypted archive
- console platform filesystem

---

## 4. Async I/O

Audio threadからreadしない。

```text
Audio Thread
 ↓ request queue
Streaming Scheduler
 ↓
I/O Worker
 ↓
Completion Queue
 ↓
Decoder
```

---

## 5. Streaming Scheduler

Priority要素:

```text
deadline
voice priority
buffer fill
media importance
distance/audibility
seek status
```

---

## 6. Starvation

状態:

```text
Healthy
LowBuffer
Starved
Recovering
```

Policy:

```text
silence
hold last
pause logical timeline
skip forward
stop
```

種類ごとに選択。

Musicはtimeline syncを優先する場合がある。

---

## 7. Decode Pipeline

```text
I/O chunk
 ↓
Compressed Ring Buffer
 ↓
Decoder
 ↓
PCM Buffer
 ↓
Resampler
 ↓
Voice
```

---

## 8. Codec Profile

Source Assetはcodecを固定しない。

Build Profile:

```text
Desktop HQ
Mobile
Web
Voice
Music
Short SFX
```

Property:

```text
codec
quality/bitrate
sample rate
channel policy
stream threshold
prefetch
seek table
normalization
```

---

## 9. Folder Inheritanceとの統合

```auralia
folder Music {
    defaults {
        media {
            residency Stream;
            codec opus;
            quality 0.8;
            prefetch 500ms;
        }
    }
}
```

Platform overrideはAuralia.toml profileで重ねる。

---

## 10. Web

HTTP Rangeを前提に:

```text
Header/TOC first
IR
prefetch
stream chunks
```

Service Worker/CDN cachingはHost Adapter領域。

---

## 11. Memory Budget

Profiler:

```text
Compressed cache
Decoded PCM
Stream buffers
Decoder states
Seek tables
```

を分離表示。

---

## 12. Bank SizeとRuntime Costを別表示

Asset list:

```text
Encoded size
Resident size
Peak decode buffer
Initial fetch
Estimated bandwidth
```

---

## 13. Seek

Music/MIDI sync用途にfast seek重要。

Codecごとにseek granularityを記録。
Loop point周辺に追加indexを生成可能。

---

## 14. Custom Codec

Plugin interfaceとして将来許可するがv0.4ではBuiltin codec中心。

Custom codecがWASMで現実的かは性能評価後に決定。