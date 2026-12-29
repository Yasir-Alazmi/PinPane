<script lang="ts">
  import type { UiStrings } from '../i18n';
  import { readTools, type ReadToolId } from '../pdfCommands';
  import type { PinPaneSettings } from '../types';
  import CustomisePanel from './CustomisePanel.svelte';
  import Icon from './Icon.svelte';

  interface Props {
    settings: PinPaneSettings;
    strings: UiStrings;
    onChange: (patch: Partial<PinPaneSettings>) => void;
    onClose: () => void;
  }

  let { settings, strings, onChange, onClose }: Props = $props();

  let list = $state<HTMLElement | null>(null);
  /** The order under the pointer, saved when it is let go. */
  let moving = $state.raw<{ id: ReadToolId; order: ReadToolId[] } | null>(null);

  let words = $derived(strings.readBar);
  let tools = $derived(readTools(moving?.order ?? settings.readBarTools));
  let order = $derived(tools.shown.map((tool) => tool.id));

  const save = (readBarTools: ReadToolId[]) => onChange({ readBarTools });

  function moved(id: ReadToolId, to: number): ReadToolId[] {
    const next = order.filter((other) => other !== id);
    next.splice(to, 0, id);
    return next;
  }

  function drag(event: PointerEvent) {
    if (!moving || !list) return;
    const rows = [...list.children].slice(0, order.length);
    const over = rows.findIndex((row) => event.clientY < row.getBoundingClientRect().bottom);
    const to = over < 0 ? rows.length - 1 : over;
    if (order[to] !== moving.id) moving = { id: moving.id, order: moved(moving.id, to) };
  }

  function drop() {
    if (moving) save(moving.order);
    moving = null;
  }
</script>

<svelte:window onpointermove={drag} onpointerup={drop} onpointercancel={() => (moving = null)} />

<CustomisePanel title={words.customise} {strings} {onClose} onReset={() => onChange({ readBarPlace: 'top', readBarTools: null })}>
  <fieldset>
    <legend>{words.place}</legend>
    {#each ['top', 'side', 'bottom'] as const as place (place)}
      <label class="layout" class:chosen={settings.readBarPlace === place}>
        <input type="radio" name="bar-place" checked={settings.readBarPlace === place} onchange={() => onChange({ readBarPlace: place })} />
        <span><b>{words.places[place][0]}</b><small>{words.places[place][1]}</small></span>
      </label>
    {/each}
    <p>{words.where}</p>
  </fieldset>

  <fieldset>
    <legend>{words.order}</legend>
    <ul bind:this={list}>
      {#each [...tools.shown, ...tools.hidden] as tool (tool.id)}
        {@const at = order.indexOf(tool.id)}
        {@const name = words.tools[tool.id]}
        <li class:hidden={at < 0} class:moving={moving?.id === tool.id} data-row={tool.id}>
          {#if at >= 0}
            <span
              class="grip"
              aria-hidden="true"
              data-grip
              onpointerdown={(event) => {
                event.preventDefault();
                moving = { id: tool.id, order };
              }}
            >⠿</span>
          {:else}
            <span class="grip"></span>
          {/if}
          <Icon name={tool.icon} size={15} />
          <label for="bar-{tool.id}">{name}</label>
          {#if at >= 0}
            <button
              type="button"
              class="pin-btn-ghost close"
              data-up
              disabled={at === 0}
              aria-label={words.earlier(name)}
              title={words.earlier(name)}
              onclick={() => save(moved(tool.id, at - 1))}
            >
              <Icon name="chevronUp" size={13} />
            </button>
            <button
              type="button"
              class="pin-btn-ghost close"
              disabled={at === order.length - 1}
              aria-label={words.later(name)}
              title={words.later(name)}
              onclick={() => save(moved(tool.id, at + 1))}
            >
              <Icon name="chevronDown" size={13} />
            </button>
          {/if}
          <input
            id="bar-{tool.id}"
            type="checkbox"
            checked={at >= 0}
            onchange={() => save(at < 0 ? [...order, tool.id] : order.filter((id) => id !== tool.id))}
          />
        </li>
      {/each}
    </ul>
    <p>{words.orderHint}</p>
  </fieldset>
</CustomisePanel>

<style>
  li {
    display: flex;
    min-height: 36px;
    align-items: center;
    gap: 6px;
    border-radius: 7px;
  }
  li.hidden {
    color: var(--pin-text-muted);
  }
  li.moving {
    background: var(--pin-accent-soft);
  }
  label {
    min-width: 0;
    flex: 1;
    cursor: pointer;
  }
  .grip {
    width: 16px;
    flex-shrink: 0;
    color: var(--pin-text-subtle);
    cursor: grab;
    text-align: center;
    touch-action: none;
  }
  .hidden .grip {
    cursor: default;
  }
  input[type='checkbox'] {
    width: 17px;
    height: 17px;
    flex-shrink: 0;
    margin-inline-start: 6px;
  }
</style>
