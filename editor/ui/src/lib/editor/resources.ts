import type { ResourceSummary } from "../api.generated";

export type ResourceCategory =
  | "section"
  | "event"
  | "asset"
  | "music"
  | "control"
  | "routing"
  | "build"
  | "plugin"
  | "folder"
  | "unknown";

export type ResourceDocumentKind =
  | "event"
  | "audio"
  | "music"
  | "midi"
  | "mixer"
  | "bank"
  | "control"
  | "plugin"
  | "generic"
  | null;

export interface ResourceKindMetadata {
  /** Normalized, presentation-independent kind key. */
  key: string;
  label: string;
  category: ResourceCategory;
  document: ResourceDocumentKind;
  canHaveChildren: boolean;
}

export interface ResourceBreadcrumbItem {
  id: string;
  name: string;
  kind: string;
  path: string;
}

export interface FlattenedResource {
  resource: ResourceSummary;
  parentId: string | null;
  sectionId: string;
  sectionName: string;
  depth: number;
  breadcrumb: readonly ResourceBreadcrumbItem[];
  kind: ResourceKindMetadata;
  isSection: boolean;
}

export type ResourceQueryField =
  | "text"
  | "name"
  | "kind"
  | "path"
  | "section"
  | "id";

export interface ResourceQueryTerm {
  field: ResourceQueryField;
  value: string;
  excluded: boolean;
}

export interface ParsedResourceQuery {
  raw: string;
  terms: readonly ResourceQueryTerm[];
}

export interface ResourceSectionView {
  section: ResourceSummary;
  /** Matching resources grouped under this section, with ancestors retained. */
  tree: readonly ResourceSummary[];
  /** Matching rows only; section headers and ancestor-only rows are omitted. */
  matches: readonly FlattenedResource[];
  matchCount: number;
}

export interface ResourceSectionOptions {
  /** Keep zero-result sections while a query is active. */
  includeEmpty?: boolean;
}

const KNOWN_KIND_METADATA: Readonly<Record<string, ResourceKindMetadata>> = {
  section: kind("section", "Section", "section", null, true),
  folder: kind("folder", "Folder", "folder", null, true),
  workunit: kind("workunit", "Work Unit", "folder", null, true),
  event: kind("event", "Event", "event", "event", true),
  cue: kind("cue", "Event", "event", "event", true),
  audio: kind("audio", "Audio Asset", "asset", "audio", false),
  audiosource: kind("audiosource", "Audio Asset", "asset", "audio", false),
  asset: kind("asset", "Asset", "asset", "audio", false),
  music: kind("music", "Music Sequence", "music", "music", true),
  musicsequence: kind(
    "musicsequence",
    "Music Sequence",
    "music",
    "music",
    true,
  ),
  timeline: kind("timeline", "Timeline", "music", "music", true),
  midi: kind("midi", "MIDI", "music", "midi", false),
  bus: kind("bus", "Bus", "routing", "mixer", true),
  mixer: kind("mixer", "Mixer", "routing", "mixer", true),
  aux: kind("aux", "Aux Bus", "routing", "mixer", true),
  bank: kind("bank", "Bank", "build", "bank", true),
  parameter: kind("parameter", "Parameter", "control", "control", false),
  control: kind("control", "Control", "control", "control", false),
  state: kind("state", "State", "control", "control", true),
  switch: kind("switch", "Switch", "control", "control", true),
  category: kind("category", "Category", "control", "control", true),
  snapshot: kind("snapshot", "Snapshot", "control", "control", true),
  attenuation: kind("attenuation", "Attenuation", "control", "control", false),
  localization: kind(
    "localization",
    "Localization",
    "control",
    "control",
    true,
  ),
  instrument: kind("instrument", "Instrument", "plugin", "plugin", true),
  generator: kind("generator", "Generator", "plugin", "plugin", true),
  plugin: kind("plugin", "Plugin", "plugin", "plugin", false),
};

function kind(
  key: string,
  label: string,
  category: ResourceCategory,
  document: ResourceDocumentKind,
  canHaveChildren: boolean,
): ResourceKindMetadata {
  return { key, label, category, document, canHaveChildren };
}

function normalized(value: string): string {
  return value.normalize("NFKC").trim().toLocaleLowerCase();
}

function normalizedKind(value: string): string {
  return normalized(value).replace(/[\s_-]+/g, "");
}

function breadcrumbItem(resource: ResourceSummary): ResourceBreadcrumbItem {
  return {
    id: resource.id,
    name: resource.name,
    kind: resource.kind,
    path: resource.path,
  };
}

export function getResourceKindMetadata(
  kindName: string,
): ResourceKindMetadata {
  const key = normalizedKind(kindName);
  return (
    KNOWN_KIND_METADATA[key] ??
    kind(
      key || "resource",
      kindName.trim() || "Resource",
      "unknown",
      "generic",
      false,
    )
  );
}

/**
 * Flattens every resource recursively. Top-level resources are treated as
 * browser sections and are included at depth 0.
 */
export function flattenResources(
  resources: readonly ResourceSummary[],
): FlattenedResource[] {
  const flattened: FlattenedResource[] = [];

  for (const section of resources) {
    visitResource(section, null, section, 0, [], flattened);
  }

  return flattened;
}

function visitResource(
  resource: ResourceSummary,
  parentId: string | null,
  section: ResourceSummary,
  depth: number,
  ancestors: readonly ResourceBreadcrumbItem[],
  output: FlattenedResource[],
): void {
  const breadcrumb = [...ancestors, breadcrumbItem(resource)];
  output.push({
    resource,
    parentId,
    sectionId: section.id,
    sectionName: section.name,
    depth,
    breadcrumb,
    kind: getResourceKindMetadata(resource.kind),
    isSection: depth === 0,
  });

  for (const child of resource.children) {
    visitResource(child, resource.id, section, depth + 1, breadcrumb, output);
  }
}

const QUERY_FIELD_ALIASES: Readonly<Record<string, ResourceQueryField>> = {
  name: "name",
  type: "kind",
  kind: "kind",
  path: "path",
  section: "section",
  id: "id",
};

/**
 * Parses the local query subset supported by the current ResourceSummary:
 * plain text, name:, type:/kind:, path:, section:, and id:. A leading '-'
 * excludes a term. Quoted values may contain spaces.
 */
export function parseResourceQuery(query: string): ParsedResourceQuery {
  const terms: ResourceQueryTerm[] = [];
  for (const rawToken of tokenizeQuery(query)) {
    let token = rawToken;
    let excluded = false;
    if (token.startsWith("-") && token.length > 1) {
      excluded = true;
      token = token.slice(1);
    }

    const separator = token.indexOf(":");
    const possibleField =
      separator > 0 ? normalized(token.slice(0, separator)) : "";
    const field = QUERY_FIELD_ALIASES[possibleField];
    const rawValue = field ? token.slice(separator + 1) : token;
    const value = unquote(rawValue).trim();
    if (!value) continue;
    terms.push({ field: field ?? "text", value, excluded });
  }
  return { raw: query, terms };
}

function tokenizeQuery(query: string): string[] {
  return query.match(/(?:[^\s"]+:)?"[^"]*"|\S+/g) ?? [];
}

function unquote(value: string): string {
  return value.length >= 2 && value.startsWith('"') && value.endsWith('"')
    ? value.slice(1, -1)
    : value;
}

export function matchesResourceQuery(
  resource: FlattenedResource,
  query: string | ParsedResourceQuery,
): boolean {
  const parsed = typeof query === "string" ? parseResourceQuery(query) : query;
  return parsed.terms.every((term) => {
    const matched = matchesTerm(resource, term);
    return term.excluded ? !matched : matched;
  });
}

function matchesTerm(
  flattened: FlattenedResource,
  term: ResourceQueryTerm,
): boolean {
  const value = normalized(term.value);
  const resource = flattened.resource;
  switch (term.field) {
    case "name":
      return fuzzyContains(resource.name, value);
    case "kind":
      return normalizedKind(resource.kind).includes(normalizedKind(term.value));
    case "path":
      return normalized(resource.path).includes(value);
    case "section":
      return (
        fuzzyContains(flattened.sectionName, value) ||
        normalized(flattened.sectionId).includes(value)
      );
    case "id":
      return normalized(resource.id).includes(value);
    case "text": {
      const breadcrumb = flattened.breadcrumb
        .map((item) => item.name)
        .join(" ");
      return (
        fuzzyContains(resource.name, value) ||
        normalized(resource.path).includes(value) ||
        normalized(resource.kind).includes(value) ||
        normalized(resource.id).includes(value) ||
        normalized(breadcrumb).includes(value)
      );
    }
  }
}

function fuzzyContains(source: string, normalizedNeedle: string): boolean {
  const candidate = normalized(source);
  if (candidate.includes(normalizedNeedle)) return true;
  let needleIndex = 0;
  for (const character of candidate) {
    if (character === normalizedNeedle[needleIndex]) needleIndex += 1;
    if (needleIndex === normalizedNeedle.length) return true;
  }
  return false;
}

export function filterResources(
  resources: readonly ResourceSummary[],
  query: string | ParsedResourceQuery,
  options: { includeSections?: boolean } = {},
): FlattenedResource[] {
  const parsed = typeof query === "string" ? parseResourceQuery(query) : query;
  return flattenResources(resources).filter(
    (resource) =>
      (options.includeSections === true || !resource.isSection) &&
      matchesResourceQuery(resource, parsed),
  );
}

/** Builds the grouped and pruned tree model used by the Resource Browser. */
export function buildResourceSections(
  resources: readonly ResourceSummary[],
  query = "",
  options: ResourceSectionOptions = {},
): ResourceSectionView[] {
  const parsed = parseResourceQuery(query);
  const queryActive = parsed.terms.length > 0;
  const sections: ResourceSectionView[] = [];

  for (const section of resources) {
    const flattened = flattenResources([section]);
    const matches = flattened
      .filter((resource) => !resource.isSection)
      .filter((resource) => matchesResourceQuery(resource, parsed));
    if (queryActive && matches.length === 0 && options.includeEmpty !== true) {
      continue;
    }

    const matchedResources = new Set(matches.map((match) => match.resource));
    const tree = section.children
      .map((child) => pruneResourceTree(child, matchedResources, !queryActive))
      .filter((child): child is ResourceSummary => child !== null);
    sections.push({
      section,
      tree,
      matches,
      matchCount: matches.length,
    });
  }

  return sections;
}

/** Alias with a UI-oriented name for callers that prefer grouping terminology. */
export const groupResourcesBySection = buildResourceSections;

function pruneResourceTree(
  resource: ResourceSummary,
  matches: ReadonlySet<ResourceSummary>,
  includeAll: boolean,
): ResourceSummary | null {
  if (includeAll) return resource;
  const children = resource.children
    .map((child) => pruneResourceTree(child, matches, false))
    .filter((child): child is ResourceSummary => child !== null);
  if (!matches.has(resource) && children.length === 0) return null;
  return { ...resource, children };
}

export function getResourceBreadcrumb(
  resources: readonly ResourceSummary[],
  resourceId: string | null | undefined,
): readonly ResourceBreadcrumbItem[] {
  if (!resourceId) return [];
  return (
    flattenResources(resources).find(
      (resource) => resource.resource.id === resourceId,
    )?.breadcrumb ?? []
  );
}

export function findResource(
  resources: readonly ResourceSummary[],
  resourceId: string | null | undefined,
): FlattenedResource | null {
  if (!resourceId) return null;
  return (
    flattenResources(resources).find(
      (resource) => resource.resource.id === resourceId,
    ) ?? null
  );
}
