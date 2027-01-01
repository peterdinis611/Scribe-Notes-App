import { describe, expect, it } from 'vitest'
import type { Editor } from '@tiptap/react'
import { editorBubbleMenuLayer, editorBubbleScrollTarget } from '@/lib/editor/bubble-menu-layer'

function mockEditor(dom: HTMLElement): Editor {
  return { view: { dom }, isDestroyed: false } as unknown as Editor
}

describe('editorBubbleMenuLayer', () => {
  it('mounts on document.body with fixed positioning', () => {
    const host = document.createElement('div')
    document.body.append(host)
    const editor = mockEditor(host)
    const layer = editorBubbleMenuLayer(editor)

    expect(layer.appendTo()).toBe(document.body)
    expect(layer.options.strategy).toBe('fixed')
    expect(layer.options.placement).toBe('top')
    host.remove()
  })

  it('tracks the inner editor scroller instead of the window', () => {
    const scroller = document.createElement('div')
    scroller.className = 'editor-scroll'
    const host = document.createElement('div')
    scroller.append(host)
    document.body.append(scroller)

    const editor = mockEditor(host)
    expect(editorBubbleScrollTarget(editor)).toBe(scroller)
    expect(editorBubbleMenuLayer(editor).options.scrollTarget).toBe(scroller)
    scroller.remove()
  })

  it('falls back to the window when the editor is not in a scroller', () => {
    const host = document.createElement('div')
    document.body.append(host)
    expect(editorBubbleScrollTarget(mockEditor(host))).toBe(window)
    host.remove()
  })
})
