<script lang="ts">
  import type { UiStrings } from '../i18n';
  import { wheelTriggerLabel } from '../wheelTrigger';

  interface Props {
    trigger: number;
    strings: UiStrings;
    onOpenOffice: () => void;
  }

  let { trigger, strings, onOpenOffice }: Props = $props();
</script>

<h2>{strings.wheelStepsTitle}</h2>
<ol>
  {#each strings.wheelSteps(wheelTriggerLabel(trigger, strings)) as step, at (at)}
    <li><span aria-hidden="true">{at + 1}</span><p>{step}</p></li>
  {/each}
</ol>

<h2>{strings.wheelFormatsTitle}</h2>
<dl dir="ltr">
  {#each strings.wheelFormats as [from, to] (from)}
    <dt>{from}</dt>
    <dd>{to}</dd>
  {/each}
</dl>
<p class="note">{strings.wheelOfficeNote}</p>
<button type="button" onclick={onOpenOffice} class="pin-btn-surface h-[34px] px-3 font-medium">
  {strings.wheelOfficeOpen}
</button>

<style>
  h2 {
    margin: 26px 0 6px;
    font-size: 15px;
    font-weight: 650;
  }
  ol li {
    display: flex;
    gap: 12px;
    padding: 6px 0;
  }
  ol span {
    display: grid;
    width: 24px;
    height: 24px;
    flex: none;
    place-items: center;
    border-radius: 7px;
    background: var(--pin-accent-soft);
    color: var(--pin-accent-text);
    font-weight: 650;
  }
  ol p,
  .note {
    max-width: 62ch;
    line-height: 1.6;
  }
  dl {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    gap: 7px 22px;
  }
  dt {
    font-weight: 550;
  }
  dd {
    color: var(--pin-text-muted);
  }
  .note {
    margin: 12px 0;
    color: var(--pin-text-muted);
    font-size: 13px;
  }
</style>
