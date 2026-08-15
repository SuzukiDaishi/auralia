<script lang="ts">
  import type {
    AuthoringDocument,
    EditorSnapshot,
    JsonValue,
    ResourceSummary,
  } from "../lib/api.generated";
  import {
    getResourceKindMetadata,
    type ResourceBreadcrumbItem,
  } from "../lib/editor/resources";
  import type { DocumentView } from "../lib/editor/types";
  import AuthoringNode from "./AuthoringNode.svelte";
  import Icon from "./Icon.svelte";

  export let snapshot: EditorSnapshot;
  export let selected: ResourceSummary | null = null;
  export let breadcrumb: readonly ResourceBreadcrumbItem[] = [];
  export let activeView: DocumentView = "compose";
  export let previewAvailable = false;
  export let onView: (view: DocumentView) => void = () => {};
  export let onPlay = () => {};
  export let onStop = () => {};
  export let onOpenProblems = () => {};

  interface ViewTab {
    id: DocumentView;
    label: string;
    icon: string;
  }

  const metadataLabels: Record<string, string> = {
    output_bus: "Output bus",
    categories: "Categories",
    flags: "Flags",
    playable: "Playable",
    projected_node_count: "Projected nodes",
    sample_rate: "Sample rate",
    channels: "Channels",
    frame_count: "Frames",
    duration_samples: "Duration",
    tempo_bpm: "Tempo",
    time_signature: "Time signature",
  };

  function labelFor(key: string): string {
    return (
      metadataLabels[key] ??
      key.replaceAll("_", " ").replace(/^./, (letter) => letter.toUpperCase())
    );
  }

  function formatValue(value: JsonValue): string {
    if (Array.isArray(value))
      return value.map((item) => formatValue(item)).join(", ");
    if (value && typeof value === "object") {
      return Object.entries(value)
        .map(([key, entry]) => `${key}: ${formatValue(entry)}`)
        .join(" · ");
    }
    if (typeof value === "boolean") return value ? "Yes" : "No";
    return value == null ? "—" : String(value);
  }

  function tabsFor(
    resource: ResourceSummary | null,
    document: AuthoringDocument | null,
  ): ViewTab[] {
    if (!resource) return [];
    const kind = (document?.kind ?? resource.kind).toLowerCase();
    if (kind.includes("timeline") || kind.includes("music")) {
      return [
        { id: "timeline", label: "Timeline", icon: "music" },
        { id: "properties", label: "Overview", icon: "parameter" },
        { id: "test", label: "Audition", icon: "play" },
        { id: "references", label: "References", icon: "external" },
      ];
    }
    if (kind.includes("audio")) {
      return [
        { id: "waveform", label: "Waveform", icon: "audio" },
        { id: "properties", label: "Overview", icon: "parameter" },
        { id: "test", label: "Audition", icon: "play" },
        { id: "references", label: "References", icon: "external" },
      ];
    }
    if (kind.includes("midi")) {
      return [
        { id: "timeline", label: "Piano roll", icon: "midi" },
        { id: "properties", label: "Overview", icon: "parameter" },
      ];
    }
    if (kind.includes("event") || kind.includes("playable")) {
      return [
        { id: "compose", label: "Structure", icon: "event" },
        { id: "properties", label: "Overview", icon: "parameter" },
        { id: "test", label: "Audition", icon: "play" },
        { id: "references", label: "References", icon: "external" },
      ];
    }
    return [{ id: "summary", label: "Overview", icon: "parameter" }];
  }

  function defaultView(
    resource: ResourceSummary | null,
    document: AuthoringDocument | null,
  ): DocumentView {
    return tabsFor(resource, document)[0]?.id ?? "summary";
  }

  function metadataEntries(
    document: AuthoringDocument | null,
  ): Array<[string, JsonValue]> {
    return document ? Object.entries(document.metadata) : [];
  }

  function diagnosticCount(resource: ResourceSummary | null): number {
    if (!resource) return 0;
    const path = resource.path.replaceAll("\\", "/");
    return snapshot.diagnostics.filter(
      (diagnostic) => diagnostic.location.path.replaceAll("\\", "/") === path,
    ).length;
  }

  function noteStyle(
    start: number,
    duration: number,
    key: number,
    maxTick: number,
  ): string {
    const left = Math.max(0, (start / maxTick) * 100);
    const width = Math.max(0.8, (duration / maxTick) * 100);
    const top = ((127 - key) / 127) * 100;
    return `left:${left}%;width:${width}%;top:${top}%`;
  }

  $: document = snapshot.authoring_document;
  $: kind = selected ? getResourceKindMetadata(selected.kind) : null;
  $: tabs = tabsFor(selected, document);
  $: if (selected && tabs.length && !tabs.some((tab) => tab.id === activeView))
    onView(defaultView(selected, document));
  $: metadata = metadataEntries(document);
  $: problemCount = diagnosticCount(selected);
  $: maxMidiTick = Math.max(
    1,
    ...snapshot.midi_notes.map((note) => note.start_tick + note.duration_tick),
  );
</script>

<main
  class="document-area"
  data-testid="central-editor"
  data-resource-id={selected?.id ?? ""}
>
  {#if !selected}
    <section class="document-empty">
      <div class="empty-orbit"><Icon name="audio" size={28} /></div>
      <h1>Select an audio object</h1>
      <p>
        Use the Resource Browser or Quick Open to inspect, edit, and audition
        project data.
      </p>
      <div class="empty-shortcuts">
        <span><kbd>Ctrl P</kbd> Quick Open</span>
        <span><kbd>Ctrl Shift P</kbd> Commands</span>
      </div>
    </section>
  {:else}
    <header class="document-chrome">
      <div class="object-tab-strip" role="tablist" aria-label="Open objects">
        <button class="active" type="button" role="tab" aria-selected="true">
          <Icon
            name={kind?.document === "audio"
              ? "audio"
              : kind?.document === "music"
                ? "music"
                : "event"}
            size={13}
          />
          <span>{selected.name}</span>
          <i class="clean-indicator" title="Source is synchronized"></i>
        </button>
        <span class="tab-strip-spacer"></span>
      </div>

      <div class="document-titlebar">
        <div class="document-identity">
          <span class={"document-kind-icon " + (kind?.category ?? "unknown")}>
            <Icon
              name={kind?.document === "audio"
                ? "audio"
                : kind?.document === "music"
                  ? "music"
                  : kind?.document === "midi"
                    ? "midi"
                    : "event"}
              size={20}
            />
          </span>
          <div>
            <nav class="breadcrumb" aria-label="Resource path">
              {#each breadcrumb as item, index}
                <span>{item.name}</span>{#if index < breadcrumb.length - 1}<Icon
                    name="chevron-right"
                    size={10}
                  />{/if}
              {/each}
            </nav>
            <h1>{selected.name}</h1>
          </div>
        </div>
        <div class="document-badges">
          <span>{document?.kind ?? selected.kind}</span>
          {#if document}<span class="read-model-badge">COMPILED IR</span>{/if}
          {#if problemCount}<button
              class="problem-chip"
              type="button"
              onclick={onOpenProblems}
              ><Icon name="warning" size={12} />{problemCount}</button
            >{/if}
        </div>
      </div>

      <nav class="document-view-tabs" aria-label="Object views">
        {#each tabs as tab}
          <button
            class:active={activeView === tab.id}
            type="button"
            onclick={() => onView(tab.id)}
            aria-current={activeView === tab.id ? "page" : undefined}
          >
            <Icon name={tab.icon} size={13} />{tab.label}
          </button>
        {/each}
      </nav>
    </header>

    <section class="document-content">
      {#if (activeView === "compose" || activeView === "timeline") && document?.nodes.length}
        <div class="structure-workspace">
          <header class="canvas-toolbar">
            <div>
              <span class="canvas-status-dot"></span><strong
                >{document.kind} projection</strong
              ><span
                >{metadata.find(
                  ([key]) => key === "projected_node_count",
                )?.[1] ?? document.nodes.length} node(s)</span
              >
            </div>
            {#if document.route.length}<div class="route-chip">
                <Icon name="bus" size={12} />{document.route.join(" / ")}
              </div>{/if}
          </header>
          <div class="structure-canvas">
            <div class="canvas-grid" aria-hidden="true"></div>
            <div class="node-graph" aria-label="Compiled object structure">
              {#each document.nodes as node (node.id)}
                <AuthoringNode {node} />
              {/each}
            </div>
          </div>
          {#if document.capability_message}
            <div class="capability-note inline">
              <Icon name="info" size={13} /><span
                >{document.capability_message}</span
              >
            </div>
          {/if}
        </div>
      {:else if activeView === "timeline" && snapshot.midi_notes.length}
        <div class="midi-workspace">
          <header class="canvas-toolbar">
            <div>
              <strong>Piano roll</strong><span
                >{snapshot.midi_notes.length} authored notes</span
              >
            </div>
            <span class="read-model-badge">SOURCE DATA</span>
          </header>
          <div class="piano-roll" aria-label="MIDI note overview">
            <div class="piano-keys" aria-hidden="true"></div>
            <div class="midi-grid">
              {#each snapshot.midi_notes as note (note.id)}
                <button
                  type="button"
                  class="midi-note"
                  style={noteStyle(
                    note.start_tick,
                    note.duration_tick,
                    note.key,
                    maxMidiTick,
                  )}
                  title={`Note ${note.key} · velocity ${note.velocity} · channel ${note.channel}`}
                  aria-label={`MIDI note ${note.key}, velocity ${note.velocity}`}
                ></button>
              {/each}
            </div>
          </div>
        </div>
      {:else if activeView === "waveform"}
        <div class="waveform-workspace">
          <header class="canvas-toolbar">
            <div>
              <strong>Source overview</strong><span>{selected.path}</span>
            </div>
            <span class="read-model-badge">METADATA</span>
          </header>
          <div class="waveform-unavailable">
            <div class="waveform-ruler" aria-hidden="true">
              <span>0:00</span><span>Source end</span>
            </div>
            <div class="waveform-baseline" aria-hidden="true"></div>
            <div class="waveform-message">
              <Icon name="audio" size={25} /><strong
                >Waveform peaks are not indexed yet</strong
              ><span
                >The source is real and selectable; the current Host contract
                exposes compiled media metadata only.</span
              >
            </div>
          </div>
          {#if document?.capability_message}<div class="capability-note inline">
              <Icon name="info" size={13} /><span
                >{document.capability_message}</span
              >
            </div>{/if}
        </div>
      {:else if activeView === "test"}
        <div class="audition-workspace">
          <div class="audition-focus">
            <span class:online={previewAvailable} class="audition-device"
              ><Icon name="audio" size={17} />{snapshot.preview
                .device_state}</span
            >
            <button
              class:playing={snapshot.preview.playing}
              class="audition-play"
              type="button"
              onclick={onPlay}
              disabled={!previewAvailable}
              aria-label={snapshot.preview.playing
                ? "Pause audition"
                : "Audition selected object"}
            >
              <Icon
                name={snapshot.preview.playing ? "pause" : "play"}
                size={28}
              />
            </button>
            <h2>
              {snapshot.preview.playing
                ? "Auditioning "
                : "Audition "}{selected.name}
            </h2>
            <p>
              {previewAvailable
                ? `${snapshot.preview.audition_mode} · Context ${snapshot.preview.context}`
                : "Select a playable Event connected to the Preview Runtime."}
            </p>
            <button
              class="secondary-button"
              type="button"
              onclick={onStop}
              disabled={!previewAvailable}
              ><Icon name="stop" size={13} />Stop and return</button
            >
          </div>
        </div>
      {:else if activeView === "references"}
        <div class="reference-workspace">
          <header class="canvas-toolbar">
            <div>
              <strong>Compiled references</strong><span
                >{document?.references.length ?? 0} direct reference(s)</span
              >
            </div>
          </header>
          {#if !document?.references.length}
            <div class="document-section-empty">
              <Icon name="external" size={22} /><strong
                >No compiled references</strong
              ><span
                >The current projection does not report dependencies for this
                object.</span
              >
            </div>
          {:else}
            <div class="reference-list">
              {#each document.references as reference}
                <article>
                  <span class="reference-icon"
                    ><Icon name="external" size={14} /></span
                  ><strong>{reference}</strong><small>Compiled dependency</small
                  >
                </article>
              {/each}
            </div>
          {/if}
        </div>
      {:else}
        <div class="overview-workspace">
          <section class="overview-primary">
            <header>
              <span class="eyebrow">OBJECT</span>
              <h2>{selected.name}</h2>
              <p>{selected.path}</p>
            </header>
            <dl class="metadata-grid">
              <div>
                <dt>Type</dt>
                <dd>{document?.kind ?? selected.kind}</dd>
              </div>
              <div>
                <dt>Resource ID</dt>
                <dd title={document?.resource_id ?? selected.id}>
                  {document?.resource_id ?? selected.id}
                </dd>
              </div>
              {#each metadata as [key, value]}
                <div>
                  <dt>{labelFor(key)}</dt>
                  <dd>{formatValue(value)}</dd>
                </div>
              {/each}
            </dl>
          </section>
          <aside class="overview-side">
            <section>
              <span class="eyebrow">AUTHORING</span><strong
                >{Object.keys(snapshot.properties).length} local properties</strong
              >
              <p>
                Edit target-specific values in the selection-driven Inspector.
              </p>
            </section>
            <section>
              <span class="eyebrow">DIAGNOSTICS</span><strong
                >{problemCount
                  ? `${problemCount} active`
                  : "Source valid"}</strong
              >
              <p>
                {problemCount
                  ? "Open Problems to inspect compiler diagnostics."
                  : "No compiler diagnostic targets this source."}
              </p>
            </section>
          </aside>
        </div>
      {/if}
    </section>
  {/if}
</main>
