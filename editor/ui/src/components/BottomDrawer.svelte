<script lang="ts">
  import type {
    BuildJob,
    EditorSnapshot,
    LspDiagnostic,
  } from "../lib/api.generated";
  import type { ActivityNotice, BottomTab } from "../lib/editor/types";
  import Icon from "./Icon.svelte";

  export let active: BottomTab = "problems";
  export let collapsed = true;
  export let diagnostics: LspDiagnostic[] = [];
  export let buildJobs: BuildJob[] = [];
  export let snapshot: EditorSnapshot;
  export let notices: ActivityNotice[] = [];
  export let onTab: (tab: BottomTab) => void = () => {};
  export let onToggle = () => {};
  export let onBuild = () => {};
  export let onCancelBuild: (id: string) => void = () => {};
  export let onRevealDiagnostic: (diagnostic: LspDiagnostic) => void = () => {};

  const tabs: Array<{ id: BottomTab; label: string; icon: string }> = [
    { id: "problems", label: "Problems", icon: "warning" },
    { id: "build", label: "Build", icon: "build" },
    { id: "profiler", label: "Profiler", icon: "meter" },
    { id: "meter", label: "Meter", icon: "audio" },
    { id: "activity", label: "Activity", icon: "info" },
  ];

  function countFor(tab: BottomTab): number {
    if (tab === "problems") return diagnostics.length;
    if (tab === "build")
      return buildJobs.filter(
        (job) => job.status === "running" || job.status === "failed",
      ).length;
    return 0;
  }

  function progress(job: BuildJob): number {
    return Math.max(0, Math.min(100, Math.round(job.progress * 100)));
  }

  function peakPercent(db: number): number {
    return Math.max(0, Math.min(100, ((db + 60) / 60) * 100));
  }

  function shortPath(path: string): string {
    const pieces = path.replaceAll("\\", "/").split("/");
    return pieces.slice(-3).join("/");
  }
</script>

<section
  class:collapsed
  class="bottom-drawer"
  aria-label="Diagnostics and execution drawer"
>
  <header class="drawer-tabs">
    <div class="drawer-tab-list" role="tablist" aria-label="Bottom panels">
      {#each tabs as tab}
        <button
          class:active={active === tab.id && !collapsed}
          type="button"
          role="tab"
          aria-selected={active === tab.id && !collapsed}
          onclick={() => {
            onTab(tab.id);
            if (collapsed) onToggle();
          }}
        >
          <Icon name={tab.icon} size={13} />
          <span>{tab.label}</span>
          {#if countFor(tab.id) > 0}<em>{countFor(tab.id)}</em>{/if}
        </button>
      {/each}
    </div>
    <div class="drawer-summary">
      {#if collapsed}
        {#if diagnostics.length}
          <span class="summary-warning"
            ><Icon name="warning" size={12} />{diagnostics.length} problem{diagnostics.length ===
            1
              ? ""
              : "s"}</span
          >
        {:else}
          <span><Icon name="check" size={12} />No blocking problems</span>
        {/if}
      {/if}
    </div>
    <button
      class="icon-button drawer-toggle"
      type="button"
      onclick={onToggle}
      aria-label={collapsed ? "Expand bottom drawer" : "Collapse bottom drawer"}
    >
      <Icon name={collapsed ? "chevron-up" : "chevron-down"} size={14} />
    </button>
  </header>

  {#if !collapsed}
    <div class="drawer-content" role="tabpanel" data-testid={"panel-" + active}>
      {#if active === "problems"}
        <div class="problems-panel">
          <header class="drawer-panel-heading">
            <div>
              <strong>Project problems</strong><span
                >Incremental compiler and source diagnostics</span
              >
            </div>
            <div class="severity-legend">
              <span><i class="error"></i>{diagnostics.length} active</span>
            </div>
          </header>
          <div class="problem-list">
            {#if !diagnostics.length}
              <div class="drawer-empty compact">
                <Icon name="check" size={22} />
                <strong>No compiler diagnostics</strong>
                <span
                  >The current authoring revision is structurally valid.</span
                >
              </div>
            {/if}
            {#each diagnostics as diagnostic}
              <button
                type="button"
                onclick={() => onRevealDiagnostic(diagnostic)}
              >
                <span class="problem-severity"
                  ><Icon name="error" size={14} /></span
                >
                <span class="problem-code">{diagnostic.code}</span>
                <span class="problem-message">{diagnostic.message}</span>
                <span class="problem-location" title={diagnostic.location.path}>
                  {shortPath(diagnostic.location.path)}:{diagnostic.location
                    .start}
                </span>
                <Icon name="chevron-right" size={13} />
              </button>
            {/each}
          </div>
        </div>
      {:else if active === "build"}
        <div class="build-panel" data-testid="panel-build">
          <header class="drawer-panel-heading">
            <div>
              <strong>Bank builds</strong><span
                >Artifacts are produced from an immutable source revision.</span
              >
            </div>
            <button class="primary-button small" type="button" onclick={onBuild}
              ><Icon name="build" size={13} />Build changed</button
            >
          </header>
          <div class="build-list">
            {#if !buildJobs.length}
              <div class="drawer-empty compact">
                <Icon name="bank" size={22} />
                <strong>No build in this session</strong>
                <span>Build the default Bank to inspect artifact evidence.</span
                >
              </div>
            {/if}
            {#each [...buildJobs].reverse() as job}
              <article
                class:failed={job.status === "failed"}
                class:running={job.status === "running"}
              >
                <header>
                  <span class="build-state">
                    <Icon
                      name={job.status === "succeeded"
                        ? "check"
                        : job.status === "failed"
                          ? "error"
                          : "build"}
                      size={15}
                    />
                  </span>
                  <div>
                    <strong>{job.bank ?? "default"} · {job.profile}</strong>
                    <span>Revision {job.input_revision} · {job.status}</span>
                  </div>
                  <em
                    >{job.artifact_bytes == null
                      ? "—"
                      : Math.round(job.artifact_bytes / 1024) + " KiB"}</em
                  >
                  {#if job.status === "running"}
                    <button
                      class="secondary-button small"
                      type="button"
                      onclick={() => onCancelBuild(job.id)}>Cancel</button
                    >
                  {/if}
                </header>
                <div class="build-progress">
                  <span style={"width:" + progress(job) + "%"}></span>
                </div>
                <p>{job.message}</p>
                {#if job.output}<code title={job.output}>{job.output}</code
                  >{/if}
                {#if job.artifact}
                  <div class="artifact-evidence">
                    <span>
                      <span>Resources</span><strong
                        >{job.resource_count ??
                          job.artifact.resources.length}</strong
                      >
                    </span>
                    <span
                      ><small>SHA-256</small><code
                        >{job.artifact_sha256?.slice(0, 16)}…</code
                      ></span
                    >
                    <span
                      ><small>Target</small><strong
                        >{job.artifact.build_target}</strong
                      ></span
                    >
                    <span
                      ><small>Default</small><strong
                        >{job.artifact.default_entry ?? "None"}</strong
                      ></span
                    >
                  </div>
                {/if}
              </article>
            {/each}
          </div>
        </div>
      {:else if active === "profiler"}
        <div class="profiler-panel">
          <header class="drawer-panel-heading">
            <div>
              <strong>Local preview telemetry</strong><span
                >Selection-aware Runtime summary</span
              >
            </div>
            <span class="read-model-badge">LIVE SUMMARY</span>
          </header>
          <div class="profiler-cards">
            <article>
              <small>CPU</small><strong
                >{snapshot.profiler.cpu_percent.toFixed(2)}%</strong
              ><span>Preview Runtime</span>
            </article>
            <article>
              <small>Voices</small><strong
                >{snapshot.profiler.physical_voices}<em>
                  / {snapshot.profiler.voices}</em
                ></strong
              ><span>Physical / logical</span>
            </article>
            <article>
              <small>Peak</small><strong
                >{snapshot.profiler.master_peak_db.toFixed(1)} dB</strong
              ><span>Master output</span>
            </article>
            <article class:xrun={snapshot.profiler.xruns > 0}>
              <small>XRuns</small><strong>{snapshot.profiler.xruns}</strong
              ><span>Audio device</span>
            </article>
          </div>
          <div class="capability-note">
            <Icon name="info" size={14} />
            <span
              >Per-instance Event Trace is not exposed by the current Runtime
              contract. This panel shows only real aggregate telemetry.</span
            >
          </div>
        </div>
      {:else if active === "meter"}
        <div class="meter-panel">
          <header class="drawer-panel-heading">
            <div>
              <strong>Master output</strong><span
                >{snapshot.preview.device_state}</span
              >
            </div>
            <strong class="meter-readout"
              >{snapshot.profiler.master_peak_db.toFixed(1)} dBFS</strong
            >
          </header>
          <div
            class="horizontal-meter"
            role="meter"
            aria-label="Master peak"
            aria-valuemin="-60"
            aria-valuemax="0"
            aria-valuenow={snapshot.profiler.master_peak_db}
          >
            <div class="meter-zones"></div>
            <span
              style={"width:" +
                peakPercent(snapshot.profiler.master_peak_db) +
                "%"}
            ></span>
            <div class="meter-ticks">
              <i>-60</i><i>-36</i><i>-18</i><i>-6</i><i>0</i>
            </div>
          </div>
        </div>
      {:else}
        <div class="activity-panel">
          <header class="drawer-panel-heading">
            <div>
              <strong>Activity</strong><span
                >Human-readable authoring and Runtime events</span
              >
            </div>
          </header>
          <div class="activity-list">
            {#if !notices.length}<div class="drawer-empty compact">
                <Icon name="info" size={22} /><strong>No activity yet</strong>
              </div>{/if}
            {#each [...notices].reverse() as notice}
              <article class={notice.severity}>
                <span
                  ><Icon
                    name={notice.severity === "error"
                      ? "error"
                      : notice.severity === "warning"
                        ? "warning"
                        : notice.severity === "success"
                          ? "check"
                          : "info"}
                    size={13}
                  /></span
                >
                <time>{notice.time}</time>
                <div>
                  <strong>{notice.title}</strong>{#if notice.detail}<small
                      >{notice.detail}</small
                    >{/if}
                </div>
              </article>
            {/each}
          </div>
        </div>
      {/if}
    </div>
  {/if}
</section>
