<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { HTMLAttributes } from 'svelte/elements';

  interface Props extends HTMLAttributes<HTMLDivElement> {
    /** The button that opened it. */
    from: HTMLElement;
    wide: number;
    /** Next to the button, not above or below it. */
    beside?: boolean;
    isRtl: boolean;
    onClose: () => void;
    children: Snippet;
  }

  let { from, wide, beside = false, isRtl, onClose, children, ...rest }: Props = $props();

  let menuRef = $state<HTMLElement | null>(null);

  let at = $derived.by(() => {
    const box = from.getBoundingClientRect();
    const width = Math.min(wide, window.innerWidth - 12);
    const wanted = beside ? (isRtl ? box.left - width - 6 : box.right + 6) : isRtl ? box.left : box.right - width;
    const left = Math.max(6, Math.min(wanted, window.innerWidth - width - 6));
    const up = box.top > window.innerHeight / 2;
    const near = beside ? (up ? box.bottom : box.top) : up ? box.top - 6 : box.bottom + 6;
    const vertical = up
      ? `bottom: ${window.innerHeight - near}px; max-height: ${near - 6}px`
      : `top: ${near}px; max-height: ${window.innerHeight - near - 6}px`;
    return `left: ${left}px; width: ${width}px; ${vertical};`;
  });

  function closeOnEscape(event: KeyboardEvent) {
    if (event.key !== 'Escape') return;
    event.preventDefault();
    event.stopPropagation();
    from.focus();
    onClose();
  }

  function closeOutside(event: PointerEvent) {
    if (!(event.target instanceof Node)) return;
    if (!menuRef?.contains(event.target) && !from.contains(event.target)) onClose();
  }
</script>

<svelte:window onkeydowncapture={closeOnEscape} onpointerdowncapture={closeOutside} onresize={onClose} />

<div {...rest} bind:this={menuRef} class="menu pin-popover" role="group" dir={isRtl ? 'rtl' : 'ltr'} style={at}>
  {@render children()}
</div>

<style>
  .menu {
    position: fixed;
    z-index: 50;
    overflow-y: auto;
    padding: 6px;
    font-size: 13px;
    pointer-events: auto;
    user-select: none;
  }
  .menu :global(.row) {
    display: flex;
    width: 100%;
    min-height: 36px;
    align-items: center;
    gap: 2px;
    padding: 0 10px;
    border-radius: 7px;
    text-align: start;
  }
  .menu :global(.press) {
    gap: 10px;
    cursor: pointer;
  }
  .menu :global(.press > span) {
    min-width: 0;
    flex: 1;
  }
  .menu :global(.press:hover:not(:disabled)) {
    background: var(--pin-hover);
  }
  .menu :global(.press[aria-pressed='true']) {
    color: var(--pin-accent-text);
  }
  .menu :global(.press:disabled) {
    opacity: 0.45;
    cursor: default;
  }
  .menu :global(.last) {
    margin-top: 4px;
    border-top: 1px solid var(--pin-border-subtle);
    border-radius: 0 0 7px 7px;
  }
</style>
