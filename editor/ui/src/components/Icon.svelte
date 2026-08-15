<script lang="ts">
  export let name = "circle";
  export let size = 16;
  export let strokeWidth = 1.8;
</script>

<svg
  class="icon"
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width={strokeWidth}
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
>
  {#if name === "play"}
    <path d="m8 5 11 7-11 7z" />
  {:else if name === "pause"}
    <path d="M9 5v14M15 5v14" />
  {:else if name === "stop"}
    <rect x="6" y="6" width="12" height="12" rx="1.5" />
  {:else if name === "loop"}
    <path
      d="M17 2.5 21 6l-4 3.5M3 11V9a3 3 0 0 1 3-3h15M7 21.5 3 18l4-3.5M21 13v2a3 3 0 0 1-3 3H3"
    />
  {:else if name === "undo"}
    <path d="M9 7 4 12l5 5M5 12h8a6 6 0 0 1 6 6" />
  {:else if name === "redo"}
    <path d="m15 7 5 5-5 5M19 12h-8a6 6 0 0 0-6 6" />
  {:else if name === "search"}
    <circle cx="11" cy="11" r="6.5" /><path d="m16 16 4 4" />
  {:else if name === "command"}
    <path
      d="M9 6a3 3 0 1 0-3 3h12a3 3 0 1 0-3-3v12a3 3 0 1 0 3-3H6a3 3 0 1 0 3 3z"
    />
  {:else if name === "build"}
    <path d="m14 4 6 6-10 10H4v-6zM12 6l6 6M4 20l4-1-3-3z" />
  {:else if name === "folder"}
    <path d="M3 6.5h6l2 2h10v9.5a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />
  {:else if name === "event"}
    <path d="M5 4h8l6 6v10H5zM13 4v6h6" /><path d="m9 16 2.5-4 2.5 4" />
  {:else if name === "audio"}
    <path d="M4 14v-4M8 18V6M12 15V9M16 20V4M20 14v-4" />
  {:else if name === "music"}
    <path d="M9 18V6l10-2v12M9 9l10-2" /><circle
      cx="6.5"
      cy="18"
      r="2.5"
    /><circle cx="16.5" cy="16" r="2.5" />
  {:else if name === "midi"}
    <rect x="3" y="5" width="18" height="14" rx="2" /><path
      d="M7 5v8M11 5v8M15 5v8M19 5v8M5 13h14"
    />
  {:else if name === "parameter"}
    <path d="M4 6h10M18 6h2M4 12h2M10 12h10M4 18h7M15 18h5" /><circle
      cx="16"
      cy="6"
      r="2"
    /><circle cx="8" cy="12" r="2" /><circle cx="13" cy="18" r="2" />
  {:else if name === "bus"}
    <path d="M5 4v16M12 4v16M19 4v16M3 8h4M10 15h4M17 10h4" />
  {:else if name === "bank"}
    <path d="m4 7 8-4 8 4-8 4zM4 7v10l8 4 8-4V7M12 11v10" />
  {:else if name === "warning"}
    <path d="M12 3 2.8 20h18.4z" /><path d="M12 9v5M12 17.5h.01" />
  {:else if name === "error"}
    <circle cx="12" cy="12" r="9" /><path d="m9 9 6 6M15 9l-6 6" />
  {:else if name === "info"}
    <circle cx="12" cy="12" r="9" /><path d="M12 11v6M12 7h.01" />
  {:else if name === "check"}
    <path d="m4 12 5 5L20 6" />
  {:else if name === "chevron-down"}
    <path d="m7 9 5 5 5-5" />
  {:else if name === "chevron-up"}
    <path d="m7 15 5-5 5 5" />
  {:else if name === "chevron-right"}
    <path d="m9 7 5 5-5 5" />
  {:else if name === "chevron-left"}
    <path d="m15 7-5 5 5 5" />
  {:else if name === "panel-left"}
    <rect x="3" y="4" width="18" height="16" rx="2" /><path d="M9 4v16" />
  {:else if name === "panel-right"}
    <rect x="3" y="4" width="18" height="16" rx="2" /><path d="M15 4v16" />
  {:else if name === "more"}
    <circle cx="5" cy="12" r="1" fill="currentColor" stroke="none" /><circle
      cx="12"
      cy="12"
      r="1"
      fill="currentColor"
      stroke="none"
    /><circle cx="19" cy="12" r="1" fill="currentColor" stroke="none" />
  {:else if name === "sun"}
    <circle cx="12" cy="12" r="4" /><path
      d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"
    />
  {:else if name === "moon"}
    <path d="M20 15.5A8.5 8.5 0 0 1 8.5 4 8.5 8.5 0 1 0 20 15.5z" />
  {:else if name === "close"}
    <path d="m6 6 12 12M18 6 6 18" />
  {:else if name === "external"}
    <path d="M14 4h6v6M20 4l-9 9M18 13v6H5V6h6" />
  {:else if name === "meter"}
    <path d="M4 20V10M9 20V4M14 20v-7M19 20V7" />
  {:else if name === "plugin"}
    <path d="M8 4v4M16 4v4M5 8h14v4a7 7 0 0 1-14 0zM12 19v2" />
  {:else if name === "node"}
    <rect x="7" y="7" width="10" height="10" rx="2" /><path
      d="M2 12h5M17 12h5"
    />
  {:else}
    <circle cx="12" cy="12" r="8" />
  {/if}
</svg>
