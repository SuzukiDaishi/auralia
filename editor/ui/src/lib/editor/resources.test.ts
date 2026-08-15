import { describe, expect, it } from "vitest";
import type { ResourceSummary } from "../api.generated";
import {
  buildResourceSections,
  filterResources,
  findResource,
  flattenResources,
  getResourceBreadcrumb,
  getResourceKindMetadata,
  parseResourceQuery,
} from "./resources";

const resources: ResourceSummary[] = [
  {
    id: "nav:content",
    name: "Content",
    kind: "Section",
    path: "audio",
    children: [
      {
        id: "folder:characters",
        name: "Characters",
        kind: "Folder",
        path: "audio/characters",
        children: [
          {
            id: "resource:footstep",
            name: "Footstep_Player",
            kind: "Event",
            path: "audio/characters/footsteps.aur",
            children: [],
          },
        ],
      },
      {
        id: "resource:play-demo",
        name: "PlayDemo",
        kind: "Event",
        path: "audio/content/main.aur",
        children: [],
      },
    ],
  },
  {
    id: "nav:media",
    name: "Media",
    kind: "Section",
    path: "media",
    children: [
      {
        id: "media:demo.wav",
        name: "demo.wav",
        kind: "Audio",
        path: "media/demo.wav",
        children: [],
      },
      {
        id: "media:foot step metal.wav",
        name: "Foot Step Metal.wav",
        kind: "Audio Source",
        path: "media/sfx/Foot Step Metal.wav",
        children: [],
      },
    ],
  },
  {
    id: "nav:banks",
    name: "Banks",
    kind: "Section",
    path: "banks",
    children: [
      {
        id: "bank:main",
        name: "Main",
        kind: "Bank",
        path: "Auralia.toml",
        children: [],
      },
    ],
  },
];

describe("Resource Browser helpers", () => {
  it("flattens arbitrary resource depth with section and breadcrumb context", () => {
    const flattened = flattenResources(resources);

    expect(flattened).toHaveLength(9);
    expect(flattened.map((item) => item.resource.id)).toEqual([
      "nav:content",
      "folder:characters",
      "resource:footstep",
      "resource:play-demo",
      "nav:media",
      "media:demo.wav",
      "media:foot step metal.wav",
      "nav:banks",
      "bank:main",
    ]);
    const footstep = flattened.find(
      (item) => item.resource.id === "resource:footstep",
    );
    expect(footstep).toMatchObject({
      parentId: "folder:characters",
      sectionId: "nav:content",
      sectionName: "Content",
      depth: 2,
      isSection: false,
    });
    expect(footstep?.breadcrumb.map((item) => item.name)).toEqual([
      "Content",
      "Characters",
      "Footstep_Player",
    ]);
  });

  it("parses field aliases, quoted values, and exclusions", () => {
    expect(
      parseResourceQuery(
        'type:"Audio Source" section:Media path:"media/sfx" -name:demo',
      ).terms,
    ).toEqual([
      { field: "kind", value: "Audio Source", excluded: false },
      { field: "section", value: "Media", excluded: false },
      { field: "path", value: "media/sfx", excluded: false },
      { field: "name", value: "demo", excluded: true },
    ]);
  });

  it("filters recursively with plain, typed, path, section, id, and negative terms", () => {
    expect(
      filterResources(resources, "ftstp plyr").map((item) => item.resource.id),
    ).toEqual(["resource:footstep"]);
    expect(
      filterResources(resources, "type:event -name:demo").map(
        (item) => item.resource.id,
      ),
    ).toEqual(["resource:footstep"]);
    expect(
      filterResources(resources, 'type:"audio source" path:media/sfx').map(
        (item) => item.resource.id,
      ),
    ).toEqual(["media:foot step metal.wav"]);
    expect(
      filterResources(resources, "section:Media id:demo.wav").map(
        (item) => item.resource.id,
      ),
    ).toEqual(["media:demo.wav"]);
  });

  it("groups search results by section and retains matching ancestors", () => {
    const sections = buildResourceSections(resources, "foot");

    expect(sections.map((section) => section.section.name)).toEqual([
      "Content",
      "Media",
    ]);
    expect(sections[0].matchCount).toBe(1);
    expect(sections[0].tree).toEqual([
      expect.objectContaining({
        id: "folder:characters",
        children: [expect.objectContaining({ id: "resource:footstep" })],
      }),
    ]);
    expect(sections[1].matches.map((item) => item.resource.id)).toEqual([
      "media:foot step metal.wav",
    ]);
    expect(
      buildResourceSections(resources, "missing", { includeEmpty: true }),
    ).toHaveLength(3);
  });

  it("returns selection breadcrumbs and stable kind metadata", () => {
    expect(
      getResourceBreadcrumb(resources, "resource:footstep").map(
        (item) => item.id,
      ),
    ).toEqual(["nav:content", "folder:characters", "resource:footstep"]);
    expect(getResourceBreadcrumb(resources, "resource:missing")).toEqual([]);
    expect(findResource(resources, "bank:main")?.kind).toMatchObject({
      category: "build",
      document: "bank",
    });
    expect(getResourceKindMetadata("Audio Source")).toMatchObject({
      key: "audiosource",
      label: "Audio Asset",
      category: "asset",
      document: "audio",
    });
    expect(getResourceKindMetadata("CustomThing")).toMatchObject({
      key: "customthing",
      label: "CustomThing",
      category: "unknown",
      document: "generic",
    });
  });
});
