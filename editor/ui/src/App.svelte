<script lang="ts">
  import { onMount } from "svelte";
  import BottomDrawer from "./components/BottomDrawer.svelte";
  import CommandPalette from "./components/CommandPalette.svelte";
  import DocumentArea from "./components/DocumentArea.svelte";
  import Icon from "./components/Icon.svelte";
  import ProjectDialog from "./components/ProjectDialog.svelte";
  import ResourceBrowser from "./components/ResourceBrowser.svelte";
  import SelectionInspector from "./components/SelectionInspector.svelte";
  import StatusBar from "./components/StatusBar.svelte";
  import TopToolbar from "./components/TopToolbar.svelte";
  import {
    ApiConflictError,
    bootstrap,
    buildBank,
    cancelBuild,
    closeProject,
    command,
    connectEvents,
    consumeAutomationToken,
    createProject,
    getBuild,
    openProject,
  } from "./lib/api";
  import type {
    BuildJob,
    EditorCommand,
    EditorSnapshot,
    JsonValue,
    LspDiagnostic,
    ResourceSummary,
  } from "./lib/api.generated";
  import { COMMANDS, type CommandId } from "./lib/editor/commandRegistry";
  import {
    filterResources,
    findResource,
    flattenResources,
    getResourceBreadcrumb,
  } from "./lib/editor/resources";
  import type {
    ActivityNotice,
    BrowserTab,
    BottomTab,
    DocumentView,
    EditorViewState,
    PaletteItem,
    ProjectDialogMode,
    PropertyCommitState,
  } from "./lib/editor/types";

  const VIEW_STATE_KEY = "auralia.editor.v2.view";
  const defaultViewState: EditorViewState = {
    browserTab: "objects",
    bottomTab: "problems",
    bottomCollapsed: true,
    browserCollapsed: false,
    inspectorCollapsed: false,
  };

  let snapshot: EditorSnapshot | null = null;
  let error = "";
  let busyLabel = "";
  let browserTab: BrowserTab = defaultViewState.browserTab;
  let browserQuery = "";
  let bottomTab: BottomTab = defaultViewState.bottomTab;
  let bottomCollapsed = defaultViewState.bottomCollapsed;
  let browserCollapsed = defaultViewState.browserCollapsed;
  let inspectorCollapsed = defaultViewState.inspectorCollapsed;
  let documentView: DocumentView = "compose";
  let draft: Record<string, JsonValue> = {};
  let commitState: PropertyCommitState | null = null;
  let paletteOpen = false;
  let paletteMode: "commands" | "resources" = "commands";
  let paletteQuery = "";
  let paletteItems: PaletteItem[] = [];
  let projectMenuOpen = false;
  let projectDialogOpen = false;
  let projectDialogMode: ProjectDialogMode = "open";
  let notices: ActivityNotice[] = [];
  let history: string[] = [];
  let historyIndex = -1;
  let lastEventSequence = 0;
  let socket: WebSocket | null = null;
  let alive = true;
  let propertyCommitQueue = Promise.resolve();

  $: busy = Boolean(busyLabel);
  $: selectedRow = snapshot
    ? findResource(snapshot.resources, snapshot.selected_resource)
    : null;
  $: selected = selectedRow?.resource ?? null;
  $: breadcrumb = snapshot
    ? getResourceBreadcrumb(snapshot.resources, snapshot.selected_resource)
    : [];
  $: selectedDiagnosticCount =
    selected && snapshot
      ? snapshot.diagnostics.filter((diagnostic) =>
          samePath(diagnostic.location.path, selected.path),
        ).length
      : 0;
  $: building =
    snapshot?.build_jobs.some((job) => job.status === "running") ?? false;
  $: previewAvailable = Boolean(
    snapshot?.capabilities["preview.transport"]?.status === "REAL" &&
      selected &&
      ["event", "playable"].includes(selected.kind.toLowerCase()),
  );
  $: canNavigateBack = historyIndex > 0;
  $: canNavigateForward =
    historyIndex >= 0 && historyIndex < history.length - 1;
  onMount(() => {
    restoreViewState();
    consumeAutomationToken();
    void initialize();
    const keydown = (event: KeyboardEvent) => handleGlobalKeydown(event);
    window.addEventListener("keydown", keydown);
    return () => {
      alive = false;
      socket?.close();
      window.removeEventListener("keydown", keydown);
    };
  });

  async function initialize() {
    busyLabel = "Opening project…";
    try {
      const initial = await bootstrap();
      applySnapshot(initial);
      if (initial.selected_resource) {
        history = [initial.selected_resource];
        historyIndex = 0;
      }
      addNotice(
        "success",
        "Project ready",
        `${initial.project_name} · revision ${initial.revisions.authoring}`,
      );
      socket = connectEvents((event) => {
        void applyHostEvent(event).catch((reason) => showError(reason));
      });
    } catch (reason) {
      showError(reason);
    } finally {
      busyLabel = "";
    }
  }

  function applySnapshot(next: EditorSnapshot, preserveDraft = false) {
    snapshot = next;
    if (!preserveDraft) draft = { ...next.properties };
    document.documentElement.dataset.theme = next.theme;
    if (paletteOpen) {
      paletteItems = buildPaletteItems(next, paletteMode, paletteQuery);
    }
  }

  async function refreshSnapshotPreservingDraft() {
    if (!snapshot) return;
    const previousProperties = snapshot.properties;
    const dirtyDraft = Object.fromEntries(
      Object.entries(draft).filter(
        ([property, value]) => !deepEqual(value, previousProperties[property]),
      ),
    );
    applySnapshot(await bootstrap());
    draft = { ...draft, ...dirtyDraft };
  }

  function samePath(left: string, right: string): boolean {
    return left.replaceAll("\\", "/") === right.replaceAll("\\", "/");
  }

  function addNotice(
    severity: ActivityNotice["severity"],
    title: string,
    detail: string | undefined = undefined,
    resourceId: string | undefined = undefined,
  ) {
    notices = [
      ...notices.slice(-49),
      {
        id: crypto.randomUUID(),
        time: new Intl.DateTimeFormat(undefined, {
          hour: "2-digit",
          minute: "2-digit",
          second: "2-digit",
        }).format(new Date()),
        severity,
        title,
        detail,
        resourceId,
      },
    ];
  }

  function showError(reason: unknown) {
    error = reason instanceof Error ? reason.message : String(reason);
    addNotice("error", "Action failed", error);
  }

  async function runSessionCommand(value: EditorCommand, label = "Updating…") {
    if (!snapshot || busy) return;
    busyLabel = label;
    error = "";
    try {
      const result = await command(snapshot, value);
      applySnapshot(result.snapshot);
    } catch (reason) {
      if (reason instanceof ApiConflictError) {
        applySnapshot(await bootstrap());
        addNotice(
          "warning",
          "Editor resynchronized",
          "The project revision changed before the command ran.",
        );
      }
      showError(reason);
    } finally {
      busyLabel = "";
    }
  }

  async function selectResource(
    resource: ResourceSummary,
    recordHistory = true,
  ) {
    if (!snapshot || busy || resource.id === snapshot.selected_resource) return;
    commitState = null;
    busyLabel = "Opening object…";
    error = "";
    try {
      const result = await command(snapshot, {
        type: "select_resource",
        resource_id: resource.id,
      });
      applySnapshot(result.snapshot);
      if (recordHistory) {
        history = [...history.slice(0, historyIndex + 1), resource.id];
        historyIndex = history.length - 1;
      }
    } catch (reason) {
      showError(reason);
    } finally {
      busyLabel = "";
    }
  }

  async function navigateHistory(offset: -1 | 1) {
    if (!snapshot) return;
    const nextIndex = historyIndex + offset;
    const resourceId = history[nextIndex];
    const row = findResource(snapshot.resources, resourceId);
    if (!row) return;
    await selectResource(row.resource, false);
    historyIndex = nextIndex;
  }

  function editDraft(property: string, value: JsonValue) {
    draft = { ...draft, [property]: value };
    if (commitState?.property === property && commitState.state !== "saving") {
      commitState = null;
    }
  }

  function queuePropertyCommit(property: string) {
    propertyCommitQueue = propertyCommitQueue.then(
      () => commitProperty(property),
      () => commitProperty(property),
    );
  }

  async function commitProperty(property: string) {
    if (!snapshot || !selected) return;
    const authored = snapshot.properties[property];
    const value = draft[property];
    if (deepEqual(authored, value)) {
      commitState = null;
      return;
    }
    const sourceSnapshot = snapshot;
    const sourceResourceId = selected.id;
    const valueAtCommit = value;
    const propertyCommand: EditorCommand = {
      type: "set_property",
      resource_id: sourceResourceId,
      property,
      value,
    };
    busyLabel = `Saving ${property}…`;
    error = "";
    commitState = { property, state: "previewing" };
    try {
      const preview = await command(sourceSnapshot, propertyCommand, true);
      if (!preview.preview_id || !preview.preview_hash) {
        throw new Error(
          "The Host did not return a semantic transaction preview reference.",
        );
      }
      const p4Files = preview.diagnostics
        .filter((diagnostic) =>
          diagnostic.startsWith("P4_CONFIRMATION_REQUIRED:"),
        )
        .flatMap((diagnostic) =>
          diagnostic.slice("P4_CONFIRMATION_REQUIRED:".length).split(","),
        )
        .map((path) => path.trim())
        .filter(Boolean);
      const checkout =
        p4Files.length === 0 ||
        window.confirm(
          `Check out the affected files with P4?\n\n${p4Files.join("\n")}`,
        );
      if (!checkout) {
        draft = { ...draft, [property]: authored };
        commitState = null;
        return;
      }
      commitState = { property, state: "saving" };
      const committed = await command(
        sourceSnapshot,
        propertyCommand,
        false,
        { id: preview.preview_id, hash: preview.preview_hash },
        p4Files.length > 0,
      );
      const latestDraft = { ...draft };
      const preservedDraft = Object.fromEntries(
        Object.entries(latestDraft).filter(
          ([key, entry]) =>
            (key === property && !deepEqual(entry, valueAtCommit)) ||
            (key !== property &&
              !deepEqual(entry, sourceSnapshot.properties[key])),
        ),
      );
      applySnapshot(committed.snapshot);
      draft = { ...draft, ...preservedDraft };
      commitState = { property, state: "saved" };
      addNotice(
        "success",
        `${property} saved`,
        `Authoring revision ${committed.snapshot.revisions.authoring}`,
        sourceResourceId,
      );
      window.setTimeout(() => {
        if (
          commitState?.property === property &&
          commitState.state === "saved"
        ) {
          commitState = null;
        }
      }, 1800);
    } catch (reason) {
      if (reason instanceof ApiConflictError) {
        const latest = await bootstrap();
        applySnapshot(latest, true);
        draft = { ...draft, [property]: valueAtCommit };
        commitState = {
          property,
          state: "conflict",
          message: "Source changed; your draft is preserved.",
        };
        addNotice(
          "warning",
          "Source changed during edit",
          `${property} was not overwritten.`,
          sourceResourceId,
        );
      } else {
        commitState = {
          property,
          state: "error",
          message: reason instanceof Error ? reason.message : String(reason),
        };
      }
      showError(reason);
    } finally {
      busyLabel = "";
    }
  }

  function deepEqual(
    left: JsonValue | undefined,
    right: JsonValue | undefined,
  ): boolean {
    return JSON.stringify(left) === JSON.stringify(right);
  }

  async function togglePlay() {
    if (!snapshot || !previewAvailable) return;
    await runSessionCommand(
      { type: "set_transport", playing: !snapshot.preview.playing },
      snapshot.preview.playing ? "Pausing…" : "Starting preview…",
    );
  }

  async function stopPreview() {
    if (!snapshot || !previewAvailable) return;
    await runSessionCommand(
      { type: "set_transport", playing: false, position_samples: 0 },
      "Stopping preview…",
    );
  }

  async function toggleLoop() {
    if (!snapshot || !previewAvailable) return;
    await runSessionCommand(
      {
        type: "set_loop",
        enabled: !snapshot.preview.loop_enabled,
        start_samples: snapshot.preview.loop_start_samples,
        end_samples:
          snapshot.preview.loop_end_samples ||
          snapshot.preview.duration_samples ||
          48_000,
      },
      "Updating loop…",
    );
  }

  async function undo() {
    await runSessionCommand({ type: "undo" }, "Undoing…");
  }

  async function redo() {
    await runSessionCommand({ type: "redo" }, "Redoing…");
  }

  async function toggleTheme() {
    if (!snapshot) return;
    const theme = snapshot.theme === "dark" ? "light" : "dark";
    await runSessionCommand({ type: "set_theme", theme }, "Changing theme…");
  }

  async function runBuild() {
    if (!snapshot || busy || building) return;
    busyLabel = "Starting Bank build…";
    error = "";
    bottomTab = "build";
    bottomCollapsed = false;
    saveViewState();
    try {
      const job = await buildBank(snapshot);
      upsertBuild(job);
      addNotice(
        "info",
        "Bank build started",
        `${job.bank ?? "default"} · ${job.profile}`,
      );
      void monitorBuild(job.id);
    } catch (reason) {
      showError(reason);
    } finally {
      busyLabel = "";
    }
  }

  async function monitorBuild(id: string) {
    if (!alive) return;
    try {
      const job = await getBuild(id);
      upsertBuild(job);
      if (job.status === "running") {
        window.setTimeout(() => void monitorBuild(id), 250);
      } else {
        addNotice(
          job.status === "succeeded"
            ? "success"
            : job.status === "failed"
              ? "error"
              : "warning",
          `Bank build ${job.status}`,
          job.message,
        );
      }
    } catch (reason) {
      showError(reason);
    }
  }

  async function cancelRunningBuild(id: string) {
    try {
      upsertBuild(await cancelBuild(id));
      addNotice("warning", "Build cancellation requested", id);
    } catch (reason) {
      showError(reason);
    }
  }

  function upsertBuild(job: BuildJob) {
    if (!snapshot) return;
    const jobs = snapshot.build_jobs.filter(
      (candidate) => candidate.id !== job.id,
    );
    snapshot = { ...snapshot, build_jobs: [...jobs, job] };
  }

  async function applyHostEvent(event: unknown) {
    if (!snapshot || !event || typeof event !== "object") return;
    const message = event as Record<string, unknown>;
    const sequence =
      typeof message.sequence === "number" ? message.sequence : 0;
    if (sequence && lastEventSequence && sequence !== lastEventSequence + 1) {
      await refreshSnapshotPreservingDraft();
      addNotice(
        "warning",
        "Live state resynchronized",
        "An event sequence gap was detected.",
      );
    }
    if (sequence) lastEventSequence = sequence;

    if (
      ["project_changed", "snapshot", "resync_required"].includes(
        String(message.type),
      )
    ) {
      await refreshSnapshotPreservingDraft();
      addNotice("info", "Project state refreshed");
      return;
    }
    if (
      ["build_stage", "build_completed"].includes(String(message.type)) &&
      typeof message.id === "string"
    ) {
      upsertBuild(await getBuild(message.id));
      return;
    }
    if (message.type === "external_change_detected") {
      await refreshSnapshotPreservingDraft();
      addNotice(
        "warning",
        "Source changed externally",
        "Uncommitted Inspector values were preserved.",
      );
      return;
    }
    if (message.type === "meter_frame") applyMeterFrame(message);
  }

  function applyMeterFrame(message: Record<string, unknown>) {
    if (!snapshot) return;
    snapshot = {
      ...snapshot,
      preview: {
        ...snapshot.preview,
        position_samples: numberOr(
          message.position_samples,
          snapshot.preview.position_samples,
        ),
        duration_samples: nullableNumberOr(
          message.duration_samples,
          snapshot.preview.duration_samples,
        ),
        device_state: stringOr(
          message.device_state,
          snapshot.preview.device_state,
        ),
        stale: false,
      },
      profiler: {
        ...snapshot.profiler,
        sequence: numberOr(
          message.runtime_sequence,
          snapshot.profiler.sequence,
        ),
        cpu_percent: numberOr(
          message.cpu_percent,
          snapshot.profiler.cpu_percent,
        ),
        voices: numberOr(message.logical_voices, snapshot.profiler.voices),
        physical_voices: numberOr(
          message.physical_voices,
          snapshot.profiler.physical_voices,
        ),
        xruns: numberOr(message.xruns, snapshot.profiler.xruns),
        master_peak_db: numberOr(
          message.peak_db,
          snapshot.profiler.master_peak_db,
        ),
      },
    };
  }

  function numberOr(value: unknown, fallback: number): number {
    return typeof value === "number" ? value : fallback;
  }

  function nullableNumberOr(
    value: unknown,
    fallback: number | null,
  ): number | null {
    return typeof value === "number" || value === null ? value : fallback;
  }

  function stringOr(value: unknown, fallback: string): string {
    return typeof value === "string" ? value : fallback;
  }

  function revealDiagnostic(diagnostic: LspDiagnostic) {
    if (!snapshot) return;
    const match = flattenResources(snapshot.resources).find((row) =>
      samePath(row.resource.path, diagnostic.location.path),
    );
    if (match) void selectResource(match.resource);
    bottomTab = "problems";
    bottomCollapsed = false;
    saveViewState();
  }

  function openBottom(tab: BottomTab) {
    bottomTab = tab;
    bottomCollapsed = false;
    saveViewState();
  }

  function setBrowserTab(tab: BrowserTab) {
    browserTab = tab;
    saveViewState();
  }

  function openPalette(mode: "commands" | "resources") {
    paletteMode = mode;
    paletteQuery = "";
    paletteItems = snapshot ? buildPaletteItems(snapshot, mode, "") : [];
    paletteOpen = true;
  }

  function updatePaletteQuery(query: string) {
    paletteQuery = query;
    paletteItems = snapshot
      ? buildPaletteItems(snapshot, paletteMode, query)
      : [];
  }

  function buildPaletteItems(
    currentSnapshot: EditorSnapshot,
    mode: "commands" | "resources",
    query: string,
  ): PaletteItem[] {
    if (mode === "resources") {
      return filterResources(currentSnapshot.resources, query).map((row) => ({
        id: `resource:${row.resource.id}`,
        label: row.resource.name,
        detail: `${row.kind.label} · ${row.resource.path}`,
        category: "Resource",
        keywords: [row.resource.kind, row.resource.path, row.sectionName],
        run: () => selectResource(row.resource),
      }));
    }
    return COMMANDS.filter((metadata) => metadata.palette).map((metadata) => ({
      id: metadata.id,
      label: metadata.label,
      detail: metadata.description,
      category: "Command",
      keywords: [...metadata.keywords, metadata.category],
      shortcut: displayShortcut(metadata.defaultShortcut),
      disabled: Boolean(
        metadata.capability &&
          currentSnapshot.capabilities[metadata.capability]?.status !== "REAL",
      ),
      run: () => executeCommand(metadata.id),
    }));
  }

  function displayShortcut(shortcut: string | undefined): string | undefined {
    if (!shortcut) return undefined;
    const modifier = /Mac|iPhone|iPad/.test(navigator.platform) ? "⌘" : "Ctrl";
    return shortcut.replace("Mod", modifier).replaceAll("+", " ");
  }

  async function executeCommand(id: CommandId) {
    switch (id) {
      case "app.commandPalette":
        openPalette("commands");
        break;
      case "project.quickOpen":
        openPalette("resources");
        break;
      case "project.search":
        browserCollapsed = false;
        browserTab = "search";
        saveViewState();
        break;
      case "edit.undo":
        await undo();
        break;
      case "edit.redo":
        await redo();
        break;
      case "transport.playPause":
        await togglePlay();
        break;
      case "transport.stop":
        await stopPreview();
        break;
      case "build.run":
        await runBuild();
        break;
      case "view.toggleTheme":
        await toggleTheme();
        break;
      case "view.toggleProblems":
        openBottom("problems");
        break;
      case "view.toggleBuild":
        openBottom("build");
        break;
    }
  }

  function handleGlobalKeydown(event: KeyboardEvent) {
    if (event.isComposing) return;
    const target = event.target as HTMLElement | null;
    const editing = Boolean(
      target?.closest("input, textarea, select, [contenteditable='true']"),
    );
    const key = event.key.toLowerCase();
    const mod = event.ctrlKey || event.metaKey;

    if (event.key === "Escape") {
      paletteOpen = false;
      projectMenuOpen = false;
      return;
    }
    if (mod && event.shiftKey && key === "p") {
      event.preventDefault();
      openPalette("commands");
    } else if (mod && !event.shiftKey && key === "p") {
      event.preventDefault();
      openPalette("resources");
    } else if (!editing && mod && key === "z") {
      event.preventDefault();
      void (event.shiftKey ? redo() : undo());
    } else if (!editing && event.code === "Space") {
      event.preventDefault();
      void (event.shiftKey ? stopPreview() : togglePlay());
    } else if (!editing && event.key === "F7") {
      event.preventDefault();
      void runBuild();
    } else if (!editing && event.altKey && event.key === "ArrowLeft") {
      event.preventDefault();
      void navigateHistory(-1);
    } else if (!editing && event.altKey && event.key === "ArrowRight") {
      event.preventDefault();
      void navigateHistory(1);
    }
  }

  function restoreViewState() {
    try {
      const stored = JSON.parse(
        localStorage.getItem(VIEW_STATE_KEY) ?? "null",
      ) as Partial<EditorViewState> | null;
      if (!stored) return;
      browserTab =
        stored.browserTab === "banks"
          ? "objects"
          : (stored.browserTab ?? browserTab);
      bottomTab = stored.bottomTab ?? bottomTab;
      bottomCollapsed = stored.bottomCollapsed ?? bottomCollapsed;
      browserCollapsed = stored.browserCollapsed ?? browserCollapsed;
      inspectorCollapsed = stored.inspectorCollapsed ?? inspectorCollapsed;
    } catch {
      localStorage.removeItem(VIEW_STATE_KEY);
    }
  }

  function saveViewState() {
    localStorage.setItem(
      VIEW_STATE_KEY,
      JSON.stringify({
        browserTab,
        bottomTab,
        bottomCollapsed,
        browserCollapsed,
        inspectorCollapsed,
      } satisfies EditorViewState),
    );
  }

  function showProjectDialog(mode: ProjectDialogMode) {
    projectMenuOpen = false;
    projectDialogMode = mode;
    projectDialogOpen = true;
  }

  async function openProjectPath(path: string) {
    busyLabel = "Opening project…";
    try {
      const result = await openProject(path);
      applySnapshot(result.snapshot);
      resetNavigation(result.snapshot);
      projectDialogOpen = false;
      addNotice("success", "Project opened", result.snapshot.project_name);
    } catch (reason) {
      showError(reason);
    } finally {
      busyLabel = "";
    }
  }

  async function createProjectAt(parent: string, name: string) {
    busyLabel = "Creating project…";
    try {
      const result = await createProject(parent, name);
      applySnapshot(result.snapshot);
      resetNavigation(result.snapshot);
      projectDialogOpen = false;
      addNotice("success", "Project created", result.snapshot.project_name);
    } catch (reason) {
      showError(reason);
    } finally {
      busyLabel = "";
    }
  }

  async function closeActiveProject() {
    busyLabel = "Closing project…";
    try {
      const result = await closeProject();
      applySnapshot(result.snapshot);
      resetNavigation(result.snapshot);
      projectMenuOpen = false;
      addNotice("info", "Project closed safely");
    } catch (reason) {
      showError(reason);
    } finally {
      busyLabel = "";
    }
  }

  function resetNavigation(next: EditorSnapshot) {
    history = next.selected_resource ? [next.selected_resource] : [];
    historyIndex = history.length - 1;
    documentView = "compose";
  }
</script>

<svelte:head>
  <title>{snapshot?.project_name ?? "Auralia"} — Auralia Editor</title>
</svelte:head>

<div class:busy class="app-frame" data-testid="editor-shell">
  {#if snapshot}
    <TopToolbar
      projectName={snapshot.project_name}
      preview={snapshot.preview}
      {previewAvailable}
      {busy}
      {building}
      theme={snapshot.theme}
      problemCount={snapshot.diagnostics.length}
      {canNavigateBack}
      {canNavigateForward}
      onProject={() => (projectMenuOpen = !projectMenuOpen)}
      onBack={() => void navigateHistory(-1)}
      onForward={() => void navigateHistory(1)}
      onUndo={() => void undo()}
      onRedo={() => void redo()}
      onStop={() => void stopPreview()}
      onPlay={() => void togglePlay()}
      onLoop={() => void toggleLoop()}
      onBuild={() => void runBuild()}
      onQuickOpen={() => openPalette("resources")}
      onCommands={() => openPalette("commands")}
      onTheme={() => void toggleTheme()}
      onProblems={() => openBottom("problems")}
    />

    {#if projectMenuOpen}
      <div class="project-menu" role="menu" aria-label="Project actions">
        <button
          type="button"
          role="menuitem"
          onclick={() => showProjectDialog("open")}
        >
          <Icon name="folder" size={14} />
          <span
            ><strong>Open project…</strong><small
              >Open a canonical Auralia project</small
            ></span
          >
        </button>
        <button
          type="button"
          role="menuitem"
          onclick={() => showProjectDialog("create")}
        >
          <Icon name="event" size={14} />
          <span
            ><strong>New project…</strong><small
              >Create a project from the standard scaffold</small
            ></span
          >
        </button>
        <span class="menu-separator"></span>
        <button
          type="button"
          role="menuitem"
          onclick={() => void closeActiveProject()}
        >
          <Icon name="close" size={14} />
          <span
            ><strong>Close project</strong><small>{snapshot.project_root}</small
            ></span
          >
        </button>
      </div>
    {/if}

    <div class="editor-shell">
      <section
        class:browser-hidden={browserCollapsed}
        class:inspector-hidden={inspectorCollapsed}
        class="workbench"
      >
        {#if browserCollapsed}
          <aside class="collapsed-rail browser-rail">
            <button
              type="button"
              class="rail-reveal"
              onclick={() => {
                browserCollapsed = false;
                saveViewState();
              }}
              aria-label="Show Resource Browser"
              ><Icon name="panel-left" size={14} /><span>Browser</span></button
            >
          </aside>
        {:else}
          <ResourceBrowser
            resources={snapshot.resources}
            selectedId={snapshot.selected_resource}
            diagnostics={snapshot.diagnostics}
            activeTab={browserTab}
            query={browserQuery}
            onTab={setBrowserTab}
            onQuery={(query) => (browserQuery = query)}
            onSelect={(resource) => void selectResource(resource)}
            onCollapse={() => {
              browserCollapsed = true;
              saveViewState();
            }}
          />
        {/if}

        <section class="document-stack">
          <DocumentArea
            {snapshot}
            {selected}
            {breadcrumb}
            activeView={documentView}
            {previewAvailable}
            onView={(view) => (documentView = view)}
            onPlay={() => void togglePlay()}
            onStop={() => void stopPreview()}
            onOpenProblems={() => openBottom("problems")}
          />
        </section>

        {#if inspectorCollapsed}
          <aside class="collapsed-rail inspector-rail">
            <button
              type="button"
              class="rail-reveal"
              onclick={() => {
                inspectorCollapsed = false;
                saveViewState();
              }}
              aria-label="Show Inspector"
              ><Icon name="panel-right" size={14} /><span>Inspector</span
              ></button
            >
          </aside>
        {:else}
          <SelectionInspector
            {selected}
            properties={snapshot.properties}
            {draft}
            {commitState}
            diagnostics={selectedDiagnosticCount}
            revision={snapshot.revisions.authoring}
            onDraft={editDraft}
            onCommit={queuePropertyCommit}
            onOpenDiagnostics={() => openBottom("problems")}
            onClose={() => {
              inspectorCollapsed = true;
              saveViewState();
            }}
          />
        {/if}
      </section>

      <BottomDrawer
        active={bottomTab}
        collapsed={bottomCollapsed}
        diagnostics={snapshot.diagnostics}
        buildJobs={snapshot.build_jobs}
        {snapshot}
        {notices}
        onTab={(tab) => {
          bottomTab = tab;
          saveViewState();
        }}
        onToggle={() => {
          bottomCollapsed = !bottomCollapsed;
          saveViewState();
        }}
        onBuild={() => void runBuild()}
        onCancelBuild={(id) => void cancelRunningBuild(id)}
        onRevealDiagnostic={revealDiagnostic}
      />

      <StatusBar
        {snapshot}
        {selected}
        {busyLabel}
        {browserCollapsed}
        {inspectorCollapsed}
        onToggleBrowser={() => {
          browserCollapsed = !browserCollapsed;
          saveViewState();
        }}
        onToggleInspector={() => {
          inspectorCollapsed = !inspectorCollapsed;
          saveViewState();
        }}
      />
    </div>
  {:else if error}
    <main class="editor-error" data-testid="error-state">
      <span class="state-mark error"><Icon name="error" size={28} /></span>
      <h1>Auralia Editor could not open the project</h1>
      <p>{error}</p>
      <button
        class="primary-button"
        type="button"
        onclick={() => void initialize()}>Retry</button
      >
    </main>
  {:else}
    <main class="editor-loading" data-testid="loading-state">
      <span class="brand-mark large">A</span>
      <div class="loading-pulse"><span></span><span></span><span></span></div>
      <h1>Opening Auralia project</h1>
      <p>Indexing sources, media, and authoring state…</p>
    </main>
  {/if}

  {#if snapshot && error}
    <div class="error-banner" role="alert" data-testid="error-state">
      <Icon name="error" size={14} />
      <strong>Action failed</strong>
      <span>{error}</span>
      <button
        type="button"
        onclick={() => (error = "")}
        aria-label="Dismiss error"><Icon name="close" size={13} /></button
      >
    </div>
  {/if}

  <CommandPalette
    open={paletteOpen}
    mode={paletteMode}
    query={paletteQuery}
    items={paletteItems}
    onQuery={updatePaletteQuery}
    onClose={() => (paletteOpen = false)}
  />
  <ProjectDialog
    open={projectDialogOpen}
    mode={projectDialogMode}
    {busy}
    currentPath={snapshot?.project_root ?? ""}
    onClose={() => (projectDialogOpen = false)}
    onOpen={(path) => void openProjectPath(path)}
    onCreate={(parent, name) => void createProjectAt(parent, name)}
  />
</div>
