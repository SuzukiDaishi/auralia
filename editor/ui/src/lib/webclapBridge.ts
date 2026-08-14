export interface BridgeMessage {
  version: 1;
  type: "ready" | "parameter_snapshot" | "parameter_set";
  payload: Record<string, unknown>;
}

const MAX_BYTES = 1024 * 1024;
const MAX_DEPTH = 32;
const MAX_ITEMS = 65_536;
const MAX_UPDATES = 4_096;

function binary(value: unknown): Uint8Array | null {
  if (value instanceof ArrayBuffer) return new Uint8Array(value);
  if (ArrayBuffer.isView(value))
    return new Uint8Array(value.buffer, value.byteOffset, value.byteLength);
  return null;
}

class CborReader {
  private offset = 0;
  private items = 0;

  constructor(private readonly bytes: Uint8Array) {}

  read(): unknown {
    const value = this.item(0);
    if (this.offset !== this.bytes.length)
      throw new Error("WebCLAP CBOR message has trailing bytes");
    return value;
  }

  private take(count: number): Uint8Array {
    if (count < 0 || this.offset + count > this.bytes.length)
      throw new Error("WebCLAP CBOR message is truncated");
    const result = this.bytes.subarray(this.offset, this.offset + count);
    this.offset += count;
    return result;
  }

  private length(info: number): number {
    if (info < 24) return info;
    const size = info === 24 ? 1 : info === 25 ? 2 : info === 26 ? 4 : 0;
    if (!size) throw new Error("WebCLAP CBOR uses an unsupported length");
    const view = new DataView(this.take(size).buffer, this.bytes.byteOffset + this.offset - size, size);
    return size === 1 ? view.getUint8(0) : size === 2 ? view.getUint16(0) : view.getUint32(0);
  }

  private item(depth: number): unknown {
    if (depth > MAX_DEPTH) throw new Error("WebCLAP UI message is too deep");
    this.items += 1;
    if (this.items > MAX_ITEMS) throw new Error("WebCLAP UI message has too many items");
    const initial = this.take(1)[0];
    const major = initial >>> 5;
    const info = initial & 31;
    if (major === 0) return this.length(info);
    if (major === 1) return -1 - this.length(info);
    if (major === 2 || major === 3) {
      const value = this.take(this.length(info));
      return major === 2 ? value.slice() : new TextDecoder("utf-8", { fatal: true }).decode(value);
    }
    if (major === 4) {
      const length = this.length(info);
      const result: unknown[] = [];
      for (let index = 0; index < length; index += 1) result.push(this.item(depth + 1));
      return result;
    }
    if (major === 5) {
      const length = this.length(info);
      const result: Record<string, unknown> = {};
      for (let index = 0; index < length; index += 1) {
        const key = this.item(depth + 1);
        if (typeof key !== "string" && typeof key !== "number")
          throw new Error("WebCLAP CBOR map key must be text or an integer");
        const name = String(key);
        if (Object.hasOwn(result, name)) throw new Error(`WebCLAP CBOR duplicate map key: ${name}`);
        result[name] = this.item(depth + 1);
      }
      return result;
    }
    if (major !== 7) throw new Error("WebCLAP CBOR type is unsupported");
    if (info === 20) return false;
    if (info === 21) return true;
    if (info === 22) return null;
    if (info === 26) {
      const value = this.take(4);
      return new DataView(value.buffer, value.byteOffset, 4).getFloat32(0);
    }
    if (info === 27) {
      const value = this.take(8);
      return new DataView(value.buffer, value.byteOffset, 8).getFloat64(0);
    }
    throw new Error("WebCLAP CBOR simple value is unsupported");
  }
}

function inspect(value: unknown, depth = 0): number {
  if (depth > MAX_DEPTH) throw new Error("WebCLAP UI message is too deep");
  if (value === null || typeof value !== "object") return 1;
  let count = 1;
  for (const item of Array.isArray(value) ? value : Object.values(value)) {
    count += inspect(item, depth + 1);
    if (count > MAX_ITEMS) throw new Error("WebCLAP UI message has too many items");
  }
  return count;
}

function numericParams(value: unknown): Record<string, number> {
  if (!value || typeof value !== "object" || Array.isArray(value))
    throw new Error("WebCLAP params must be an object");
  const entries = Object.entries(value);
  if (entries.length > MAX_UPDATES)
    throw new Error("WebCLAP UI sent too many parameter updates");
  const params: Record<string, number> = {};
  for (const [id, parameter] of entries) {
    if (!/^\d+$/.test(id) || Number(id) > 0xffff_ffff)
      throw new Error(`WebCLAP parameter id is invalid: ${id}`);
    if (typeof parameter !== "number" || !Number.isFinite(parameter))
      throw new Error(`WebCLAP parameter ${id} is not finite`);
    params[id] = parameter;
  }
  return params;
}

export function normalizeBridgeMessage(input: unknown): BridgeMessage | null {
  const bytes = binary(input);
  if (bytes && bytes.byteLength > MAX_BYTES)
    throw new Error("WebCLAP UI message exceeds 1 MiB");
  const value = bytes ? new CborReader(bytes).read() : input;
  if (!bytes) {
    const text = JSON.stringify(value);
    if (new TextEncoder().encode(text).byteLength > MAX_BYTES)
      throw new Error("WebCLAP UI message exceeds 1 MiB");
    inspect(value);
  }
  if (value === "ready") return { version: 1, type: "ready", payload: {} };
  if (!value || typeof value !== "object" || Array.isArray(value)) return null;
  const message = value as Record<string, unknown>;
  if (message.version === 1 && typeof message.type === "string") {
    if (!["ready", "parameter_snapshot", "parameter_set"].includes(message.type))
      return null;
    return {
      version: 1,
      type: message.type as BridgeMessage["type"],
      payload:
        message.payload && typeof message.payload === "object"
          ? (message.payload as Record<string, unknown>)
          : {},
    };
  }
  if ("params" in message)
    return {
      version: 1,
      type: "parameter_snapshot",
      payload: { params: numericParams(message.params) },
    };
  if (Array.isArray(message.set) && message.set.length === 2) {
    const [id, parameter] = message.set;
    const params = numericParams({ [String(id)]: parameter });
    return { version: 1, type: "parameter_set", payload: { params } };
  }
  return null;
}

function encodeLength(target: number[], major: number, value: number): void {
  if (!Number.isInteger(value) || value < 0 || value > 0xffff_ffff)
    throw new Error("WebCLAP CBOR integer is outside u32");
  if (value < 24) target.push((major << 5) | value);
  else if (value <= 0xff) target.push((major << 5) | 24, value);
  else if (value <= 0xffff) target.push((major << 5) | 25, value >>> 8, value & 0xff);
  else
    target.push(
      (major << 5) | 26,
      (value >>> 24) & 0xff,
      (value >>> 16) & 0xff,
      (value >>> 8) & 0xff,
      value & 0xff,
    );
}

function encodeText(target: number[], value: string): void {
  const bytes = new TextEncoder().encode(value);
  encodeLength(target, 3, bytes.length);
  target.push(...bytes);
}

/** Canonical native WebCLAP v1 snapshot: `{params: {u32: f64}}`. */
export function encodeParameterSnapshot(parameters: Record<string, number>): ArrayBuffer {
  const params = numericParams(parameters);
  const entries = Object.entries(params).sort(([left], [right]) => Number(left) - Number(right));
  const target: number[] = [];
  encodeLength(target, 5, 1);
  encodeText(target, "params");
  encodeLength(target, 5, entries.length);
  for (const [id, value] of entries) {
    encodeLength(target, 0, Number(id));
    target.push(0xfb);
    const bytes = new Uint8Array(8);
    new DataView(bytes.buffer).setFloat64(0, value);
    target.push(...bytes);
  }
  if (target.length > MAX_BYTES) throw new Error("WebCLAP UI message exceeds 1 MiB");
  return Uint8Array.from(target).buffer;
}

export class BridgeRateLimit {
  private samples: number[] = [];

  accept(now = performance.now()): boolean {
    this.samples = this.samples.filter((sample) => now - sample < 1000);
    if (this.samples.length >= 240) return false;
    this.samples.push(now);
    return true;
  }
}
