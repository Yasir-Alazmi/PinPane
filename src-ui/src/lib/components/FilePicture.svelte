<script lang="ts">
  import { isSheet, peek, type Look } from '../library';
  import type { DocumentFormat } from '../types';
  import FileBadge from './FileBadge.svelte';
  import Icon from './Icon.svelte';

  interface Props {
    name: string;
    path: string;
    format: DocumentFormat;
    /** Changes when the file does, so its picture is made again. */
    stamp?: number;
    badge?: boolean;
  }

  let { name, path, format, stamp = 0, badge = true }: Props = $props();

  let look = $state.raw<Look | null>(null);
  let wide = $derived(isSheet(format) || format === 'image');
  let rows = $derived(
    look?.kind === 'text' && isSheet(format)
      ? look.text.split('\n').slice(0, 8).map((line) => line.split('  ').slice(0, 5))
      : null,
  );

  $effect(() => {
    void stamp;
    const gone = new AbortController();
    void peek(path, gone.signal).then((next) => {
      if (!gone.signal.aborted) look = next;
    });
    return () => gone.abort();
  });
</script>

<span class="paper" class:wide aria-hidden="true">
  {#if look?.kind === 'image'}
    <img
      src={look.url}
      alt=""
      decoding="async"
      draggable="false"
      onerror={() => {
        look = { kind: 'none' };
      }}
    />
  {:else if rows}
    <table dir="auto">
      <tbody>
        {#each rows as row, line (line)}
          <tr>{#each row as cell, column (column)}<td dir="auto">{cell}</td>{/each}</tr>
        {/each}
      </tbody>
    </table>
  {:else if look?.kind === 'text'}
    <span class="lines" dir="auto">{look.text}</span>
  {:else if look}
    <span class="mark">
      <Icon
        name={look.kind === 'locked' ? 'lock' : look.kind === 'cloud' ? 'cloud' : 'file'}
        size={26}
        strokeWidth={1.4}
      />
    </span>
  {/if}
  {#if badge}<span class="badge"><FileBadge {name} {format} /></span>{/if}
</span>

<style>
  .paper {
    position: relative;
    display: block;
    width: 100%;
    aspect-ratio: 0.77;
    overflow: hidden;
    border-radius: 4px;
    background: #fff;
    color: #27272a;
    box-shadow: var(--pin-page-shadow);
  }
  .wide {
    aspect-ratio: 1.36;
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    object-position: top;
  }
  .lines {
    display: block;
    padding: 10px;
    font-size: 7.5px;
    line-height: 1.7;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    unicode-bidi: plaintext;
  }
  table {
    width: 100%;
    border-collapse: collapse;
    table-layout: fixed;
    font-size: 7.5px;
  }
  td {
    height: 16px;
    padding: 0 4px;
    overflow: hidden;
    border: 1px solid #e4e4e7;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  tr:first-child td {
    background: #e3f2ea;
    font-weight: 600;
  }
  .mark {
    display: grid;
    height: 100%;
    place-items: center;
    color: #8b8b96;
  }
  .badge {
    position: absolute;
    inset-block-end: 6px;
    inset-inline-end: 6px;
    line-height: 0;
  }
</style>
