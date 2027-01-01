import StarterKit from '@tiptap/starter-kit'
import { EditorContent, useEditor } from '@tiptap/react'
import { act, cleanup, render, waitFor } from '@testing-library/react'
import { afterEach, beforeAll, describe, expect, it } from 'vitest'
import '@/i18n'
import { EditorTextBubbleMenu } from '@/components/editor/EditorTextBubbleMenu'
import { TooltipProvider } from '@/components/ui/tooltip'

function stubClientRects() {
  const rect = (): DOMRect =>
    ({
      x: 12,
      y: 12,
      width: 80,
      height: 18,
      top: 12,
      right: 92,
      bottom: 30,
      left: 12,
      toJSON() {
        return this
      },
    }) as DOMRect
  const list = (): DOMRectList =>
    ({
      length: 1,
      item: () => rect(),
      0: rect(),
      [Symbol.iterator]: function* () {
        yield rect()
      },
    }) as unknown as DOMRectList
  for (const proto of [Text.prototype, Element.prototype, Range.prototype]) {
    Object.defineProperty(proto, 'getBoundingClientRect', {
      configurable: true,
      value: () => rect(),
    })
    Object.defineProperty(proto, 'getClientRects', {
      configurable: true,
      value: () => list(),
    })
  }
}

function Harness({ onReady }: { onReady: (editor: NonNullable<ReturnType<typeof useEditor>>) => void }) {
  const editor = useEditor({
    extensions: [StarterKit],
    content: '<p>Select this sentence for the bubble bar.</p>',
    editable: true,
    immediatelyRender: true,
  })

  if (editor) onReady(editor)

  return (
    <TooltipProvider>
      <div className="editor-scroll" style={{ overflow: 'hidden', height: 64 }}>
        <EditorContent editor={editor} />
        {editor ? <EditorTextBubbleMenu editor={editor} /> : null}
      </div>
    </TooltipProvider>
  )
}

describe('EditorTextBubbleMenu', () => {
  beforeAll(() => {
    stubClientRects()
  })

  afterEach(() => {
    cleanup()
    document.body.replaceChildren()
  })

  it('shows the selection bar on document.body, outside the editor scroller', async () => {
    let editor: ReturnType<typeof useEditor> = null

    render(
      <Harness
        onReady={(current) => {
          editor = current
        }}
      />,
    )

    await waitFor(() => {
      expect(editor?.view).toBeTruthy()
    })

    await act(async () => {
      editor!.commands.setTextSelection({ from: 1, to: 7 })
      editor!.view.focus()
    })

    await waitFor(() => {
      const menu = document.body.querySelector('.editor-bubble-menu--text')
      expect(menu).toBeTruthy()
      expect(menu?.closest('.editor-scroll')).toBeNull()
      expect(menu?.parentElement).toBe(document.body)
      expect(menu?.querySelector('[aria-label*="Bold"], [aria-label*="Tučné"]')).toBeTruthy()
      expect(menu?.querySelector('[aria-label*="Highlight"], [aria-label*="Zvýraz"]')).toBeTruthy()
    })
  })
})
