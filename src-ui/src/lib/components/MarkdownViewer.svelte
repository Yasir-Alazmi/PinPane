<script lang="ts">
  import { tick, untrack, type Component } from 'svelte';
  import { readMarkdownText } from '../ipc';
  import type { UiStrings } from '../i18n';
  import {
    escapeHtml,
    formatInlineSafe,
    highlightEscapedText,
    parseMarkdown,
  } from '../markdown/parser';
  import { getTabEditorController, type TabEditEntry } from '../stores/editState.svelte';
  import type {
    DocumentMeta,
    EditSaveMode,
    MarkdownDirMode,
    MarkdownTelemetry,
    OpenTab,
  } from '../types';
  import EditContextBar from './EditContextBar.svelte';
  import EditModeToggle from './EditModeToggle.svelte';
  import Icon from './Icon.svelte';

  interface Props {
    tab: OpenTab;
    searchQuery: string;
    searchStepRequest?: { seq: number; delta: number } | null;
    defaultFontSize: number;
    strings: UiStrings;
    isRtl: boolean;
    isDark?: boolean;
    editSaveMode?: EditSaveMode;
    editState?: TabEditEntry;
    editBusy?: boolean;
    onOpenSearch?: () => void;
    onTelemetryChange?: (telemetry: MarkdownTelemetry) => void;
    onSearchMatchesChange?: (info: { total: number; current: number }) => void;
    onScrollChange?: (scrollTop: number) => void;
    onViewModeChange?: (mode: 'rendered' | 'raw') => void;
    onTabMetaUpdated?: (meta: DocumentMeta) => void;
    onShowToast?: (message: string, tone?: 'error' | 'info') => void;
    onEnterEdit?: () => void;
    onRequestExitEdit?: () => void;
    onDiscardAndExitEdit?: () => void;
    onKeepEditing?: () => void;
  }

  let {
    tab,
    searchQuery,
    searchStepRequest = null,
    defaultFontSize,
    strings,
    isRtl,
    isDark = true,
    editSaveMode = 'safeCopyPrompt',
    editState,
    editBusy = false,
    onOpenSearch,
    onTelemetryChange,
    onSearchMatchesChange,
    onScrollChange,
    onViewModeChange,
    onTabMetaUpdated,
    onShowToast,
    onEnterEdit,
    onRequestExitEdit,
    onDiscardAndExitEdit,
    onKeepEditing,
  }: Props = $props();

  let readerBodyRef = $state<HTMLDivElement | null>(null);
  let rawText = $state('');
  let loading = $state(true);
  let loadError = $state('');
  let loadAttempt = $state(0);
  let fontSize = $state(15);
  let constrainedWidth = $state(true);
  let viewMode = $state<'rendered' | 'raw'>('rendered');
  let dirMode = $state<MarkdownDirMode>('auto');
  let copiedBlockIdx = $state<number | null>(null);
  let copiedAll = $state(false);

  let matchCursor = $state(0);
  let lastSearchStepSeq = -1;

  let TextMarkdownEditorComp = $state<Component<any> | null>(null);
  let editorScrollRatio = $state(0);
  let editorTelemetry = $state<MarkdownTelemetry | null>(null);

  let canLaunchTextEditor = $derived(
    tab.meta.format === 'markdown' || tab.meta.format === 'plaintext',
  );
  let isEditingText = $derived(Boolean(editState?.editMode) && canLaunchTextEditor);

  $effect(() => {
    fontSize = defaultFontSize;
  });

  let prevEditMode = false;

  $effect(() => {
    const active = isEditingText;
    if (active === prevEditMode) return;
    if (active) {
      if (readerBodyRef) {
        const maxScroll = Math.max(1, readerBodyRef.scrollHeight - readerBodyRef.clientHeight);
        editorScrollRatio = readerBodyRef.scrollTop / maxScroll;
      }
      prevEditMode = true;
      if (!TextMarkdownEditorComp) {
        void import('./editors/TextMarkdownEditor.svelte').then((m) => {
          TextMarkdownEditorComp = m.default;
        });
      }
      return;
    }

    prevEditMode = false;
    editorTelemetry = null;
    const restoreRatio = editorScrollRatio;
    void tick().then(() => {
      if (!readerBodyRef) return;
      const maxScroll = Math.max(0, readerBodyRef.scrollHeight - readerBodyRef.clientHeight);
      readerBodyRef.scrollTop = Math.round(maxScroll * restoreRatio);
    });
  });

  let currentDocId = $derived(tab.meta.id);
  let loadedKey = '';
  let restoringScroll = false;

  $effect(() => {
    const docId = currentDocId;
    const loadKey = `${docId}:${loadAttempt}`;
    if (loadKey === loadedKey) return;
    loadedKey = loadKey;

    // Read initial per-tab view state untracked so scroll/mode updates never re-trigger loading.
    const { fmt, savedMode, savedScroll } = untrack(() => ({
      fmt: tab.meta.format,
      savedMode: tab.markdownViewMode,
      savedScroll: tab.scrollTop ?? 0,
    }));

    viewMode = savedMode ?? (fmt === 'plaintext' ? 'raw' : 'rendered');
    rawText = '';
    loadError = '';
    loading = true;
    restoringScroll = true;
    matchCursor = 0;
    let cancelled = false;

    void readMarkdownText(docId)
      .then((content) => {
        if (cancelled) return;
        rawText = content;
      })
      .catch((err) => {
        if (cancelled) return;
        const message = String(err);
        loadError = message.includes('PACK_STOPPED:') ? strings.packStoppedNotice : message;
      })
      .finally(() => {
        if (cancelled) return;
        loading = false;
        void tick().then(() => {
          if (cancelled) return;
          if (readerBodyRef) {
            readerBodyRef.scrollTop = savedScroll > 0 ? savedScroll : 0;
          }
          restoringScroll = false;
        });
      });

    return () => {
      cancelled = true;
    };
  });

  let blocks = $derived(!isEditingText && viewMode === 'rendered' ? parseMarkdown(rawText) : []);
  let lineCount = $derived(rawText ? rawText.split(/\r?\n/).length : 0);
  let wordCount = $derived(rawText.trim() ? rawText.trim().split(/\s+/).length : 0);
  let isLegacyOffice = $derived(tab.meta.format === 'doc' || tab.meta.format === 'ppt');

  $effect(() => {
    if (isEditingText && editorTelemetry) {
      onTelemetryChange?.(editorTelemetry);
      return;
    }
    onTelemetryChange?.({
      lineCount,
      wordCount,
      fontSize,
    });
  });

  function updateMarkFocusStyles(marks: NodeListOf<HTMLElement>, activeIdx: number) {
    marks.forEach((el, i) => {
      if (i === activeIdx) {
        el.style.backgroundColor = 'var(--pin-amber)';
        el.style.color = 'var(--pin-amber-contrast)';
        el.style.fontWeight = '600';
      } else {
        el.style.backgroundColor = 'var(--pin-amber-soft)';
        el.style.color = 'var(--pin-amber)';
        el.style.fontWeight = '';
      }
    });
  }

  // Sync rendered <mark> matches with Find Pill
  $effect(() => {
    const q = searchQuery.trim();
    void blocks;
    void viewMode;
    void rawText;

    if (isEditingText || !q || loading) {
      matchCursor = 0;
      onSearchMatchesChange?.({ total: 0, current: 0 });
      return;
    }

    void tick().then(() => {
      const container = readerBodyRef;
      if (!container) return;
      const marks = container.querySelectorAll<HTMLElement>('mark.pin-md-mark');
      if (marks.length === 0) {
        matchCursor = 0;
        onSearchMatchesChange?.({ total: 0, current: 0 });
        return;
      }
      const clamped = Math.min(matchCursor, marks.length - 1);
      matchCursor = clamped;
      updateMarkFocusStyles(marks, clamped);
      onSearchMatchesChange?.({ total: marks.length, current: clamped + 1 });
    });
  });

  $effect(() => {
    if (!searchStepRequest || searchStepRequest.seq === lastSearchStepSeq) return;
    lastSearchStepSeq = searchStepRequest.seq;
    const container = readerBodyRef;
    if (!container) return;
    const marks = container.querySelectorAll<HTMLElement>('mark.pin-md-mark');
    if (marks.length === 0) return;
    const next = (matchCursor + searchStepRequest.delta + marks.length) % marks.length;
    matchCursor = next;
    updateMarkFocusStyles(marks, next);
    marks[next]?.scrollIntoView({ block: 'center', behavior: 'smooth' });
    onSearchMatchesChange?.({ total: marks.length, current: next + 1 });
  });

  async function copyCodeBlock(idx: number, text: string) {
    await navigator.clipboard.writeText(text).catch(() => undefined);
    copiedBlockIdx = idx;
    setTimeout(() => {
      if (copiedBlockIdx === idx) copiedBlockIdx = null;
    }, 1500);
  }

  async function copyAllMarkdown() {
    await navigator.clipboard.writeText(rawText).catch(() => undefined);
    copiedAll = true;
    setTimeout(() => {
      copiedAll = false;
    }, 1600);
  }
</script>

<div
  class="h-full w-full flex flex-col overflow-hidden"
  dir={isRtl ? 'rtl' : 'ltr'}
  style="background-color: var(--pin-canvas); color: var(--pin-text);"
>
  <!-- Unified 36px Sub-Toolbar -->
  <div
    role="toolbar"
    aria-label="Reader controls"
    class="h-9 shrink-0 px-2.5 border-b flex items-center justify-between gap-1.5 text-xs select-none"
    style="background-color: var(--pin-canvas); border-color: var(--pin-border-subtle);"
  >
    <div class="flex items-center justify-between gap-2 min-w-0 flex-1 overflow-x-auto no-scrollbar">
    <!-- Start: Width, View Mode, Text Direction -->
    <div class="flex items-center gap-1.5 shrink-0">
      {#if !isEditingText}
        <button
          type="button"
          aria-pressed={constrainedWidth}
          title={constrainedWidth ? strings.readingMeasure : strings.fullWidth}
          onclick={() => (constrainedWidth = !constrainedWidth)}
          class={`h-[26px] px-2 gap-1 text-[11px] font-medium ${
            constrainedWidth ? 'pin-btn-active' : 'pin-btn-ghost'
          }`}
        >
          <Icon name="readingWidth" size={13} />
          <span class="hidden sm:inline">{constrainedWidth ? strings.readingMeasure : strings.fullWidth}</span>
        </button>

        <div class="pin-segmented h-[26px]" role="group" aria-label="View mode">
          <button
            type="button"
            aria-pressed={viewMode === 'rendered'}
            onclick={() => {
              viewMode = 'rendered';
              onViewModeChange?.('rendered');
            }}
            class="pin-segmented-item h-[20px] px-2 text-[11px]"
          >
            <Icon name="markdown" size={12} />
            <span class="hidden sm:inline">{strings.renderedView}</span>
          </button>
          <button
            type="button"
            aria-pressed={viewMode === 'raw'}
            onclick={() => {
              viewMode = 'raw';
              onViewModeChange?.('raw');
            }}
            class="pin-segmented-item h-[20px] px-2 text-[11px]"
          >
            <Icon name="code" size={12} />
            <span class="hidden sm:inline">{strings.rawSourceView}</span>
          </button>
        </div>
      {/if}

      <div class="pin-segmented h-[26px]" role="group" aria-label="Text direction">
        {#each [
          { id: 'auto' as MarkdownDirMode, label: strings.dirAuto },
          { id: 'rtl' as MarkdownDirMode, label: strings.dirRtl },
          { id: 'ltr' as MarkdownDirMode, label: strings.dirLtr },
        ] as d}
          <button
            type="button"
            aria-pressed={dirMode === d.id}
            onclick={() => (dirMode = d.id)}
            class="pin-segmented-item h-[20px] px-1.5 text-[10.5px] mono-data"
          >
            {d.label}
          </button>
        {/each}
      </div>
    </div>

    <!-- End: Font Size Stepper, Copy Markdown, Find -->
    <div class="flex items-center gap-1 shrink-0 mono-data">
      <div
        class="inline-flex items-center h-[26px] rounded-[6px] border"
        style="background-color: var(--pin-control-bg); border-color: var(--pin-border-subtle);"
      >
        <button
          type="button"
          aria-label={strings.decreaseFont}
          title={strings.decreaseFont}
          onclick={() => (fontSize = Math.max(12, fontSize - 1))}
          class="w-6 h-full inline-flex items-center justify-center rounded-s-[5px] cursor-pointer hover:bg-[var(--pin-hover)]"
          style="color: var(--pin-text-muted);"
        >
          <Icon name="fontDecrease" size={12} />
        </button>
        <span class="px-1.5 text-[11px] font-semibold" style="color: var(--pin-text);">
          {fontSize}px
        </span>
        <button
          type="button"
          aria-label={strings.increaseFont}
          title={strings.increaseFont}
          onclick={() => (fontSize = Math.min(24, fontSize + 1))}
          class="w-6 h-full inline-flex items-center justify-center rounded-e-[5px] cursor-pointer hover:bg-[var(--pin-hover)]"
          style="color: var(--pin-text-muted);"
        >
          <Icon name="fontIncrease" size={12} />
        </button>
      </div>

      <button
        type="button"
        onclick={copyAllMarkdown}
        title={strings.copyAllMarkdown}
        class="h-[26px] px-2 gap-1 text-[11px] pin-btn-ghost"
      >
        <Icon name={copiedAll ? 'check' : 'copy'} size={12} />
        <span class="hidden md:inline">{copiedAll ? strings.copiedAllMarkdown : strings.copyAllMarkdown}</span>
      </button>

      {#if onOpenSearch && !isEditingText}
        <button
          type="button"
          aria-label={strings.search}
          title={`${strings.search} (Ctrl+F)`}
          onclick={onOpenSearch}
          class="w-[26px] h-[26px] pin-btn-ghost"
        >
          <Icon name="search" size={13} />
        </button>
      {/if}
    </div>
    </div>

    <EditModeToggle
      editMode={Boolean(editState?.editMode)}
      isDirty={Boolean(editState?.isDirty)}
      busy={editBusy}
      {strings}
      {onEnterEdit}
      {onRequestExitEdit}
    />
  </div>

  {#if editState}
    <EditContextBar
      format={tab.meta.format}
      {editState}
      {strings}
      {isRtl}
      hasEditor={canLaunchTextEditor}
      onUndo={() => getTabEditorController(tab.meta.id)?.undo()}
      onRedo={() => getTabEditorController(tab.meta.id)?.redo()}
      onSave={() => void getTabEditorController(tab.meta.id)?.save({ exitAfter: false })}
      onSaveAs={() => void getTabEditorController(tab.meta.id)?.saveAs()}
      onSaveAndExit={() =>
        void getTabEditorController(tab.meta.id)?.save({ exitAfter: true, forcePrompt: false })}
      onExitEdit={() => onRequestExitEdit?.()}
      onDiscardAndExit={() => onDiscardAndExitEdit?.()}
      onKeepEditing={() => onKeepEditing?.()}
    />
  {/if}

  {#if isEditingText}
    {#if TextMarkdownEditorComp}
      {#key tab.meta.id}
        <TextMarkdownEditorComp
          {tab}
          {fontSize}
          {dirMode}
          {isRtl}
          {isDark}
          {strings}
          {editSaveMode}
          initialScrollRatio={editorScrollRatio}
          onTelemetry={(info: MarkdownTelemetry) => {
            editorTelemetry = info;
          }}
          onContentSynced={(content: string) => {
            rawText = content;
          }}
          onScrollRatioChange={(ratio: number) => {
            editorScrollRatio = ratio;
          }}
          {onTabMetaUpdated}
          {onShowToast}
          {onRequestExitEdit}
          onExitComplete={() => onDiscardAndExitEdit?.()}
        />
      {/key}
    {:else}
      <div class="flex-1 min-h-0 p-4 text-xs" style="color: var(--pin-text-subtle);">
        {strings.loadingDocument}
      </div>
    {/if}
  {:else}
  <!-- Scrollable Reader Body -->
  <div
    bind:this={readerBodyRef}
    onscroll={() => {
      if (!loading && !restoringScroll && readerBodyRef) {
        onScrollChange?.(readerBodyRef.scrollTop);
      }
    }}
    class="flex-1 min-h-0 min-w-0 overflow-auto p-4 sm:p-6 select-text"
    dir={dirMode}
    style="overscroll-behavior: contain;"
  >
    {#if loading}
      <div class="text-xs" style="color: var(--pin-text-subtle);">{strings.loadingDocument}</div>
    {:else if loadError}
      <div class="flex flex-col items-start gap-2 text-xs" style="color: var(--pin-text-subtle);">
        <p role="alert">{loadError}</p>
        <button
          type="button"
          onclick={() => (loadAttempt += 1)}
          class="px-3 py-1 rounded-md font-medium cursor-pointer"
          style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
        >
          {strings.retry}
        </button>
      </div>
    {:else}
      <div class={constrainedWidth ? 'w-full max-w-[72ch] mx-auto min-w-0' : 'w-full min-w-0'}>
        {#if isLegacyOffice}
          <div
            class="mb-4 px-3 py-2 rounded-lg border flex items-center gap-2 text-xs"
            style="background-color: var(--pin-surface); border-color: var(--pin-border-subtle); color: var(--pin-text-muted);"
          >
            <Icon name="info" size={14} class="shrink-0" />
            <span>{strings.legacyOfficeNotice}</span>
          </div>
        {/if}

        {#if viewMode === 'raw'}
          <pre
            class="p-4 rounded-xl border mono-data whitespace-pre-wrap break-words leading-relaxed max-w-full"
            style={`font-size: ${Math.max(12, fontSize - 1)}px; background-color: var(--pin-surface); border-color: var(--pin-border-subtle); color: var(--pin-text);`}
          >{@html highlightEscapedText(escapeHtml(rawText), searchQuery)}</pre>
        {:else}
          <article class="space-y-3 leading-relaxed" style={`font-size: ${fontSize}px;`}>
            {#each blocks as block, idx}
              {#if block.kind === 'h1'}
                <h1
                  class="text-[1.48em] font-bold tracking-tight pt-2 pb-1.5 border-b"
                  style="color: var(--pin-text); border-color: var(--pin-border-subtle);"
                >
                  {@html formatInlineSafe(block.text, searchQuery, strings.blockedRemoteImage)}
                </h1>
              {:else if block.kind === 'h2'}
                <h2 class="text-[1.22em] font-bold pt-2" style="color: var(--pin-text);">
                  {@html formatInlineSafe(block.text, searchQuery, strings.blockedRemoteImage)}
                </h2>
              {:else if block.kind === 'h3'}
                <h3 class="text-[1.06em] font-semibold pt-1" style="color: var(--pin-text-muted);">
                  {@html formatInlineSafe(block.text, searchQuery, strings.blockedRemoteImage)}
                </h3>
              {:else if block.kind === 'quote'}
                <blockquote
                  class="ps-3.5 pe-2 py-1.5 border-s-[3px] rounded-e-lg"
                  style="border-color: var(--pin-accent); background-color: var(--pin-surface); color: var(--pin-text-muted);"
                >
                  {@html formatInlineSafe(block.text, searchQuery, strings.blockedRemoteImage)}
                </blockquote>
              {:else if block.kind === 'task'}
                <div class="flex items-start gap-2 ps-1">
                  <span
                    aria-hidden="true"
                    class="mt-[0.28em] w-4 h-4 rounded-[4px] border inline-flex items-center justify-center shrink-0"
                    style={block.checked
                      ? 'background-color: var(--pin-accent); border-color: var(--pin-accent); color: var(--pin-accent-contrast);'
                      : 'background-color: var(--pin-surface); border-color: var(--pin-border-strong);'}
                  >
                    {#if block.checked}
                      <Icon name="check" size={11} strokeWidth={2.5} />
                    {/if}
                  </span>
                  <span class={block.checked ? 'line-through opacity-75' : ''}>
                    {@html formatInlineSafe(block.text, searchQuery, strings.blockedRemoteImage)}
                  </span>
                </div>
              {:else if block.kind === 'ul'}
                <p class="ps-5 relative">
                  <span class="absolute start-1.5" style="color: var(--pin-text-subtle);">•</span>
                  {@html formatInlineSafe(block.text, searchQuery, strings.blockedRemoteImage)}
                </p>
              {:else if block.kind === 'ol'}
                <p class="ps-2">
                  {@html formatInlineSafe(block.text, searchQuery, strings.blockedRemoteImage)}
                </p>
              {:else if block.kind === 'hr'}
                <hr class="my-4" style="border-color: var(--pin-border-subtle);" />
              {:else if block.kind === 'table'}
                <div
                  class="my-3 overflow-x-auto rounded-lg border"
                  style="border-color: var(--pin-border-subtle);"
                >
                  <table class="w-full border-collapse text-[0.9em]">
                    <thead>
                      <tr style="background-color: var(--pin-surface); border-bottom: 1px solid var(--pin-border);">
                        {#each block.headers as header, ci}
                          <th
                            scope="col"
                            class="px-3 py-2 font-semibold border-e last:border-e-0"
                            style={`text-align: ${block.aligns[ci] ?? 'start'}; border-color: var(--pin-border-subtle);`}
                          >
                            {@html formatInlineSafe(header, searchQuery, strings.blockedRemoteImage)}
                          </th>
                        {/each}
                      </tr>
                    </thead>
                    <tbody>
                      {#each block.rows as row}
                        <tr class="border-t" style="border-color: var(--pin-border-subtle);">
                          {#each block.headers as _h, ci}
                            <td
                              class="px-3 py-1.5 border-e last:border-e-0"
                              style={`text-align: ${block.aligns[ci] ?? 'start'}; border-color: var(--pin-border-subtle);`}
                            >
                              {@html formatInlineSafe(row[ci] ?? '', searchQuery, strings.blockedRemoteImage)}
                            </td>
                          {/each}
                        </tr>
                      {/each}
                    </tbody>
                  </table>
                </div>
              {:else if block.kind === 'code'}
                <div
                  class="rounded-xl border overflow-hidden my-2.5"
                  style="background-color: var(--pin-surface); border-color: var(--pin-border-subtle);"
                  dir="ltr"
                >
                  <div
                    class="px-3 py-1.5 border-b flex items-center justify-between text-[11px] mono-data"
                    style="background-color: var(--pin-chrome); border-color: var(--pin-border-subtle); color: var(--pin-text-subtle);"
                  >
                    <span>{block.lang || 'code'}</span>
                    <button
                      type="button"
                      onclick={() => void copyCodeBlock(idx, block.text)}
                      class="inline-flex items-center gap-1 cursor-pointer hover:opacity-85"
                      style="color: var(--pin-text);"
                    >
                      <Icon name={copiedBlockIdx === idx ? 'check' : 'copy'} size={12} />
                      <span>{copiedBlockIdx === idx ? strings.copiedCode : strings.copyCode}</span>
                    </button>
                  </div>
                  <pre class="p-3 overflow-x-auto text-[0.86em] mono-data"><code>{@html highlightEscapedText(escapeHtml(block.text), searchQuery)}</code></pre>
                </div>
              {:else}
                <p>{@html formatInlineSafe(block.text, searchQuery, strings.blockedRemoteImage)}</p>
              {/if}
            {/each}
          </article>
        {/if}
      </div>
    {/if}
  </div>
  {/if}
</div>
