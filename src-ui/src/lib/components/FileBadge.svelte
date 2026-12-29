<script lang="ts">
  import { fileColor, fileLabel } from '../library';
  import type { DocumentFormat } from '../types';

  let { name, format }: { name: string; format: DocumentFormat } = $props();
</script>

<span style:background-color={fileColor(name, format)} dir="ltr">{fileLabel(name)}</span>

<style>
  span {
    display: inline-block;
    flex-shrink: 0;
    padding: 3px 6px;
    border-radius: 4px;
    color: #fff;
    font-size: 10.5px;
    font-weight: 700;
    line-height: 1.1;
  }
</style>
