# 57. Primary References Used During Final Review

**Status: INFORMATIVE**

Research date: 2026-08-10.

## UUID

RFC 9562:
https://www.rfc-editor.org/rfc/rfc9562.html

Auralia uses UUIDv7 for newly generated AuthoringId/ProjectNamespaceId.

## Deterministic CBOR

RFC 8949:
https://www.rfc-editor.org/rfc/rfc8949.html

Auralia Structured Data v1 defines a protocol-specific deterministic CBOR profile based on RFC 8949 deterministic encoding concepts.

## WebAssembly

WebAssembly Core 3.0:
https://webassembly.github.io/spec/core/

Binary values:
https://webassembly.github.io/spec/core/binary/values.html

Auralia WASM plugins are portable WebAssembly modules; Auralia's Bank format itself intentionally uses its own fixed-width little-endian container representation.

## Cargo custom subcommands

Cargo Book:
https://doc.rust-lang.org/cargo/reference/external-tools.html

This supports the `cargo auralia ...` external-subcommand model.


## Ogg Opus

RFC 7845:
https://www.rfc-editor.org/rfc/rfc7845.html

Auralia Core `Encoding=Opus` uses a non-chained Ogg Opus logical stream for a portable, externally specified compressed media representation.
