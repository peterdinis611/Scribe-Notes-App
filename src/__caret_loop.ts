import { Editor } from '@tiptap/core'
import StarterKit from '@tiptap/starter-kit'
import { TauriInputFix } from '@/lib/editor/tauri-input-fix'

const params = new URLSearchParams(location.search)
const transformed = params.get('transform') === '1'
const spellcheck = params.get('spellcheck') !== '0'
const useFix = params.get('fix') !== '0'

if (transformed) {
  document.getElementById('stage')?.classList.add('is-transformed')
}

const editor = new Editor({
  element: document.getElementById('editor')!,
  extensions: useFix ? [TauriInputFix, StarterKit] : [StarterKit],
  content: '<p>Hello</p>',
  editorProps: {
    attributes: {
      class: 'tiptap',
      spellcheck: spellcheck ? 'true' : 'false',
      lang: 'sk',
    },
  },
})

declare global {
  interface Window {
    caretSample: () => Record<string, unknown>
    focusEditor: () => boolean
  }
}

window.focusEditor = () => {
  editor.commands.focus('end')
  return editor.isFocused
}

window.caretSample = () => {
  const sel = window.getSelection()
  const rect = sel && sel.rangeCount > 0 ? sel.getRangeAt(0).getBoundingClientRect() : null
  const scroll = document.scrollingElement
  return {
    text: editor.getText(),
    from: editor.state.selection.from,
    focused: editor.isFocused,
    offset: sel?.anchorOffset ?? null,
    caretAtEnd: Boolean(
      sel?.anchorNode && sel.anchorOffset === (sel.anchorNode.textContent || '').length,
    ),
    x: rect ? Number(rect.x.toFixed(2)) : null,
    y: rect ? Number(rect.y.toFixed(2)) : null,
    h: rect ? Number(rect.height.toFixed(2)) : null,
    scrollTop: scroll?.scrollTop ?? 0,
  }
}
