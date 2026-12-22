<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { open as openFileDialog, save as saveFileDialog } from '@tauri-apps/plugin-dialog';
  import { savePdfEdits, savePdfEditsAs, setEditDirty } from '../../ipc';
  import type { UiStrings } from '../../i18n';
  import {
    renderTextStampPng,
    type PdfPageSlot,
    type PdfPendingTextInput,
    type PdfStudioAnnotation,
    type PdfStudioBridgeState,
    type PdfStudioTool,
  } from '../../pdf/renderTextStamp';
  import {
    isTabActivelyEditing,
    patchTabEdit,
    registerTabEditorController,
    setTabEditFromSession,
    unregisterTabEditorController,
  } from '../../stores/editState.svelte';
  import type {
    DocumentMeta,
    EditSaveMode,
    EditSessionMeta,
    OpenTab,
    PdfAnnotation,
    PdfPageOp,
    PdfPoint,
  } from '../../types';
  import Icon, { type IconName } from '../Icon.svelte';
  import SaveDecisionDialog from './SaveDecisionDialog.svelte';

  interface Props {
    tab: OpenTab;
    currentSlotIndex: number;
    strings: UiStrings;
    isRtl: boolean;
    editSaveMode?: EditSaveMode;
    onStudioStateChange: (state: PdfStudioBridgeState | null) => void;
    onCurrentSlotChange?: (slotIdx: number) => void;
    onTabMetaUpdated?: (meta: DocumentMeta, session?: EditSessionMeta | null) => void;
    onBumpGeneration?: () => void;
    onShowToast?: (message: string, tone?: 'error' | 'info') => void;
    onExitComplete?: () => void;
  }

  let {
    tab,
    currentSlotIndex,
    strings,
    isRtl,
    editSaveMode = 'safeCopyPrompt',
    onStudioStateChange,
    onCurrentSlotChange,
    onTabMetaUpdated,
    onBumpGeneration,
    onShowToast,
    onExitComplete,
  }: Props = $props();

  interface MergedEntry {
    id: string;
    sourcePath: string;
    title: string;
    insertAt: number | null;
  }

  interface StudioSnapshot {
    pageSlots: PdfPageSlot[];
    mergedFiles: MergedEntry[];
    annotations: PdfStudioAnnotation[];
  }

  const COLOR_SWATCHES = ['#f59e0b', '#ef4444', '#10b981', '#3b82f6', '#18181b'];
  const STROKE_SIZES = [2, 3, 5];
  const FONT_SIZES = [13, 16, 22];

  const TOOLS: Array<{ id: PdfStudioTool; icon: IconName }> = [
    { id: 'select', icon: 'hand' },
    { id: 'highlight', icon: 'highlighter' },
    { id: 'freeText', icon: 'typeText' },
    { id: 'note', icon: 'stickyNote' },
    { id: 'rect', icon: 'square' },
    { id: 'ink', icon: 'pen' },
    { id: 'eraser', icon: 'eraser' },
  ];

  function initialSlotsForCount(count: number): PdfPageSlot[] {
    const n = Math.max(1, count);
    return Array.from({ length: n }, (_, i) => ({
      key: `orig-${i}`,
      origPageIndex: i,
      extraRotDeg: 0,
    }));
  }

  let mountedDocId = '';
  let baselinePageCount = $state(1);
  let activeTool = $state<PdfStudioTool>('highlight');
  let activeColor = $state<string>('#f59e0b');
  let strokeWidth = $state<number>(3);
  let fontSize = $state<number>(16);

  let pageSlots = $state<PdfPageSlot[]>([]);
  let mergedFiles = $state<MergedEntry[]>([]);
  let annotations = $state<PdfStudioAnnotation[]>([]);
  let draftAnnotation = $state<PdfStudioAnnotation | null>(null);
  let selectedAnnId = $state<string | null>(null);
  let pendingTextInput = $state<PdfPendingTextInput | null>(null);

  let undoStack = $state<StudioSnapshot[]>([]);
  let redoStack = $state<StudioSnapshot[]>([]);

  let saveDecisionOpen = $state(false);
  let saveDecisionBusy = $state(false);
  let isReadOnly = $state(false);
  let externalConflictOpen = $state(false);
  let pendingExitAfterSave = $state(false);

  let dragOrigin: { origPageIndex: number; x: number; y: number; points: PdfPoint[] } | null = null;
  let lastSentDirty = false;
  let lastSentUndo = false;
  let lastSentRedo = false;
  let nextAnnSeq = 1;

  function toolLabel(id: PdfStudioTool): string {
    switch (id) {
      case 'select':
        return strings.pdfToolSelect;
      case 'highlight':
        return strings.pdfToolHighlight;
      case 'freeText':
        return strings.pdfToolFreeText;
      case 'note':
        return strings.pdfToolNote;
      case 'rect':
        return strings.pdfToolRect;
      case 'ink':
        return strings.pdfToolInk;
      case 'eraser':
        return strings.pdfToolEraser;
    }
  }

  function cloneSnapshot(): StudioSnapshot {
    return {
      pageSlots: pageSlots.map((s) => ({ ...s })),
      mergedFiles: mergedFiles.map((m) => ({ ...m })),
      annotations: annotations.map((a) => ({
        ...a,
        rect: a.rect ? ([...a.rect] as [number, number, number, number]) : null,
        points: a.points ? a.points.map((p) => ({ ...p })) : undefined,
      })),
    };
  }

  function hasPendingChanges(): boolean {
    if (annotations.length > 0 || mergedFiles.length > 0) return true;
    if (pageSlots.length !== baselinePageCount) return true;
    for (let i = 0; i < pageSlots.length; i++) {
      if (pageSlots[i].origPageIndex !== i || pageSlots[i].extraRotDeg % 360 !== 0) {
        return true;
      }
    }
    return false;
  }

  function syncDirtyState() {
    const docId = mountedDocId || tab.meta.id;
    if (!isTabActivelyEditing(docId)) return;
    const dirty = hasPendingChanges();
    const canUndo = undoStack.length > 0;
    const canRedo = redoStack.length > 0;
    patchTabEdit(docId, { isDirty: dirty, canUndo, canRedo, hasEditor: true });
    if (dirty !== lastSentDirty || canUndo !== lastSentUndo || canRedo !== lastSentRedo) {
      lastSentDirty = dirty;
      lastSentUndo = canUndo;
      lastSentRedo = canRedo;
      void setEditDirty(docId, dirty, canUndo, canRedo).catch(() => undefined);
    }
  }

  function pushUndo() {
    undoStack = [...undoStack.slice(-49), cloneSnapshot()];
    redoStack = [];
  }

  function applySnapshot(snap: StudioSnapshot) {
    pageSlots = snap.pageSlots;
    mergedFiles = snap.mergedFiles;
    annotations = snap.annotations;
    selectedAnnId = null;
    pendingTextInput = null;
    draftAnnotation = null;
    syncDirtyState();
  }

  function handleUndo() {
    if (undoStack.length === 0) return;
    const prev = undoStack[undoStack.length - 1];
    redoStack = [...redoStack, cloneSnapshot()];
    undoStack = undoStack.slice(0, -1);
    applySnapshot(prev);
  }

  function handleRedo() {
    if (redoStack.length === 0) return;
    const next = redoStack[redoStack.length - 1];
    undoStack = [...undoStack, cloneSnapshot()];
    redoStack = redoStack.slice(0, -1);
    applySnapshot(next);
  }

  function safeSlotIndex(): number {
    if (pageSlots.length === 0) return 0;
    return Math.max(0, Math.min(pageSlots.length - 1, currentSlotIndex));
  }

  function rotateCurrentPage() {
    const idx = safeSlotIndex();
    if (!pageSlots[idx]) return;
    pushUndo();
    pageSlots = pageSlots.map((slot, i) =>
      i === idx ? { ...slot, extraRotDeg: (slot.extraRotDeg + 90) % 360 } : slot,
    );
    syncDirtyState();
  }

  function moveCurrentPage(delta: -1 | 1) {
    const idx = safeSlotIndex();
    const target = idx + delta;
    if (target < 0 || target >= pageSlots.length) return;
    pushUndo();
    const next = [...pageSlots];
    const [moved] = next.splice(idx, 1);
    next.splice(target, 0, moved);
    pageSlots = next;
    onCurrentSlotChange?.(target);
    syncDirtyState();
  }

  function deleteCurrentPage() {
    if (pageSlots.length <= 1) {
      onShowToast?.(strings.pdfDeleteLastPageGuard, 'error');
      return;
    }
    const idx = safeSlotIndex();
    pushUndo();
    const next = pageSlots.filter((_, i) => i !== idx);
    pageSlots = next;
    onCurrentSlotChange?.(Math.min(idx, next.length - 1));
    syncDirtyState();
  }

  async function handleMergePdf() {
    const picked = await openFileDialog({
      multiple: false,
      filters: [{ name: 'PDF', extensions: ['pdf'] }],
    });
    if (!picked || typeof picked !== 'string') return;
    const docId = mountedDocId || tab.meta.id;
    if (!isTabActivelyEditing(docId)) return;
    const parts = picked.replaceAll('\\', '/').split('/');
    const title = parts[parts.length - 1] || picked;
    pushUndo();
    mergedFiles = [
      ...mergedFiles,
      {
        id: `merge-${Date.now()}-${nextAnnSeq++}`,
        sourcePath: picked,
        title,
        insertAt: null,
      },
    ];
    syncDirtyState();
  }

  function clamp01(v: number): number {
    return Math.max(0, Math.min(1, v));
  }

  function onPagePointerDown(origPageIndex: number, nx: number, ny: number, _e: PointerEvent) {
    const x = clamp01(nx);
    const y = clamp01(ny);

    if (activeTool === 'select' || activeTool === 'eraser') {
      selectedAnnId = null;
      return;
    }

    if (activeTool === 'freeText' || activeTool === 'note') {
      pendingTextInput = {
        origPageIndex,
        kind: activeTool,
        x,
        y,
        text: '',
      };
      return;
    }

    dragOrigin = { origPageIndex, x, y, points: [{ x, y }] };
    const id = `ann-${Date.now()}-${nextAnnSeq++}`;
    if (activeTool === 'ink') {
      draftAnnotation = {
        id,
        pageIndex: origPageIndex,
        origPageIndex,
        kind: 'ink',
        color: activeColor,
        opacity: 1,
        strokeWidth,
        rect: null,
        points: [{ x, y }],
      };
    } else {
      draftAnnotation = {
        id,
        pageIndex: origPageIndex,
        origPageIndex,
        kind: activeTool === 'highlight' ? 'highlight' : 'rect',
        color: activeColor,
        opacity: activeTool === 'highlight' ? 0.35 : 1,
        strokeWidth,
        rect: [x, y, 0.001, 0.001],
      };
    }
  }

  function onPagePointerMove(origPageIndex: number, nx: number, ny: number, _e: PointerEvent) {
    if (!dragOrigin || !draftAnnotation || dragOrigin.origPageIndex !== origPageIndex) return;
    const x = clamp01(nx);
    const y = clamp01(ny);

    if (draftAnnotation.kind === 'ink') {
      const pts = dragOrigin.points;
      const prev = pts[pts.length - 1];
      if (!prev || Math.hypot(x - prev.x, y - prev.y) >= 0.004) {
        dragOrigin.points = [...pts, { x, y }];
        draftAnnotation = { ...draftAnnotation, points: dragOrigin.points };
      }
    } else {
      const rx = Math.min(dragOrigin.x, x);
      const ry = Math.min(dragOrigin.y, y);
      const rw = Math.abs(x - dragOrigin.x);
      const rh = Math.abs(y - dragOrigin.y);
      draftAnnotation = { ...draftAnnotation, rect: [rx, ry, rw, rh] };
    }
  }

  function onPagePointerUp(origPageIndex: number, _nx: number, _ny: number, _e: PointerEvent) {
    if (!dragOrigin || !draftAnnotation || dragOrigin.origPageIndex !== origPageIndex) {
      dragOrigin = null;
      draftAnnotation = null;
      return;
    }
    const finalAnn = draftAnnotation;
    dragOrigin = null;
    draftAnnotation = null;

    if (finalAnn.kind === 'ink') {
      if (!finalAnn.points || finalAnn.points.length < 2) return;
    } else if (finalAnn.rect) {
      const [, , w, h] = finalAnn.rect;
      if (w < 0.008 && h < 0.008) return;
    }

    pushUndo();
    annotations = [...annotations, finalAnn];
    selectedAnnId = finalAnn.id;
    syncDirtyState();
  }

  function onSelectAnnotation(annId: string | null) {
    if (activeTool === 'eraser' && annId) {
      onDeleteAnnotation(annId);
      return;
    }
    selectedAnnId = annId;
  }

  function onDeleteAnnotation(annId: string) {
    if (!annotations.some((a) => a.id === annId)) return;
    pushUndo();
    annotations = annotations.filter((a) => a.id !== annId);
    if (selectedAnnId === annId) selectedAnnId = null;
    syncDirtyState();
  }

  function onUpdatePendingText(text: string) {
    if (!pendingTextInput) return;
    pendingTextInput = { ...pendingTextInput, text };
  }

  function onCommitPendingText() {
    const pending = pendingTextInput;
    pendingTextInput = null;
    if (!pending || !pending.text.trim()) return;
    const text = pending.text.trim();
    const id = `ann-${Date.now()}-${nextAnnSeq++}`;

    pushUndo();
    if (pending.kind === 'freeText') {
      const stamp = renderTextStampPng(text, activeColor, fontSize);
      const boxW = stamp ? Math.min(0.65, Math.max(0.12, stamp.widthPx / 620)) : 0.28;
      const boxH = stamp ? Math.min(0.35, Math.max(0.04, stamp.heightPx / 840)) : 0.06;
      const clampedX = Math.min(pending.x, Math.max(0, 1 - boxW));
      const clampedY = Math.min(pending.y, Math.max(0, 1 - boxH));
      annotations = [
        ...annotations,
        {
          id,
          pageIndex: pending.origPageIndex,
          origPageIndex: pending.origPageIndex,
          kind: 'freeText',
          color: activeColor,
          opacity: 1,
          strokeWidth: 1,
          rect: [clampedX, clampedY, boxW, boxH],
          text,
          fontSize,
          stampPngBase64: stamp?.base64 ?? null,
        },
      ];
    } else {
      annotations = [
        ...annotations,
        {
          id,
          pageIndex: pending.origPageIndex,
          origPageIndex: pending.origPageIndex,
          kind: 'note',
          color: activeColor,
          opacity: 1,
          strokeWidth: 1,
          rect: [Math.min(pending.x, 0.94), Math.min(pending.y, 0.94), 0.04, 0.04],
          text,
          fontSize: 12,
        },
      ];
    }
    selectedAnnId = id;
    syncDirtyState();
  }

  function onCancelPendingText() {
    pendingTextInput = null;
  }

  function compileEditPlan(): { pageOps: PdfPageOp[]; compiledAnnotations: PdfAnnotation[] } {
    const pageOps: PdfPageOp[] = [];
    const keptSet = new Set(pageSlots.map((s) => s.origPageIndex));

    // 1. Delete removed pages in descending order so indices remain valid
    for (let orig = baselinePageCount - 1; orig >= 0; orig--) {
      if (!keptSet.has(orig)) {
        pageOps.push({ op: 'delete', pageIndex: orig });
      }
    }

    // 2. Reorder remaining pages if sequence changed
    const remainingOrig = Array.from({ length: baselinePageCount }, (_, i) => i).filter((i) =>
      keptSet.has(i),
    );
    const desiredOrder = pageSlots.map((s) => remainingOrig.indexOf(s.origPageIndex));
    const isIdentity = desiredOrder.every((val, idx) => val === idx);
    if (!isIdentity && desiredOrder.length > 0) {
      pageOps.push({ op: 'reorder', order: desiredOrder });
    }

    // 3. Apply per-page rotations in post-reorder index space
    for (let finalIdx = 0; finalIdx < pageSlots.length; finalIdx++) {
      const deg = ((pageSlots[finalIdx].extraRotDeg % 360) + 360) % 360;
      if (deg !== 0) {
        pageOps.push({ op: 'rotate', pageIndex: finalIdx, deltaDeg: deg });
      }
    }

    // 4. Append merged PDF files
    for (const m of mergedFiles) {
      pageOps.push({ op: 'mergeFile', sourcePath: m.sourcePath, insertAt: m.insertAt });
    }

    // 5. Map annotations into final post-pageOps page indices
    const compiledAnnotations: PdfAnnotation[] = [];
    for (const ann of annotations) {
      const finalIdx = pageSlots.findIndex((s) => s.origPageIndex === ann.origPageIndex);
      if (finalIdx < 0) continue;
      let stamp = ann.stampPngBase64 ?? null;
      if (ann.kind === 'freeText' && ann.text && !stamp) {
        stamp = renderTextStampPng(ann.text, ann.color, ann.fontSize ?? fontSize)?.base64 ?? null;
      }
      compiledAnnotations.push({
        id: ann.id,
        pageIndex: finalIdx,
        kind: ann.kind,
        color: ann.color,
        opacity: ann.opacity,
        strokeWidth: ann.strokeWidth,
        rect: ann.rect ?? null,
        points: ann.points,
        text: ann.text ?? null,
        fontSize: ann.fontSize ?? null,
        stampPngBase64: stamp,
      });
    }

    return { pageOps, compiledAnnotations };
  }

  function resetAfterSave(nextPageCount: number) {
    baselinePageCount = Math.max(1, nextPageCount);
    pageSlots = initialSlotsForCount(baselinePageCount);
    mergedFiles = [];
    annotations = [];
    undoStack = [];
    redoStack = [];
    selectedAnnId = null;
    pendingTextInput = null;
    draftAnnotation = null;
    externalConflictOpen = false;
    syncDirtyState();
  }

  function suggestSaveAsPath(): string {
    const cur = tab.meta.path || tab.meta.title || 'document.pdf';
    const dot = cur.lastIndexOf('.');
    if (dot > 0) {
      return `${cur.slice(0, dot)}-edited.pdf`;
    }
    return `${cur}-edited.pdf`;
  }

  async function performReplaceOriginal(forceOverwrite = false): Promise<boolean> {
    const docId = mountedDocId || tab.meta.id;
    const { pageOps, compiledAnnotations } = compileEditPlan();
    saveDecisionBusy = true;
    patchTabEdit(docId, { saving: true });
    try {
      const res = await savePdfEdits(docId, pageOps, compiledAnnotations, forceOverwrite);
      if (!isTabActivelyEditing(docId)) return false;

      if (res.status === 'saved') {
        const nextCount = res.pageCount ?? res.meta?.pageCount ?? pageSlots.length;
        resetAfterSave(nextCount);
        if (res.meta) {
          onTabMetaUpdated?.(res.meta, res.session ?? null);
        }
        if (res.session) {
          setTabEditFromSession(res.session);
        }
        onBumpGeneration?.();
        onShowToast?.(strings.pdfSavedToast, 'info');
        saveDecisionOpen = false;
        if (pendingExitAfterSave) {
          pendingExitAfterSave = false;
          onExitComplete?.();
        }
        return true;
      }
      if (res.status === 'externalConflict') {
        externalConflictOpen = true;
        saveDecisionOpen = false;
        onShowToast?.(strings.externalConflictNotice, 'error');
        return false;
      }
      if (res.status === 'readOnly') {
        isReadOnly = true;
        saveDecisionOpen = true;
        return false;
      }
      saveDecisionOpen = false;
      pendingExitAfterSave = false;
      onShowToast?.(strings.pdfSaveErrorToast(res.detail || 'unknown error'), 'error');
      return false;
    } catch (err) {
      saveDecisionOpen = false;
      pendingExitAfterSave = false;
      onShowToast?.(strings.pdfSaveErrorToast(String(err)), 'error');
      return false;
    } finally {
      saveDecisionBusy = false;
      patchTabEdit(docId, { saving: false });
    }
  }

  async function performSaveAsNewFile(rebindTab = true): Promise<boolean> {
    const docId = mountedDocId || tab.meta.id;
    const chosen = await saveFileDialog({
      defaultPath: suggestSaveAsPath(),
      filters: [{ name: 'PDF', extensions: ['pdf'] }],
    });
    if (!chosen || typeof chosen !== 'string') return false;
    if (!isTabActivelyEditing(docId)) return false;

    const { pageOps, compiledAnnotations } = compileEditPlan();
    saveDecisionBusy = true;
    patchTabEdit(docId, { saving: true });
    try {
      const res = await savePdfEditsAs(docId, chosen, pageOps, compiledAnnotations, rebindTab);
      if (!isTabActivelyEditing(docId)) return false;

      if (res.rebound) {
        resetAfterSave(res.pageCount);
        if (res.meta) {
          onTabMetaUpdated?.(res.meta, res.session ?? null);
        }
        if (res.session) {
          setTabEditFromSession(res.session);
        }
        onBumpGeneration?.();
      }
      onShowToast?.(strings.pdfSavedToast, 'info');
      saveDecisionOpen = false;
      if (rebindTab && pendingExitAfterSave) {
        pendingExitAfterSave = false;
        onExitComplete?.();
      }
      return true;
    } catch (err) {
      saveDecisionOpen = false;
      pendingExitAfterSave = false;
      onShowToast?.(strings.pdfSaveErrorToast(String(err)), 'error');
      return false;
    } finally {
      saveDecisionBusy = false;
      patchTabEdit(docId, { saving: false });
    }
  }

  async function handleControllerSave(options?: {
    exitAfter?: boolean;
    forcePrompt?: boolean;
    directReplace?: boolean;
  }): Promise<boolean> {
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

  const editorController = {
    undo: handleUndo,
    redo: handleRedo,
    save: (opts?: { exitAfter?: boolean; forcePrompt?: boolean; directReplace?: boolean }) =>
      handleControllerSave(opts),
    saveAs: () => performSaveAsNewFile(true),
  };

  $effect(() => {
    onStudioStateChange({
      activeTool,
      pageSlots,
      annotations,
      draftAnnotation,
      selectedAnnId,
      pendingTextInput,
      onPagePointerDown,
      onPagePointerMove,
      onPagePointerUp,
      onSelectAnnotation,
      onDeleteAnnotation,
      onUpdatePendingText,
      onCommitPendingText,
      onCancelPendingText,
    });
  });

  onMount(() => {
    mountedDocId = tab.meta.id;
    baselinePageCount = Math.max(1, tab.meta.pageCount || tab.meta.pageDimensions?.length || 1);
    pageSlots = initialSlotsForCount(baselinePageCount);
    registerTabEditorController(mountedDocId, editorController);
    syncDirtyState();
  });

  onDestroy(() => {
    const docId = mountedDocId || tab.meta.id;
    onStudioStateChange(null);
    unregisterTabEditorController(docId, editorController);
  });
</script>

<!-- Compact 34px PDF Studio Toolbar -->
<div
  dir={isRtl ? 'rtl' : 'ltr'}
  role="toolbar"
  aria-label="PDF Studio tools"
  class="min-h-[34px] shrink-0 px-2.5 py-1 border-b flex items-center justify-between gap-2 text-[11px] select-none overflow-x-auto no-scrollbar"
  style="background-color: var(--pin-chrome); border-color: var(--pin-border-subtle); color: var(--pin-text);"
>
  <!-- Drawing & Annotation Tools -->
  <div class="flex items-center gap-1 shrink-0">
    <div class="pin-segmented h-[26px]" role="group" aria-label="Annotation tools">
      {#each TOOLS as tool}
        <button
          type="button"
          aria-pressed={activeTool === tool.id}
          aria-label={toolLabel(tool.id)}
          title={toolLabel(tool.id)}
          onclick={() => {
            activeTool = tool.id;
            pendingTextInput = null;
          }}
          class="pin-segmented-item h-[20px] px-1.5 text-[11px]"
        >
          <Icon name={tool.icon} size={12} />
          <span class="hidden lg:inline">{toolLabel(tool.id)}</span>
        </button>
      {/each}
    </div>

    <span class="w-px h-4 mx-0.5 shrink-0" style="background-color: var(--pin-border);" aria-hidden="true"></span>

    <!-- 5 Color Chips -->
    <div class="flex items-center gap-1" role="group" aria-label="Color palette">
      {#each COLOR_SWATCHES as swatch}
        <button
          type="button"
          aria-label={swatch}
          aria-pressed={activeColor === swatch}
          onclick={() => (activeColor = swatch)}
          class="w-4 h-4 rounded-full cursor-pointer transition-transform hover:scale-110"
          style={`background-color: ${swatch}; ${
            activeColor === swatch
              ? 'outline: 2px solid var(--pin-accent); outline-offset: 1.5px;'
              : 'border: 1px solid var(--pin-border-strong);'
          }`}
        ></button>
      {/each}
    </div>

    <span class="w-px h-4 mx-0.5 shrink-0" style="background-color: var(--pin-border);" aria-hidden="true"></span>

    <!-- Stroke / Font Size Picker -->
    {#if activeTool === 'freeText'}
      <div class="pin-segmented h-[24px] mono-data" role="group" aria-label={strings.pdfFontSizeLabel}>
        {#each FONT_SIZES as fs}
          <button
            type="button"
            aria-pressed={fontSize === fs}
            onclick={() => (fontSize = fs)}
            class="pin-segmented-item h-[18px] px-1.5 text-[10px]"
          >
            {fs}
          </button>
        {/each}
      </div>
    {:else}
      <div class="pin-segmented h-[24px] mono-data" role="group" aria-label={strings.pdfStrokeWidthLabel}>
        {#each STROKE_SIZES as sw}
          <button
            type="button"
            aria-pressed={strokeWidth === sw}
            onclick={() => (strokeWidth = sw)}
            class="pin-segmented-item h-[18px] px-1.5 text-[10px]"
          >
            {sw}px
          </button>
        {/each}
      </div>
    {/if}
  </div>

  <!-- Page Operations & Merge PDF -->
  <div class="flex items-center gap-1 shrink-0">
    <button
      type="button"
      onclick={rotateCurrentPage}
      title={strings.pdfRotatePageBtn}
      aria-label={strings.pdfRotatePageBtn}
      class="h-[26px] px-1.5 gap-1 text-[11px] pin-btn-ghost"
    >
      <Icon name="rotate" size={12} />
      <span class="hidden xl:inline">{strings.pdfRotatePageBtn}</span>
    </button>

    <button
      type="button"
      disabled={safeSlotIndex() <= 0}
      onclick={() => moveCurrentPage(-1)}
      title={strings.pdfMovePageUpBtn}
      aria-label={strings.pdfMovePageUpBtn}
      class="w-[26px] h-[26px] pin-btn-ghost disabled:opacity-40"
    >
      <Icon name="arrowUp" size={12} />
    </button>

    <button
      type="button"
      disabled={safeSlotIndex() >= pageSlots.length - 1}
      onclick={() => moveCurrentPage(1)}
      title={strings.pdfMovePageDownBtn}
      aria-label={strings.pdfMovePageDownBtn}
      class="w-[26px] h-[26px] pin-btn-ghost disabled:opacity-40"
    >
      <Icon name="arrowDown" size={12} />
    </button>

    <button
      type="button"
      disabled={pageSlots.length <= 1}
      onclick={deleteCurrentPage}
      title={strings.pdfDeletePageBtn}
      aria-label={strings.pdfDeletePageBtn}
      class="w-[26px] h-[26px] pin-btn-ghost disabled:opacity-40"
      style="color: var(--pin-danger);"
    >
      <Icon name="trash" size={12} />
    </button>

    <span class="w-px h-4 mx-0.5 shrink-0" style="background-color: var(--pin-border);" aria-hidden="true"></span>

    <button
      type="button"
      onclick={() => void handleMergePdf()}
      title={strings.pdfMergeFileBtn}
      class="h-[26px] px-2 gap-1 text-[11px] font-medium pin-btn-surface"
    >
      <Icon name="merge" size={12} />
      <span class="hidden sm:inline">{strings.pdfMergeFileBtn}</span>
    </button>

    {#if mergedFiles.length > 0}
      <span
        class="px-1.5 py-0.5 rounded mono-data text-[10px] font-semibold border"
        style="background-color: var(--pin-accent-soft); border-color: var(--pin-accent-border); color: var(--pin-accent-text);"
        title={mergedFiles.map((m) => m.title).join(', ')}
      >
        {strings.pdfMergedPendingBadge(mergedFiles.length)}
      </span>
    {/if}

    {#if selectedAnnId}
      <button
        type="button"
        onclick={() => selectedAnnId && onDeleteAnnotation(selectedAnnId)}
        title={strings.pdfDeleteAnnBtn}
        class="h-[26px] px-2 gap-1 text-[11px] font-medium rounded-md cursor-pointer"
        style="background-color: var(--pin-danger-soft); color: var(--pin-danger);"
      >
        <Icon name="trash" size={11} />
        <span class="hidden md:inline">{strings.pdfDeleteAnnBtn}</span>
      </button>
    {/if}
  </div>
</div>

{#if externalConflictOpen}
  <div
    dir={isRtl ? 'rtl' : 'ltr'}
    class="shrink-0 px-3 py-1.5 border-b text-[11px] flex flex-wrap items-center justify-between gap-2"
    style="background-color: var(--pin-amber-soft); border-color: var(--pin-amber-border); color: var(--pin-amber);"
  >
    <span class="font-medium">{strings.externalConflictNotice}</span>
    <div class="flex items-center gap-1.5 shrink-0">
      <button
        type="button"
        onclick={() => void performReplaceOriginal(true)}
        class="h-6 px-2.5 rounded-md font-semibold cursor-pointer"
        style="background-color: var(--pin-danger-soft); color: var(--pin-danger);"
      >
        {strings.overwriteDiskBtn}
      </button>
      <button
        type="button"
        onclick={() => void performSaveAsNewFile(true)}
        class="h-6 px-2.5 rounded-md font-semibold cursor-pointer"
        style="background-color: var(--pin-accent); color: var(--pin-accent-contrast);"
      >
        {strings.saveAsCopyBtn}
      </button>
    </div>
  </div>
{/if}

<SaveDecisionDialog
  open={saveDecisionOpen}
  fileName={tab.meta.title}
  {isReadOnly}
  busy={saveDecisionBusy}
  exportFormats={[]}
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
  onExportFormat={async () => {
    await performSaveAsNewFile(false);
  }}
/>
