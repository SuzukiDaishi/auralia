<script lang="ts">
  import type { PreviewState } from "../lib/api.generated";
  import Icon from "./Icon.svelte";

  export let projectName = "Auralia";
  export let preview: PreviewState | null = null;
  export let previewAvailable = false;
  export let busy = false;
  export let building = false;
  export let theme = "dark";
  export let problemCount = 0;
  export let canNavigateBack = false;
  export let canNavigateForward = false;
  export let onProject = () => {};
  export let onBack = () => {};
  export let onForward = () => {};
  export let onUndo = () => {};
  export let onRedo = () => {};
  export let onStop = () => {};
  export let onPlay = () => {};
  export let onLoop = () => {};
  export let onBuild = () => {};
  export let onQuickOpen = () => {};
  export let onCommands = () => {};
  export let onTheme = () => {};
  export let onProblems = () => {};

  function formatSamples(samples: number): string {
    const milliseconds = Math.floor((samples / 48_000) * 1000);
    const minutes = Math.floor(milliseconds / 60_000);
    const seconds = Math.floor((milliseconds % 60_000) / 1000);
    const millis = milliseconds % 1000;
    return (
      String(minutes).padStart(2, "0") +
      ":" +
      String(seconds).padStart(2, "0") +
      "." +
      String(millis).padStart(3, "0")
    );
  }

  $: deviceState = preview?.device_state ?? "Preview unavailable";
  $: time = preview ? formatSamples(preview.position_samples) : "00:00.000";
</script>

<header class="top-toolbar" aria-label="Project and audition toolbar">
  <button
    class="project-switcher"
    type="button"
    onclick={onProject}
    title="Open project"
  >
    <span class="brand-mark" aria-hidden="true">A</span>
    <span class="project-copy">
      <strong>{projectName}</strong>
      <small>Auralia Editor</small>
    </span>
    <Icon name="chevron-down" size={13} />
  </button>

  <div class="toolbar-divider"></div>

  <div class="toolbar-group compact" aria-label="Navigation history">
    <button
      class="icon-button"
      type="button"
      onclick={onBack}
      disabled={!canNavigateBack}
      aria-label="Back"
      title="Back · Alt+Left"
    >
      <Icon name="chevron-left" />
    </button>
    <button
      class="icon-button"
      type="button"
      onclick={onForward}
      disabled={!canNavigateForward}
      aria-label="Forward"
      title="Forward · Alt+Right"
    >
      <Icon name="chevron-right" />
    </button>
  </div>

  <div class="toolbar-group compact" aria-label="Edit history">
    <button
      class="icon-button"
      type="button"
      onclick={onUndo}
      disabled={busy}
      aria-label="Undo"
      title="Undo · Ctrl/Cmd+Z"
    >
      <Icon name="undo" />
    </button>
    <button
      class="icon-button"
      type="button"
      onclick={onRedo}
      disabled={busy}
      aria-label="Redo"
      title="Redo · Ctrl/Cmd+Shift+Z"
    >
      <Icon name="redo" />
    </button>
  </div>

  <div class="transport-cluster" role="group" aria-label="Audition transport">
    <button
      class="icon-button transport-button"
      type="button"
      data-testid="transport-stop"
      onclick={onStop}
      disabled={!previewAvailable || busy}
      aria-label="Stop and return to start"
      title={deviceState}
    >
      <Icon name="stop" size={14} />
    </button>
    <button
      class:playing={preview?.playing}
      class="icon-button transport-button play-button"
      type="button"
      data-testid="transport-play"
      onclick={onPlay}
      disabled={!previewAvailable || busy}
      aria-label={preview?.playing ? "Pause" : "Play selected object"}
      title={deviceState}
    >
      <Icon name={preview?.playing ? "pause" : "play"} size={15} />
    </button>
    <button
      class:active={preview?.loop_enabled}
      class="icon-button transport-button"
      type="button"
      onclick={onLoop}
      disabled={!previewAvailable || busy}
      aria-label="Toggle audition loop"
      title="Audition loop"
    >
      <Icon name="loop" size={15} />
    </button>
    <output class="transport-time" aria-label="Transport position"
      >{time}</output
    >
  </div>

  <span class="context-button" role="status" title={deviceState}>
    <span class:online={previewAvailable} class="connection-dot"></span>
    <span>{previewAvailable ? "Local preview" : "Preview offline"}</span>
  </span>

  <div class="toolbar-spacer"></div>

  <button
    class="quick-open-button"
    type="button"
    onclick={onQuickOpen}
    data-testid="global-search"
  >
    <Icon name="search" size={15} />
    <span>Quick Open</span>
    <kbd>Ctrl P</kbd>
  </button>

  <button
    class:hasIssues={problemCount > 0}
    class="icon-button problem-button"
    type="button"
    onclick={onProblems}
    aria-label={String(problemCount) + " problems"}
    title="Open Problems"
  >
    <Icon name={problemCount > 0 ? "warning" : "check"} />
    {#if problemCount > 0}<span>{problemCount}</span>{/if}
  </button>

  <button
    class="build-button"
    type="button"
    data-testid="build-button"
    onclick={onBuild}
    disabled={busy || building}
  >
    <Icon name="build" size={14} />
    <span>{building ? "Building" : "Build"}</span>
    {#if building}<span class="button-spinner" aria-hidden="true"></span>{/if}
  </button>

  <button
    class="icon-button"
    type="button"
    onclick={onCommands}
    aria-label="Command palette"
    title="Command Palette · Ctrl/Cmd+Shift+P"
  >
    <Icon name="command" />
  </button>
  <button
    class="icon-button"
    type="button"
    data-testid="theme-toggle"
    onclick={onTheme}
    aria-label="Toggle theme"
    title="Toggle theme"
  >
    <Icon name={theme === "light" ? "moon" : "sun"} />
  </button>
</header>
