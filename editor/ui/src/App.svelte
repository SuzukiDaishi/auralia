<script lang="ts">
  import { onMount } from "svelte";
  import {
    bootstrap,
    ApiConflictError,
    buildBank,
    getBuild,
    command,
    connectEvents,
    consumeAutomationToken,
    openProject,
    createProject,
    closeProject,
  } from "./lib/api";
  import type {
    EditorCommand,
    EditorSnapshot,
    JsonValue,
    PluginDescriptor,
    ResourceSummary,
  } from "./lib/api.generated";
  import {
    BridgeRateLimit,
    encodeParameterSnapshot,
    normalizeBridgeMessage,
  } from "./lib/webclapBridge";

  const workspaces = [
    "Content",
    "Mixer",
    "Controls",
    "States",
    "Switches",
    "Categories",
    "Snapshots",
    "Localization",
    "Banks",
    "Timeline",
    "Spatial",
  ];
  const bottomPanels = [
    "Profiler",
    "Build",
    "Console",
    "Source",
    "AI",
    "P4",
    "Bank Size",
  ];
  const enabledBottomPanels = new Set(["Build", "Console"]);
  let snapshot: EditorSnapshot | null = null;
  let error = "",
    busy = false,
    activeWorkspace = "Content",
    activeBottom = "Console";
  let activeContentTab = "Event Structure",
    search = "",
    previewResult = "";
  let selectedPlugin: PluginDescriptor | null = null;
  let selectedPluginId = "";
  let inspectorDraft: Record<string, JsonValue> = {};
  let pendingPropertyPreview: {
    id: string;
    hash: string;
    command: EditorCommand;
    p4Files: string[];
  } | null = null;
  let paletteOpen = false,
    paletteQuery = "",
    bottomCollapsed = false;
  let consoleLines = ["Editor Host connecting…"];
  let webclapFrame: HTMLIFrameElement | null = null;
  let lastEventSequence = 0;
  const webclapRateLimit = new BridgeRateLimit();

  $: selectedResource = snapshot?.selected_resource
    ? findResource(snapshot.resources, snapshot.selected_resource)
    : null;
  $: selectedName = selectedResource?.name ?? "No selection";
  $: filteredPlugins =
    snapshot?.plugins.filter((p) =>
      `${p.name} ${p.kind}`.toLowerCase().includes(search.toLowerCase()),
    ) ?? [];
  $: selectedPlugin =
    snapshot?.plugins.find((plugin) => plugin.id === selectedPluginId) ??
    snapshot?.plugins.find((plugin) => plugin.has_ui) ??
    snapshot?.plugins[0] ??
    null;
  $: paletteCommands = [
    ...workspaces.filter(
      (name) =>
        snapshot?.capabilities[`workspace.${name.toLowerCase()}`]?.status ===
        "REAL",
    ).map((name) => ({
      name: `Open ${name}`,
      action: () => (activeWorkspace = name),
    })),
    { name: "Build all Banks", action: runBuild },
    { name: "Toggle theme", action: toggleTheme },
  ].filter((item) =>
    item.name.toLowerCase().includes(paletteQuery.toLowerCase()),
  );

  onMount(() => {
    let socket: WebSocket | null = null;
    void (async () => {
      consumeAutomationToken();
      try {
        snapshot = await bootstrap();
        inspectorDraft = { ...snapshot.properties };
        selectedPluginId =
          snapshot.plugins.find((plugin) => plugin.has_ui)?.id ??
          snapshot.plugins[0]?.id ??
          "";
        document.documentElement.dataset.theme = snapshot.theme;
        consoleLines = [
          `Opened ${snapshot.project_name}`,
          `${snapshot.plugins.length} WebCLAP bundles verified`,
        ];
        socket = connectEvents((event) => {
          void applyHostEvent(event).catch((reason) => {
            error = reason instanceof Error ? reason.message : String(reason);
          });
        });
      } catch (reason) {
        error = reason instanceof Error ? reason.message : String(reason);
      }
    })();
    return () => socket?.close();
  });

  onMount(() => {
    const key = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement;
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
        event.preventDefault();
        paletteOpen = true;
      }
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "z") {
        event.preventDefault();
        void send({ type: event.shiftKey ? "redo" : "undo" });
      }
      if (
        event.code === "Space" &&
        !["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName)
      ) {
        event.preventDefault();
        void togglePlay();
      }
      if (event.key === "Escape") paletteOpen = false;
    };
    const message = (event: MessageEvent) => {
      if (!selectedPlugin?.ui_url || !webclapFrame) return;
      if (
        event.origin !== new URL(selectedPlugin.ui_url).origin ||
        event.source !== webclapFrame.contentWindow
      )
        return;
      try {
        if (!webclapRateLimit.accept()) throw new Error("WebCLAP UI rate limit exceeded");
        const normalized = normalizeBridgeMessage(event.data);
        if (!normalized) {
          consoleLines = [
            ...consoleLines.slice(-30),
            `WebCLAP UI warning · unknown message from ${selectedPlugin.name}`,
          ];
          return;
        }
        if (normalized.type === "parameter_set") {
          consoleLines = [
            ...consoleLines.slice(-30),
            "WebCLAP authoring is disabled until the Preview Runtime handshake is active",
          ];
        } else if (normalized.type === "ready") {
          const parameters = Object.fromEntries(
            selectedPlugin.parameters.map((parameter) => [
              String(parameter.id),
              parameter.default,
            ]),
          );
          const payload = encodeParameterSnapshot(parameters);
          webclapFrame.contentWindow?.postMessage(
            payload,
            new URL(selectedPlugin.ui_url).origin,
            [payload],
          );
        }
        consoleLines = [
          ...consoleLines.slice(-30),
          `WebCLAP UI ${normalized.type} · revision ${snapshot?.revisions.authoring ?? 0}`,
        ];
      } catch (reason) {
        error = reason instanceof Error ? reason.message : String(reason);
      }
    };
    window.addEventListener("keydown", key);
    window.addEventListener("message", message);
    return () => {
      window.removeEventListener("keydown", key);
      window.removeEventListener("message", message);
    };
  });

  async function send(value: EditorCommand, preview = false) {
    if (!snapshot) return;
    busy = true;
    error = "";
    try {
      const result = await command(snapshot, value, preview);
      if (preview)
        previewResult = `${result.affected_work_units.length} Work Unit(s) · validation passed`;
      else {
        snapshot = result.snapshot;
        inspectorDraft = { ...snapshot.properties };
        consoleLines = [
          ...consoleLines,
          `Applied ${value.type} · revision ${snapshot.revisions.authoring}`,
        ];
      }
    } catch (reason) {
      if (reason instanceof ApiConflictError) {
        snapshot = await bootstrap();
        inspectorDraft = { ...snapshot.properties };
      }
      error = reason instanceof Error ? reason.message : String(reason);
    } finally {
      busy = false;
    }
  }
  async function applyHostEvent(event: unknown) {
    if (!event || typeof event !== "object") return;
    const message = event as Record<string, unknown>;
    const sequence = typeof message.sequence === "number" ? message.sequence : 0;
    if (sequence && lastEventSequence && sequence !== lastEventSequence + 1) {
      snapshot = await bootstrap();
      inspectorDraft = { ...snapshot.properties };
      consoleLines = [...consoleLines.slice(-30), "Event gap detected; snapshot resynchronized"];
    }
    if (sequence) lastEventSequence = sequence;
    if (message.type === "project_changed" || message.type === "snapshot" || message.type === "resync_required") {
      snapshot = await bootstrap();
      inspectorDraft = { ...snapshot.properties };
    } else if (
      (message.type === "build_stage" || message.type === "build_completed") &&
      typeof message.id === "string"
    ) {
      const job = await getBuild(message.id);
      if (snapshot) {
        const jobs = snapshot.build_jobs.filter((candidate) => candidate.id !== job.id);
        snapshot = { ...snapshot, build_jobs: [...jobs, job] };
      }
    } else if (message.type === "external_change_detected") {
      error = "Project changed externally; the pending draft was preserved. Preview again after reviewing the source.";
    } else if (message.type === "meter_frame" && snapshot) {
      snapshot = {
        ...snapshot,
        preview: {
          ...snapshot.preview,
          position_samples:
            typeof message.position_samples === "number"
              ? message.position_samples
              : snapshot.preview.position_samples,
          duration_samples:
            typeof message.duration_samples === "number"
              ? message.duration_samples
              : snapshot.preview.duration_samples,
          device_state:
            typeof message.device_state === "string"
              ? message.device_state
              : snapshot.preview.device_state,
          stale: false,
        },
        profiler: {
          ...snapshot.profiler,
          sequence:
            typeof message.runtime_sequence === "number"
              ? message.runtime_sequence
              : snapshot.profiler.sequence,
          cpu_percent:
            typeof message.cpu_percent === "number"
              ? message.cpu_percent
              : snapshot.profiler.cpu_percent,
          voices:
            typeof message.logical_voices === "number"
              ? message.logical_voices
              : snapshot.profiler.voices,
          physical_voices:
            typeof message.physical_voices === "number"
              ? message.physical_voices
              : snapshot.profiler.physical_voices,
          xruns:
            typeof message.xruns === "number"
              ? message.xruns
              : snapshot.profiler.xruns,
          master_peak_db:
            typeof message.peak_db === "number"
              ? message.peak_db
              : snapshot.profiler.master_peak_db,
        },
      };
    }
    consoleLines = [
      ...consoleLines.slice(-30),
      `Host event: ${JSON.stringify(event)}`,
    ];
  }
  async function selectResource(resource: ResourceSummary) {
    pendingPropertyPreview = null;
    previewResult = "";
    await send({ type: "select_resource", resource_id: resource.id });
  }
  function findResource(
    resources: ResourceSummary[],
    id: string,
  ): ResourceSummary | null {
    for (const resource of resources) {
      if (resource.id === id) return resource;
      const child = findResource(resource.children, id);
      if (child) return child;
    }
    return null;
  }
  function workspaceEnabled(name: string): boolean {
    return snapshot?.capabilities[`workspace.${name.toLowerCase()}`]?.status === "REAL";
  }
  function formatSamples(samples: number): string {
    const milliseconds = Math.floor((samples / 48_000) * 1000);
    const minutes = Math.floor(milliseconds / 60_000);
    const seconds = Math.floor((milliseconds % 60_000) / 1000);
    return `${String(minutes).padStart(2, "0")}:${String(seconds).padStart(2, "0")}.${String(milliseconds % 1000).padStart(3, "0")}`;
  }
  async function togglePlay() {
    if (snapshot)
      await send({ type: "set_transport", playing: !snapshot.preview.playing });
  }
  async function toggleLoop() {
    if (!snapshot) return;
    await send({
      type: "set_loop",
      enabled: !snapshot.preview.loop_enabled,
      start_samples: snapshot.preview.loop_start_samples,
      end_samples:
        snapshot.preview.loop_end_samples ||
        snapshot.preview.duration_samples ||
        Math.max(48_000, snapshot.preview.position_samples + 48_000),
    });
  }
  async function applyProperties(preview: boolean) {
    if (!snapshot) return;
    const value: EditorCommand = {
      type: "set_properties",
      resource_id: snapshot.selected_resource ?? "selection",
      properties: inspectorDraft,
    };
    busy = true;
    error = "";
    try {
      if (preview) {
        const result = await command(snapshot, value, true);
        if (!result.preview_id || !result.preview_hash)
          throw new Error("Host did not return a transaction preview reference");
        pendingPropertyPreview = {
          id: result.preview_id,
          hash: result.preview_hash,
          command: value,
          p4Files: result.diagnostics
            .filter((diagnostic) => diagnostic.startsWith("P4_CONFIRMATION_REQUIRED:"))
            .flatMap((diagnostic) =>
              diagnostic
                .slice("P4_CONFIRMATION_REQUIRED:".length)
                .split(",")
                .map((path) => path.trim())
                .filter(Boolean),
            ),
        };
        previewResult = `${result.source_diffs.length} file diff(s) · ${result.affected_work_units.length} Work Unit(s) · validation passed`;
      } else {
        if (!pendingPropertyPreview)
          throw new Error("Preview is required before Apply");
        const p4Checkout =
          pendingPropertyPreview.p4Files.length === 0 ||
          window.confirm(
            `Check out these existing files with P4 before Apply?\n\n${pendingPropertyPreview.p4Files.join("\n")}`,
          );
        if (!p4Checkout) return;
        const result = await command(
          snapshot,
          pendingPropertyPreview.command,
          false,
          { id: pendingPropertyPreview.id, hash: pendingPropertyPreview.hash },
          pendingPropertyPreview.p4Files.length > 0,
        );
        snapshot = result.snapshot;
        inspectorDraft = { ...snapshot.properties };
        pendingPropertyPreview = null;
        previewResult = "";
        consoleLines = [
          ...consoleLines,
          `Committed semantic transaction · revision ${snapshot.revisions.authoring}`,
        ];
      }
    } catch (reason) {
      error = reason instanceof Error ? reason.message : String(reason);
    } finally {
      busy = false;
    }
  }
  async function runBuild() {
    busy = true;
    try {
      if (!snapshot) throw new Error("No project is open");
      const job = await buildBank(snapshot);
      consoleLines = [...consoleLines, job.message];
      snapshot = await bootstrap();
      activeBottom = "Build";
      bottomCollapsed = false;
      void monitorBuild(job.id);
    } catch (reason) {
      error = reason instanceof Error ? reason.message : String(reason);
    } finally {
      busy = false;
    }
  }
  async function monitorBuild(id: string) {
    try {
      const job = await getBuild(id);
      if (snapshot) {
        const jobs = snapshot.build_jobs.filter((candidate) => candidate.id !== id);
        snapshot = { ...snapshot, build_jobs: [...jobs, job] };
      }
      if (job.status === "running") {
        window.setTimeout(() => void monitorBuild(id), 150);
      } else {
        consoleLines = [...consoleLines, `${job.status}: ${job.message}`];
      }
    } catch (reason) {
      error = reason instanceof Error ? reason.message : String(reason);
    }
  }
  async function toggleTheme() {
    if (!snapshot) return;
    const theme = snapshot.theme === "dark" ? "light" : "dark";
    await send({ type: "set_theme", theme });
    document.documentElement.dataset.theme = theme;
  }
  async function chooseProject() {
    const path = window.prompt("Canonical project directory (Cargo.toml + Auralia.toml)");
    if (!path) return;
    busy = true;
    error = "";
    try {
      const result = await openProject(path);
      snapshot = result.snapshot;
      inspectorDraft = { ...snapshot.properties };
      consoleLines = [...consoleLines.slice(-30), `Opened ${snapshot.project_name}`];
    } catch (reason) {
      error = reason instanceof Error ? reason.message : String(reason);
    } finally {
      busy = false;
    }
  }
  async function makeProject() {
    const parent = window.prompt("Parent directory for the new project");
    if (!parent) return;
    const name = window.prompt("Project name");
    if (!name) return;
    busy = true;
    error = "";
    try {
      const result = await createProject(parent, name);
      snapshot = result.snapshot;
      inspectorDraft = { ...snapshot.properties };
      consoleLines = [...consoleLines.slice(-30), `Created ${snapshot.project_name}`];
    } catch (reason) {
      error = reason instanceof Error ? reason.message : String(reason);
    } finally {
      busy = false;
    }
  }
  async function closeActiveProject() {
    busy = true;
    error = "";
    try {
      const result = await closeProject();
      snapshot = result.snapshot;
      inspectorDraft = {};
      consoleLines = [...consoleLines.slice(-30), "Project closed safely"];
    } catch (reason) {
      error = reason instanceof Error ? reason.message : String(reason);
    } finally {
      busy = false;
    }
  }
</script>

<svelte:head
  ><title>{snapshot?.project_name ?? "Auralia"} — Auralia Studio</title></svelte:head
>
<div class="app-shell" class:busy data-testid="editor-shell">
  <header class="topbar" aria-label="Transport and project toolbar">
    <button class="brand" data-testid="app-brand"
      ><span>A</span><b>Auralia</b><small>STUDIO</small></button
    >
    <button on:click={chooseProject} disabled={busy}>Open</button>
    <button on:click={makeProject} disabled={busy}>New</button>
    <button on:click={closeActiveProject} disabled={busy || !snapshot?.project_root}>Close</button>
    <div class="transport" role="group" aria-label="Preview transport">
      <button
        data-testid="transport-stop"
        disabled={snapshot?.capabilities["preview.transport"]?.status !== "REAL"}
        title={snapshot?.preview.device_state ?? "Preview Runtime unavailable"}
        on:click={() =>
          send({ type: "set_transport", playing: false, position_samples: 0 })}
        >■</button
      >
      <button
        class:active={snapshot?.preview.playing}
        data-testid="transport-play"
        disabled={snapshot?.capabilities["preview.transport"]?.status !== "REAL"}
        title={snapshot?.preview.device_state ?? "Preview Runtime unavailable"}
        on:click={togglePlay}>{snapshot?.preview.playing ? "Ⅱ" : "▶"}</button
      ><button
        class:active={snapshot?.preview.loop_enabled}
        disabled={snapshot?.capabilities["preview.transport"]?.status !== "REAL"}
        title="Toggle the Preview Runtime half-open loop range"
        on:click={toggleLoop}>↻</button
      ><code>{snapshot ? formatSamples(snapshot.preview.position_samples) : "Runtime offline"}</code>
    </div>
    <label
      >Target<select data-testid="target-select" disabled title="Target selection is disabled until build request profiles are queried"
        ><option>Windows · x64</option><option>Web · WASM</option></select
      ></label
    >
    <label
      >Profile<select data-testid="profile-select" disabled title="Profile selection is disabled until build profiles are queried"
        ><option>desktop</option><option>web</option><option>release</option
        ></select
      ></label
    >
    <button
      class="primary"
      data-testid="build-button"
      on:click={runBuild}
      disabled={busy}>Build Banks</button
    >
    <span class="status-pill"><i></i>Live Disabled</span><span
      class="status-pill"
      class:warning={!snapshot?.p4_available}
      >P4 {snapshot?.p4_available ? "Ready" : "Offline"}</span
    >
    <div class="global-search">
      <span>⌕</span><input
        bind:value={search}
        data-testid="global-search"
        placeholder="Search resources…"
      /><kbd>Ctrl K</kbd>
    </div>
    <button data-testid="theme-toggle" on:click={toggleTheme}
      >{snapshot?.theme === "light" ? "☾" : "☼"}</button
    >
  </header>
  {#if error}<div class="error-banner" role="alert" data-testid="error-state">
      <b>Action failed</b><span>{error}</span><button
        on:click={() => (error = "")}>×</button
      >
    </div>{/if}
  {#if !snapshot && !error}
    <main class="loading-state" data-testid="loading-state">
      <div class="loader"></div>
      <h1>Opening Auralia project</h1>
      <p>Indexing Work Units, media, Banks, and WebCLAP bundles…</p>
    </main>
  {:else if snapshot}
    <div class="studio-grid" class:bottom-collapsed={bottomCollapsed}>
      <aside class="navigator" aria-label="Project navigation">
        <div class="pane-title"><span>PROJECT</span><button>‹</button></div>
        <nav>
          {#each workspaces as workspace}<button
              class:active={activeWorkspace === workspace}
              data-testid={`nav-${workspace.toLowerCase()}`}
              disabled={!workspaceEnabled(workspace)}
              title={workspaceEnabled(workspace)
                ? `Open ${workspace}`
                : snapshot.capabilities[`workspace.${workspace.toLowerCase()}`]?.disabled_reason ??
                  `${workspace} is disabled until its source → Runtime/Bank vertical slice passes`}
              on:click={() => (activeWorkspace = workspace)}
              ><i>{workspace[0]}</i><span>{workspace}</span
              >{#if workspace === "Content"}<em
                  >{snapshot.resources[0]?.children.length ?? 0}</em
                >{/if}</button
            >{/each}
        </nav>
        <div class="tree-heading">
          <span>WORK UNITS</span><button>＋</button>
        </div>
        <div class="resource-tree" role="tree" data-testid="resource-tree">
          {#each snapshot.resources as section}<div>
              <b>⌄ {section.name}</b>{#each section.children as resource}<button
                  role="treeitem"
                  aria-selected={snapshot.selected_resource === resource.id}
                  class:selected={snapshot.selected_resource === resource.id}
                  data-resource-id={resource.id}
                  on:click={() => selectResource(resource)}
                  ><i class={`dot ${resource.kind.toLowerCase()}`}></i><span
                    >{resource.name}</span
                  ><small>{resource.kind}</small></button
                >{/each}
            </div>{/each}
        </div>
        <footer>⑂ main <span>{snapshot.revisions.authoring} rev</span></footer>
      </aside>

      <main class="editor-area" data-testid="central-editor">
        <div class="tab-strip">
          <button class="active">◆ {activeWorkspace}<i></i></button><span
          ></span><button>▦</button><button>•••</button>
        </div>
        <section
          class="editor-content"
          data-testid={`editor-${activeWorkspace.toLowerCase()}`}
        >
          <div class="editor-heading">
            <div>
              <small>{activeWorkspace.toUpperCase()} / {selectedName}</small>
              <h1>
                {activeWorkspace === "Content" ? selectedName : activeWorkspace}
              </h1>
            </div>
            <div class="segmented">
              {#each ["Isolated", "Game-Accurate"] as mode}<button
                  class:active={snapshot.preview.audition_mode === mode}
                  disabled
                  title="Audition context is disabled until Preview Runtime M5"
                  on:click={() =>
                    send({
                      type: "set_audition",
                      mode,
                      context: snapshot!.preview.context,
                    })}>{mode}</button
                >{/each}
            </div>
            <div class="segmented compact">
              {#each ["A", "B"] as context}<button
                  class:active={snapshot.preview.context === context}
                  disabled
                  title="A/B context is disabled until Preview Runtime M5"
                  on:click={() =>
                    send({
                      type: "set_audition",
                      mode: snapshot!.preview.audition_mode,
                      context,
                    })}>{context}</button
                >{/each}
            </div>
          </div>

          {#if activeWorkspace === "Localization"}
            <div class="matrix-wrap" data-testid="localization-matrix">
              <table>
                <thead><tr><th>Locale</th><th>Fallback</th><th>Logical ResourceId</th><th>Localized ResourceId</th></tr></thead>
                <tbody>
                  {#each snapshot.localization as table}
                    {#each Object.entries(table.entries) as [logical, localized]}
                      <tr><th>{table.locale}</th><td>{table.fallback ?? "—"}</td><td><code>{logical}</code></td><td><code>{localized}</code></td></tr>
                    {/each}
                  {/each}
                </tbody>
              </table>
              {#if !snapshot.localization.length}<p class="empty-panel">No localization declarations are present in the compiled source.</p>{/if}
              <p>Values are compiled from source, emitted as a Bank LocalizationTable, and resolved by the Runtime fallback chain captured per event.</p>
            </div>
          {:else if activeWorkspace === "Content"}
            <div class="subtabs">
              {#each ["Event Structure", "Property Matrix", "Waveform", "References"] as tab}<button
                  class:active={activeContentTab === tab}
                  disabled={tab === "Waveform" || tab === "References"}
                  title={tab === "Waveform" || tab === "References"
                    ? `${tab} is disabled until M7/M3`
                    : `Open ${tab}`}
                  on:click={() => (activeContentTab = tab)}>{tab}</button
                >{/each}
            </div>
            {#if activeContentTab === "Property Matrix"}
              <div class="matrix-wrap" data-testid="property-matrix">
                <table>
                  <thead><tr><th>Resource</th><th>Property</th><th>Local source value</th></tr></thead>
                  <tbody>
                    {#each Object.entries(inspectorDraft) as [property, value]}
                      <tr><th>{selectedName}</th><td>{property}</td><td>{String(value)}</td></tr>
                    {/each}
                  </tbody>
                </table>
                {#if !Object.keys(inspectorDraft).length}<p class="empty-panel">No local editable properties.</p>{/if}
              </div>
            {:else}
              <div class="typed-editor">
                <div class="typed-detail">
                  <small>{snapshot.selected_resource ? "SEMANTIC RESOURCE" : "NO SELECTION"}</small>
                  <h2>{selectedName}</h2>
                  <p>{snapshot.selected_resource ?? "Select a resource from the real project index."}</p>
                  <p>Persistent edits use Preview → affected Work Units → Apply.</p>
                  <button disabled title="Node CRUD is disabled until M3">＋ Node — Disabled</button>
                </div>
              </div>
            {/if}
          {:else if activeWorkspace === "Banks"}
            <div class="banks" data-testid="banks-editor">
              <article class="bank-card">
                <header><i>B</i><div><h3>Build artifacts</h3><p>Values are read from completed compiler jobs.</p></div></header>
                {#if !snapshot.build_jobs.length}<p>No Bank has been built in this session.</p>{/if}
                {#each snapshot.build_jobs as job}
                  <dl>
                    <div><dt>{job.bank ?? "default"} · {job.profile}</dt><dd>{job.status}</dd></div>
                    <div><dt>Artifact bytes</dt><dd>{job.artifact_bytes ?? "Unavailable"}</dd></div>
                    <div><dt>Resources</dt><dd>{job.resource_count ?? "Unavailable"}</dd></div>
                    <div><dt>SHA-256</dt><dd>{job.artifact_sha256 ?? "Unavailable"}</dd></div>
                    {#if job.artifact}
                      <div><dt>Default</dt><dd>{job.artifact.default_entry ?? "None"}</dd></div>
                      <div><dt>Exports</dt><dd>{Object.keys(job.artifact.exports).join(", ") || "None"}</dd></div>
                      <div><dt>Patchability</dt><dd>{job.artifact.patchability}</dd></div>
                    {/if}
                  </dl>
                  {#if job.artifact}<details>
                    <summary>Why Included / Build diff</summary>
                    <ul>
                      {#each job.artifact.build_diff as difference}<li>{difference}</li>{/each}
                      {#each job.artifact.resources as resource}<li>
                        <code>{resource.resource_type}</code> {resource.resource_id} — {resource.why_included}
                      </li>{/each}
                    </ul>
                  </details>{/if}
                {/each}
                <footer><button disabled title="ClosureEdge read model is not complete">Why Included — Disabled</button><button class="primary" on:click={runBuild}>Build</button></footer>
              </article>
              <div class="plugin-catalog">
                <header><h3>WebCLAP Catalog</h3><span>{snapshot.plugins.length} configured bundle(s)</span></header>
                {#if !filteredPlugins.length}<p>No plugin bundles are configured in this project.</p>{/if}
                {#each filteredPlugins as plugin}<button
                    class:selected={selectedPlugin?.id === plugin.id}
                    data-plugin-id={plugin.id}
                    on:click={() => (selectedPluginId = plugin.id)}
                    ><i>{plugin.kind === "Instrument" ? "I" : "FX"}</i><span><b>{plugin.name}</b><small>{plugin.vendor} · {plugin.version}</small></span><em>{plugin.has_ui ? "UI" : "DSP"}</em></button>{/each}
              </div>
            </div>
          {:else}
            <div class="empty-panel"><h2>{activeWorkspace} is disabled</h2><p>This workspace remains unavailable until its source → Runtime/Bank vertical slice and E2E evidence pass.</p></div>
          {/if}

          {#if false}
          {#if activeWorkspace === "Content"}
            <div class="subtabs">
              {#each ["Event Structure", "Waveform", "References", "Property Matrix"] as tab}<button
                  class:active={activeContentTab === tab}
                  on:click={() => (activeContentTab = tab)}>{tab}</button
                >{/each}
            </div>
            {#if activeContentTab === "Event Structure"}
              <div class="event-workspace">
                <div class="graph-toolbar">
                  <button>＋ Node</button><button>⌗ Auto layout</button><span
                  ></span><b>86%</b>
                </div>
                <svg
                  class="event-graph"
                  viewBox="0 0 900 470"
                  aria-label="Audio event graph"
                  ><defs
                    ><pattern
                      id="grid"
                      width="20"
                      height="20"
                      patternUnits="userSpaceOnUse"
                      ><path
                        d="M20 0H0V20"
                        fill="none"
                        stroke="currentColor"
                        opacity=".12"
                      /></pattern
                    ></defs
                  ><rect width="900" height="470" fill="url(#grid)" /><path
                    class="wire"
                    d="M220 235C300 235 275 110 370 110M220 235H370M220 235C300 235 275 360 370 360M560 110C625 110 615 235 700 235M560 235H700M560 360C625 360 615 235 700 235"
                  />{#each [{ x: 40, y: 185, w: 180, t: "EVENT", n: "Play_Engine" }, { x: 370, y: 65, w: 190, t: "RANDOM", n: "Engine Variations" }, { x: 370, y: 190, w: 190, t: "AUDIO SOURCE", n: "engine_loop.wav" }, { x: 370, y: 315, w: 190, t: "SCATTER", n: "Mechanical Detail" }, { x: 700, y: 190, w: 160, t: "BUS OUTPUT", n: "SFX / Engine" }] as node, index}<g
                      class:selected={index === 2}
                      class="graph-node"
                      ><rect
                        x={node.x}
                        y={node.y}
                        width={node.w}
                        height="90"
                        rx="8"
                      /><text x={node.x + 18} y={node.y + 29}>{node.t}</text
                      ><text class="node-name" x={node.x + 18} y={node.y + 61}
                        >{node.n}</text
                      ></g
                    >{/each}</svg
                >
                <div class="wave-card">
                  <header>
                    WAVEFORM · NON-DESTRUCTIVE <span>-6.2 dB</span>
                  </header>
                  <div class="waveform"><i></i></div>
                  <footer>
                    48 kHz · Stereo <span>Loop 0:01.120—0:04.840</span><button
                      >Replace source</button
                    >
                  </footer>
                </div>
              </div>
            {:else if activeContentTab === "Property Matrix"}
              <div class="matrix-wrap" data-testid="property-matrix">
                <table>
                  <thead
                    ><tr
                      ><th>Resource</th><th>Gain</th><th>Pitch</th><th
                        >Priority</th
                      ><th>Spatial</th><th>Effective source</th></tr
                    ></thead
                  ><tbody
                    >{#each ["Play_Engine", "Engine_Idle", "Engine_Accel", "Engine_Decel"] as item, index}<tr
                        tabindex="0"
                        ><th>{item}</th><td contenteditable="true"
                          >{index ? "-1.0" : "0.0"} dB</td
                        ><td contenteditable="true">0 st</td><td
                          >{50 + index}</td
                        ><td><input type="checkbox" checked /></td><td
                          ><span>Folder Default</span></td
                        ></tr
                      >{/each}</tbody
                  >
                </table>
                <footer>
                  <span>4 rows · keyboard editing enabled</span><button
                    on:click={() => applyProperties(true)}
                    >Preview Changes</button
                  ><button
                    class="primary"
                    on:click={() => applyProperties(false)}>Apply Matrix</button
                  >
                </footer>
              </div>
            {:else}<div class="empty-panel">
                <b>⌁</b>
                <h2>{activeContentTab}</h2>
                <p>
                  Resolved from the current compile graph. Source identities and
                  Work Units remain canonical.
                </p>
              </div>{/if}
          {:else if activeWorkspace === "Mixer"}
            <div class="mixer" data-testid="mixer-editor">
              <div class="mixer-toolbar">
                <button>＋ Bus</button><button>＋ Aux</button><button
                  >Snapshot Stack</button
                ><span></span><small>Latency compensated · 128 spl</small>
              </div>
              <div class="strips">
                {#each ["Master", "Music", "SFX", "Dialogue", "Reverb"] as bus, index}<article
                    class="channel-strip"
                  >
                    <header>
                      <i class={`c${index}`}></i><b>{bus}</b><button>•••</button
                      >
                    </header>
                    <div class="insert">
                      <small>INSERT 1</small>{index === 0
                        ? "Limiter"
                        : index === 1
                          ? "Z Audio EQ"
                          : index === 4
                            ? "Parametric Reverb"
                            : "＋ Add DSP"}
                    </div>
                    <div class="insert">
                      <small>INSERT 2</small>{index === 2
                        ? "Compressor"
                        : "＋ Add DSP"}
                    </div>
                    <div class="meter">
                      <i style={`height:${42 + index * 8}%`}></i><i
                        style={`height:${37 + index * 7}%`}
                      ></i>
                    </div>
                    <input
                      type="range"
                      min="-60"
                      max="12"
                      value={index ? "-6" : "0"}
                    /><output>{index ? "-6.0" : "0.0"}</output>
                    <footer>
                      <button>M</button><button>S</button><button>●</button>
                    </footer>
                  </article>{/each}
                <article class="dsp-card">
                  <h3>DSP GRAPH · Music</h3>
                  <div>
                    <span>IN</span><i></i><button>EQ</button><i></i><button
                      >OTT</button
                    ><i></i><button>Limiter</button><i></i><span>OUT</span>
                  </div>
                  <h3>Snapshot Stack</h3>
                  <p>Base</p>
                  <p>Combat <b>72%</b></p>
                  <p>Menu <b>18%</b></p>
                </article>
              </div>
            </div>
          {:else if activeWorkspace === "Timeline"}
            <div class="timeline" data-testid="timeline-editor">
              <div class="timeline-tools">
                <button
                  on:click={() =>
                    send({ type: "quantize_midi", grid_ticks: 240 })}
                  >Quantize 1/16</button
                ><button
                  on:click={() =>
                    send({ type: "transpose_midi", semitones: 1 })}
                  >Transpose +1</button
                ><button>Velocity</button><button>CC</button><button
                  >Pitch Bend</button
                ><button>Sustain</button><span></span><select
                  ><option>{selectedPlugin?.name}</option></select
                >
              </div>
              <div class="track">
                <header>
                  <b>1</b>MIDI · Lead <button>M</button><button>S</button>
                </header>
                <div>
                  <span>Lead Theme A <small>4 bars · loop</small></span>
                </div>
              </div>
              <div class="piano-roll">
                <aside>
                  {#each Array.from({ length: 13 }, (_, i) => 72 - i) as key}<i
                      class:black={[1, 3, 6, 8, 10].includes(key % 12)}
                      >{key === 60 ? "C4" : ""}</i
                    >{/each}
                </aside>
                <div class="note-grid">
                  {#each snapshot!.midi_notes as note}<button
                      class="midi-note"
                      aria-label={`MIDI note ${note.key}`}
                      data-testid="midi-note"
                      data-note-id={note.id}
                      style={`left:${note.start_tick / 38.4}px;width:${Math.max(24, note.duration_tick / 38.4)}px;top:${(72 - note.key) * 22}px;opacity:${0.45 + note.velocity / 230}`}
                      on:dblclick={() =>
                        send({ type: "delete_midi_note", note_id: note.id })}
                    ></button>{/each}
                </div>
              </div>
              <div class="velocity">
                <b>VELOCITY</b>{#each snapshot!.midi_notes as note}<i
                    style={`left:${80 + note.start_tick / 38.4}px;height:${note.velocity / 2}px`}
                  ></i>{/each}
              </div>
            </div>
          {:else if activeWorkspace === "Spatial"}
            <div class="spatial" data-testid="spatial-editor">
              <div class="scene">
                <div class="scene-grid"></div>
                <span class="listener">⌁</span><button class="emitter e1"
                  >●<small>Engine</small></button
                ><button class="emitter e2">●<small>Ambience</small></button><i
                  class="radius"
                ></i>
              </div>
              <aside class="curve-editor">
                <h3>Attenuation</h3>
                <svg viewBox="0 0 360 220"
                  ><path
                    class="curve-grid"
                    d="M0 55H360M0 110H360M0 165H360M90 0V220M180 0V220M270 0V220"
                  /><path
                    class="curve-line"
                    d="M0 18C65 20 75 46 120 62S200 115 350 205"
                  /><circle cx="120" cy="62" r="6" /></svg
                ><label>Min distance<input value="1.0 m" /></label><label
                  >Max distance<input value="50.0 m" /></label
                ><button class="primary">Audition path</button>
              </aside>
              <article class="future-card">
                <span>FUTURE</span>
                <h3>Rooms & Portals</h3>
                <p>{snapshot!.feature_status.rooms_portals}</p>
                <button disabled>Open geometry propagation</button>
              </article>
            </div>
          {:else if activeWorkspace === "Banks"}
            <div class="banks" data-testid="banks-editor">
              <article class="bank-card">
                <header>
                  <i>B</i>
                  <div>
                    <h3>Main</h3>
                    <p>Default entry · Main.Play</p>
                  </div>
                  <b>14.8 MB</b>
                </header>
                <div class="size-bar"><i></i><i></i><i></i></div>
                <dl>
                  <div>
                    <dt>Media</dt>
                    <dd>11.2 MB</dd>
                  </div>
                  <div>
                    <dt>WASM</dt>
                    <dd>2.9 MB</dd>
                  </div>
                  <div>
                    <dt>Tables</dt>
                    <dd>0.7 MB</dd>
                  </div>
                </dl>
                <footer>
                  <button data-testid="why-included">Why Included</button
                  ><button>Build diff</button><button
                    class="primary"
                    on:click={runBuild}>Build</button
                  >
                </footer>
              </article>
              <article class="why-card">
                <h3>Why Included · SimpleSynth</h3>
                <ol>
                  <li>Main exports <code>Main.Play</code></li>
                  <li>Main.Play reaches <code>Lead</code></li>
                  <li>Lead uses WebCLAP Synth</li>
                  <li>PluginManifest reaches <code>module.wasm</code></li>
                </ol>
                <p>Editor UI assets are excluded from Bank output.</p>
              </article>
              <div class="plugin-catalog">
                <header>
                  <h3>WebCLAP Catalog</h3>
                  <span>{snapshot!.plugins.length} verified</span>
                </header>
                {#each filteredPlugins.slice(0, 12) as plugin}<button
                    class:selected={selectedPlugin?.id === plugin.id}
                    data-plugin-id={plugin.id}
                    on:click={() => (selectedPluginId = plugin.id)}
                    ><i>{plugin.kind === "Instrument" ? "I" : "FX"}</i><span
                      ><b>{plugin.name}</b><small
                        >{plugin.vendor} · {plugin.version}</small
                      ></span
                    ><em>{plugin.has_ui ? "UI" : "DSP"}</em></button
                  >{/each}
              </div>
            </div>
          {:else}
            <div class="typed-editor" data-testid="typed-resource-editor">
              <div class="typed-list">
                <header>
                  <input
                    placeholder={`Filter ${activeWorkspace.toLowerCase()}…`}
                  /><button>＋ New</button>
                </header>
                {#each ["Master", "Music", "Combat", "Menu", "Dialogue", "SFX", "Cinematic"] as item, index}<button
                    class:selected={index === 1}
                    ><i>{activeWorkspace[0]}</i><span
                      ><b>{activeWorkspace.slice(0, -1)}_{item}</b><small
                        >ResourceId · 019…{index}a</small
                      ></span
                    ></button
                  >{/each}
              </div>
              <div class="typed-detail">
                <small>{activeWorkspace.toUpperCase()}</small>
                <h2>{activeWorkspace.slice(0, -1)}_Music</h2>
                <p>
                  Typed authoring data uses the same semantic transaction route
                  as Property Matrix.
                </p>
                <label>Display name<input value="Music" /></label><label
                  >Default value<input value="0" /></label
                ><label
                  >Description<textarea rows="4"
                    >Stable ResourceId with reference tracking.</textarea
                  ></label
                >
                <h3>References</h3>
                <div>
                  Main.Play <span>Event</span><button>Open source</button>
                </div>
                <div>Music Bus <span>Mixer</span><button>Reveal</button></div>
              </div>
            </div>
          {/if}
          {/if}
        </section>
      </main>

      <aside class="inspector" data-testid="inspector">
        <div class="pane-title"><span>INSPECTOR</span><button>•••</button></div>
        <div class="selection-card">
          <i>{selectedResource?.kind?.[0]?.toUpperCase() ?? "–"}</i>
          <div>
            <small>{selectedResource?.kind?.toUpperCase() ?? "NO SELECTION"}</small><b>{selectedName}</b><span
              >{snapshot.selected_resource}</span
            >
          </div>
        </div>
        <details open>
          <summary>General <span>−</span></summary>
          <div class="property-list">
            {#each Object.entries(inspectorDraft) as [property, value]}<label
                ><span>{property.replaceAll("_", " ")}</span
                >{#if typeof value === "boolean"}<input
                    type="checkbox"
                    checked={value}
                    on:change={(e) =>
                      (inspectorDraft[property] = e.currentTarget.checked)}
                  />{:else}<input
                    aria-label={property}
                    value={String(value)}
                    on:input={(e) =>
                      (inspectorDraft[property] = Number.isNaN(
                        Number(e.currentTarget.value),
                      )
                        ? e.currentTarget.value
                        : Number(e.currentTarget.value))}
                  />{/if}<button>◆</button></label
              >{/each}
          </div>
        </details>
        <details open>
          <summary>Effective breakdown <span>−</span></summary>
          <div class="breakdown">
            {#if Object.keys(inspectorDraft).length}
              <p>Object <b>local source value</b></p>
            {:else}
              <p>No local properties on this resource.</p>
            {/if}
            <p>Inherited/runtime stages <b>Unavailable — M6</b></p>
          </div>
        </details>
        <details open>
          <summary>WebCLAP <span>−</span></summary><select
            bind:value={selectedPluginId}
            >{#each snapshot.plugins as plugin}<option value={plugin.id}
                >{plugin.name}</option
              >{/each}</select
          >{#if selectedPlugin}<div class="plugin-meta">
              <span>{selectedPlugin.kind}</span><span
                >{selectedPlugin.license}</span
              ><span>{selectedPlugin.file_count} files</span>
            </div>{/if}{#if selectedPlugin?.ui_url}<div
              class="plugin-frame"
              data-testid="webclap-ui"
            >
              <header>{selectedPlugin.name}<span>Sandboxed</span></header>
              <iframe
                bind:this={webclapFrame}
                src={selectedPlugin.ui_url}
                title={`${selectedPlugin.name} UI`}
                sandbox="allow-scripts allow-same-origin"
              ></iframe>
            </div>{:else}<p class="no-ui">
              DSP-only bundle · no embedded UI
            </p>{/if}
        </details>
        <details><summary>References <span>＋</span></summary></details>
        <details><summary>Source & Identity <span>＋</span></summary></details>
        <div class="transaction-box">
          <p>
            Pending transaction <b
              >{snapshot.pending_work_units.length} Work Units</b
            >
          </p>
          {#if previewResult}<small>{previewResult}</small>{/if}
          <div>
            <button
              data-testid="preview-property"
              disabled={Object.keys(inspectorDraft).length === 0}
              on:click={() => applyProperties(true)}>Preview</button
            ><button
              class="primary"
              data-testid="apply-property"
              disabled={!pendingPropertyPreview}
              on:click={() => applyProperties(false)}>Apply</button
            >
          </div>
        </div>
      </aside>

      <section class="bottom-panel">
        <div class="bottom-tabs">
          {#each bottomPanels as panel}<button
              class:active={activeBottom === panel}
              disabled={!enabledBottomPanels.has(panel)}
              title={enabledBottomPanels.has(panel)
                ? `Open ${panel}`
                : `${panel} is disabled until its real service is connected`}
              on:click={() => {
                if (enabledBottomPanels.has(panel)) {
                  activeBottom = panel;
                  bottomCollapsed = false;
                }
              }}
              >{panel}{#if panel === "Build" && snapshot.build_jobs.length}<em
                  >{snapshot.build_jobs.length}</em
                >{/if}</button
            >{/each}<span></span><button
            on:click={() => (bottomCollapsed = !bottomCollapsed)}>⌄</button
          >
        </div>
        <div
          class="bottom-content"
          data-testid={`panel-${activeBottom.toLowerCase().replace(" ", "-")}`}
        >
          {#if activeBottom === "Profiler"}<div class="profiler">
              <article>
                <small>EDITOR CPU</small><b
                  >{snapshot.profiler.cpu_percent.toFixed(1)}<em>%</em></b
                ><svg viewBox="0 0 150 40"
                  ><path
                    d="M0 31L15 28L30 30L45 20L60 24L75 10L90 18L105 15L120 22L135 8L150 13"
                  /></svg
                >
              </article>
              <article>
                <small>VOICES</small><b
                  >{snapshot.profiler.physical_voices}<em>
                    / {snapshot.profiler.voices}</em
                  ></b
                ><progress
                  value={snapshot.profiler.physical_voices}
                  max={snapshot.profiler.voices}
                ></progress>
              </article>
              <article>
                <small>MASTER PEAK</small><b
                  >{snapshot.profiler.master_peak_db}<em>dB</em></b
                ><progress value="72" max="100"></progress>
              </article>
              <article>
                <small>XRUNS</small><b class="good">{snapshot.profiler.xruns}</b
                ><span>Realtime stable</span>
              </article>
            </div>
          {:else if activeBottom === "Build"}<div class="build-list">
              {#if !snapshot.build_jobs.length}<p>
                  No build jobs in this session.
                </p>{/if}{#each snapshot.build_jobs as job}<article>
                  <i class:success={job.status === "succeeded"}></i>
                  <div>
                    <b>{job.profile} · {job.bank ?? "all Banks"}</b><small>{job.status}</small><span
                      >{job.message}</span
                    ><progress value={job.progress} max="1"></progress>
                  </div>
                  <code>{job.output ?? job.status}</code>
                </article>{/each}
            </div>
          {:else if activeBottom === "Console"}<div class="console">
              {#each consoleLines as line, index}<p>
                  <span>{String(index + 1).padStart(3, "0")}</span>{line}
                </p>{/each}
            </div>
          {:else if activeBottom === "Source"}<div class="source-view">
              <pre><code
                  >event Play_Engine {"{"} play Engine_Loop; output SFX.Engine; gain_db = 0.0; {"}"}</code
                ></pre>
              <button>Open in VS Code ↗</button>
            </div>
          {:else if activeBottom === "AI"}<div class="ai-panel">
              <i>A</i>
              <div>
                <h3>External coding workflow</h3>
                <p>
                  Use this project in VS Code/Codex. No model key is embedded.
                </p>
                <span>MCP integration · future extension point</span>
              </div>
              <button>Copy project context</button><button
                >Open VS Code ↗</button
              >
            </div>
          {:else if activeBottom === "P4"}<div class="p4-panel">
              <i class:offline={!snapshot.p4_available}></i>
              <div>
                <h3>
                  {snapshot.p4_available
                    ? "Perforce is ready"
                    : "Perforce CLI not found"}
                </h3>
                <p>
                  {snapshot.p4_available
                    ? "Affected Work Units are shown before checkout."
                    : "Using filesystem writeability preflight."}
                </p>
              </div>
              <button disabled={!snapshot.p4_available}
                >Checkout Work Units</button
              >
            </div>
          {:else}<div class="bank-size">
              <i></i>
              <dl>
                <dt>Media</dt>
                <dd>75.7%</dd>
                <dt>WebCLAP WASM</dt>
                <dd>19.6%</dd>
                <dt>Runtime tables</dt>
                <dd>4.7%</dd>
              </dl>
              <p>Editor HTML/CSS/JS excluded</p>
            </div>{/if}
        </div>
      </section>
    </div>
  {/if}
  {#if paletteOpen}<div
      class="palette-backdrop"
      role="presentation"
      on:click={() => (paletteOpen = false)}
      on:keydown={(event) => event.key === "Escape" && (paletteOpen = false)}
    >
      <div
        class="command-palette"
        role="dialog"
        aria-modal="true"
        tabindex="-1"
        data-testid="command-palette"
        on:click|stopPropagation
        on:keydown|stopPropagation
      >
        <header>
          ⌕ <input
            bind:value={paletteQuery}
            placeholder="Type a command…"
          />
        </header>
        {#each paletteCommands.slice(0, 9) as item}<button
            on:click={() => {
              item.action();
              paletteOpen = false;
            }}>{item.name}<kbd>Enter</kbd></button
          >{/each}
        <footer>↑↓ Navigate · Esc Close</footer>
      </div>
    </div>{/if}
</div>
