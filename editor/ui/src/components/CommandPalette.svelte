<script lang="ts">
  import { tick } from "svelte";
  import type { PaletteItem } from "../lib/editor/types";
  import Icon from "./Icon.svelte";

  export let open = false;
  export let mode: "commands" | "resources" = "commands";
  export let query = "";
  export let items: PaletteItem[] = [];
  export let onQuery: (value: string) => void = () => {};
  export let onClose = () => {};

  let input: HTMLInputElement | null = null;
  let activeIndex = 0;

  $: filtered = items.filter((item) => {
    const value = query.trim().toLowerCase();
    if (!value) return true;
    return [item.label, item.detail ?? "", ...(item.keywords ?? [])]
      .join(" ")
      .toLowerCase()
      .includes(value);
  });
  $: if (activeIndex >= filtered.length)
    activeIndex = Math.max(0, filtered.length - 1);
  $: if (open) {
    void tick().then(() => input?.focus());
  }

  async function choose(item: PaletteItem) {
    if (item.disabled) return;
    onClose();
    await item.run();
  }

  function onKeydown(event: KeyboardEvent) {
    if (event.key === "ArrowDown") {
      event.preventDefault();
      activeIndex = Math.min(filtered.length - 1, activeIndex + 1);
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      activeIndex = Math.max(0, activeIndex - 1);
    } else if (event.key === "Enter" && filtered[activeIndex]) {
      event.preventDefault();
      void choose(filtered[activeIndex]);
    } else if (event.key === "Escape") {
      event.preventDefault();
      onClose();
    }
  }
</script>

{#if open}
  <div
    class="palette-backdrop"
    role="presentation"
    onclick={(event) => event.currentTarget === event.target && onClose()}
  >
    <div
      class="command-palette"
      role="dialog"
      aria-modal="true"
      aria-label={mode === "resources" ? "Quick Open" : "Command Palette"}
      data-testid="command-palette"
    >
      <header>
        <Icon name={mode === "resources" ? "search" : "command"} size={18} />
        <input
          bind:this={input}
          value={query}
          oninput={(event) => {
            onQuery(event.currentTarget.value);
            activeIndex = 0;
          }}
          onkeydown={onKeydown}
          placeholder={mode === "resources"
            ? "Open an Event, Asset, Bus, or Bank…"
            : "Type a command…"}
          aria-label={mode === "resources"
            ? "Search resources"
            : "Search commands"}
          autocomplete="off"
        />
        <kbd>Esc</kbd>
      </header>
      <div class="palette-results" role="listbox" aria-label="Results">
        {#if !filtered.length}
          <div class="palette-empty">
            <Icon name="search" size={22} />
            <strong
              >No matching {mode === "resources"
                ? "resources"
                : "commands"}</strong
            >
            <span>Try a name, kind, path, or a shorter phrase.</span>
          </div>
        {/if}
        {#each filtered as item, index}
          <button
            class:active={index === activeIndex}
            class:disabled={item.disabled}
            type="button"
            role="option"
            aria-selected={index === activeIndex}
            disabled={item.disabled}
            onmouseenter={() => (activeIndex = index)}
            onclick={() => void choose(item)}
          >
            <span class="palette-item-icon">
              <Icon
                name={item.category === "Resource" ? "event" : "command"}
                size={15}
              />
            </span>
            <span>
              <strong>{item.label}</strong>
              {#if item.detail}<small>{item.detail}</small>{/if}
            </span>
            <em>{item.category}</em>
            {#if item.shortcut}<kbd>{item.shortcut}</kbd>{/if}
          </button>
        {/each}
      </div>
      <footer>
        <span><kbd>↑↓</kbd> Navigate</span>
        <span><kbd>Enter</kbd> Open</span>
        <span>{filtered.length} result{filtered.length === 1 ? "" : "s"}</span>
      </footer>
    </div>
  </div>
{/if}
