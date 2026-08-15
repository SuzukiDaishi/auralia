<script lang="ts">
  import type { JsonValue, ResourceSummary } from "../lib/api.generated";
  import type { PropertyCommitState } from "../lib/editor/types";
  import Icon from "./Icon.svelte";

  export let selected: ResourceSummary | null = null;
  export let properties: Record<string, JsonValue> = {};
  export let draft: Record<string, JsonValue> = {};
  export let commitState: PropertyCommitState | null = null;
  export let diagnostics = 0;
  export let revision = 0;
  export let collapsed = false;
  export let onDraft: (property: string, value: JsonValue) => void = () => {};
  export let onCommit: (property: string) => void = () => {};
  export let onOpenDiagnostics = () => {};
  export let onClose = () => {};

  interface NumericMeta {
    min: number;
    max: number;
    step: number;
    unit: string;
  }

  const labels: Record<string, string> = {
    gain_db: "Volume",
    pitch_semitones: "Pitch",
    priority: "Priority",
    pan: "Pan",
    spread: "Spread",
    max_instances: "Max Instances",
    fade_in_ms: "Fade In",
    fade_out_ms: "Fade Out",
  };

  function labelFor(property: string): string {
    return (
      labels[property] ??
      property
        .split("_")
        .map((part) => part.charAt(0).toUpperCase() + part.slice(1))
        .join(" ")
    );
  }

  function numericMeta(property: string, value: number): NumericMeta {
    if (property.includes("gain") || property.endsWith("_db")) {
      return { min: -96, max: 24, step: 0.1, unit: "dB" };
    }
    if (property.includes("pitch") || property.includes("semitone")) {
      return { min: -48, max: 48, step: 0.01, unit: "st" };
    }
    if (property.includes("frequency") || property.endsWith("_hz")) {
      return { min: 20, max: 20_000, step: 1, unit: "Hz" };
    }
    if (property.endsWith("_ms")) {
      return { min: 0, max: Math.max(5_000, value * 2), step: 1, unit: "ms" };
    }
    if (property.includes("priority")) {
      return { min: 0, max: 255, step: 1, unit: "" };
    }
    if (property.includes("pan")) {
      return { min: -1, max: 1, step: 0.01, unit: "" };
    }
    return {
      min: Math.min(0, value),
      max: Math.max(100, value * 2),
      step: 0.01,
      unit: "",
    };
  }

  function numberInput(property: string, value: string) {
    const parsed = Number(value);
    if (Number.isFinite(parsed)) onDraft(property, parsed);
  }

  function textInput(property: string, value: string, current: JsonValue) {
    if (typeof current === "boolean") {
      onDraft(property, value === "true");
    } else {
      onDraft(property, value);
    }
  }

  function keydown(event: KeyboardEvent, property: string) {
    if (event.key === "Enter") {
      event.preventDefault();
      onCommit(property);
    } else if (event.key === "Escape") {
      event.preventDefault();
      onDraft(property, properties[property]);
      (event.currentTarget as HTMLInputElement).blur();
    }
  }

  $: propertyEntries = Object.entries(draft);
</script>

{#if !collapsed}
  <aside
    class="selection-inspector"
    aria-label="Selection Inspector"
    data-testid="inspector"
    data-resource-id={selected?.id ?? ""}
  >
    <header class="panel-header">
      <div>
        <span class="eyebrow">INSPECTOR</span>
        <strong>{selected?.name ?? "No selection"}</strong>
      </div>
      <button
        class="icon-button subtle"
        type="button"
        onclick={onClose}
        aria-label="Close Inspector"
        title="Hide Inspector"
      >
        <Icon name="panel-right" size={14} />
      </button>
    </header>

    {#if !selected}
      <div class="inspector-empty">
        <div class="empty-icon"><Icon name="parameter" size={22} /></div>
        <strong>Select an audio object</strong>
        <p>
          The Inspector shows only properties that belong to the current
          selection.
        </p>
      </div>
    {:else}
      <section class="identity-card">
        <div class="resource-avatar">
          <Icon
            name={selected.kind.toLowerCase() === "audio"
              ? "audio"
              : selected.kind.toLowerCase() === "event"
                ? "event"
                : "parameter"}
            size={18}
          />
        </div>
        <div>
          <strong>{selected.name}</strong>
          <span>{selected.kind} · Local source</span>
        </div>
        <span class="revision-badge">r{revision}</span>
      </section>

      {#if diagnostics > 0}
        <button
          class="selection-diagnostic"
          type="button"
          onclick={onOpenDiagnostics}
        >
          <Icon name="warning" size={14} />
          <span
            >{diagnostics} diagnostic{diagnostics === 1 ? "" : "s"} affect this source</span
          >
          <Icon name="chevron-right" size={13} />
        </button>
      {/if}

      <section class="inspector-section" aria-labelledby="properties-heading">
        <header>
          <h3 id="properties-heading">Local properties</h3>
          <span>{propertyEntries.length}</span>
        </header>
        {#if !propertyEntries.length}
          <div class="section-empty">
            <span>No local overrides</span>
            <small
              >This object uses defaults or has no editable core properties.</small
            >
          </div>
        {/if}
        {#each propertyEntries as [property, value]}
          <div
            class:committing={commitState?.property === property &&
              ["previewing", "saving"].includes(commitState.state)}
            class="property-row"
          >
            <div class="property-heading">
              <label for={"property-" + property}>{labelFor(property)}</label>
              <span class="source-chip" title="Value is authored locally"
                >LOCAL</span
              >
            </div>

            {#if typeof value === "number"}
              {@const meta = numericMeta(property, value)}
              <div class="numeric-property">
                <input
                  class="property-slider"
                  type="range"
                  min={meta.min}
                  max={meta.max}
                  step={meta.step}
                  {value}
                  disabled={commitState?.property === property &&
                    ["previewing", "saving"].includes(commitState.state)}
                  aria-label={property + " slider"}
                  oninput={(event) =>
                    numberInput(property, event.currentTarget.value)}
                  onchange={() => onCommit(property)}
                />
                <div class="value-box">
                  <input
                    id={"property-" + property}
                    type="number"
                    min={meta.min}
                    max={meta.max}
                    step={meta.step}
                    {value}
                    disabled={commitState?.property === property &&
                      ["previewing", "saving"].includes(commitState.state)}
                    aria-label={property}
                    oninput={(event) =>
                      numberInput(property, event.currentTarget.value)}
                    onblur={() => onCommit(property)}
                    onkeydown={(event) => keydown(event, property)}
                  />
                  {#if meta.unit}<span>{meta.unit}</span>{/if}
                </div>
              </div>
            {:else if typeof value === "boolean"}
              <label class="toggle-property">
                <input
                  id={"property-" + property}
                  type="checkbox"
                  checked={value}
                  disabled={commitState?.property === property &&
                    ["previewing", "saving"].includes(commitState.state)}
                  aria-label={property}
                  onchange={(event) => {
                    onDraft(property, event.currentTarget.checked);
                    onCommit(property);
                  }}
                />
                <span aria-hidden="true"></span>
                <em>{value ? "On" : "Off"}</em>
              </label>
            {:else}
              <input
                id={"property-" + property}
                class="text-property"
                type="text"
                value={String(value ?? "")}
                disabled={commitState?.property === property &&
                  ["previewing", "saving"].includes(commitState.state)}
                aria-label={property}
                oninput={(event) =>
                  textInput(property, event.currentTarget.value, value)}
                onblur={() => onCommit(property)}
                onkeydown={(event) => keydown(event, property)}
              />
            {/if}

            <div class="property-status" aria-live="polite">
              {#if commitState?.property === property}
                {#if commitState.state === "previewing"}Validating…
                {:else if commitState.state === "saving"}Saving…
                {:else if commitState.state === "saved"}<Icon
                    name="check"
                    size={11}
                  /> Saved
                {:else if commitState.state === "conflict"}<Icon
                    name="warning"
                    size={11}
                  /> Source changed
                {:else if commitState.state === "error"}<Icon
                    name="error"
                    size={11}
                  />
                  {commitState.message ?? "Failed"}
                {/if}
              {:else}
                <span>Effective: {String(value)}</span>
              {/if}
            </div>
          </div>
        {/each}
      </section>

      <section
        class="inspector-section source-section"
        aria-labelledby="source-heading"
      >
        <header><h3 id="source-heading">Source</h3></header>
        <dl>
          <div>
            <dt>Path</dt>
            <dd title={selected.path}>{selected.path}</dd>
          </div>
          <div>
            <dt>Resource ID</dt>
            <dd title={selected.id}>{selected.id}</dd>
          </div>
          <div>
            <dt>Ownership</dt>
            <dd>Canonical source</dd>
          </div>
        </dl>
      </section>
    {/if}
  </aside>
{/if}
