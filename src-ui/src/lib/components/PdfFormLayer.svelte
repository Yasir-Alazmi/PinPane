<script lang="ts">
  import type { PdfEditSession } from '../stores/pdfEdit.svelte';
  import type { PageRect, PdfEditOp, PdfField, PdfFieldValue } from '../types';

  interface Props {
    session: PdfEditSession;
    page: number;
    /** Of the displayed page, in CSS pixels. */
    height: number;
    onEdit: (op: PdfEditOp) => void;
    onTypingFocusChange?: (focused: boolean) => void;
  }

  let { session, page, height, onEdit, onTypingFocusChange }: Props = $props();

  type Box = PdfField['boxes'][number];

  let places = $derived(
    session.fields.flatMap((field, i) =>
      field.boxes
        .filter((box) => box.page === page)
        .map((box) => ({ field, box, key: `${i}-${box.at}` })),
    ),
  );
  /** What was filled in here and is not in the page's picture yet. */
  let waiting = $derived(
    new Map(session.pending.flatMap((op) => (op.op === 'setField' ? [[op.name, op.value]] : []))),
  );

  const percent = (part: number) => `${(part * 100).toFixed(3)}%`;
  const at = ([x, y, w, h]: PageRect) =>
    `left: ${percent(x)}; top: ${percent(y)}; width: ${percent(w)}; height: ${percent(h)};`;
  const letters = (field: PdfField, [, , , h]: PageRect) =>
    `font-size: ${Math.max(9, Math.min(field.isMultiline || field.kind === 'list' ? 13 : 18, h * height * 0.66))}px;`;

  function label(field: PdfField): string {
    return field.label ?? field.name.split('.').pop() ?? field.name;
  }

  function set(field: PdfField, value: PdfFieldValue) {
    onEdit({ op: 'setField', page, name: field.name, value });
  }

  function textOf(field: PdfField): string {
    const value = waiting.get(field.name);
    return typeof value === 'object' && 'text' in value ? value.text : field.text;
  }

  function chosen(field: PdfField): number[] {
    const value = waiting.get(field.name);
    return typeof value === 'object' && 'choice' in value ? value.choice : field.selected;
  }

  function isOn(field: PdfField, box: Box): boolean {
    const value = waiting.get(field.name);
    if (value === 'clear') return false;
    if (typeof value !== 'object' || !('press' in value)) return box.isOn;
    return value.press.at === box.at && value.press.state === box.state;
  }

  function press(field: PdfField, box: Box) {
    if (!isOn(field, box)) {
      if (box.state) set(field, { press: { state: box.state, at: box.at } });
    } else if (field.kind === 'check') {
      set(field, 'clear');
    }
  }

  function commitText(field: PdfField, text: string) {
    if (text !== textOf(field)) set(field, { text });
  }

  type TextInput = HTMLInputElement | HTMLTextAreaElement;

  /** The keys of a field are its own, not the page's. */
  function handleKey(e: KeyboardEvent, field: PdfField) {
    if (e.ctrlKey || e.metaKey) {
      // Saving takes what is in the file, so what is being typed has to go there first.
      if (e.code === 'KeyS') commitText(field, (e.currentTarget as TextInput).value);
      return;
    }
    e.stopPropagation();
    const input = e.currentTarget as TextInput;
    if (e.key === 'Escape') {
      input.value = textOf(field);
      input.blur();
    } else if (e.key === 'Enter' && !field.isMultiline) {
      commitText(field, input.value);
    }
  }
</script>

<div class="absolute inset-0 z-[12] pointer-events-none">
  {#each places as { field, box, key } (key)}
    {@const place = at(box.rect)}
    {#if field.kind === 'check' || field.kind === 'radio'}
      {@const on = isOn(field, box)}
      <button
        type="button"
        role={field.kind === 'check' ? 'checkbox' : 'radio'}
        aria-checked={on}
        aria-label={field.kind === 'radio' ? `${label(field)}: ${box.state}` : label(field)}
        title={field.label}
        class="pin-pdf-field absolute pointer-events-auto cursor-pointer"
        style={place}
        onclick={() => press(field, box)}
        onkeydown={(e) => {
          if (e.key === ' ' || e.key === 'Enter') e.stopPropagation();
        }}
      ></button>
    {:else if field.kind === 'list' || (field.kind === 'combo' && !field.takesOther)}
      {@const picked = chosen(field)}
      <select
        multiple={field.takesMany}
        dir={/[\u0600-\u06ff]/.test(field.options.join('')) ? 'rtl' : 'ltr'}
        size={field.kind === 'list' ? 2 : undefined}
        aria-label={label(field)}
        aria-required={field.isRequired}
        title={field.label}
        class="pin-pdf-field absolute pointer-events-auto cursor-pointer"
        class:shown={field.kind === 'list' || waiting.has(field.name)}
        style={place + letters(field, box.rect)}
        onkeydown={(e) => e.stopPropagation()}
        onchange={(e) =>
          set(field, {
            choice: Array.from(e.currentTarget.selectedOptions, (o) => Number(o.value)).filter((n) => n >= 0),
          })}
      >
        {#if field.kind === 'combo'}
          <option value="-1" selected={picked.length === 0}></option>
        {/if}
        {#each field.options as option, i (i)}
          <option value={i} selected={picked.includes(i)}>{option}</option>
        {/each}
      </select>
    {:else}
      {@const shared = {
        value: textOf(field),
        dir: 'auto' as const,
        maxlength: field.maxLen,
        spellcheck: false,
        title: field.label,
        'aria-label': label(field),
        'aria-required': field.isRequired,
        style: place + letters(field, box.rect),
        onfocus: () => onTypingFocusChange?.(true),
        onkeydown: (e: KeyboardEvent) => handleKey(e, field),
        onblur: (e: FocusEvent) => {
          onTypingFocusChange?.(false);
          commitText(field, (e.currentTarget as TextInput).value);
        },
      }}
      {#if field.isMultiline}
        <textarea
          {...shared}
          class="pin-pdf-field absolute pointer-events-auto resize-none"
          class:shown={waiting.has(field.name)}
        ></textarea>
      {:else}
        <input
          {...shared}
          type={field.isPassword ? 'password' : 'text'}
          autocomplete="off"
          list={field.takesOther ? `pdf-field-${key}` : undefined}
          class="pin-pdf-field absolute pointer-events-auto"
          class:shown={waiting.has(field.name)}
        />
        {#if field.takesOther}
          <datalist id={`pdf-field-${key}`}>
            {#each field.options as option, i (i)}<option value={option}></option>{/each}
          </datalist>
        {/if}
      {/if}
    {/if}
  {/each}
</div>

<style>
  /* The page's own picture shows the value; the field covers it only while it is being filled. */
  .pin-pdf-field {
    padding: 0 2px;
    border: 0;
    border-radius: 2px;
    line-height: 1.2;
    color: transparent;
    background-color: color-mix(in srgb, var(--pin-accent) 12%, transparent);
    outline: 1px solid color-mix(in srgb, var(--pin-accent) 35%, transparent);
  }
  .pin-pdf-field:hover {
    outline-color: var(--pin-accent);
  }
  .pin-pdf-field:focus-visible {
    outline: 2px solid var(--pin-accent);
  }
  :is(input, textarea, select).pin-pdf-field:focus,
  :is(input, textarea, select).pin-pdf-field.shown {
    color: black;
    background-color: white;
  }
  select.pin-pdf-field {
    appearance: none;
  }
  option {
    color: black;
    background-color: white;
  }
  select.shown option:checked {
    background: color-mix(in srgb, var(--pin-accent) 30%, white);
  }
</style>
