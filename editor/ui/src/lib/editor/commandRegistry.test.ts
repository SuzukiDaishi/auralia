import { describe, expect, it } from "vitest";
import {
  COMMANDS,
  commandsForShortcut,
  getCommand,
  normalizeShortcut,
  searchCommands,
  shortcutFromKeyboard,
} from "./commandRegistry";

describe("Editor command registry", () => {
  it("has unique IDs and the required shared commands", () => {
    expect(new Set(COMMANDS.map((command) => command.id)).size).toBe(
      COMMANDS.length,
    );
    expect(getCommand("project.quickOpen")).toMatchObject({
      label: "Quick Open Resource",
      defaultShortcut: "Mod+P",
      effect: "session",
    });
    expect(getCommand("edit.undo").effect).toBe("authoring");
    expect(getCommand("edit.redo").effect).toBe("authoring");
    expect(getCommand("build.run")).toMatchObject({
      capability: "workspace.banks",
      effect: "build",
    });
    expect(getCommand("view.toggleTheme").requiresProject).toBe(false);
    expect(getCommand("view.toggleProblems").defaultShortcut).toBe(
      "Mod+Shift+M",
    );
  });

  it("searches label, description, ID, keywords, and fuzzy label text", () => {
    expect(searchCommands("quick")[0]?.id).toBe("project.quickOpen");
    expect(searchCommands("diagnostics")[0]?.id).toBe("view.toggleProblems");
    expect(searchCommands("abank")[0]?.id).toBe("build.run");
    expect(searchCommands("toggle theme")[0]?.id).toBe("view.toggleTheme");
    expect(searchCommands("ply ps")[0]?.id).toBe("transport.playPause");
    expect(searchCommands("no such command")).toEqual([]);
    expect(
      searchCommands("").some((command) => command.id === "app.commandPalette"),
    ).toBe(false);
  });

  it("normalizes aliases, modifier order, named keys, and primary Mod", () => {
    expect(normalizeShortcut("shift+ctrl+p")).toBe("Ctrl+Shift+P");
    expect(normalizeShortcut("Cmd+Shift+p")).toBe("Meta+Shift+P");
    expect(normalizeShortcut("primary+p", "windows")).toBe("Ctrl+P");
    expect(normalizeShortcut("Mod+P", "macos")).toBe("Meta+P");
    expect(normalizeShortcut("alt+down")).toBe("Alt+ArrowDown");
    expect(normalizeShortcut("f7")).toBe("F7");
    expect(normalizeShortcut("Ctrl+Shift")).toBeNull();
    expect(normalizeShortcut("Ctrl+A+B")).toBeNull();
  });

  it("normalizes keyboard input and resolves commands per platform", () => {
    expect(
      shortcutFromKeyboard(
        { key: "z", ctrlKey: true, shiftKey: true },
        "windows",
      ),
    ).toBe("Ctrl+Shift+Z");
    expect(shortcutFromKeyboard({ key: "Shift", shiftKey: true })).toBeNull();
    expect(
      commandsForShortcut({ key: "z", ctrlKey: true }, "windows").map(
        (command) => command.id,
      ),
    ).toEqual(["edit.undo"]);
    expect(
      commandsForShortcut(
        { key: "z", metaKey: true, shiftKey: true },
        "macos",
      ).map((command) => command.id),
    ).toEqual(["edit.redo"]);
    expect(commandsForShortcut("Ctrl+Shift+M", "windows")[0]?.id).toBe(
      "view.toggleProblems",
    );
    expect(commandsForShortcut("F7", "linux")[0]?.id).toBe("build.run");
  });
});
