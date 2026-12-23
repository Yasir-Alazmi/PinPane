<script lang="ts">
  export type IconName =
    | 'pinpane'
    | 'plus'
    | 'minus'
    | 'close'
    | 'minimize'
    | 'maximize'
    | 'restore'
    | 'fullscreen'
    | 'exitFullscreen'
    | 'pin'
    | 'pinFilled'
    | 'ghost'
    | 'focusLock'
    | 'opacity'
    | 'language'
    | 'palette'
    | 'search'
    | 'settings'
    | 'windowLayout'
    | 'chevronDown'
    | 'chevronUp'
    | 'chevronLeft'
    | 'chevronRight'
    | 'more'
    | 'sidebar'
    | 'continuous'
    | 'singlePage'
    | 'grid'
    | 'fitWidth'
    | 'fitPage'
    | 'zoomIn'
    | 'zoomOut'
    | 'rotate'
    | 'hand'
    | 'eyeCare'
    | 'flipH'
    | 'flipV'
    | 'checkerboard'
    | 'freeze'
    | 'readingWidth'
    | 'code'
    | 'fontDecrease'
    | 'fontIncrease'
    | 'copy'
    | 'check'
    | 'upload'
    | 'download'
    | 'sun'
    | 'moon'
    | 'monitor'
    | 'trash'
    | 'keyboard'
    | 'refresh'
    | 'table'
    | 'file'
    | 'image'
    | 'markdown'
    | 'rtl'
    | 'info'
    | 'history'
    | 'lock'
    | 'edit'
    | 'save'
    | 'undo'
    | 'redo'
    | 'wrap'
    | 'split'
    | 'alert'
    | 'export'
    | 'braces'
    | 'wand'
    | 'bold'
    | 'italic'
    | 'strikethrough'
    | 'heading'
    | 'list'
    | 'listOrdered'
    | 'checkSquare'
    | 'quote'
    | 'link'
    | 'eye'
    | 'packs'
    | 'splitPane'
    | 'swap'
    | 'highlighter'
    | 'typeText'
    | 'stickyNote'
    | 'square'
    | 'pen'
    | 'eraser'
    | 'merge'
    | 'arrowUp'
    | 'arrowDown'
    | 'underline'
    | 'alignLeft'
    | 'alignCenter'
    | 'alignRight'
    | 'circle'
    | 'line'
    | 'arrowUpRight'
    | 'signature'
    | 'scanText'
    | 'redact'
    | 'duplicate'
    | 'reset'
    | 'textCursor'
    | 'stamp'
    | 'droplet'
    | 'hash'
    | 'filePlus'
    | 'scissors'
    | 'shield'
    | 'unlock'
    | 'diff'
    | 'imageDown'
    | 'compress';

  interface Props {
    name: IconName;
    size?: number;
    strokeWidth?: number;
    class?: string;
  }

  let { name, size = 16, strokeWidth = 1.75, class: className = '' }: Props = $props();
</script>

<svg
  aria-hidden="true"
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width={strokeWidth}
  stroke-linecap="round"
  stroke-linejoin="round"
  class={`shrink-0 ${className}`}
>
  {#if name === 'pinpane'}
    <rect x="4" y="5" width="12" height="14" rx="2.5" />
    <path d="M10 3h7a2 2 0 0 1 2 2v12" />
    <circle cx="10" cy="12" r="2" fill="currentColor" stroke="none" />
  {:else if name === 'plus'}
    <path d="M12 5v14M5 12h14" />
  {:else if name === 'minus'}
    <path d="M5 12h14" />
  {:else if name === 'close'}
    <path d="M6 6l12 12M18 6L6 18" />
  {:else if name === 'minimize'}
    <path d="M5 12h14" />
  {:else if name === 'maximize'}
    <rect x="5" y="5" width="14" height="14" rx="1.5" />
  {:else if name === 'restore'}
    <rect x="4.5" y="7.5" width="11" height="11" rx="1.2" />
    <path d="M8.5 7.5V5.5a1 1 0 0 1 1-1h9a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1h-2" />
  {:else if name === 'fullscreen'}
    <path d="M4 9V5h4M15 5h5v4M20 15v4h-5M9 19H4v-4" />
  {:else if name === 'exitFullscreen'}
    <path d="M9 4v5H4M15 4v5h5M4 15h5v5M20 15h-5v5" />
  {:else if name === 'pin'}
    <path d="M15 4.5l4.5 4.5-3.5 3.5.5 4-4-4-4.5 4.5-1-1 4.5-4.5-4-4 4 .5z" />
    <path d="M8 16l-4 4" />
  {:else if name === 'pinFilled'}
    <path
      d="M15 4.5l4.5 4.5-3.5 3.5.5 4-4-4-4.5 4.5-1-1 4.5-4.5-4-4 4 .5z"
      fill="currentColor"
    />
    <path d="M8 16l-4 4" />
  {:else if name === 'ghost'}
    <path d="M12 3a7 7 0 0 0-7 7v9l2.5-2 2.5 2 2-2 2 2 2.5-2 2.5 2v-9a7 7 0 0 0-7-7z" />
    <circle cx="9.5" cy="10" r="1" fill="currentColor" stroke="none" />
    <circle cx="14.5" cy="10" r="1" fill="currentColor" stroke="none" />
  {:else if name === 'focusLock'}
    <rect x="4" y="4" width="16" height="16" rx="3" stroke-dasharray="3 2.5" />
    <circle cx="12" cy="12" r="2.5" />
  {:else if name === 'opacity'}
    <circle cx="12" cy="12" r="8" />
    <path d="M12 4a8 8 0 0 0 0 16Z" fill="currentColor" stroke="none" />
  {:else if name === 'language'}
    <circle cx="12" cy="12" r="9" />
    <path d="M3 12h18M12 3a13.5 13.5 0 0 1 0 18M12 3a13.5 13.5 0 0 0 0 18" />
  {:else if name === 'palette'}
    <path d="M12 3a9 9 0 1 0 0 18c1.1 0 2-.9 2-2 0-.5-.2-1-.5-1.4-.3-.4-.5-.8-.5-1.3 0-1.1.9-2 2-2h2.3A3.7 3.7 0 0 0 21 10.6C21 6.4 17 3 12 3Z" />
    <circle cx="8" cy="10.5" r="1" fill="currentColor" stroke="none" />
    <circle cx="11.5" cy="7.5" r="1" fill="currentColor" stroke="none" />
    <circle cx="15.5" cy="9.5" r="1" fill="currentColor" stroke="none" />
  {:else if name === 'search'}
    <circle cx="11" cy="11" r="6.5" />
    <path d="M16 16l4.5 4.5" />
  {:else if name === 'settings'}
    <circle cx="12" cy="12" r="3" />
    <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" />
  {:else if name === 'windowLayout'}
    <rect x="3" y="4" width="18" height="16" rx="2" />
    <path d="M3 9h18M12 9v11" />
  {:else if name === 'chevronDown'}
    <path d="M6 9l6 6 6-6" />
  {:else if name === 'chevronUp'}
    <path d="M6 15l6-6 6 6" />
  {:else if name === 'chevronLeft'}
    <path d="M15 6l-6 6 6 6" />
  {:else if name === 'chevronRight'}
    <path d="M9 6l6 6-6 6" />
  {:else if name === 'more'}
    <circle cx="6" cy="12" r="1.4" fill="currentColor" stroke="none" />
    <circle cx="12" cy="12" r="1.4" fill="currentColor" stroke="none" />
    <circle cx="18" cy="12" r="1.4" fill="currentColor" stroke="none" />
  {:else if name === 'sidebar'}
    <rect x="3" y="4" width="18" height="16" rx="2" />
    <path d="M9 4v16" />
  {:else if name === 'continuous'}
    <rect x="5" y="3" width="14" height="8" rx="1.5" />
    <rect x="5" y="13" width="14" height="8" rx="1.5" />
  {:else if name === 'singlePage'}
    <rect x="5" y="3" width="14" height="18" rx="2" />
    <path d="M9 8h6M9 12h6M9 16h4" />
  {:else if name === 'grid'}
    <rect x="4" y="4" width="6.5" height="6.5" rx="1.2" />
    <rect x="13.5" y="4" width="6.5" height="6.5" rx="1.2" />
    <rect x="4" y="13.5" width="6.5" height="6.5" rx="1.2" />
    <rect x="13.5" y="13.5" width="6.5" height="6.5" rx="1.2" />
  {:else if name === 'fitWidth'}
    <path d="M4 6v12M20 6v12M7 12h10M9.5 9.5L7 12l2.5 2.5M14.5 9.5L17 12l-2.5 2.5" />
  {:else if name === 'fitPage'}
    <rect x="5" y="4" width="14" height="16" rx="1.5" />
    <path d="M12 7v10M9.5 9.5L12 7l2.5 2.5M9.5 14.5L12 17l2.5-2.5" />
  {:else if name === 'zoomIn'}
    <circle cx="10.5" cy="10.5" r="6" />
    <path d="M15 15l5 5M10.5 8v5M8 10.5h5" />
  {:else if name === 'zoomOut'}
    <circle cx="10.5" cy="10.5" r="6" />
    <path d="M15 15l5 5M8 10.5h5" />
  {:else if name === 'rotate'}
    <path d="M21 12a9 9 0 1 1-2.64-6.36" />
    <path d="M21 3v6h-6" />
  {:else if name === 'hand'}
    <path d="M18 11V6a2 2 0 0 0-4 0v5M14 10V4a2 2 0 0 0-4 0v6M10 10V6a2 2 0 0 0-4 0v8l-1.5-1.5a1.8 1.8 0 0 0-2.5 2.5l4.3 4.3A4.5 4.5 0 0 0 9.5 21H14a6 6 0 0 0 6-6v-4a2 2 0 0 0-2-2Z" />
  {:else if name === 'eyeCare'}
    <circle cx="12" cy="12" r="8" />
    <path d="M12 4v16M12 8l6 6M12 12l5 5" />
  {:else if name === 'flipH'}
    <path d="M12 4v16" stroke-dasharray="2 2.5" />
    <path d="M9 7L4 12l5 5V7zM15 7l5 5-5 5V7z" />
  {:else if name === 'flipV'}
    <path d="M4 12h16" stroke-dasharray="2 2.5" />
    <path d="M7 9l5-5 5 5H7zM7 15l5 5 5-5H7z" />
  {:else if name === 'checkerboard'}
    <rect x="4" y="4" width="16" height="16" rx="2" />
    <rect x="6" y="6" width="6" height="6" fill="currentColor" stroke="none" />
    <rect x="12" y="12" width="6" height="6" fill="currentColor" stroke="none" />
  {:else if name === 'freeze'}
    <rect x="3" y="4" width="18" height="16" rx="2" />
    <path d="M3 10h18" />
    <path d="M4 4h16v6H4z" fill="currentColor" opacity="0.22" stroke="none" />
  {:else if name === 'readingWidth'}
    <path d="M4 5v14M20 5v14M7 9h10M7 12h10M7 15h6" />
  {:else if name === 'code'}
    <path d="M9 7l-5 5 5 5M15 7l5 5-5 5" />
  {:else if name === 'fontDecrease'}
    <path d="M4 17l4.5-10L13 17M5.5 14h6M16 12h5" />
  {:else if name === 'fontIncrease'}
    <path d="M4 17l4.5-10L13 17M5.5 14h6M16 12h5M18.5 9.5v5" />
  {:else if name === 'copy'}
    <rect x="9" y="9" width="11" height="11" rx="2" />
    <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" />
  {:else if name === 'check'}
    <path d="M5 12.5l4.5 4.5L19 7" />
  {:else if name === 'upload'}
    <path d="M12 15V4M8 8l4-4 4 4" />
    <path d="M4 16v3a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-3" />
  {:else if name === 'download'}
    <path d="M12 4v11M8 11l4 4 4-4" />
    <path d="M4 16v3a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-3" />
  {:else if name === 'sun'}
    <circle cx="12" cy="12" r="4" />
    <path d="M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M4.93 19.07l1.41-1.41M17.66 6.34l1.41-1.41" />
  {:else if name === 'moon'}
    <path d="M20 14.5A8.5 8.5 0 0 1 9.5 4a8.5 8.5 0 1 0 10.5 10.5z" />
  {:else if name === 'monitor'}
    <rect x="3" y="4" width="18" height="12" rx="2" />
    <path d="M8 20h8M12 16v4" />
  {:else if name === 'trash'}
    <path d="M4 7h16M10 11v6M14 11v6M5 7l1 12a2 2 0 0 0 2 2h8a2 2 0 0 0 2-2l1-12M9 7V4h6v3" />
  {:else if name === 'keyboard'}
    <rect x="2" y="6" width="20" height="12" rx="2" />
    <path d="M6 10h.01M10 10h.01M14 10h.01M18 10h.01M6 14h12" />
  {:else if name === 'refresh'}
    <path d="M3 12a9 9 0 0 1 15.36-6.36L21 8" />
    <path d="M21 3v5h-5" />
    <path d="M21 12a9 9 0 0 1-15.36 6.36L3 16" />
    <path d="M3 21v-5h5" />
  {:else if name === 'table'}
    <rect x="3" y="4" width="18" height="16" rx="2" />
    <path d="M3 10h18M9 4v16" />
  {:else if name === 'file'}
    <path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z" />
    <path d="M14 3v5h5" />
  {:else if name === 'image'}
    <rect x="3" y="4" width="18" height="16" rx="2" />
    <circle cx="8.5" cy="9" r="1.5" />
    <path d="M21 16l-5-5-5 5-3-3-5 5" />
  {:else if name === 'markdown'}
    <rect x="3" y="5" width="18" height="14" rx="2" />
    <path d="M7 15V9l2.5 3L12 9v6M16 15V9M14.5 13l1.5 2 1.5-2" />
  {:else if name === 'rtl'}
    <path d="M4 7h11M4 12h8M4 17h11" />
    <path d="M19 6v12M16.5 9.5L19 7l2.5 2.5" />
  {:else if name === 'info'}
    <circle cx="12" cy="12" r="9" />
    <path d="M12 16v-4M12 8h.01" />
  {:else if name === 'history'}
    <path d="M3 12a9 9 0 1 0 3-6.7L3 8" />
    <path d="M3 3v5h5M12 7v5l3.5 2" />
  {:else if name === 'lock'}
    <rect x="5" y="11" width="14" height="10" rx="2" />
    <path d="M8 11V7a4 4 0 0 1 8 0v4" />
  {:else if name === 'edit'}
    <path d="M12 20h9" />
    <path d="M16.5 3.5a2.12 2.12 0 1 1 3 3L7 19l-4 1 1-4Z" />
  {:else if name === 'save'}
    <path d="M19 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11l5 5v11a2 2 0 0 1-2 2z" />
    <polyline points="17 21 17 13 7 13 7 21" />
    <polyline points="7 3 7 8 15 8" />
  {:else if name === 'undo'}
    <path d="M9 14L4 9l5-5" />
    <path d="M4 9h10.5a5.5 5.5 0 0 1 0 11H11" />
  {:else if name === 'redo'}
    <path d="M15 14l5-5-5-5" />
    <path d="M20 9H9.5a5.5 5.5 0 0 0 0 11H13" />
  {:else if name === 'wrap'}
    <path d="M3 6h18" />
    <path d="M3 12h15a3 3 0 1 1 0 6h-4" />
    <polyline points="16 16 14 18 16 20" />
    <path d="M3 18h7" />
  {:else if name === 'split'}
    <rect x="3" y="4" width="18" height="16" rx="2" />
    <path d="M12 4v16" />
  {:else if name === 'alert'}
    <path d="M10.29 3.86L1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0z" />
    <line x1="12" y1="9" x2="12" y2="13" />
    <line x1="12" y1="17" x2="12.01" y2="17" />
  {:else if name === 'export'}
    <path d="M14 3h7v7" />
    <path d="M10 14L21 3" />
    <path d="M21 14v5a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5" />
  {:else if name === 'braces'}
    <path d="M8 3H7a2 2 0 0 0-2 2v5a2 2 0 0 1-2 2 2 2 0 0 1 2 2v5c0 1.1.9 2 2 2h1" />
    <path d="M16 21h1a2 2 0 0 0 2-2v-5c0-1.1.9-2 2-2a2 2 0 0 1-2-2V5a2 2 0 0 0-2-2h-1" />
  {:else if name === 'wand'}
    <path d="M15 4V2M15 16v-2M8 9h2M20 9h2M17.8 11.8L19 13M17.8 6.2L19 5M3 21l9-9M12.2 6.2L11 5" />
  {:else if name === 'bold'}
    <path d="M6 4h8a4 4 0 0 1 4 4 4 4 0 0 1-4 4H6z" />
    <path d="M6 12h9a4 4 0 0 1 4 4 4 4 0 0 1-4 4H6z" />
  {:else if name === 'italic'}
    <line x1="19" y1="4" x2="10" y2="4" />
    <line x1="14" y1="20" x2="5" y2="20" />
    <line x1="15" y1="4" x2="9" y2="20" />
  {:else if name === 'strikethrough'}
    <path d="M16 4H9a3 3 0 0 0-2.83 4" />
    <path d="M14 12a4 4 0 0 1 0 8H6" />
    <line x1="4" y1="12" x2="20" y2="12" />
  {:else if name === 'heading'}
    <path d="M6 12h12" />
    <path d="M6 4v16" />
    <path d="M18 4v16" />
  {:else if name === 'list'}
    <line x1="8" y1="6" x2="21" y2="6" />
    <line x1="8" y1="12" x2="21" y2="12" />
    <line x1="8" y1="18" x2="21" y2="18" />
    <line x1="3" y1="6" x2="3.01" y2="6" />
    <line x1="3" y1="12" x2="3.01" y2="12" />
    <line x1="3" y1="18" x2="3.01" y2="18" />
  {:else if name === 'listOrdered'}
    <line x1="10" y1="6" x2="21" y2="6" />
    <line x1="10" y1="12" x2="21" y2="12" />
    <line x1="10" y1="18" x2="21" y2="18" />
    <path d="M4 6h1v4M4 10h2M6 18H4c0-1 2-2 2-3s-1-1.5-2-1" />
  {:else if name === 'checkSquare'}
    <polyline points="9 11 12 14 22 4" />
    <path d="M21 12v7a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11" />
  {:else if name === 'quote'}
    <path d="M3 21c3 0 7-1 7-8V5c0-1.25-.756-2.017-2-2H4c-1.25 0-2 .75-2 1.972V11c0 1.25.75 2 2 2 1 0 1 0 1 1v1c0 1-1 2-2 2s-1 .008-1 1.031V20c0 1 0 1 1 1z" />
    <path d="M15 21c3 0 7-1 7-8V5c0-1.25-.757-2.017-2-2h-4c-1.25 0-2 .75-2 1.972V11c0 1.25.75 2 2 2h.75c0 2.25.25 4-2.75 4v3c0 1 0 1 1 1z" />
  {:else if name === 'link'}
    <path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71" />
    <path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71" />
  {:else if name === 'eye'}
    <path d="M1 12s4-8 11-8 11 8 11 8-4 8-11 8-11-8-11-8z" />
    <circle cx="12" cy="12" r="3" />
  {:else if name === 'packs'}
    <path d="M21 8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16Z" />
    <path d="m3.3 7 8.7 5 8.7-5" />
    <path d="M12 22V12" />
  {:else if name === 'splitPane'}
    <rect x="3" y="4" width="18" height="16" rx="2" />
    <path d="M12 4v16" />
    <path d="M7 9h2M15 9h2M7 13h2M15 13h2" />
  {:else if name === 'swap'}
    <path d="M7 16l-4-4 4-4" />
    <path d="M3 12h13" />
    <path d="M17 8l4 4-4 4" />
    <path d="M21 12H8" />
  {:else if name === 'highlighter'}
    <path d="m9 11-6 6v3h9l3-3" />
    <path d="m22 12-4.6 4.6a2 2 0 0 1-2.8 0l-5.2-5.2a2 2 0 0 1 0-2.8L14 4" />
  {:else if name === 'typeText'}
    <polyline points="4 7 4 4 20 4 20 7" />
    <line x1="9" y1="20" x2="15" y2="20" />
    <line x1="12" y1="4" x2="12" y2="20" />
  {:else if name === 'stickyNote'}
    <path d="M16 3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2V8Z" />
    <path d="M15 3v4a2 2 0 0 0 2 2h4" />
  {:else if name === 'square'}
    <rect x="4" y="4" width="16" height="16" rx="2" />
  {:else if name === 'pen'}
    <path d="M17 3a2.85 2.83 0 1 1 4 4L7.5 20.5 2 22l1.5-5.5Z" />
  {:else if name === 'eraser'}
    <path d="m7 21-4.3-4.3c-1-1-1-2.5 0-3.4l9.6-9.6c1-1 2.5-1 3.4 0l5.6 5.6c1 1 1 2.5 0 3.4L13 21" />
    <path d="M22 21H7" />
    <path d="m5 11 9 9" />
  {:else if name === 'merge'}
    <path d="M8 3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h3" />
    <path d="M16 3h3a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2h-3" />
    <path d="M12 7v10M9 12h6" />
  {:else if name === 'arrowUp'}
    <path d="M12 19V5" />
    <path d="m5 12 7-7 7 7" />
  {:else if name === 'arrowDown'}
    <path d="M12 5v14" />
    <path d="m19 12-7 7-7-7" />
  {:else if name === 'underline'}
    <path d="M6 4v6a6 6 0 0 0 12 0V4" />
    <line x1="4" y1="20" x2="20" y2="20" />
  {:else if name === 'alignLeft'}
    <line x1="3" y1="6" x2="21" y2="6" />
    <line x1="3" y1="12" x2="15" y2="12" />
    <line x1="3" y1="18" x2="18" y2="18" />
  {:else if name === 'alignCenter'}
    <line x1="3" y1="6" x2="21" y2="6" />
    <line x1="6" y1="12" x2="18" y2="12" />
    <line x1="4" y1="18" x2="20" y2="18" />
  {:else if name === 'alignRight'}
    <line x1="3" y1="6" x2="21" y2="6" />
    <line x1="9" y1="12" x2="21" y2="12" />
    <line x1="6" y1="18" x2="21" y2="18" />
  {:else if name === 'circle'}
    <circle cx="12" cy="12" r="8.5" />
  {:else if name === 'line'}
    <line x1="4" y1="20" x2="20" y2="4" />
  {:else if name === 'arrowUpRight'}
    <line x1="5" y1="19" x2="19" y2="5" />
    <polyline points="9 5 19 5 19 15" />
  {:else if name === 'signature'}
    <path d="M3 17c3.5-6 6-10 7.5-10s1.5 5 0 8c-.8 1.5 1 2 2.5.5 1.2-1.2 2-3.5 3-3.5 1 0 1 2.5 2.5 2.5.8 0 1.7-.7 2.5-1.5" />
    <line x1="3" y1="21" x2="21" y2="21" />
  {:else if name === 'scanText'}
    <path d="M3 7V5a2 2 0 0 1 2-2h2" />
    <path d="M17 3h2a2 2 0 0 1 2 2v2" />
    <path d="M21 17v2a2 2 0 0 1-2 2h-2" />
    <path d="M7 21H5a2 2 0 0 1-2-2v-2" />
    <path d="M7 9h10M7 12h8M7 15h6" />
  {:else if name === 'redact'}
    <rect x="3" y="6" width="18" height="12" rx="2" fill="currentColor" opacity="0.28" />
    <rect x="3" y="6" width="18" height="12" rx="2" />
    <line x1="6" y1="12" x2="18" y2="12" />
  {:else if name === 'duplicate'}
    <rect x="8" y="8" width="12" height="12" rx="2" />
    <path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2" />
  {:else if name === 'reset'}
    <path d="M3 12a9 9 0 1 0 3-6.7L3 8" />
    <path d="M3 3v5h5" />
  {:else if name === 'textCursor'}
    <path d="M17 22h-1a4 4 0 0 1-4-4V6a4 4 0 0 1 4-4h1" />
    <path d="M7 22h1a4 4 0 0 0 4-4v-1" />
    <path d="M7 2h1a4 4 0 0 1 4 4v1" />
    <path d="M5 12h14" />
  {:else if name === 'stamp'}
    <path d="M5 20h14" />
    <path d="M4 17h16v-2a3 3 0 0 0-3-3h-2.2a1 1 0 0 1-.95-1.32l.65-2.18a3 3 0 1 0-5 0l.65 2.18A1 1 0 0 1 9.2 12H7a3 3 0 0 0-3 3v2Z" />
  {:else if name === 'droplet'}
    <path d="M12 2.69l5.66 5.66a8 8 0 1 1-11.31 0z" />
  {:else if name === 'hash'}
    <line x1="4" y1="9" x2="20" y2="9" />
    <line x1="4" y1="15" x2="20" y2="15" />
    <line x1="10" y1="3" x2="8" y2="21" />
    <line x1="16" y1="3" x2="14" y2="21" />
  {:else if name === 'filePlus'}
    <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" />
    <polyline points="14 2 14 8 20 8" />
    <line x1="12" y1="18" x2="12" y2="12" />
    <line x1="9" y1="15" x2="15" y2="15" />
  {:else if name === 'scissors'}
    <circle cx="6" cy="6" r="3" />
    <circle cx="6" cy="18" r="3" />
    <line x1="20" y1="4" x2="8.12" y2="15.88" />
    <line x1="14.47" y1="14.48" x2="20" y2="20" />
    <line x1="8.12" y1="8.12" x2="12" y2="12" />
  {:else if name === 'shield'}
    <path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z" />
  {:else if name === 'unlock'}
    <rect x="3" y="11" width="18" height="11" rx="2" ry="2" />
    <path d="M7 11V7a5 5 0 0 1 9.9-1" />
  {:else if name === 'diff'}
    <path d="M12 3v18" />
    <path d="M5 7h4M5 12h4M5 17h4" />
    <path d="M15 7h4M17 5v4M15 17h4" />
  {:else if name === 'imageDown'}
    <rect x="3" y="3" width="18" height="18" rx="2" />
    <circle cx="9" cy="9" r="1.5" />
    <path d="m21 15-4.5-4.5L9 18" />
  {:else if name === 'compress'}
    <polyline points="4 14 10 14 10 20" />
    <polyline points="20 10 14 10 14 4" />
    <line x1="14" y1="10" x2="21" y2="3" />
    <line x1="3" y1="21" x2="10" y2="14" />
  {/if}
</svg>
