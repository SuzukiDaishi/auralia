<script lang="ts">
  import type { EditorSnapshot, ResourceSummary } from "../lib/api.generated";
  import Icon from "./Icon.svelte";

  export let snapshot: EditorSnapshot;
  export let selected: ResourceSummary | null = null;
  export let busyLabel = "";
  export let browserCollapsed = false;
  export let inspectorCollapsed = false;
  export let onToggleBrowser = () => {};
  export let onToggleInspector = () => {};
</script>

<footer class="status-bar" aria-label="Editor status">
  <button
    class:active={!browserCollapsed}
    type="button"
    onclick={onToggleBrowser}
    aria-label="Toggle Resource Browser"
  >
    <Icon name="panel-left" size={13} />
    Browser
  </button>
  <span class="status-separator"></span>
  <span title={snapshot.project_root} data-testid="authoring-revision">
    <span class="status-dot clean"></span>
    Revision {snapshot.revisions.authoring}
  </span>
  <span class="status-separator"></span>
  <span
    >{selected ? selected.kind + " · " + selected.name : "No selection"}</span
  >
  <span class="status-spacer"></span>
  {#if busyLabel}
    <span class="status-task"
      ><span class="button-spinner"></span>{busyLabel}</span
    >
  {/if}
  <span title={snapshot.preview.device_state}>
    <Icon name="audio" size={12} />
    {snapshot.preview.no_audio ? "No audio" : snapshot.preview.device_state}
  </span>
  <span class="status-separator"></span>
  <span>{snapshot.p4_available ? "P4 ready" : "Source local"}</span>
  <button
    class:active={!inspectorCollapsed}
    type="button"
    onclick={onToggleInspector}
    aria-label="Toggle Inspector"
  >
    Inspector
    <Icon name="panel-right" size={13} />
  </button>
</footer>
