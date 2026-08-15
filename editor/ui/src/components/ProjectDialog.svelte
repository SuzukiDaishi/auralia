<script lang="ts">
  import { tick } from "svelte";
  import type { ProjectDialogMode } from "../lib/editor/types";
  import Icon from "./Icon.svelte";

  export let open = false;
  export let mode: ProjectDialogMode = "open";
  export let busy = false;
  export let currentPath = "";
  export let onClose = () => {};
  export let onOpen: (path: string) => void = () => {};
  export let onCreate: (parent: string, name: string) => void = () => {};

  let path = "";
  let name = "";
  let pathInput: HTMLInputElement | null = null;

  $: if (open && !path) path = mode === "open" ? currentPath : "";
  $: if (open) void tick().then(() => pathInput?.focus());

  function submit() {
    if (mode === "open") {
      if (path.trim()) onOpen(path.trim());
    } else if (path.trim() && name.trim()) {
      onCreate(path.trim(), name.trim());
    }
  }
</script>

{#if open}
  <div
    class="modal-backdrop"
    role="presentation"
    onclick={(event) => event.currentTarget === event.target && onClose()}
  >
    <div
      class="project-dialog"
      role="dialog"
      aria-modal="true"
      aria-labelledby="project-dialog-title"
    >
      <header>
        <div>
          <span class="eyebrow">PROJECT</span>
          <h2 id="project-dialog-title">
            {mode === "open"
              ? "Open an Auralia project"
              : "Create an Auralia project"}
          </h2>
        </div>
        <button
          class="icon-button"
          type="button"
          onclick={onClose}
          aria-label="Close project dialog"
        >
          <Icon name="close" />
        </button>
      </header>
      <form
        onsubmit={(event) => {
          event.preventDefault();
          submit();
        }}
      >
        <label>
          <span
            >{mode === "open" ? "Project directory" : "Parent directory"}</span
          >
          <input
            bind:this={pathInput}
            bind:value={path}
            autocomplete="off"
            placeholder={mode === "open"
              ? "Directory containing Auralia.toml"
              : "Directory that will contain the project"}
            disabled={busy}
          />
          <small
            >A canonical project contains Cargo.toml and Auralia.toml.</small
          >
        </label>
        {#if mode === "create"}
          <label>
            <span>Project name</span>
            <input
              bind:value={name}
              autocomplete="off"
              placeholder="MyGameAudio"
              disabled={busy}
            />
          </label>
        {/if}
        <footer>
          <button
            class="secondary-button"
            type="button"
            onclick={onClose}
            disabled={busy}>Cancel</button
          >
          <button
            class="primary-button"
            type="submit"
            disabled={busy ||
              !path.trim() ||
              (mode === "create" && !name.trim())}
          >
            {busy
              ? "Working…"
              : mode === "open"
                ? "Open project"
                : "Create project"}
          </button>
        </footer>
      </form>
    </div>
  </div>
{/if}
