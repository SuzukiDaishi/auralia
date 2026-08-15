import type {
  BuildJob,
  EditorSnapshot,
  JsonValue,
  LspDiagnostic,
  ResourceSummary,
} from "../api.generated";

export type BrowserTab = "objects" | "assets" | "banks" | "search";
export type BottomTab =
  | "problems"
  | "build"
  | "profiler"
  | "meter"
  | "activity";
export type ProjectDialogMode = "open" | "create";
export type DocumentView =
  | "compose"
  | "properties"
  | "waveform"
  | "timeline"
  | "test"
  | "references"
  | "summary";

export interface ActivityNotice {
  id: string;
  time: string;
  severity: "info" | "success" | "warning" | "error";
  title: string;
  detail?: string;
  resourceId?: string;
}

export interface PropertyCommitState {
  property: string;
  state: "idle" | "previewing" | "saving" | "saved" | "conflict" | "error";
  message?: string;
}

export interface PaletteItem {
  id: string;
  label: string;
  detail?: string;
  category: "Command" | "Resource";
  keywords?: string[];
  shortcut?: string;
  disabled?: boolean;
  run: () => void | Promise<void>;
}

export interface EditorViewState {
  browserTab: BrowserTab;
  bottomTab: BottomTab;
  bottomCollapsed: boolean;
  browserCollapsed: boolean;
  inspectorCollapsed: boolean;
}

export interface ResourceWithContext {
  resource: ResourceSummary;
  parents: ResourceSummary[];
  depth: number;
}

export interface InspectorProps {
  snapshot: EditorSnapshot;
  selected: ResourceSummary | null;
  draft: Record<string, JsonValue>;
  commitState: PropertyCommitState | null;
  onDraft: (property: string, value: JsonValue) => void;
  onCommit: (property: string) => void | Promise<void>;
}

export interface BottomDrawerProps {
  active: BottomTab;
  collapsed: boolean;
  diagnostics: LspDiagnostic[];
  buildJobs: BuildJob[];
  snapshot: EditorSnapshot;
  notices: ActivityNotice[];
}
