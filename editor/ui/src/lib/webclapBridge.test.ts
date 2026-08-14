import { describe, expect, it } from "vitest";
import {
  BridgeRateLimit,
  encodeParameterSnapshot,
  normalizeBridgeMessage,
} from "./webclapBridge";

describe("WebCLAP UI bridge", () => {
  it("normalizes legacy messages", () => {
    expect(normalizeBridgeMessage("ready")?.type).toBe("ready");
    expect(normalizeBridgeMessage({ set: [7, 0.5] })).toEqual({
      version: 1,
      type: "parameter_set",
      payload: { params: { "7": 0.5 } },
    });
  });

  it("normalizes native CBOR and emits a canonical parameter snapshot", () => {
    expect(
      normalizeBridgeMessage(Uint8Array.from([0x65, 0x72, 0x65, 0x61, 0x64, 0x79]).buffer),
    ).toEqual({ version: 1, type: "ready", payload: {} });
    const set = Uint8Array.from([
      0xa1, 0x63, 0x73, 0x65, 0x74, 0x82, 0x1a, 0, 0, 0, 7, 0xfb,
      0x3f, 0xe0, 0, 0, 0, 0, 0, 0,
    ]).buffer;
    expect(normalizeBridgeMessage(set)).toEqual({
      version: 1,
      type: "parameter_set",
      payload: { params: { "7": 0.5 } },
    });
    expect(normalizeBridgeMessage(encodeParameterSnapshot({ "7": 0.5 }))).toEqual({
      version: 1,
      type: "parameter_snapshot",
      payload: { params: { "7": 0.5 } },
    });
  });

  it("rejects non-finite values and limits messages", () => {
    expect(() => normalizeBridgeMessage({ set: [7, Number.NaN] })).toThrow();
    expect(() => normalizeBridgeMessage(Uint8Array.from([0x9f]).buffer)).toThrow();
    const limit = new BridgeRateLimit();
    for (let index = 0; index < 240; index += 1) expect(limit.accept(0)).toBe(true);
    expect(limit.accept(0)).toBe(false);
  });
});
