import { fireEvent, render, screen, within } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import type { EditorSnapshot, ResourceSummary } from "../lib/api.generated";
import DocumentArea from "./DocumentArea.svelte";
import ResourceBrowser from "./ResourceBrowser.svelte";

const eventResource: ResourceSummary = {
  id: "resource:event-play-demo",
  name: "PlayDemo",
  kind: "Event",
  path: "audio/demo.aem",
  children: [],
};

const audioResource: ResourceSummary = {
  id: "resource:audio-demo-tone",
  name: "DemoTone",
  kind: "Audio",
  path: "audio/demo.aem",
  children: [],
};

const resources: ResourceSummary[] = [
  {
    id: "nav:content",
    name: "Content",
    kind: "Section",
    path: "audio",
    children: [eventResource, audioResource],
  },
];

function snapshot(): EditorSnapshot {
  return {
    api_version: "auralia.editor-automation/v1",
    project_name: "AuthoringTest",
    project_root: "/project",
    revisions: {
      authoring: 7,
      asset_catalog: 3,
      build_input: 4,
      preview_generation: 2,
    },
    theme: "dark",
    selected_resource: eventResource.id,
    resources,
    diagnostics: [],
    plugins: [],
    midi_notes: [],
    midi_document: null,
    localization: [],
    properties: { gain_db: -3 },
    authoring_document: {
      resource_id: "1001",
      name: "PlayDemo",
      kind: "Event",
      source_path: "audio/demo.aem",
      route: ["Master"],
      nodes: [
        {
          id: "node:0",
          kind: "Sequence",
          label: "Intro sequence",
          detail: "2 children",
          weight: null,
          children: [
            {
              id: "node:1",
              kind: "AudioSource",
              label: "DemoTone",
              detail: "48 kHz · mono",
              weight: null,
              children: [],
            },
          ],
        },
      ],
      references: ["Bus Master (2001)"],
      metadata: { projected_node_count: 2 },
      capability_message:
        "Compiled Event projection is read-only; typed structural mutations are not connected",
    },
    preview: {
      playing: false,
      position_samples: 0,
      audition_mode: "Isolated",
      context: "A",
      no_audio: false,
      device_state: "ready",
      generation: 2,
      stale: false,
      duration_samples: 48_000,
      loop_enabled: false,
      loop_start_samples: 0,
      loop_end_samples: 48_000,
    },
    profiler: {
      sequence: 0,
      cpu_percent: 0,
      voices: 0,
      physical_voices: 0,
      xruns: 0,
      master_peak_db: -120,
    },
    build_jobs: [],
    p4_available: false,
    pending_work_units: [],
    feature_status: {},
    capabilities: {
      "preview.transport": {
        status: "REAL",
        disabled_reason: null,
        spec_reference: "test",
        backend_contract: "test",
      },
    },
  };
}

describe("authoring UI", () => {
  it("keeps Resource Browser selection keyed by ResourceId", async () => {
    const onSelect = vi.fn();
    render(ResourceBrowser, {
      resources,
      selectedId: eventResource.id,
      onSelect,
    });

    const tree = screen.getByTestId("resource-tree");
    const selected = within(tree).getByRole("treeitem", { name: /PlayDemo/ });
    expect(selected).toHaveAttribute("data-resource-id", eventResource.id);
    expect(selected).toHaveAttribute("aria-selected", "true");

    await fireEvent.click(selected);
    expect(onSelect).toHaveBeenCalledWith(eventResource);
  });

  it("renders the real compiled node projection in the central document", () => {
    render(DocumentArea, {
      snapshot: snapshot(),
      selected: eventResource,
      breadcrumb: [
        {
          id: "nav:content",
          name: "Content",
          kind: "Section",
          path: "audio",
        },
        {
          id: eventResource.id,
          name: eventResource.name,
          kind: eventResource.kind,
          path: eventResource.path,
        },
      ],
      activeView: "compose",
      previewAvailable: true,
    });

    const editor = screen.getByTestId("central-editor");
    expect(editor).toHaveAttribute("data-resource-id", eventResource.id);
    expect(
      within(editor).getByRole("heading", { name: "PlayDemo" }),
    ).toBeInTheDocument();
    expect(within(editor).getByText("Intro sequence")).toBeInTheDocument();
    expect(within(editor).getByText("DemoTone")).toBeInTheDocument();
    expect(within(editor).getByText("Master")).toBeInTheDocument();
    expect(within(editor).getByText("COMPILED IR")).toBeInTheDocument();
  });
});
