<script lang="ts">
  import type { LspDiagnostic, ResourceSummary } from "../lib/api.generated";
  import {
    filterResources,
    type FlattenedResource,
  } from "../lib/editor/resources";
  import type { BrowserTab } from "../lib/editor/types";
  import Icon from "./Icon.svelte";

  export let resources: ResourceSummary[] = [];
  export let selectedId: string | null = null;
  export let diagnostics: LspDiagnostic[] = [];
  export let activeTab: BrowserTab = "objects";
  export let query = "";
  export let collapsed = false;
  export let onTab: (tab: BrowserTab) => void = () => {};
  export let onQuery: (query: string) => void = () => {};
  export let onSelect: (resource: ResourceSummary) => void = () => {};
  export let onCollapse = () => {};

  let treeElement: HTMLDivElement | null = null;

  const tabs: Array<{ id: BrowserTab; label: string; icon: string }> = [
    { id: "objects", label: "Objects", icon: "event" },
    { id: "assets", label: "Assets", icon: "audio" },
    { id: "search", label: "Search", icon: "search" },
  ];

  function accepts(row: FlattenedResource): boolean {
    if (activeTab === "search") return true;
    if (activeTab === "assets") {
      return (
        row.resource.id.startsWith("media:") || row.kind.document === "midi"
      );
    }
    if (activeTab === "banks") return row.kind.category === "build";
    return (
      !row.resource.id.startsWith("media:") &&
      !["build", "section"].includes(row.kind.category)
    );
  }

  function iconFor(row: FlattenedResource): string {
    if (row.kind.document === "audio") return "audio";
    if (row.kind.document === "event") return "event";
    if (row.kind.document === "music") return "music";
    if (row.kind.document === "midi") return "midi";
    if (row.kind.document === "mixer") return "bus";
    if (row.kind.document === "bank") return "bank";
    if (row.kind.document === "control") return "parameter";
    return "folder";
  }

  function diagnosticsFor(resource: ResourceSummary): number {
    return diagnostics.filter(
      (diagnostic) =>
        diagnostic.location.path.replaceAll("\\", "/") ===
        resource.path.replaceAll("\\", "/"),
    ).length;
  }

  function group(
    rows: FlattenedResource[],
  ): Array<{ id: string; name: string; rows: FlattenedResource[] }> {
    const grouped: Array<{
      id: string;
      name: string;
      rows: FlattenedResource[];
    }> = [];
    for (const row of rows) {
      const current = grouped.find((section) => section.id === row.sectionId);
      if (current) current.rows.push(row);
      else
        grouped.push({ id: row.sectionId, name: row.sectionName, rows: [row] });
    }
    return grouped;
  }

  function treeKeydown(event: KeyboardEvent) {
    if (!treeElement) return;
    const items = [
      ...treeElement.querySelectorAll<HTMLButtonElement>('[role="treeitem"]'),
    ];
    const index = items.indexOf(event.target as HTMLButtonElement);
    if (index < 0) return;
    let next = index;
    if (event.key === "ArrowDown") next = Math.min(items.length - 1, index + 1);
    else if (event.key === "ArrowUp") next = Math.max(0, index - 1);
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = items.length - 1;
    else if (event.key === "Enter") {
      event.preventDefault();
      items[index]?.click();
      return;
    } else return;
    event.preventDefault();
    items[next]?.focus();
  }

  $: allMatches = filterResources(resources, query);
  $: visibleRows = allMatches.filter(accepts);
  $: groups = group(visibleRows);
  $: placeholder =
    activeTab === "assets"
      ? "Search assets…"
      : activeTab === "banks"
        ? "Search Banks…"
        : activeTab === "search"
          ? "type:event path:audio…"
          : "Search objects…";
</script>

{#if !collapsed}
  <aside class="resource-browser" aria-label="Resource Browser">
    <header class="panel-header">
      <div>
        <span class="eyebrow">PROJECT</span>
        <strong>Resource Browser</strong>
      </div>
      <button
        class="icon-button subtle"
        type="button"
        onclick={onCollapse}
        aria-label="Hide Resource Browser"
        title="Hide Browser"
      >
        <Icon name="panel-left" size={14} />
      </button>
    </header>

    <nav class="browser-tabs" aria-label="Resource kinds">
      {#each tabs as tab}
        <button
          class:active={activeTab === tab.id}
          type="button"
          onclick={() => onTab(tab.id)}
          aria-current={activeTab === tab.id ? "page" : undefined}
        >
          <Icon name={tab.icon} size={14} />
          <span>{tab.label}</span>
        </button>
      {/each}
    </nav>

    <label class="browser-search">
      <Icon name="search" size={14} />
      <input
        value={query}
        oninput={(event) => onQuery(event.currentTarget.value)}
        {placeholder}
        aria-label="Filter resources"
        autocomplete="off"
      />
      {#if query}
        <button
          type="button"
          onclick={() => onQuery("")}
          aria-label="Clear resource filter"
          ><Icon name="close" size={12} /></button
        >
      {:else}
        <kbd>Ctrl P</kbd>
      {/if}
    </label>

    <div class="browser-context">
      <span
        >{activeTab === "search"
          ? "All resources"
          : tabs.find((tab) => tab.id === activeTab)?.label}</span
      >
      <em>{visibleRows.length}</em>
    </div>

    <div
      class="resource-tree"
      role="tree"
      aria-label="Project resources"
      data-testid="resource-tree"
      tabindex="-1"
      bind:this={treeElement}
      onkeydown={treeKeydown}
    >
      {#if !groups.length}
        <div class="browser-empty">
          <Icon
            name={query ? "search" : activeTab === "banks" ? "bank" : "folder"}
            size={22}
          />
          <strong
            >{query
              ? "No matching resources"
              : "No " + activeTab + " in this project"}</strong
          >
          <span
            >{query
              ? "Try another name, type:, or path: filter."
              : "Only real indexed resources appear here."}</span
          >
        </div>
      {/if}
      {#each groups as section}
        <section class="resource-group" aria-label={section.name}>
          <header>
            <Icon name="chevron-down" size={12} />
            <strong>{section.name}</strong>
            <span>{section.rows.length}</span>
          </header>
          {#each section.rows as row}
            <button
              class:selected={selectedId === row.resource.id}
              type="button"
              role="treeitem"
              aria-level={Math.max(1, row.depth)}
              aria-selected={selectedId === row.resource.id}
              tabindex={selectedId === row.resource.id ||
              (!selectedId && row === section.rows[0])
                ? 0
                : -1}
              data-resource-id={row.resource.id}
              onclick={() => onSelect(row.resource)}
              title={row.resource.path}
            >
              <span class={"resource-kind " + row.kind.category}
                ><Icon name={iconFor(row)} size={14} /></span
              >
              <span class="resource-name">
                <strong>{row.resource.name}</strong>
                <small>{row.kind.label}</small>
              </span>
              {#if diagnosticsFor(row.resource) > 0}
                <em class="resource-problem" title="Diagnostics"
                  ><Icon name="error" size={11} />{diagnosticsFor(
                    row.resource,
                  )}</em
                >
              {/if}
            </button>
          {/each}
        </section>
      {/each}
    </div>

    <footer class="browser-footer">
      <span><i class="source-state"></i>Canonical source</span>
      <span>{resources.length} section{resources.length === 1 ? "" : "s"}</span>
    </footer>
  </aside>
{/if}
