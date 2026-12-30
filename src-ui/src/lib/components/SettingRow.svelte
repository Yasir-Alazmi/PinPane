<script lang="ts">
  import type { Snippet } from 'svelte';

  interface Props {
    title: string;
    hint?: string;
    /** Longer text under the row, such as what is new in an update. */
    detail?: string;
    /** Another setting has made this one meaningless for now. */
    off?: boolean;
    children?: Snippet;
  }

  let { title, hint = '', detail = '', off = false, children }: Props = $props();
</script>

<li inert={off} class:off>
  <div class="words">
    <b><bdi>{title}</bdi></b>
    {#if hint}<p>{hint}</p>{/if}
  </div>
  {@render children?.()}
  {#if detail}<pre dir="auto">{detail}</pre>{/if}
</li>

<style>
  li {
    display: flex;
    min-height: 56px;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 20px;
    padding: 9px 0;
    break-inside: avoid;
  }
  li:not(:last-child) {
    border-bottom: 1px solid var(--pin-border);
  }
  .off {
    opacity: 0.5;
  }
  .words {
    min-width: 0;
    flex: 1 1 230px;
    overflow-wrap: anywhere;
  }
  b {
    font-weight: 550;
  }
  p {
    max-width: 58ch;
    color: var(--pin-text-muted);
    font-size: 13px;
    line-height: 1.55;
  }
  pre {
    flex-basis: 100%;
    color: var(--pin-text-muted);
    font: inherit;
    font-size: 13px;
    line-height: 1.6;
    white-space: pre-wrap;
  }
</style>
