import CharacterCount from '@tiptap/extension-character-count'
import Color from '@tiptap/extension-color'
import { BackgroundColor, TextStyle } from '@tiptap/extension-text-style'
import { ListKeymap } from '@tiptap/extension-list'
import { Selection, TrailingNode } from '@tiptap/extensions'
import { SyntaxCodeBlock } from '@/lib/editor/code-block-extension'
import { Details, DetailsContent, DetailsSummary } from '@tiptap/extension-details'
import Emoji, { gitHubEmojis } from '@tiptap/extension-emoji'
import Focus from '@tiptap/extension-focus'
import Highlight from '@tiptap/extension-highlight'
import InvisibleCharacters from '@tiptap/extension-invisible-characters'
import Link from '@tiptap/extension-link'
import Placeholder from '@tiptap/extension-placeholder'
import Subscript from '@tiptap/extension-subscript'
import Superscript from '@tiptap/extension-superscript'
import { Table } from '@tiptap/extension-table'
import { TableRow } from '@tiptap/extension-table-row'
import TaskItem from '@tiptap/extension-task-item'
import TaskList from '@tiptap/extension-task-list'
import TextAlign from '@tiptap/extension-text-align'
import Typography from '@tiptap/extension-typography'
import Underline from '@tiptap/extension-underline'
import { LeafletMap } from '@/lib/editor/map-extension'
import { Video, YoutubeWithPlayer } from '@/lib/editor/video-extension'
import { Markdown } from '@tiptap/markdown'
import Dropcursor from '@tiptap/extension-dropcursor'
import Gapcursor from '@tiptap/extension-gapcursor'
import StarterKit from '@tiptap/starter-kit'
import i18n from '@/i18n'
import { createEmojiSuggestion } from '@/lib/editor/emoji-suggestion'
import { Callout } from '@/lib/editor/callout'
import { CommentMark } from '@/lib/editor/comment-mark'
import { Footnote, createFootnoteEditHandler } from '@/lib/editor/footnote'
import { FontFamily } from '@/lib/editor/font-family'
import { FontSize } from '@/lib/editor/font-size'
import { BlockSpacing } from '@/lib/editor/block-spacing'
import { ListItemWithBlocks } from '@/lib/editor/list-item'
import { MathJs } from '@/lib/editor/math-js-extension'
import { D3Chart } from '@/lib/editor/d3-chart-extension'
import { MermaidDiagram } from '@/lib/editor/mermaid-extension'
import { LottieAnimation } from '@/lib/editor/lottie-extension'
import { Model3d } from '@/lib/editor/model-3d-extension'
import { PaintPad } from '@/lib/editor/paint-extension'
import { PageBreak } from '@/lib/editor/page-break'
import { ResizableImage } from '@/lib/editor/resizable-image'
import { SearchReplace } from '@/lib/editor/search-extension'
import { SlashCommands } from '@/lib/editor/slash-commands'
import { TableOfContents } from '@/lib/editor/table-of-contents'
import { CustomTableCell, CustomTableHeader } from '@/lib/editor/table-extensions'
import { ClipboardPaste } from '@/lib/editor/paste-handler'
import { MarkdownShortcuts } from '@/lib/editor/markdown-shortcuts'
import { TauriInputFix } from '@/lib/editor/tauri-input-fix'
import { WikiLink } from '@/lib/editor/wiki-link'
import { WikiEmbed } from '@/lib/editor/wiki-embed'
import { listPluginExtensions } from '@/lib/plugins/surfaces/extensions'

type EditorExtensionsOptions = {
  onInsertImages?: (files: File[], pos?: number) => void | Promise<void>
}

/**
 * Always return fresh extension instances. Reusing TipTap extension singletons
 * across editor create/destroy cycles (Strict Mode, HMR, split pane) leaves the
 * editor looking fine but unable to accept input.
 */
export function getEditorExtensions(options: EditorExtensionsOptions = {}) {
  const { onInsertImages } = options

  return [
    TauriInputFix.configure({}),
    StarterKit.configure({
      heading: { levels: [1, 2, 3, 4, 5, 6] },
      horizontalRule: {},
      codeBlock: false,
      listItem: false,
    }),
    ListItemWithBlocks.configure({}),
    SyntaxCodeBlock.configure({
      defaultLanguage: null,
      HTMLAttributes: {
        class: 'scribe-code-block',
      },
    }),
    TextStyle.configure({}),
    FontSize.configure({}),
    FontFamily.configure({}),
    BlockSpacing.configure({}),
    Color.configure({}),
    BackgroundColor.configure({}),
    CommentMark.configure({}),
    Underline.configure({}),
    Subscript.configure({}),
    Superscript.configure({}),
    Highlight.configure({
      multicolor: true,
    }),
    Link.configure({
      openOnClick: false,
      autolink: true,
      defaultProtocol: 'https',
    }),
    TextAlign.configure({
      types: ['heading', 'paragraph'],
      alignments: ['left', 'center', 'right', 'justify'],
    }),
    TaskList.configure({}),
    TaskItem.configure({ nested: true }),
    ListKeymap.configure({
      listTypes: [
        { itemName: 'listItem', wrapperNames: ['bulletList', 'orderedList'] },
        { itemName: 'taskItem', wrapperNames: ['taskList'] },
      ],
    }),
    Table.configure({
      resizable: true,
    }),
    TableRow.configure({}),
    CustomTableHeader.configure({}),
    CustomTableCell.configure({}),
    Details.configure({
      persist: true,
      HTMLAttributes: { class: 'details-block' },
    }),
    DetailsContent.configure({}),
    DetailsSummary.configure({}),
    Emoji.configure({
      emojis: gitHubEmojis,
      enableEmoticons: true,
      suggestion: createEmojiSuggestion(),
    }),
    MathJs.configure({}),
    MermaidDiagram.configure({}),
    D3Chart.configure({}),
    LottieAnimation.configure({}),
    Model3d.configure({}),
    PaintPad.configure({}),
    Video.configure({}),
    LeafletMap.configure({}),
    YoutubeWithPlayer.configure({
      width: 640,
      height: 360,
      nocookie: true,
    }),
    PageBreak.configure({}),
    Callout.configure({}),
    Footnote.configure({ onEdit: createFootnoteEditHandler() }),
    WikiLink.configure({}),
    WikiEmbed.configure({}),
    SearchReplace.configure({}),
    TableOfContents.configure({}),
    ResizableImage.configure({
      allowBase64: true,
      inline: false,
    }),
    CharacterCount.configure({}),
    Focus.configure({
      className: 'has-focus',
      mode: 'deepest',
    }),
    Selection.configure({
      className: 'tiptap-text-selection',
    }),
    TrailingNode.configure({
      node: 'paragraph',
      notAfter: 'paragraph',
    }),
    InvisibleCharacters.configure({
      visible: false,
    }),
    ClipboardPaste.configure({
      onInsertImages: (files) => {
        if (files.length) void onInsertImages?.(files)
      },
      onDropImages: (files, pos) => {
        if (files.length) void onInsertImages?.(files, pos)
      },
    }),
    Dropcursor.configure({
      color: 'var(--color-accent)',
      width: 3,
      class: 'editor-drop-indicator',
    }),
    Gapcursor.configure({}),
    Typography.configure({
      // `--` → em dash would break markdown `---` horizontal rules
      emDash: false,
    }),
    MarkdownShortcuts.configure({}),
    SlashCommands.configure({
      onInsertImages: (files) => {
        if (files.length) void onInsertImages?.(files)
      },
    }),
    Placeholder.configure({
      placeholder: () => i18n.t('editor.placeholder'),
    }),
    Markdown.configure({
      indentation: { style: 'space', size: 2 },
    }),
    ...listPluginExtensions(),
  ]
}
