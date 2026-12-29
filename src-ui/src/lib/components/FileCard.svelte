<script lang="ts">
  import { withoutExtension } from '../library';
  import type { DocumentFormat } from '../types';
  import FilePicture from './FilePicture.svelte';

  interface Props {
    name: string;
    path: string;
    format: DocumentFormat;
    note?: string;
    stamp?: number;
    /** The picture takes only the height it needs. */
    snug?: boolean;
    onOpen: () => void;
  }

  let { name, path, format, note = '', stamp, snug = false, onOpen }: Props = $props();
</script>

<button type="button" data-card title={path} onclick={onOpen}>
  <span class="picture" class:snug><FilePicture {name} {path} {format} {stamp} /></span>
  <!-- A name keeps its own direction and still starts where the page does. -->
  <span class="name"><bdi>{withoutExtension(name)}</bdi></span>
  {#if note}<span class="note">{note}</span>{/if}
</button>

<style>
  button {
    display: flex;
    width: 100%;
    min-width: 0;
    flex-direction: column;
    border-radius: 6px;
    text-align: start;
    cursor: pointer;
  }
  .picture {
    display: flex;
    width: 100%;
    aspect-ratio: 0.77;
    align-items: flex-end;
    transition: translate 140ms ease-out;
  }
  .snug {
    aspect-ratio: auto;
  }
  button:hover .picture {
    translate: 0 -2px;
  }
  .name,
  .note {
    display: block;
    width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .name {
    margin-top: 8px;
    color: var(--pin-text);
    font-size: 13px;
    font-weight: 600;
  }
  .note {
    color: var(--pin-text-muted);
    font-size: 11.5px;
  }
  @media (prefers-reduced-motion: reduce) {
    .picture {
      transition: none;
    }
  }
</style>
