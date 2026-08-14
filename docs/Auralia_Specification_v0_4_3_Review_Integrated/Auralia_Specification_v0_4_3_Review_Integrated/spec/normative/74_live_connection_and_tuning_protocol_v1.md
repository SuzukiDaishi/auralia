# 74. Studio ↔ Runtime Live Connection and Tuning Protocol v1

**Status: NORMATIVE for Studio Live Extension**

Live server disabled by default in shipping. Development default is loopback-only; remote bind explicit; 128-bit random session token required.

Protocol uses binary frames: payload length, protocol_version=1, message_type, sequence, ASD1 payload. Required transport profiles: Native/engine bridge TCP; Web Runtime WebSocket binary.

States: Disconnected, Connecting, Authenticating, Syncing, Ready, Closing. Handshake exchanges Runtime ABI, ProjectNamespaceId, mounted Banks, capabilities, sample rate/block and token proof. Namespace mismatch refuses authoring connection.

Live Tuning messages are keyed by ResourceId+PropertyId, apply next render block, and are coalesced by key; Studio SHOULD transmit drag updates <=60Hz.

Commit converts selected tuning overrides to Semantic Transaction; Discard removes them. Disconnect clears that session's tuning/solo/mute/bypass by default.

Profiler/debug data is bridged from non-RT rings; Render Thread performs no socket I/O.

## Non-loopback security

Loopback TCP/WebSocket may use the random bearer token directly. Any non-loopback connection MUST use TLS/WSS or an authenticated engine/platform tunnel; plaintext remote bearer-token transport is forbidden. Token is never written to project files or capture files.
