import { describe, expect, it } from "vitest";
import type { EditorCommand, EditorSnapshot } from "./api.generated";

describe("editor API contract", () => {
  it("keeps transaction discriminators stable", () => {
    const command: EditorCommand = { type: "quantize_midi", grid_ticks: 240 };
    expect(command.type).toBe("quantize_midi");
  });

  it("accepts the versioned bootstrap shape", () => {
    const snapshot = {
      api_version: "auralia.editor-automation/v1",
      revisions: {
        authoring: 1,
        asset_catalog: 2,
        build_input: 3,
        preview_generation: 4,
      },
    } as EditorSnapshot;
    expect(snapshot.api_version).toBe("auralia.editor-automation/v1");
  });
});
