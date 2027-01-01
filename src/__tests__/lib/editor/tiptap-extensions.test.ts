import { Editor } from '@tiptap/core'
import { ListKeymap } from '@tiptap/extension-list'
import { BackgroundColor, TextStyle } from '@tiptap/extension-text-style'
import { Selection, TrailingNode } from '@tiptap/extensions'
import StarterKit from '@tiptap/starter-kit'
import { afterEach, describe, expect, it } from 'vitest'
import { getEditorExtensions } from '@/lib/editor/extensions'

function createMiniEditor() {
  return new Editor({
    extensions: [
      StarterKit,
      TextStyle,
      BackgroundColor,
      ListKeymap.configure({
        listTypes: [{ itemName: 'listItem', wrapperNames: ['bulletList', 'orderedList'] }],
      }),
      Selection.configure({ className: 'tiptap-text-selection' }),
      TrailingNode.configure({ node: 'paragraph', notAfter: 'paragraph' }),
    ],
    content: '<p>Hello world</p>',
  })
}

describe('TipTap extension kit', () => {
  let editor: Editor | null = null

  afterEach(() => {
    editor?.destroy()
    editor = null
  })

  it('paints a text background on the selection', () => {
    editor = createMiniEditor()
    editor.commands.setTextSelection({ from: 1, to: 6 })
    expect(editor.commands.setBackgroundColor('#fff3a3')).toBe(true)
    expect(editor.getHTML()).toContain('background-color')
    expect(editor.commands.unsetBackgroundColor()).toBe(true)
    expect(editor.getHTML()).not.toContain('background-color')
  })

  it('keeps a trailing paragraph after a non-paragraph block', () => {
    editor = createMiniEditor()
    editor.commands.setContent('<pre><code>const n = 1</code></pre>')
    const last = editor.state.doc.lastChild
    expect(last?.type.name).toBe('paragraph')
  })

  it('registers list keymap, selection, trailing node, and background color in the app kit', () => {
    editor = new Editor({
      extensions: getEditorExtensions({}),
      content: '<p>Hi</p>',
    })
    const names = editor.extensionManager.extensions.map((item) => item.name)
    expect(names).toEqual(expect.arrayContaining(['listKeymap', 'selection', 'trailingNode', 'backgroundColor']))
    editor.commands.setTextSelection({ from: 1, to: 3 })
    expect(editor.commands.setBackgroundColor('#dbeafe')).toBe(true)
  })
})
