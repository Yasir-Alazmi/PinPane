<script lang="ts">
  import { onDestroy, onMount, tick } from 'svelte';
  import { save as saveFileDialog } from '@tauri-apps/plugin-dialog';
  import { Compartment, EditorState, type Extension } from '@codemirror/state';
  import {
    EditorView,
    drawSelection,
    highlightActiveLine,
    highlightActiveLineGutter,
    keymap,
    lineNumbers,
  } from '@codemirror/view';
  import {
    defaultKeymap,
    history,
    historyKeymap,
    indentWithTab,
    redo,
    redoDepth,
    undo,
    undoDepth,
  } from '@codemirror/commands';
  import {
    HighlightStyle,
    StreamLanguage,
    bracketMatching,
    foldGutter,
    foldKeymap,
    indentUnit,
    syntaxHighlighting,
  } from '@codemirror/language';
  import { closeBrackets, closeBracketsKeymap } from '@codemirror/autocomplete';
  import { openSearchPanel, search, searchKeymap } from '@codemirror/search';
  import { markdown } from '@codemirror/lang-markdown';
  import { json } from '@codemirror/lang-json';
  import { yaml } from '@codemirror/lang-yaml';
  import { tags } from '@lezer/highlight';

  import {
    checkEditFileStatus,
    clearTextRecoveryDraft,
    readTextDocumentForEdit,
    reloadTextDocument,
    saveTextDocument,
    saveTextDocumentAs,
    setEditDirty,
    writeTextRecoveryDraft,
  } from '../../ipc';
  import type { UiStrings } from '../../i18n';
  import {
    formatInlineSafe,
    parseMarkdown,
    renderStandaloneHtml,
    toggleTaskCheckboxLine,
  } from '../../markdown/parser';
  import {
    fileOpsSettled,
    getDraftSnapshot,
    getTabEdit,
    isTabActivelyEditing,
    patchTabEdit,
    registerTabEditorController,
    setDraftSnapshot,
    setTabEditFromSession,
    trackFileOp,
    unregisterTabEditorController,
  } from '../../stores/editState.svelte';
  import type {
    DocumentMeta,
    EditSaveMode,
    LineEnding,
    MarkdownDirMode,
    OpenTab,
    SaveTextResult,
    TextEditPayload,
    TextEncoding,
  } from '../../types';
  import Icon from '../Icon.svelte';
  import SaveDecisionDialog, { type SaveExportChoice } from './SaveDecisionDialog.svelte';

  export type EditorMode = 'source' | 'split' | 'preview';

  interface Props {
    tab: OpenTab;
    fontSize: number;
    dirMode: MarkdownDirMode;
    isRtl: boolean;
    isDark: boolean;
    strings: UiStrings;
    editSaveMode?: EditSaveMode;
    initialScrollRatio?: number;
    onTelemetry?: (info: { lineCount: number; wordCount: number; fontSize: number }) => void;
    onContentSynced?: (content: string) => void;
    onScrollRatioChange?: (ratio: number) => void;
    onTabMetaUpdated?: (meta: DocumentMeta) => void;
    onShowToast?: (message: string, tone?: 'error' | 'info') => void;
    onRequestExitEdit?: () => void;
    onExitComplete?: () => void;
  }

  let {
    tab,
    fontSize,
    dirMode,
    isRtl,
    isDark,
    strings,
    editSaveMode = 'safeCopyPrompt',
    initialScrollRatio = 0,
    onTelemetry,
    onContentSynced,
    onScrollRatioChange,
    onTabMetaUpdated,
    onShowToast,
    onRequestExitEdit,
    onExitComplete,
  }: Props = $props();

  const LARGE_PREVIEW_THRESHOLD = 512 * 1024;
  const GIANT_SINGLE_LINE_CHARS = 500_000;

  let containerRef = $state<HTMLDivElement | null>(null);
  let editorMountRef = $state<HTMLDivElement | null>(null);
  let previewRef = $state<HTMLDivElement | null>(null);
  let containerWidth = $state(900);

  let loading = $state(true);
  let loadErrorKind = $state<'none' | 'invalidUtf8' | 'tooLarge' | 'binary' | 'generic'>('none');
  let loadErrorDetail = $state('');

  let docContent = $state('');
  // Null when the file could not be read, so nothing counts as saved.
  let savedBaselineContent = $state<string | null>('');
  let encoding = $state<TextEncoding>('utf8');
  let lineEnding = $state<LineEnding>('lf');
  let savedLineEnding: LineEnding = 'lf';
  let isReadOnly = $state(false);
  let isLargeFile = $state(false);
  let fileSizeBytes = $state(0);

  let recoveryDraftContent = $state<string | null>(null);
  let recoveryDraftIsStale = $state(false);
  let externalConflictOpen = $state(false);
  let encodingLossPending = $state(false);
  let encodingLossForced = false;
  let saveDecisionOpen = $state(false);
  let saveDecisionBusy = $state(false);
  let pendingExitAfterSave = $state(false);

  let editorMode = $state<EditorMode>('source');
  let wordWrap = $state(true);
  let cursorPos = $state({ line: 1, col: 1 });

  let previewSource = $state('');
  let previewTimer: ReturnType<typeof setTimeout> | null = null;
  let draftTimer: ReturnType<typeof setTimeout> | null = null;
  let jsonCheckTimer: ReturnType<typeof setTimeout> | null = null;

  let jsonValidation = $state<
    | { valid: true }
    | { valid: false; message: string; line: number; col: number; offset: number }
    | null
  >(null);

  let hasMountedView = $state(false);
  let view: EditorView | null = null;
  let syncingPreviewScroll = false;
  let syncingEditorScroll = false;
  let checkingExternal = false;
  let mountedDocId = '';
  // After this the props describe whichever tab is on screen, not the one this editor opened.
  let destroyed = false;
  let draftPendingSince: number | null = null;
  let draftFailureShown = false;
  let draftQueue: Promise<void> = Promise.resolve();
  // Null forces the next sync, for when Rust may have reset its own flag.
  let lastSentDirty: boolean | null = null;
  let lastSentCanUndo = false;
  let lastSentCanRedo = false;

  const themeCompartment = new Compartment();
  const dirCompartment = new Compartment();
  const wrapCompartment = new Compartment();
  const langCompartment = new Compartment();

  let fileExt = $derived.by(() => {
    const p = tab.meta.path || tab.meta.title || '';
    const dot = p.lastIndexOf('.');
    return dot >= 0 ? p.slice(dot + 1).toLowerCase() : '';
  });

  let isMarkdownFile = $derived(
    tab.meta.format === 'markdown' || fileExt === 'md' || fileExt === 'markdown',
  );
  let isJsonFile = $derived(fileExt === 'json');
  let isStructuredCode = $derived(
    ['json', 'yaml', 'yml', 'toml', 'ini', 'conf', 'log'].includes(fileExt),
  );

  let isWideViewport = $derived(containerWidth >= 720);
  let effectiveDirMode = $derived<MarkdownDirMode>(
    isStructuredCode && dirMode === 'auto' ? 'ltr' : dirMode,
  );
  let effectiveFontFamily = $derived(
    isStructuredCode
      ? '"JetBrains Mono", "Cascadia Code", ui-monospace, SFMono-Regular, Menlo, Consolas, monospace'
      : '"IBM Plex Sans Arabic", "Segoe UI Variable", "Segoe UI", "Inter", system-ui, sans-serif',
  );

  let previewBlocks = $derived(
    isMarkdownFile && editorMode !== 'source' ? parseMarkdown(previewSource) : [],
  );

  let exportChoices = $derived.by((): SaveExportChoice[] => {
    if (isMarkdownFile) {
      return [
        { ext: 'html', label: '.html' },
        { ext: 'txt', label: '.txt' },
      ];
    }
    if (isJsonFile) {
      return [
        { ext: 'txt', label: '.txt' },
        { ext: 'json', label: '.json' },
      ];
    }
    return [
      { ext: 'txt', label: '.txt' },
      { ext: 'md', label: '.md' },
    ];
  });

  // Lightweight StreamLanguage tokenizer for .toml / .ini / .conf / .log
  const configStreamLang = StreamLanguage.define({
    token(stream) {
      if (stream.sol() && stream.eatSpace()) return null;
      if (stream.peek() === '#' || stream.peek() === ';') {
        stream.skipToEnd();
        return 'comment';
      }
      if (stream.peek() === '[') {
        stream.next();
        while (!stream.eol()) {
          if (stream.next() === ']') break;
        }
        return 'heading';
      }
      if (stream.peek() === '"' || stream.peek() === "'") {
        const quote = stream.next();
        while (!stream.eol()) {
          const ch = stream.next();
          if (ch === '\\') {
            stream.next();
          } else if (ch === quote) {
            break;
          }
        }
        return 'string';
      }
      if (stream.match(/^-?\d+(\.\d+)?\b/)) return 'number';
      if (stream.match(/^(true|false|null|INFO|WARN|ERROR|DEBUG)\b/)) return 'atom';
      if (stream.sol() && stream.match(/^[A-Za-z0-9_.-]+(?=\s*=)/)) return 'propertyName';
      stream.next();
      return null;
    },
  });

  function buildLanguageExtension(): Extension {
    if (isMarkdownFile) return markdown();
    if (isJsonFile) return json();
    if (fileExt === 'yaml' || fileExt === 'yml') return yaml();
    if (['toml', 'ini', 'conf', 'log'].includes(fileExt)) return configStreamLang;
    return [];
  }

  function buildPinThemeExtension(): Extension {
    const highlightStyle = HighlightStyle.define([
      { tag: tags.heading, color: 'var(--pin-accent-text)', fontWeight: '700' },
      { tag: tags.strong, fontWeight: '700', color: 'var(--pin-text)' },
      { tag: tags.emphasis, fontStyle: 'italic' },
      { tag: tags.strikethrough, textDecoration: 'line-through', color: 'var(--pin-text-muted)' },
      { tag: tags.link, color: 'var(--pin-accent-text)', textDecoration: 'underline' },
      { tag: tags.url, color: 'var(--pin-accent-text)' },
      { tag: tags.propertyName, color: 'var(--pin-accent-text)' },
      { tag: tags.string, color: isDark ? '#fbbf24' : '#b45309' },
      { tag: tags.number, color: isDark ? '#60a5fa' : '#1d4ed8' },
      { tag: [tags.bool, tags.null, tags.atom], color: isDark ? '#f472b6' : '#be185d' },
      { tag: tags.keyword, color: isDark ? '#c084fc' : '#7e22ce', fontWeight: '600' },
      { tag: tags.comment, color: 'var(--pin-text-subtle)', fontStyle: 'italic' },
      { tag: [tags.monospace, tags.processingInstruction], color: 'var(--pin-text-muted)' },
      { tag: tags.quote, color: 'var(--pin-text-muted)', fontStyle: 'italic' },
      { tag: tags.meta, color: 'var(--pin-text-subtle)' },
    ]);

    const uiTheme = EditorView.theme(
      {
        '&': {
          height: '100%',
          backgroundColor: 'var(--pin-canvas)',
          color: 'var(--pin-text)',
          fontSize: `${fontSize}px`,
        },
        '.cm-scroller': {
          overflow: 'auto',
          overscrollBehavior: 'contain',
          fontFamily: effectiveFontFamily,
          lineHeight: '1.65',
        },
        '.cm-content': {
          padding: '14px 12px 36px 12px',
          caretColor: 'var(--pin-accent)',
          minHeight: '100%',
        },
        '.cm-line': {
          paddingInline: '4px',
        },
        '&.cm-focused': {
          outline: 'none',
        },
        '.cm-cursor, .cm-dropCursor': {
          borderLeftColor: 'var(--pin-accent)',
          borderLeftWidth: '2px',
        },
        '&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground, .cm-content ::selection':
          {
            backgroundColor: 'var(--pin-accent-soft)',
          },
        '.cm-activeLine': {
          backgroundColor: isDark ? 'rgb(255 255 255 / 0.035)' : 'rgb(0 0 0 / 0.03)',
        },
        '.cm-gutters': {
          backgroundColor: 'var(--pin-chrome)',
          color: 'var(--pin-text-subtle)',
          borderInlineEnd: '1px solid var(--pin-border-subtle)',
          direction: 'ltr',
          fontFamily: '"JetBrains Mono", "Cascadia Code", ui-monospace, monospace',
          fontSize: '11px',
        },
        '.cm-activeLineGutter': {
          backgroundColor: 'var(--pin-surface)',
          color: 'var(--pin-text)',
        },
        '.cm-panels': {
          backgroundColor: 'var(--pin-chrome)',
          color: 'var(--pin-text)',
          borderColor: 'var(--pin-border)',
        },
        '.cm-panels.cm-panels-top': {
          borderBottom: '1px solid var(--pin-border)',
        },
        '.cm-search': {
          display: 'flex',
          flexWrap: 'wrap',
          alignItems: 'center',
          gap: '6px',
          padding: '6px 10px',
          fontSize: '12px',
        },
        '.cm-textfield': {
          backgroundColor: 'var(--pin-canvas)',
          color: 'var(--pin-text)',
          border: '1px solid var(--pin-border)',
          borderRadius: '6px',
          padding: '3px 8px',
          fontSize: '12px',
        },
        '.cm-button': {
          backgroundImage: 'none',
          backgroundColor: 'var(--pin-control-bg)',
          color: 'var(--pin-text)',
          border: '1px solid var(--pin-border-subtle)',
          borderRadius: '6px',
          padding: '2px 8px',
          cursor: 'pointer',
          fontSize: '11px',
        },
        '.cm-button:hover': {
          backgroundColor: 'var(--pin-control-hover)',
        },
        '.cm-searchMatch': {
          backgroundColor: 'var(--pin-amber-soft)',
          outline: '1px solid var(--pin-amber-border)',
        },
        '.cm-searchMatch.cm-searchMatch-selected': {
          backgroundColor: 'var(--pin-amber)',
          color: 'var(--pin-amber-contrast)',
        },
      },
      { dark: isDark },
    );

    return [uiTheme, syntaxHighlighting(highlightStyle)];
  }

  function buildDirectionExtension(): Extension {
    if (effectiveDirMode === 'auto') {
      return [
        EditorView.perLineTextDirection.of(true),
        EditorView.contentAttributes.of({ dir: 'auto' }),
      ];
    }
    return [
      EditorView.perLineTextDirection.of(false),
      EditorView.contentAttributes.of({ dir: effectiveDirMode }),
    ];
  }

  function hasGiantSingleLine(text: string): boolean {
    if (text.length <= GIANT_SINGLE_LINE_CHARS) return false;
    let maxRun = 0;
    let idx = 0;
    while (idx < text.length) {
      const nl = text.indexOf('\n', idx);
      const end = nl === -1 ? text.length : nl;
      const run = end - idx;
      if (run > maxRun) maxRun = run;
      if (maxRun > GIANT_SINGLE_LINE_CHARS) return true;
      if (nl === -1) break;
      idx = nl + 1;
    }
    return false;
  }

  function computeJsonErrorLoc(
    text: string,
    err: unknown,
  ): { message: string; line: number; col: number; offset: number } {
    const message = err instanceof Error ? err.message : String(err);
    let offset = 0;

    const lineColMatch = message.match(/line\s+(\d+)\s+column\s+(\d+)/i);
    const posMatch = message.match(/position\s+(\d+)/i);
    if (lineColMatch) {
      const targetLine = Math.max(1, Number.parseInt(lineColMatch[1], 10));
      const targetCol = Math.max(1, Number.parseInt(lineColMatch[2], 10));
      const lines = text.split('\n');
      let acc = 0;
      for (let i = 0; i < Math.min(targetLine - 1, lines.length); i++) {
        acc += lines[i].length + 1;
      }
      offset = Math.min(text.length, acc + targetCol - 1);
      return { message, line: targetLine, col: targetCol, offset };
    }
    if (posMatch) {
      offset = Math.min(text.length, Math.max(0, Number.parseInt(posMatch[1], 10)));
    }
    const prefix = text.slice(0, offset);
    const lastNl = prefix.lastIndexOf('\n');
    const line = prefix.split('\n').length;
    const col = lastNl === -1 ? offset + 1 : offset - lastNl;
    return { message, line, col, offset };
  }

  function runJsonValidation(text: string) {
    if (!isJsonFile || isLargeFile) {
      jsonValidation = null;
      return;
    }
    const trimmed = text.trim();
    if (!trimmed) {
      jsonValidation = null;
      return;
    }
    try {
      JSON.parse(text);
      jsonValidation = { valid: true };
    } catch (err) {
      jsonValidation = { valid: false, ...computeJsonErrorLoc(text, err) };
    }
  }

  function scheduleJsonValidation(text: string) {
    if (jsonCheckTimer) clearTimeout(jsonCheckTimer);
    if (!isJsonFile || isLargeFile) {
      jsonValidation = null;
      return;
    }
    jsonCheckTimer = setTimeout(() => {
      jsonCheckTimer = null;
      runJsonValidation(text);
    }, 150);
  }

  function schedulePreviewUpdate(text: string) {
    if (previewTimer) clearTimeout(previewTimer);
    if (!isMarkdownFile || editorMode === 'source') return;
    const delay = text.length > 100_000 ? 250 : 120;
    previewTimer = setTimeout(() => {
      previewTimer = null;
      previewSource = text;
    }, delay);
  }

  function editorReady(): boolean {
    return !destroyed && !loading && loadErrorKind === 'none' && recoveryDraftContent === null;
  }

  function currentText(): string {
    if (view) return view.state.doc.toString();
    return getDraftSnapshot<string>(mountedDocId) ?? docContent;
  }

  function setExternalConflict(open: boolean) {
    externalConflictOpen = open;
    patchTabEdit(mountedDocId, { externalConflict: open });
  }

  // Draft writes and deletes run one at a time, so an old write cannot land after a newer delete.
  function queueDraft(text: string | null) {
    const docId = mountedDocId;
    draftQueue = draftQueue.then(async () => {
      if (!isTabActivelyEditing(docId)) return;
      try {
        if (text === null) {
          await clearTextRecoveryDraft(docId);
        } else {
          await writeTextRecoveryDraft(docId, text, externalConflictOpen);
        }
      } catch {
        if (text === null || draftFailureShown || !isTabActivelyEditing(docId)) return;
        draftFailureShown = true;
        onShowToast?.(strings.draftWriteFailedToast, 'error');
      }
    });
  }

  function scheduleDraftWrite(text: string, dirty: boolean) {
    if (draftTimer) clearTimeout(draftTimer);
    draftTimer = null;
    if (!dirty) {
      draftPendingSince = null;
      queueDraft(null);
      return;
    }
    // Wait for a pause in typing, but never leave more than 5 seconds of it unwritten.
    draftPendingSince ??= Date.now();
    const wait = Math.max(0, Math.min(1500, 5000 - (Date.now() - draftPendingSince)));
    draftTimer = setTimeout(() => {
      draftTimer = null;
      draftPendingSince = null;
      queueDraft(text);
    }, wait);
  }

  function syncDirtyAndTelemetry(text: string, cmState: EditorState) {
    const docId = mountedDocId || tab.meta.id;
    if (!isTabActivelyEditing(docId)) return;
    const dirty = text !== savedBaselineContent || lineEnding !== savedLineEnding;
    const canUndo = undoDepth(cmState) > 0;
    const canRedo = redoDepth(cmState) > 0;
    const lineCount = text ? text.split('\n').length : 0;
    const wordCount = text.trim() ? text.trim().split(/\s+/).length : 0;

    setDraftSnapshot(docId, text);
    patchTabEdit(docId, { isDirty: dirty, canUndo, canRedo, hasEditor: true });
    onTelemetry?.({ lineCount, wordCount, fontSize });

    if (
      dirty !== lastSentDirty ||
      canUndo !== lastSentCanUndo ||
      canRedo !== lastSentCanRedo
    ) {
      lastSentDirty = dirty;
      lastSentCanUndo = canUndo;
      lastSentCanRedo = canRedo;
      setEditDirty(docId, dirty, canUndo, canRedo)
        .then((session) => {
          if (!isTabActivelyEditing(docId)) return;
          patchTabEdit(docId, { capabilities: session.capabilities });
        })
        .catch(() => undefined);
    }
  }

  function mountEditor(initialText: string) {
    if (!editorMountRef) return;
    if (view) {
      view.destroy();
      view = null;
      hasMountedView = false;
    }

    const disableHeavy = isLargeFile;
    const autoWrap = wordWrap && !hasGiantSingleLine(initialText);
    if (hasGiantSingleLine(initialText)) {
      wordWrap = false;
    }

    const extensions: Extension[] = [
      lineNumbers(),
      highlightActiveLineGutter(),
      highlightActiveLine(),
      drawSelection(),
      history(),
      indentUnit.of('  '),
      disableHeavy ? [] : foldGutter(),
      disableHeavy ? [] : bracketMatching(),
      isStructuredCode && !disableHeavy ? closeBrackets() : [],
      search({ top: true }),
      keymap.of([
        ...closeBracketsKeymap,
        ...defaultKeymap,
        ...searchKeymap,
        ...historyKeymap,
        ...foldKeymap,
        indentWithTab,
      ]),
      themeCompartment.of(buildPinThemeExtension()),
      dirCompartment.of(buildDirectionExtension()),
      wrapCompartment.of(autoWrap ? EditorView.lineWrapping : []),
      langCompartment.of(buildLanguageExtension()),
      EditorView.updateListener.of((update) => {
        if (update.selectionSet || update.docChanged) {
          const head = update.state.selection.main.head;
          const lineObj = update.state.doc.lineAt(head);
          cursorPos = { line: lineObj.number, col: head - lineObj.from + 1 };
        }
        if (update.docChanged) {
          const nextText = update.state.doc.toString();
          docContent = nextText;
          const dirty = nextText !== savedBaselineContent || lineEnding !== savedLineEnding;
          syncDirtyAndTelemetry(nextText, update.state);
          schedulePreviewUpdate(nextText);
          scheduleJsonValidation(nextText);
          scheduleDraftWrite(nextText, dirty);
        }
      }),
      EditorView.domEventHandlers({
        scroll: (_ev, cmView) => {
          if (syncingEditorScroll) return;
          const dom = cmView.scrollDOM;
          const maxScroll = Math.max(1, dom.scrollHeight - dom.clientHeight);
          const ratio = dom.scrollTop / maxScroll;
          onScrollRatioChange?.(ratio);

          if (editorMode === 'split' && previewRef) {
            const pMax = Math.max(1, previewRef.scrollHeight - previewRef.clientHeight);
            syncingPreviewScroll = true;
            previewRef.scrollTop = ratio * pMax;
            requestAnimationFrame(() => {
              syncingPreviewScroll = false;
            });
          }
        },
      }),
    ];

    const state = EditorState.create({
      doc: initialText,
      extensions,
    });

    view = new EditorView({
      state,
      parent: editorMountRef,
    });
    hasMountedView = true;

    if (initialScrollRatio > 0) {
      void tick().then(() => {
        if (!view) return;
        const dom = view.scrollDOM;
        const maxScroll = Math.max(0, dom.scrollHeight - dom.clientHeight);
        dom.scrollTop = Math.round(maxScroll * initialScrollRatio);
      });
    }

    requestAnimationFrame(() => {
      view?.focus();
    });
  }

  async function openEditor(text: string) {
    docContent = text;
    previewSource = text;
    await tick();
    if (destroyed || !isTabActivelyEditing(mountedDocId)) return;
    mountEditor(text);
    if (view) syncDirtyAndTelemetry(text, view.state);
    runJsonValidation(text);
  }

  async function applyLoadedPayload(payload: TextEditPayload) {
    const docId = mountedDocId;
    const entry = getTabEdit(docId);
    const inMemoryDraft = entry.isDirty ? getDraftSnapshot<string>(docId) : undefined;

    savedBaselineContent = payload.content;
    docContent = payload.content;
    encoding = payload.encoding;
    savedLineEnding = payload.lineEnding;
    lineEnding =
      inMemoryDraft !== undefined && entry.textFormat
        ? entry.textFormat.lineEnding
        : payload.lineEnding;
    isReadOnly = payload.isReadOnly;
    isLargeFile = payload.isLargeFile;
    fileSizeBytes = payload.fileSizeBytes;
    recoveryDraftContent =
      inMemoryDraft === undefined && payload.hasRecoveryDraft
        ? payload.recoveryDraftContent
        : null;
    recoveryDraftIsStale = payload.recoveryDraftIsStale;
    setExternalConflict(inMemoryDraft !== undefined && entry.externalConflict);
    encodingLossPending = false;
    loadErrorKind = 'none';
    loadErrorDetail = '';
    lastSentDirty = null;
    lastSentCanUndo = entry.canUndo;
    lastSentCanRedo = entry.canRedo;

    if (isMarkdownFile) {
      editorMode =
        !payload.isLargeFile && payload.fileSizeBytes < LARGE_PREVIEW_THRESHOLD && isWideViewport
          ? 'split'
          : 'source';
    } else {
      editorMode = 'source';
    }

    loading = false;
    // The user decides about an old draft before typing, so the two never compete.
    if (recoveryDraftContent !== null) return;
    await openEditor(inMemoryDraft ?? payload.content);
  }

  async function loadDocument(encodingOverride: TextEncoding | null = null) {
    const docId = mountedDocId;
    loading = true;
    loadErrorKind = 'none';
    loadErrorDetail = '';
    await fileOpsSettled(docId);
    if (destroyed || !isTabActivelyEditing(docId)) return;
    const entry = getTabEdit(docId);
    const unsavedFormat = entry.isDirty ? entry.textFormat : null;
    try {
      const payload = await readTextDocumentForEdit(
        docId,
        encodingOverride ?? unsavedFormat?.encoding ?? null,
      );
      if (destroyed || !isTabActivelyEditing(docId)) return;
      await applyLoadedPayload(payload);
    } catch (err) {
      if (destroyed || !isTabActivelyEditing(docId)) return;
      loading = false;
      const unsavedText = getTabEdit(docId).isDirty ? getDraftSnapshot<string>(docId) : undefined;
      if (unsavedText !== undefined) {
        // The file is gone or unreadable: keep the unsaved text on screen and let the user place it.
        savedBaselineContent = null;
        if (unsavedFormat) {
          encoding = unsavedFormat.encoding;
          lineEnding = unsavedFormat.lineEnding;
          savedLineEnding = unsavedFormat.lineEnding;
        }
        lastSentDirty = null;
        setExternalConflict(true);
        await openEditor(unsavedText);
        return;
      }
      const msg = String(err);
      if (msg.includes('INVALID_UTF8:')) {
        loadErrorKind = 'invalidUtf8';
      } else if (msg.includes('FILE_TOO_LARGE:')) {
        loadErrorKind = 'tooLarge';
      } else if (msg.includes('BINARY_FILE:')) {
        loadErrorKind = 'binary';
      } else {
        loadErrorKind = 'generic';
      }
      loadErrorDetail = msg;
    }
  }

  async function handleRestoreDraft() {
    const draft = recoveryDraftContent;
    if (draft === null) return;
    recoveryDraftContent = null;
    await openEditor(draft);
    if (view) scheduleDraftWrite(draft, true);
  }

  async function handleDiscardDraft() {
    try {
      await clearTextRecoveryDraft(mountedDocId);
    } catch (err) {
      onShowToast?.(String(err), 'error');
      return;
    }
    // "Restore" may have been pressed while the delete was running.
    if (destroyed || recoveryDraftContent === null) return;
    recoveryDraftContent = null;
    await openEditor(docContent);
  }

  function replaceEntireDoc(nextText: string, clearHistoryBaseline = false) {
    if (!view) {
      docContent = nextText;
      if (clearHistoryBaseline) savedBaselineContent = nextText;
      previewSource = nextText;
      return;
    }
    if (clearHistoryBaseline) {
      savedBaselineContent = nextText;
      docContent = nextText;
      previewSource = nextText;
      mountEditor(nextText);
      if (view) syncDirtyAndTelemetry(nextText, view.state);
      scheduleDraftWrite(nextText, false);
      runJsonValidation(nextText);
      return;
    }
    view.dispatch({
      changes: { from: 0, to: view.state.doc.length, insert: nextText },
    });
    view.focus();
  }

  function buildFilterForExt(ext: string): { name: string; extensions: string[] } {
    return { name: ext.toUpperCase(), extensions: [ext] };
  }

  function suggestTargetPath(targetExt: string): string {
    const cur = tab.meta.path || tab.meta.title || 'document';
    const lastSlash = Math.max(cur.lastIndexOf('/'), cur.lastIndexOf('\\'));
    const dir = lastSlash >= 0 ? cur.slice(0, lastSlash + 1) : '';
    const base = lastSlash >= 0 ? cur.slice(lastSlash + 1) : cur;
    const dot = base.lastIndexOf('.');
    const stem = dot > 0 ? base.slice(0, dot) : base;
    return `${dir}${stem}.${targetExt}`;
  }

  /**
   * Rust has just marked the tab clean with `diskText` on disk. Re-checks against what the user has
   * now, and returns true only when nothing newer is left unsaved.
   */
  function settleAgainstDisk(diskText: string): boolean {
    const docId = mountedDocId;
    if (!isTabActivelyEditing(docId)) return true;
    savedBaselineContent = diskText;
    lastSentDirty = null;
    const text = currentText();
    const newer = text !== diskText || lineEnding !== savedLineEnding;
    if (view) {
      syncDirtyAndTelemetry(text, view.state);
      scheduleDraftWrite(text, newer);
    } else {
      patchTabEdit(docId, { isDirty: newer, textFormat: { encoding, lineEnding } });
      void setEditDirty(docId, newer, lastSentCanUndo, lastSentCanRedo).catch(() => undefined);
      queueDraft(newer ? text : null);
    }
    return !newer;
  }

  /** Runs one write or reload at a time, and lets the tab's next editor wait for it to finish. */
  async function runFileOp(op: () => Promise<boolean>): Promise<boolean> {
    if (!editorReady() || saveDecisionBusy) return false;
    const docId = mountedDocId;
    saveDecisionBusy = true;
    patchTabEdit(docId, { saving: true });
    try {
      await fileOpsSettled(docId);
      if (!editorReady()) return false;
      return await trackFileOp(
        docId,
        (async () => {
          // A draft write still running would land after Rust deletes the draft.
          await draftQueue;
          try {
            return await op();
          } finally {
            await draftQueue;
          }
        })(),
      );
    } catch (err) {
      saveDecisionOpen = false;
      pendingExitAfterSave = false;
      onShowToast?.(String(err), 'error');
      return false;
    } finally {
      saveDecisionBusy = false;
      patchTabEdit(docId, { saving: false });
    }
  }

  function finishPendingExit(settled: boolean) {
    const exit = pendingExitAfterSave && settled && !destroyed;
    pendingExitAfterSave = false;
    if (exit) onExitComplete?.();
  }

  function finalizeSaveResult(
    res: SaveTextResult,
    writtenContent: string,
    meta: DocumentMeta,
    forced: boolean,
  ): boolean {
    if (res.status === 'saved') {
      encoding = res.encoding ?? encoding;
      savedLineEnding = res.lineEnding ?? savedLineEnding;
      fileSizeBytes = res.fileSizeBytes ?? fileSizeBytes;
      setExternalConflict(false);
      encodingLossPending = false;
      saveDecisionOpen = false;
      const settled = settleAgainstDisk(writtenContent);
      onTabMetaUpdated?.({ ...meta, fileSizeBytes });
      if (!destroyed) onContentSynced?.(writtenContent);
      onShowToast?.(strings.savedToast, 'info');
      finishPendingExit(settled);
      return settled;
    }
    if (res.status === 'externalConflict') {
      showConflictInsteadOfSaving();
      return false;
    }
    if (res.status === 'readOnly') {
      isReadOnly = true;
      saveDecisionOpen = true;
      return false;
    }
    if (res.status === 'encodingLoss') {
      encodingLossPending = true;
      encodingLossForced = forced;
      onShowToast?.(strings.encodingLossNotice, 'error');
      return false;
    }
    onShowToast?.(res.detail || strings.fileLockedNotice, 'error');
    return false;
  }

  function showConflictInsteadOfSaving() {
    setExternalConflict(true);
    saveDecisionOpen = false;
    pendingExitAfterSave = false;
    onShowToast?.(strings.externalConflictNotice, 'error');
  }

  async function performReplaceOriginal(forceOverwrite = false, overrideEncoding?: TextEncoding): Promise<boolean> {
    return runFileOp(async () => {
      if (externalConflictOpen && !forceOverwrite) {
        showConflictInsteadOfSaving();
        return false;
      }
      const meta = tab.meta;
      const content = currentText();
      const res = await saveTextDocument(
        mountedDocId,
        content,
        forceOverwrite,
        lineEnding,
        overrideEncoding ?? encoding,
      );
      return finalizeSaveResult(res, content, meta, forceOverwrite);
    });
  }

  async function performSaveAsNewFile(rebindTab = true, customExt?: string): Promise<boolean> {
    return runFileOp(async () => {
      const ext = customExt || fileExt || (isMarkdownFile ? 'md' : 'txt');
      const chosen = await saveFileDialog({
        defaultPath: suggestTargetPath(ext),
        filters: [buildFilterForExt(ext)],
      });
      if (!chosen || typeof chosen !== 'string' || destroyed) return false;

      const content = currentText();
      const writtenLineEnding = lineEnding;
      let payloadToWrite = content;
      if (!rebindTab && ext === 'html' && isMarkdownFile) {
        payloadToWrite = renderStandaloneHtml(
          tab.meta.title,
          content,
          isRtl || effectiveDirMode === 'rtl',
          strings.blockedRemoteImage,
        );
      } else if (!rebindTab && ext === 'json' && isJsonFile) {
        try {
          payloadToWrite = `${JSON.stringify(JSON.parse(content), null, 2)}\n`;
        } catch {
          // Keep raw text if invalid
        }
      }

      const res = await saveTextDocumentAs(
        mountedDocId,
        chosen,
        payloadToWrite,
        rebindTab,
        writtenLineEnding,
        ext === 'html' ? 'utf8' : encoding,
      );
      saveDecisionOpen = false;
      if (!res.rebound || !res.meta || !res.session) {
        pendingExitAfterSave = false;
        onShowToast?.(strings.exportedToast, 'info');
        return true;
      }

      savedLineEnding = writtenLineEnding;
      isReadOnly = false;
      encodingLossPending = false;
      fileSizeBytes = res.fileSizeBytes;
      if (isTabActivelyEditing(mountedDocId)) setTabEditFromSession(res.session);
      setExternalConflict(false);
      const settled = settleAgainstDisk(content);
      onTabMetaUpdated?.(res.meta);
      if (!destroyed) onContentSynced?.(content);
      onShowToast?.(strings.savedToast, 'info');
      finishPendingExit(settled);
      return settled;
    });
  }

  async function handleControllerSave(options?: {
    exitAfter?: boolean;
    forcePrompt?: boolean;
    directReplace?: boolean;
  }): Promise<boolean> {
    if (!editorReady() || saveDecisionBusy) return false;
    pendingExitAfterSave = Boolean(options?.exitAfter);

    const direct =
      Boolean(options?.directReplace) ||
      (!options?.forcePrompt && editSaveMode === 'directSave' && !isReadOnly);

    if (direct) {
      return performReplaceOriginal(false);
    }
    saveDecisionOpen = true;
    return false;
  }

  async function handleWindowFocusCheck() {
    if (!editorReady() || checkingExternal || saveDecisionBusy) return;
    checkingExternal = true;
    try {
      await trackFileOp(mountedDocId, syncWithDiskOnFocus());
    } catch {
      // Ignore background focus check failures
    } finally {
      checkingExternal = false;
    }
  }

  async function syncWithDiskOnFocus() {
    const docId = mountedDocId;
    const meta = tab.meta;
    const status = await checkEditFileStatus(docId);
    if (destroyed) return;
    isReadOnly = status.diskReadOnly;
    if (status.matchesDisk) return;
    const textBefore = currentText();
    if (
      textBefore !== savedBaselineContent ||
      lineEnding !== savedLineEnding ||
      !status.diskExists
    ) {
      setExternalConflict(true);
      return;
    }

    const refreshed = await reloadTextDocument(docId, encoding);
    if (!isTabActivelyEditing(docId)) return;
    savedLineEnding = refreshed.lineEnding;
    fileSizeBytes = refreshed.fileSizeBytes;
    encoding = refreshed.encoding;
    isReadOnly = refreshed.isReadOnly;
    onTabMetaUpdated?.({ ...meta, fileSizeBytes: refreshed.fileSizeBytes });
    if (currentText() !== textBefore) {
      // The user typed while the new version was loading: keep their text and ask.
      const settled = settleAgainstDisk(refreshed.content);
      setExternalConflict(!settled);
      return;
    }
    if (destroyed) return;
    lineEnding = refreshed.lineEnding;
    setExternalConflict(false);
    replaceEntireDoc(refreshed.content, true);
    onContentSynced?.(refreshed.content);
    onShowToast?.(strings.externalAutoReloadToast, 'info');
  }

  async function handleReloadFromDisk() {
    await runFileOp(async () => {
      const meta = tab.meta;
      const refreshed = await reloadTextDocument(mountedDocId, encoding);
      setExternalConflict(false);
      onTabMetaUpdated?.({ ...meta, fileSizeBytes: refreshed.fileSizeBytes });
      if (destroyed) {
        // The user chose the disk version, so the tab's next editor must not bring the old text back.
        patchTabEdit(mountedDocId, { isDirty: false });
        queueDraft(null);
        return true;
      }
      fileSizeBytes = refreshed.fileSizeBytes;
      encoding = refreshed.encoding;
      lineEnding = refreshed.lineEnding;
      savedLineEnding = refreshed.lineEnding;
      isReadOnly = refreshed.isReadOnly;
      replaceEntireDoc(refreshed.content, true);
      onContentSynced?.(refreshed.content);
      return true;
    });
  }

  // Markdown formatting actions dispatching clean CM6 transactions
  function wrapSelection(prefix: string, suffix: string, placeholder: string) {
    if (!view) return;
    const { from, to } = view.state.selection.main;
    const selected = view.state.sliceDoc(from, to);
    const body = selected || placeholder;
    const insert = `${prefix}${body}${suffix}`;
    view.dispatch({
      changes: { from, to, insert },
      selection: {
        anchor: from + prefix.length,
        head: from + prefix.length + body.length,
      },
    });
    view.focus();
  }

  function prefixActiveLines(prefix: string, numbered = false) {
    if (!view) return;
    const { from, to } = view.state.selection.main;
    const startLine = view.state.doc.lineAt(from);
    const endLine = view.state.doc.lineAt(to);
    const changes: Array<{ from: number; to: number; insert: string }> = [];
    for (let ln = startLine.number; ln <= endLine.number; ln++) {
      const line = view.state.doc.line(ln);
      const token = numbered ? `${ln - startLine.number + 1}. ` : prefix;
      changes.push({ from: line.from, to: line.from, insert: token });
    }
    view.dispatch({ changes });
    view.focus();
  }

  function toggleHeading(level: 1 | 2 | 3) {
    if (!view) return;
    const line = view.state.doc.lineAt(view.state.selection.main.head);
    const stripped = line.text.replace(/^#{1,6}\s+/, '');
    const hashes = '#'.repeat(level);
    const next = line.text.startsWith(`${hashes} `) ? stripped : `${hashes} ${stripped}`;
    view.dispatch({
      changes: { from: line.from, to: line.to, insert: next },
      selection: { anchor: line.from + next.length },
    });
    view.focus();
  }

  function insertSnippet(snippet: string) {
    if (!view) return;
    const { from, to } = view.state.selection.main;
    view.dispatch({
      changes: { from, to, insert: snippet },
      selection: { anchor: from + snippet.length },
    });
    view.focus();
  }

  function handleTogglePreviewTask(sourceLine0: number) {
    if (!view) {
      const lines = docContent.split('\n');
      const cur = lines[sourceLine0];
      if (cur === undefined) return;
      const toggled = toggleTaskCheckboxLine(cur);
      if (toggled === null) return;
      lines[sourceLine0] = toggled;
      docContent = lines.join('\n');
      previewSource = docContent;
      return;
    }
    const lineNum = sourceLine0 + 1;
    if (lineNum < 1 || lineNum > view.state.doc.lines) return;
    const line = view.state.doc.line(lineNum);
    const toggled = toggleTaskCheckboxLine(line.text);
    if (toggled === null) return;
    view.dispatch({
      changes: { from: line.from, to: line.to, insert: toggled },
    });
  }

  function handleFormatJson(pretty: boolean) {
    const cur = view ? view.state.doc.toString() : docContent;
    try {
      const parsed = JSON.parse(cur);
      const formatted = pretty ? `${JSON.stringify(parsed, null, 2)}\n` : JSON.stringify(parsed);
      replaceEntireDoc(formatted, false);
      jsonValidation = { valid: true };
    } catch (err) {
      const loc = computeJsonErrorLoc(cur, err);
      jsonValidation = { valid: false, ...loc };
      jumpToOffset(loc.offset);
    }
  }

  function jumpToOffset(offset: number) {
    if (!view) return;
    const clamped = Math.max(0, Math.min(view.state.doc.length, offset));
    view.dispatch({
      selection: { anchor: clamped },
      effects: EditorView.scrollIntoView(clamped, { y: 'center' }),
    });
    view.focus();
  }

  function toggleLineEnding() {
    if (!editorReady()) return;
    lineEnding = lineEnding === 'lf' ? 'crlf' : 'lf';
    if (view) {
      syncDirtyAndTelemetry(view.state.doc.toString(), view.state);
    } else {
      const dirty = docContent !== savedBaselineContent || lineEnding !== savedLineEnding;
      const docId = mountedDocId || tab.meta.id;
      patchTabEdit(docId, { isDirty: dirty });
      if (dirty !== lastSentDirty) {
        lastSentDirty = dirty;
        void setEditDirty(docId, dirty, lastSentCanUndo, lastSentCanRedo).catch(() => undefined);
      }
    }
  }

  function formatEncodingBadge(enc: TextEncoding): string {
    switch (enc) {
      case 'utf8Bom':
        return 'UTF-8 BOM';
      case 'utf16Le':
        return 'UTF-16 LE';
      case 'utf16Be':
        return 'UTF-16 BE';
      case 'windows1256':
        return 'Windows-1256';
      default:
        return 'UTF-8';
    }
  }

  // Dynamic CM6 compartment reconfiguration without destroying state/undo history
  $effect(() => {
    void isDark;
    void fontSize;
    void effectiveFontFamily;
    if (!view) return;
    view.dispatch({
      effects: themeCompartment.reconfigure(buildPinThemeExtension()),
    });
  });

  $effect(() => {
    void effectiveDirMode;
    if (!view) return;
    view.dispatch({
      effects: dirCompartment.reconfigure(buildDirectionExtension()),
    });
  });

  $effect(() => {
    const nextWrap = wordWrap;
    if (!view) return;
    view.dispatch({
      effects: wrapCompartment.reconfigure(nextWrap ? EditorView.lineWrapping : []),
    });
  });

  $effect(() => {
    void fileExt;
    void isMarkdownFile;
    void isJsonFile;
    if (!view) return;
    view.dispatch({
      effects: langCompartment.reconfigure(buildLanguageExtension()),
    });
  });

  $effect(() => {
    if (editorMode !== 'source') {
      previewSource = view ? view.state.doc.toString() : docContent;
    }
  });

  const editorController = {
    undo: () => {
      if (view) {
        undo(view);
        view.focus();
      }
    },
    redo: () => {
      if (view) {
        redo(view);
        view.focus();
      }
    },
    save: (opts?: { exitAfter?: boolean; forcePrompt?: boolean; directReplace?: boolean }) =>
      handleControllerSave(opts),
    saveAs: () => performSaveAsNewFile(true),
  };

  onMount(() => {
    mountedDocId = tab.meta.id;
    registerTabEditorController(mountedDocId, editorController);

    const el = containerRef;
    let ro: ResizeObserver | null = null;
    if (el) {
      containerWidth = el.clientWidth;
      ro = new ResizeObserver(() => {
        containerWidth = el.clientWidth;
      });
      ro.observe(el);
    }

    void loadDocument(null);

    return () => {
      ro?.disconnect();
    };
  });

  onDestroy(() => {
    destroyed = true;
    if (previewTimer) clearTimeout(previewTimer);
    if (draftTimer) clearTimeout(draftTimer);
    if (jsonCheckTimer) clearTimeout(jsonCheckTimer);
    const docId = mountedDocId || tab.meta.id;
    if (view) {
      if (isTabActivelyEditing(docId)) {
        const text = view.state.doc.toString();
        const dirty = text !== savedBaselineContent || lineEnding !== savedLineEnding;
        setDraftSnapshot(docId, text);
        patchTabEdit(docId, { textFormat: { encoding, lineEnding } });
        if (dirty) queueDraft(text);
      }
      view.destroy();
      view = null;
      hasMountedView = false;
    }
    unregisterTabEditorController(docId, editorController);
  });
</script>

<svelte:window onfocus={() => void handleWindowFocusCheck()} />

<div
  bind:this={containerRef}
  dir={isRtl ? 'rtl' : 'ltr'}
  class="flex-1 min-h-0 min-w-0 flex flex-col overflow-hidden"
  style="background-color: var(--pin-canvas); color: var(--pin-text);"
>
  {#if recoveryDraftContent === null}
  <!-- Compact Editor Tools Strip (32px) -->
  <div
    class="min-h-8 shrink-0 px-2.5 py-1 border-b flex items-center justify-between gap-2 text-[11px] select-none overflow-x-auto no-scrollbar"
    style="background-color: var(--pin-chrome); border-color: var(--pin-border-subtle);"
  >
    <div class="flex items-center gap-1 shrink-0">
      {#if isMarkdownFile}
        <div class="pin-segmented h-[24px]" role="group" aria-label="Editor layout">
          <button
            type="button"
            aria-pressed={editorMode === 'source'}
            onclick={() => (editorMode = 'source')}
            class="pin-segmented-item h-[18px] px-2 text-[10.5px]"
          >
            <Icon name="code" size={11} />
            <span>{strings.sourceView}</span>
          </button>
          <button
            type="button"
            aria-pressed={editorMode === 'split'}
            onclick={() => (editorMode = 'split')}
            class="pin-segmented-item h-[18px] px-2 text-[10.5px]"
          >
            <Icon name="split" size={11} />
            <span>{strings.splitView}</span>
          </button>
          <button
            type="button"
            aria-pressed={editorMode === 'preview'}
            onclick={() => (editorMode = 'preview')}
            class="pin-segmented-item h-[18px] px-2 text-[10.5px]"
          >
            <Icon name="markdown" size={11} />
            <span>{strings.previewView}</span>
          </button>
        </div>

        {#if editorMode !== 'preview'}
          <div class="h-4 w-px mx-0.5" style="background-color: var(--pin-border-subtle);"></div>

          <button
            type="button"
            title={`${strings.fmtHeading} 1`}
            onclick={() => toggleHeading(1)}
            class="h-6 px-1.5 pin-btn-ghost mono-data font-bold text-[10.5px]"
          >
            H1
          </button>
          <button
            type="button"
            title={`${strings.fmtHeading} 2`}
            onclick={() => toggleHeading(2)}
            class="h-6 px-1.5 pin-btn-ghost mono-data font-bold text-[10.5px]"
          >
            H2
          </button>
          <button
            type="button"
            title={`${strings.fmtHeading} 3`}
            onclick={() => toggleHeading(3)}
            class="h-6 px-1.5 pin-btn-ghost mono-data font-bold text-[10.5px]"
          >
            H3
          </button>
          <button
            type="button"
            title={strings.fmtBold}
            onclick={() => wrapSelection('**', '**', 'bold')}
            class="h-6 px-1.5 pin-btn-ghost font-bold text-[11px]"
          >
            B
          </button>
          <button
            type="button"
            title={strings.fmtItalic}
            onclick={() => wrapSelection('*', '*', 'italic')}
            class="h-6 px-1.5 pin-btn-ghost italic text-[11px]"
          >
            I
          </button>
          <button
            type="button"
            title={strings.fmtStrike}
            onclick={() => wrapSelection('~~', '~~', 'text')}
            class="h-6 px-1.5 pin-btn-ghost line-through text-[11px]"
          >
            S
          </button>
          <button
            type="button"
            title={strings.fmtInlineCode}
            onclick={() => wrapSelection('`', '`', 'code')}
            class="h-6 px-1.5 pin-btn-ghost mono-data text-[10.5px]"
          >
            {'</>'}
          </button>
          <button
            type="button"
            title={strings.fmtCodeBlock}
            onclick={() => wrapSelection('```\n', '\n```', 'code')}
            class="h-6 px-1.5 pin-btn-ghost mono-data text-[10px]"
          >
            {'{ }'}
          </button>
          <button
            type="button"
            title={strings.fmtLink}
            onclick={() => wrapSelection('[', '](https://example.com)', 'link')}
            class="h-6 px-1.5 pin-btn-ghost text-[10.5px]"
          >
            []()
          </button>
          <button
            type="button"
            title={strings.fmtUl}
            onclick={() => prefixActiveLines('- ')}
            class="h-6 px-1.5 pin-btn-ghost mono-data text-[10.5px]"
          >
            •
          </button>
          <button
            type="button"
            title={strings.fmtOl}
            onclick={() => prefixActiveLines('', true)}
            class="h-6 px-1.5 pin-btn-ghost mono-data text-[10.5px]"
          >
            1.
          </button>
          <button
            type="button"
            title={strings.fmtTask}
            onclick={() => prefixActiveLines('- [ ] ')}
            class="h-6 px-1.5 pin-btn-ghost mono-data text-[10.5px]"
          >
            [ ]
          </button>
          <button
            type="button"
            title={strings.fmtQuote}
            onclick={() => prefixActiveLines('> ')}
            class="h-6 px-1.5 pin-btn-ghost mono-data text-[10.5px]"
          >
            &gt;
          </button>
          <button
            type="button"
            title={strings.fmtTable}
            onclick={() =>
              insertSnippet('\n| Column 1 | Column 2 |\n| --- | --- |\n| Value 1 | Value 2 |\n')}
            class="w-6 h-6 pin-btn-ghost"
          >
            <Icon name="table" size={12} />
          </button>
        {/if}
      {:else if isJsonFile}
        <button
          type="button"
          onclick={() => handleFormatJson(true)}
          title={strings.formatJsonLabel}
          class="h-6 px-2 gap-1 pin-btn-ghost text-[11px]"
        >
          <Icon name="braces" size={12} />
          <span>{strings.formatJsonLabel}</span>
        </button>
        <button
          type="button"
          onclick={() => handleFormatJson(false)}
          title={strings.minifyJsonLabel}
          class="h-6 px-2 pin-btn-ghost text-[11px]"
        >
          {strings.minifyJsonLabel}
        </button>

        {#if jsonValidation}
          {#if jsonValidation.valid}
            <span
              class="px-2 py-0.5 rounded text-[10.5px] font-semibold inline-flex items-center gap-1"
              style="background-color: var(--pin-accent-soft); color: var(--pin-accent-text);"
            >
              <Icon name="check" size={11} />
              <span>{strings.jsonValidBadge}</span>
            </span>
          {:else}
            <button
              type="button"
              onclick={() =>
                jsonValidation && !jsonValidation.valid && jumpToOffset(jsonValidation.offset)}
              title={jsonValidation.message}
              class="h-6 px-2 rounded inline-flex items-center gap-1.5 font-semibold cursor-pointer text-[10.5px]"
              style="background-color: var(--pin-danger-soft); color: var(--pin-danger);"
            >
              <Icon name="alert" size={11} />
              <span>{strings.jsonInvalidBadge} (Ln {jsonValidation.line}, Col {jsonValidation.col})</span>
              <span class="underline">{strings.jumpToErrorLabel}</span>
            </button>
          {/if}
        {/if}
      {:else}
        <span class="px-1.5 mono-data text-[10.5px]" style="color: var(--pin-text-muted);">
          .{fileExt || 'txt'}
        </span>
      {/if}
    </div>

    <div class="flex items-center gap-1.5 shrink-0 mono-data text-[10.5px]">
      {#if hasMountedView}
        <button
          type="button"
          onclick={() => {
            if (view) openSearchPanel(view);
          }}
          title={`${strings.search} (Ctrl+F / Ctrl+H)`}
          class="h-6 px-1.5 pin-btn-ghost"
        >
          <Icon name="search" size={12} />
        </button>
      {/if}

      <button
        type="button"
        aria-pressed={wordWrap}
        onclick={() => (wordWrap = !wordWrap)}
        title={strings.wordWrapLabel}
        class={`h-6 px-1.5 gap-1 text-[10.5px] ${wordWrap ? 'pin-btn-active' : 'pin-btn-ghost'}`}
      >
        <Icon name="wrap" size={12} />
        <span class="hidden sm:inline">{strings.wordWrapLabel}</span>
      </button>

      <button
        type="button"
        onclick={toggleLineEnding}
        title="CRLF / LF"
        class="h-6 px-1.5 pin-btn-ghost text-[10.5px]"
      >
        {lineEnding.toUpperCase()}
      </button>

      <span
        class="px-1.5 py-0.5 rounded text-[10px]"
        style="background-color: var(--pin-control-bg); color: var(--pin-text-muted);"
      >
        {formatEncodingBadge(encoding)}
      </span>

      <span style="color: var(--pin-text-subtle);">
        Ln {cursorPos.line}:{cursorPos.col}
      </span>
    </div>
  </div>

  {/if}

  <!-- Conditional External Conflict Banner -->
  {#if externalConflictOpen}
    <div
      class="shrink-0 px-3 py-1.5 border-b flex flex-wrap items-center justify-between gap-2 text-[11px]"
      style="background-color: var(--pin-amber-soft); border-color: var(--pin-amber-border); color: var(--pin-amber);"
    >
      <div class="flex items-center gap-2 min-w-0">
        <Icon name="alert" size={13} class="shrink-0" />
        <span class="font-semibold truncate">{strings.externalConflictNotice}</span>
      </div>
      <div class="flex items-center gap-1.5 shrink-0">
        <button
          type="button"
          onclick={() => void handleReloadFromDisk()}
          class="h-6 px-2.5 rounded font-semibold cursor-pointer"
          style="background-color: var(--pin-canvas); color: var(--pin-text);"
        >
          {strings.reloadFromDiskBtn}
        </button>
        <button
          type="button"
          onclick={() => void performReplaceOriginal(true)}
          class="h-6 px-2.5 rounded font-semibold cursor-pointer"
          style="background-color: var(--pin-amber); color: var(--pin-amber-contrast);"
        >
          {strings.overwriteDiskBtn}
        </button>
        <button
          type="button"
          onclick={() => void performSaveAsNewFile(true)}
          class="h-6 px-2 pin-btn-surface"
        >
          {strings.saveAsCopyBtn}
        </button>
      </div>
    </div>
  {/if}

  <!-- Conditional Encoding Loss Banner -->
  {#if encodingLossPending}
    <div
      class="shrink-0 px-3 py-1.5 border-b flex flex-wrap items-center justify-between gap-2 text-[11px]"
      style="background-color: var(--pin-danger-soft); border-color: var(--pin-danger); color: var(--pin-danger);"
    >
      <span class="font-medium truncate">{strings.encodingLossNotice}</span>
      <div class="flex items-center gap-1.5 shrink-0">
        <button
          type="button"
          onclick={() => void performReplaceOriginal(encodingLossForced, 'utf8')}
          class="h-6 px-2.5 rounded font-semibold cursor-pointer"
          style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
        >
          {strings.saveAsUtf8Btn}
        </button>
        <button
          type="button"
          onclick={() => {
            encodingLossPending = false;
            pendingExitAfterSave = false;
          }}
          class="h-6 px-2 pin-btn-ghost"
        >
          {strings.dismiss}
        </button>
      </div>
    </div>
  {/if}

  <!-- Read-Only File Banner -->
  {#if isReadOnly && loadErrorKind === 'none'}
    <div
      class="shrink-0 px-3 py-1 border-b flex items-center justify-between gap-2 text-[11px]"
      style="background-color: var(--pin-surface); border-color: var(--pin-border-subtle); color: var(--pin-text-muted);"
    >
      <span class="truncate">{strings.saveReadOnlyWarning}</span>
      <button
        type="button"
        onclick={() => void performSaveAsNewFile(true)}
        class="h-6 px-2.5 rounded font-semibold cursor-pointer shrink-0"
        style="background-color: var(--pin-accent-soft); color: var(--pin-accent-text);"
      >
        {strings.saveAsCopyBtn}
      </button>
    </div>
  {/if}

  <!-- Main Editor / Split / Preview Body -->
  <div class="flex-1 min-h-0 min-w-0 flex overflow-hidden">
    {#if loading}
      <div class="p-4 text-xs" style="color: var(--pin-text-subtle);">
        {strings.loadingDocument}
      </div>
    {:else if loadErrorKind === 'invalidUtf8'}
      <div class="m-auto max-w-md p-5 rounded-xl border flex flex-col gap-3 text-xs" style="background-color: var(--pin-surface); border-color: var(--pin-border);">
        <p class="font-medium">{strings.invalidUtf8Notice}</p>
        <div class="flex items-center gap-2">
          <button
            type="button"
            onclick={() => void loadDocument('windows1256')}
            class="h-8 px-3 rounded-lg font-semibold cursor-pointer"
            style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
          >
            {strings.openAsWindows1256Btn}
          </button>
          <button
            type="button"
            onclick={() => onRequestExitEdit?.()}
            class="h-8 px-3 pin-btn-surface"
          >
            {strings.exitEditMode}
          </button>
        </div>
      </div>
    {:else if loadErrorKind === 'tooLarge' || loadErrorKind === 'binary' || loadErrorKind === 'generic'}
      <div class="m-auto max-w-md p-5 rounded-xl border flex flex-col gap-3 text-xs" style="background-color: var(--pin-surface); border-color: var(--pin-border);">
        <p class="font-medium">
          {loadErrorKind === 'tooLarge'
            ? strings.fileTooLargeEditNotice
            : loadErrorKind === 'binary'
              ? strings.binaryFileEditNotice
              : loadErrorDetail}
        </p>
        <button
          type="button"
          onclick={() => onRequestExitEdit?.()}
          class="self-start h-8 px-3 pin-btn-surface"
        >
          {strings.exitEditMode}
        </button>
      </div>
    {:else if recoveryDraftContent !== null}
      <div class="m-auto max-w-md p-5 rounded-xl border flex flex-col gap-3 text-xs" style="background-color: var(--pin-surface); border-color: var(--pin-border);">
        <p class="font-medium">
          {recoveryDraftIsStale ? strings.recoveryDraftStaleNotice : strings.recoveryDraftNotice}
        </p>
        <div class="flex items-center gap-2">
          <button
            type="button"
            onclick={() => void handleRestoreDraft()}
            class="h-8 px-3 rounded-lg font-semibold cursor-pointer"
            style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
          >
            {strings.restoreDraftBtn}
          </button>
          <button
            type="button"
            onclick={() => void handleDiscardDraft()}
            class="h-8 px-3 pin-btn-surface"
          >
            {strings.discardDraftBtn}
          </button>
        </div>
      </div>
    {:else}
      <div
        class={`flex-1 min-h-0 min-w-0 flex ${
          isWideViewport ? 'flex-row' : 'flex-col'
        } overflow-hidden`}
      >
        <!-- CodeMirror 6 Pane -->
        <div
          bind:this={editorMountRef}
          class={`${
            editorMode === 'preview'
              ? 'hidden'
              : editorMode === 'split'
                ? isWideViewport
                  ? 'w-1/2 h-full border-e'
                  : 'h-1/2 w-full border-b'
                : 'flex-1 h-full w-full'
          } min-h-0 min-w-0 overflow-hidden`}
          style="border-color: var(--pin-border);"
        ></div>

        <!-- Live Markdown Preview Pane (Split or Preview) -->
        {#if isMarkdownFile && editorMode !== 'source'}
          <div
            bind:this={previewRef}
            onscroll={() => {
              if (syncingPreviewScroll || !previewRef) return;
              const pMax = Math.max(1, previewRef.scrollHeight - previewRef.clientHeight);
              const ratio = previewRef.scrollTop / pMax;
              onScrollRatioChange?.(ratio);
              if (editorMode === 'split' && view) {
                const dom = view.scrollDOM;
                const eMax = Math.max(1, dom.scrollHeight - dom.clientHeight);
                syncingEditorScroll = true;
                dom.scrollTop = ratio * eMax;
                requestAnimationFrame(() => {
                  syncingEditorScroll = false;
                });
              }
            }}
            dir={dirMode}
            class={`${
              editorMode === 'split'
                ? isWideViewport
                  ? 'w-1/2 h-full'
                  : 'h-1/2 w-full'
                : 'flex-1 h-full w-full'
            } min-h-0 min-w-0 overflow-auto p-4 sm:p-6 select-text`}
            style="overscroll-behavior: contain;"
          >
            <article class="max-w-[72ch] mx-auto space-y-3 leading-relaxed" style={`font-size: ${fontSize}px;`}>
              {#each previewBlocks as block}
                {#if block.kind === 'h1'}
                  <h1
                    class="text-[1.48em] font-bold tracking-tight pt-2 pb-1.5 border-b"
                    style="color: var(--pin-text); border-color: var(--pin-border-subtle);"
                  >
                    {@html formatInlineSafe(block.text, '', strings.blockedRemoteImage)}
                  </h1>
                {:else if block.kind === 'h2'}
                  <h2 class="text-[1.22em] font-bold pt-2" style="color: var(--pin-text);">
                    {@html formatInlineSafe(block.text, '', strings.blockedRemoteImage)}
                  </h2>
                {:else if block.kind === 'h3'}
                  <h3 class="text-[1.06em] font-semibold pt-1" style="color: var(--pin-text-muted);">
                    {@html formatInlineSafe(block.text, '', strings.blockedRemoteImage)}
                  </h3>
                {:else if block.kind === 'quote'}
                  <blockquote
                    class="ps-3.5 pe-2 py-1.5 border-s-[3px] rounded-e-lg"
                    style="border-color: var(--pin-accent); background-color: var(--pin-surface); color: var(--pin-text-muted);"
                  >
                    {@html formatInlineSafe(block.text, '', strings.blockedRemoteImage)}
                  </blockquote>
                {:else if block.kind === 'task'}
                  <label class="flex items-start gap-2 ps-1 cursor-pointer select-none">
                    <input
                      type="checkbox"
                      checked={block.checked}
                      onchange={() => handleTogglePreviewTask(block.sourceLine)}
                      class="mt-[0.3em] w-4 h-4 rounded accent-[var(--pin-accent)] cursor-pointer shrink-0"
                    />
                    <span class={block.checked ? 'line-through opacity-75' : ''}>
                      {@html formatInlineSafe(block.text, '', strings.blockedRemoteImage)}
                    </span>
                  </label>
                {:else if block.kind === 'ul'}
                  <p class="ps-5 relative">
                    <span class="absolute start-1.5" style="color: var(--pin-text-subtle);">•</span>
                    {@html formatInlineSafe(block.text, '', strings.blockedRemoteImage)}
                  </p>
                {:else if block.kind === 'ol'}
                  <p class="ps-2">
                    {@html formatInlineSafe(block.text, '', strings.blockedRemoteImage)}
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
                              {@html formatInlineSafe(header, '', strings.blockedRemoteImage)}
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
                                {@html formatInlineSafe(row[ci] ?? '', '', strings.blockedRemoteImage)}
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
                      class="px-3 py-1 border-b text-[11px] mono-data"
                      style="background-color: var(--pin-chrome); border-color: var(--pin-border-subtle); color: var(--pin-text-subtle);"
                    >
                      <span>{block.lang || 'code'}</span>
                    </div>
                    <pre class="p-3 overflow-x-auto text-[0.86em] mono-data"><code>{block.text}</code></pre>
                  </div>
                {:else}
                  <p>{@html formatInlineSafe(block.text, '', strings.blockedRemoteImage)}</p>
                {/if}
              {/each}
            </article>
          </div>
        {/if}
      </div>
    {/if}
  </div>
</div>

<SaveDecisionDialog
  open={saveDecisionOpen}
  fileName={tab.meta.title}
  {isReadOnly}
  busy={saveDecisionBusy}
  exportFormats={exportChoices}
  {strings}
  {isRtl}
  onCancel={() => {
    saveDecisionOpen = false;
    pendingExitAfterSave = false;
  }}
  onReplaceOriginal={async () => {
    await performReplaceOriginal(false);
  }}
  onSaveAsNewFile={async () => {
    await performSaveAsNewFile(true);
  }}
  onExportFormat={async (ext) => {
    await performSaveAsNewFile(false, ext);
  }}
/>
