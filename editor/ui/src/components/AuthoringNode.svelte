<script lang="ts">
  import type { AuthoringNodeSummary } from "../lib/api.generated";
  import Icon from "./Icon.svelte";

  export let node: AuthoringNodeSummary;
  export let depth = 0;

  function iconFor(kind: string): string {
    const normalized = kind.toLowerCase();
    if (normalized.includes("audio") || normalized.includes("play"))
      return "audio";
    if (normalized.includes("timeline") || normalized.includes("tempo"))
      return "music";
    if (normalized.includes("instrument") || normalized.includes("generator"))
      return "plugin";
    if (normalized.includes("action") || normalized.includes("marker"))
      return "event";
    if (normalized.includes("switch") || normalized.includes("blend"))
      return "parameter";
    return "node";
  }
</script>

<div class="node-branch" data-depth={depth}>
  <article
    class="authoring-node"
    data-node-id={node.id}
    data-node-kind={node.kind}
  >
    <span class="node-port input" aria-hidden="true"></span>
    <span class="node-kind-icon"
      ><Icon name={iconFor(node.kind)} size={15} /></span
    >
    <span class="node-copy">
      <strong>{node.label}</strong>
      <small
        >{node.kind}{#if node.detail}
          · {node.detail}{/if}</small
      >
    </span>
    {#if node.weight != null}<span class="node-weight"
        >{Math.round(node.weight * 100)}%</span
      >{/if}
    <span class="node-port output" aria-hidden="true"></span>
  </article>

  {#if node.children.length}
    <div class="node-children" class:multiple={node.children.length > 1}>
      {#each node.children as child (child.id)}
        <svelte:self node={child} depth={depth + 1} />
      {/each}
    </div>
  {/if}
</div>
