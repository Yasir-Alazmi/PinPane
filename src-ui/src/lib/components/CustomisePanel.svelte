<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { UiStrings } from '../i18n';
  import Icon from './Icon.svelte';

  interface Props {
    title: string;
    strings: UiStrings;
    onReset: () => void;
    onClose: () => void;
    children: Snippet;
  }

  let { title, strings, onReset, onClose, children }: Props = $props();
</script>

<aside aria-label={title} data-customise-panel>
  <header>
    <h2>{title}</h2>
    <button type="button" class="pin-btn-ghost close" onclick={onClose} aria-label={strings.close} title={strings.close}>
      <Icon name="close" size={14} />
    </button>
  </header>
  {@render children()}
  <button type="button" class="pin-btn-surface reset" data-reset onclick={onReset}>{strings.home.original}</button>
</aside>

<style>
  aside {
    display: flex;
    width: 300px;
    max-width: 100%;
    flex-shrink: 0;
    flex-direction: column;
    gap: 20px;
    overflow-y: auto;
    padding: 16px;
    border-inline-start: 1px solid var(--pin-border);
    background: var(--pin-chrome);
    font-size: 13px;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  h2 {
    font-size: 14.5px;
    font-weight: 700;
  }
  aside :global(.close) {
    width: 26px;
    height: 26px;
    flex-shrink: 0;
  }
  aside :global(fieldset) {
    display: flex;
    min-width: 0;
    flex-direction: column;
    gap: 8px;
  }
  aside :global(legend) {
    margin-bottom: 8px;
    font-weight: 600;
  }
  aside :global(.layout) {
    display: flex;
    gap: 10px;
    padding: 10px 12px;
    border: 1px solid var(--pin-border);
    border-radius: 8px;
    background: var(--pin-card);
    cursor: pointer;
  }
  aside :global(.layout.chosen) {
    border-color: var(--pin-accent);
    background: var(--pin-accent-soft);
  }
  aside :global(.layout input) {
    margin-top: 4px;
  }
  aside :global(small) {
    display: block;
    margin-top: 2px;
    color: var(--pin-text-muted);
    font-size: 11.5px;
    line-height: 1.5;
  }
  aside :global(.line) {
    display: flex;
    min-height: 28px;
    align-items: center;
    justify-content: space-between;
    cursor: pointer;
  }
  aside :global(.line input) {
    width: 17px;
    height: 17px;
  }
  aside :global(p) {
    color: var(--pin-text-muted);
    font-size: 11.5px;
  }
  .reset {
    min-height: 32px;
  }
  @media (max-width: 720px) {
    aside {
      position: absolute;
      inset: 0;
      z-index: 5;
      width: 100%;
    }
  }
</style>
