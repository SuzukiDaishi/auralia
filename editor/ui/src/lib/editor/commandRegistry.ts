export type CommandId =
  | "app.commandPalette"
  | "project.quickOpen"
  | "project.search"
  | "edit.undo"
  | "edit.redo"
  | "transport.playPause"
  | "transport.stop"
  | "build.run"
  | "view.toggleTheme"
  | "view.toggleProblems"
  | "view.toggleBuild";

export type CommandCategory =
  | "application"
  | "project"
  | "edit"
  | "transport"
  | "build"
  | "view";

export type CommandEffect =
  | "none"
  | "session"
  | "authoring"
  | "runtime"
  | "build";

export type ShortcutPlatform = "generic" | "windows" | "macos" | "linux";

export interface CommandMetadata {
  id: CommandId;
  label: string;
  description: string;
  category: CommandCategory;
  keywords: readonly string[];
  defaultShortcut?: string;
  capability?: string;
  requiresProject: boolean;
  effect: CommandEffect;
  palette: boolean;
}

export interface KeyboardShortcutLike {
  key: string;
  ctrlKey?: boolean;
  metaKey?: boolean;
  altKey?: boolean;
  shiftKey?: boolean;
}

export const COMMANDS: readonly CommandMetadata[] = [
  {
    id: "app.commandPalette",
    label: "Show Command Palette",
    description: "Search and run an Auralia command.",
    category: "application",
    keywords: ["commands", "actions", "help"],
    defaultShortcut: "Mod+Shift+P",
    requiresProject: false,
    effect: "none",
    palette: false,
  },
  {
    id: "project.quickOpen",
    label: "Quick Open Resource",
    description: "Find and open an Event, Asset, Bank, or other resource.",
    category: "project",
    keywords: ["resource", "find", "go to", "browser"],
    defaultShortcut: "Mod+P",
    requiresProject: true,
    effect: "session",
    palette: true,
  },
  {
    id: "project.search",
    label: "Search Project",
    description: "Run a project-wide resource query.",
    category: "project",
    keywords: ["query", "filter", "find all"],
    defaultShortcut: "Mod+Shift+F",
    requiresProject: true,
    effect: "session",
    palette: true,
  },
  {
    id: "edit.undo",
    label: "Undo",
    description: "Undo the last authoring or session command.",
    category: "edit",
    keywords: ["revert", "history", "back"],
    defaultShortcut: "Mod+Z",
    requiresProject: true,
    effect: "authoring",
    palette: true,
  },
  {
    id: "edit.redo",
    label: "Redo",
    description: "Redo the most recently undone command.",
    category: "edit",
    keywords: ["restore", "history", "forward"],
    defaultShortcut: "Mod+Shift+Z",
    requiresProject: true,
    effect: "authoring",
    palette: true,
  },
  {
    id: "transport.playPause",
    label: "Play or Pause Audition",
    description: "Start or pause the selected audition target.",
    category: "transport",
    keywords: ["preview", "audition", "audio"],
    defaultShortcut: "Space",
    capability: "preview.transport",
    requiresProject: true,
    effect: "runtime",
    palette: true,
  },
  {
    id: "transport.stop",
    label: "Stop Audition",
    description: "Stop preview playback and return to the start.",
    category: "transport",
    keywords: ["preview", "audition", "audio", "reset"],
    defaultShortcut: "Shift+Space",
    capability: "preview.transport",
    requiresProject: true,
    effect: "runtime",
    palette: true,
  },
  {
    id: "build.run",
    label: "Build Banks",
    description: "Build the selected target, profile, and Banks.",
    category: "build",
    keywords: ["compile", "package", "abank", "artifact"],
    defaultShortcut: "F7",
    capability: "workspace.banks",
    requiresProject: true,
    effect: "build",
    palette: true,
  },
  {
    id: "view.toggleTheme",
    label: "Toggle Light or Dark Theme",
    description: "Switch the local Editor color theme.",
    category: "view",
    keywords: ["appearance", "light", "dark", "colors"],
    requiresProject: false,
    effect: "session",
    palette: true,
  },
  {
    id: "view.toggleProblems",
    label: "Toggle Problems",
    description: "Show or hide authoring and build diagnostics.",
    category: "view",
    keywords: ["diagnostics", "errors", "warnings", "drawer"],
    defaultShortcut: "Mod+Shift+M",
    requiresProject: false,
    effect: "session",
    palette: true,
  },
  {
    id: "view.toggleBuild",
    label: "Toggle Build Panel",
    description: "Show or hide build jobs and artifacts.",
    category: "view",
    keywords: ["banks", "jobs", "artifacts", "drawer"],
    requiresProject: false,
    effect: "session",
    palette: true,
  },
] as const;

const COMMAND_BY_ID: ReadonlyMap<CommandId, CommandMetadata> = new Map(
  COMMANDS.map((command) => [command.id, command] as const),
);

export function getCommand(commandId: CommandId): CommandMetadata {
  const command = COMMAND_BY_ID.get(commandId);
  if (!command) throw new Error(`Unknown Editor command: ${commandId}`);
  return command;
}

/**
 * Searches only metadata. Execution, enabled predicates, and Svelte state stay
 * outside this registry so menu, toolbar, context menu, and palette can share it.
 */
export function searchCommands(
  query: string,
  commands: readonly CommandMetadata[] = COMMANDS,
): CommandMetadata[] {
  const terms = normalizeSearch(query).split(/\s+/).filter(Boolean);
  const visible = commands.filter((command) => command.palette);
  if (terms.length === 0) return [...visible];

  return visible
    .map((command) => ({ command, score: commandSearchScore(command, terms) }))
    .filter((result) => result.score >= 0)
    .sort(
      (left, right) =>
        right.score - left.score ||
        left.command.label.localeCompare(right.command.label),
    )
    .map((result) => result.command);
}

function commandSearchScore(
  command: CommandMetadata,
  terms: readonly string[],
): number {
  const label = normalizeSearch(command.label);
  const id = normalizeSearch(command.id.replaceAll(".", " "));
  const category = normalizeSearch(command.category);
  const description = normalizeSearch(command.description);
  const keywords = normalizeSearch(command.keywords.join(" "));
  let score = 0;

  for (const term of terms) {
    if (label === term) score += 100;
    else if (label.startsWith(term)) score += 50;
    else if (label.includes(term)) score += 30;
    else if (id.includes(term)) score += 20;
    else if (keywords.includes(term)) score += 12;
    else if (description.includes(term) || category.includes(term)) score += 5;
    else if (isSubsequence(term, label)) score += 2;
    else return -1;
  }
  return score;
}

function normalizeSearch(value: string): string {
  return value.normalize("NFKC").trim().toLocaleLowerCase();
}

function isSubsequence(needle: string, source: string): boolean {
  let index = 0;
  for (const character of source) {
    if (character === needle[index]) index += 1;
    if (index === needle.length) return true;
  }
  return false;
}

const MODIFIER_ALIASES: Readonly<
  Record<string, "Mod" | "Ctrl" | "Meta" | "Alt" | "Shift">
> = {
  mod: "Mod",
  primary: "Mod",
  ctrl: "Ctrl",
  control: "Ctrl",
  "⌃": "Ctrl",
  meta: "Meta",
  cmd: "Meta",
  command: "Meta",
  "⌘": "Meta",
  alt: "Alt",
  option: "Alt",
  opt: "Alt",
  "⌥": "Alt",
  shift: "Shift",
  "⇧": "Shift",
};

const MODIFIER_ORDER = ["Mod", "Ctrl", "Meta", "Alt", "Shift"] as const;

/**
 * Returns a canonical shortcut (for example `Ctrl+Shift+P`) or null when the
 * input is incomplete/ambiguous. `Mod` remains platform-neutral unless a
 * concrete platform is supplied.
 */
export function normalizeShortcut(
  shortcut: string,
  platform: ShortcutPlatform = "generic",
): string | null {
  const rawParts = shortcut
    .split("+")
    .map((part) => part.trim())
    .filter(Boolean);
  if (rawParts.length === 0) return null;

  const modifiers = new Set<(typeof MODIFIER_ORDER)[number]>();
  let key: string | null = null;
  for (const rawPart of rawParts) {
    const alias = MODIFIER_ALIASES[rawPart.toLocaleLowerCase()];
    if (alias) {
      modifiers.add(resolveModifier(alias, platform));
      continue;
    }
    if (key !== null) return null;
    key = normalizeKey(rawPart);
  }
  if (!key) return null;

  const ordered = MODIFIER_ORDER.filter((modifier) => modifiers.has(modifier));
  return [...ordered, key].join("+");
}

function resolveModifier(
  modifier: (typeof MODIFIER_ORDER)[number],
  platform: ShortcutPlatform,
): (typeof MODIFIER_ORDER)[number] {
  if (modifier !== "Mod" || platform === "generic") return modifier;
  return platform === "macos" ? "Meta" : "Ctrl";
}

function normalizeKey(value: string): string {
  const lower = value.toLocaleLowerCase();
  const named: Readonly<Record<string, string>> = {
    esc: "Escape",
    escape: "Escape",
    return: "Enter",
    enter: "Enter",
    space: "Space",
    spacebar: "Space",
    tab: "Tab",
    backspace: "Backspace",
    delete: "Delete",
    del: "Delete",
    home: "Home",
    end: "End",
    pageup: "PageUp",
    pagedown: "PageDown",
    arrowup: "ArrowUp",
    arrowdown: "ArrowDown",
    arrowleft: "ArrowLeft",
    arrowright: "ArrowRight",
    up: "ArrowUp",
    down: "ArrowDown",
    left: "ArrowLeft",
    right: "ArrowRight",
  };
  if (named[lower]) return named[lower];
  if (/^f\d{1,2}$/.test(lower)) return lower.toUpperCase();
  return value.length === 1 ? value.toLocaleUpperCase() : value;
}

export function shortcutFromKeyboard(
  input: KeyboardShortcutLike,
  platform: ShortcutPlatform = "generic",
): string | null {
  if (isModifierKey(input.key)) return null;
  const parts: string[] = [];
  if (input.ctrlKey) parts.push("Ctrl");
  if (input.metaKey) parts.push("Meta");
  if (input.altKey) parts.push("Alt");
  if (input.shiftKey) parts.push("Shift");
  parts.push(input.key === " " ? "Space" : input.key);
  return normalizeShortcut(parts.join("+"), platform);
}

function isModifierKey(key: string): boolean {
  return ["Control", "Meta", "Alt", "Shift"].includes(key);
}

export function commandsForShortcut(
  shortcut: string | KeyboardShortcutLike,
  platform: ShortcutPlatform,
  commands: readonly CommandMetadata[] = COMMANDS,
): CommandMetadata[] {
  const normalizedInput =
    typeof shortcut === "string"
      ? normalizeShortcut(shortcut, platform)
      : shortcutFromKeyboard(shortcut, platform);
  if (!normalizedInput) return [];
  return commands.filter(
    (command) =>
      command.defaultShortcut !== undefined &&
      normalizeShortcut(command.defaultShortcut, platform) === normalizedInput,
  );
}
