import type { Editor } from '@tiptap/react'
import { getEditorViewDom } from '@/lib/editor/view-ready'

/** Inner editor scroller — window scroll never fires here. */
export function editorBubbleScrollTarget(editor: Editor | null): HTMLElement | Window {
  const dom = getEditorViewDom(editor)
  const scroll = dom?.closest('.editor-scroll')
  if (scroll instanceof HTMLElement) return scroll
  return window
}

/**
 * TipTap mounts bubble menus on the editor parent by default.
 * `.editor-scroll` clips overflow and print layout uses CSS transforms,
 * so the selection bar has to live on `document.body` with `position: fixed`.
 */
export function editorBubbleMenuLayer(editor: Editor) {
  return {
    appendTo: () => document.body,
    options: {
      strategy: 'fixed' as const,
      placement: 'top' as const,
      offset: 8,
      flip: { padding: 12 },
      shift: { padding: 12 },
      scrollTarget: editorBubbleScrollTarget(editor),
    },
  }
}
