import { BubbleMenu } from '@tiptap/react/menus'
import type { Editor } from '@tiptap/react'
import { useEditorState } from '@tiptap/react'
import {
  AlignCenter,
  AlignJustify,
  AlignLeft,
  AlignRight,
  Bold,
  Code,
  Ellipsis,
  Eraser,
  Highlighter,
  Italic,
  Link2,
  Link2Off,
  MessageSquare,
  PaintBucket,
  Sparkles,
  Strikethrough,
  Subscript,
  Superscript,
  Underline,
} from 'lucide-react'
import { useTranslation } from 'react-i18next'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { ColorSwatchGrid, CustomColorPicker } from '@/components/editor-toolbar/primitives'
import { SelectionAIContextMenu } from '@/components/editor/SelectionAIContextMenu'
import { BACKGROUND_COLORS, FONT_SIZES, HIGHLIGHT_COLORS, TEXT_COLORS } from '@/lib/editor/font-size'
import { HEADING_LEVELS } from '@/lib/editor/heading-levels'
import { hasEditorSelection } from '@/lib/editor/delete-content'
import { createCommentForSelection } from '@/lib/editor/comments'
import { promptAndApplyEditorLink } from '@/lib/editor/link-prompt'
import { editorBubbleMenuLayer } from '@/lib/editor/bubble-menu-layer'
import { keepEditorSelectionFocus } from '@/lib/editor/view-ready'
import { nlpStatus } from '@/lib/db/nlp-api'
import { cn } from '@/lib/utils'
import { IconTooltip } from '@/components/ui/tooltip'
import { useEffect, useState, type ReactNode } from 'react'

function BubbleIcon({
  label,
  active,
  onClick,
  children,
}: {
  label: string
  active?: boolean
  onClick: () => void
  children: ReactNode
}) {
  return (
    <IconTooltip label={label}>
      <button
        type="button"
        className={cn('editor-bubble-icon-btn', active && 'is-active')}
        aria-label={label}
        onMouseDown={(event) => event.preventDefault()}
        onClick={onClick}
      >
        {children}
      </button>
    </IconTooltip>
  )
}

type EditorTextBubbleMenuProps = {
  editor: Editor
}

export function EditorTextBubbleMenu({ editor }: EditorTextBubbleMenuProps) {
  const { t } = useTranslation()
  const [nlpReady, setNlpReady] = useState(false)
  const activeEditor = editor
  const bubbleState = useEditorState({
    editor,
    selector: ({ editor: current }) => ({
      bold: current.isActive('bold'),
      italic: current.isActive('italic'),
      underline: current.isActive('underline'),
      strike: current.isActive('strike'),
      code: current.isActive('code'),
      highlight: current.isActive('highlight'),
      link: current.isActive('link'),
      comment: current.isActive('comment'),
      headingLevel: HEADING_LEVELS.find((level) => current.isActive('heading', { level })) ?? null,
      fontSize: (current.getAttributes('textStyle').fontSize as string | undefined) ?? '',
      textAlign: current.isActive({ textAlign: 'center' })
        ? 'center'
        : current.isActive({ textAlign: 'right' })
          ? 'right'
          : current.isActive({ textAlign: 'justify' })
            ? 'justify'
            : 'left',
      textColor: (current.getAttributes('textStyle').color as string | undefined) ?? '',
      backgroundColor: (current.getAttributes('textStyle').backgroundColor as string | undefined) ?? '',
    }),
  })

  useEffect(() => {
    let cancelled = false
    void nlpStatus()
      .then((status) => {
        if (!cancelled) setNlpReady(Boolean(status.enabled && status.sidecarOk))
      })
      .catch(() => {
        if (!cancelled) setNlpReady(false)
      })
    return () => {
      cancelled = true
    }
  }, [])

  const currentTextColor = bubbleState.textColor

  function setLink() {
    void promptAndApplyEditorLink(activeEditor)
  }

  function selectedPlainText() {
    const { from, to } = activeEditor.state.selection
    return activeEditor.state.doc.textBetween(from, to, ' ')
  }

  function replaceSelection(next: string) {
    const { from, to } = activeEditor.state.selection
    activeEditor.chain().focus().insertContentAt({ from, to }, next).run()
  }

  function insertBelow(next: string) {
    const { to } = activeEditor.state.selection
    activeEditor.chain().focus().insertContentAt(to, `\n${next}`).run()
  }

  const layer = editorBubbleMenuLayer(editor)

  return (
    <BubbleMenu
      editor={editor}
      pluginKey="scribeTextBubbleMenu"
      appendTo={layer.appendTo}
      options={layer.options}
      className="editor-bubble-menu editor-bubble-menu--text titlebar-no-drag"
      shouldShow={({ editor: currentEditor }) =>
        hasEditorSelection(currentEditor) && !currentEditor.isActive('table')
      }
    >
      <BubbleIcon label={t('toolbar.actions.bold')} active={bubbleState.bold} onClick={() => editor.chain().focus().toggleBold().run()}>
        <Bold className="h-3.5 w-3.5" />
      </BubbleIcon>
      <BubbleIcon label={t('toolbar.actions.italic')} active={bubbleState.italic} onClick={() => editor.chain().focus().toggleItalic().run()}>
        <Italic className="h-3.5 w-3.5" />
      </BubbleIcon>
      <BubbleIcon label={t('toolbar.actions.underline')} active={bubbleState.underline} onClick={() => editor.chain().focus().toggleUnderline().run()}>
        <Underline className="h-3.5 w-3.5" />
      </BubbleIcon>
      <BubbleIcon label={t('toolbar.actions.strike')} active={bubbleState.strike} onClick={() => editor.chain().focus().toggleStrike().run()}>
        <Strikethrough className="h-3.5 w-3.5" />
      </BubbleIcon>
      <BubbleIcon label={t('toolbar.actions.inlineCode')} active={bubbleState.code} onClick={() => editor.chain().focus().toggleCode().run()}>
        <Code className="h-3.5 w-3.5" />
      </BubbleIcon>
      <BubbleIcon
        label={t('toolbar.actions.highlight')}
        active={bubbleState.highlight}
        onClick={() => {
          if (bubbleState.highlight) editor.chain().focus().unsetHighlight().run()
          else editor.chain().focus().toggleHighlight({ color: HIGHLIGHT_COLORS[0].value }).run()
        }}
      >
        <Highlighter className="h-3.5 w-3.5" />
      </BubbleIcon>
      <BubbleIcon label={t('toolbar.actions.link')} active={bubbleState.link} onClick={setLink}>
        <Link2 className="h-3.5 w-3.5" />
      </BubbleIcon>
      {bubbleState.link ? (
        <BubbleIcon
          label={t('editorActions.removeLink')}
          onClick={() => editor.chain().focus().extendMarkRange('link').unsetLink().run()}
        >
          <Link2Off className="h-3.5 w-3.5" />
        </BubbleIcon>
      ) : null}
      <BubbleIcon
        label={t('editorActions.comment')}
        active={bubbleState.comment}
        onClick={() => {
          void createCommentForSelection(editor)
        }}
      >
        <MessageSquare className="h-3.5 w-3.5" />
      </BubbleIcon>

      {nlpReady ? (
        <DropdownMenu modal={false}>
          <IconTooltip label={t('aiRewrite.title')}>
            <DropdownMenuTrigger asChild>
              <button
                type="button"
                className="editor-bubble-icon-btn"
                aria-label={t('aiRewrite.title')}
                onMouseDown={(event) => event.preventDefault()}
              >
                <Sparkles className="h-3.5 w-3.5" />
              </button>
            </DropdownMenuTrigger>
          </IconTooltip>
          <DropdownMenuContent
            align="start"
            className="selection-ai-pop"
            onCloseAutoFocus={keepEditorSelectionFocus(editor)}
          >
            <SelectionAIContextMenu
              selectedText={selectedPlainText()}
              onReplaceText={replaceSelection}
              onInsertBelow={insertBelow}
            />
          </DropdownMenuContent>
        </DropdownMenu>
      ) : null}

      <span className="editor-bubble-divider" />

      <DropdownMenu modal={false}>
        <IconTooltip label={t('toolbar.actions.moreFormatting')}>
          <DropdownMenuTrigger asChild>
            <button
              type="button"
              className="editor-bubble-icon-btn"
              aria-label={t('toolbar.actions.moreFormatting')}
              onMouseDown={(event) => event.preventDefault()}
            >
              <Ellipsis className="h-3.5 w-3.5" />
            </button>
          </DropdownMenuTrigger>
        </IconTooltip>
        <DropdownMenuContent
          align="end"
          className="editor-bubble-more"
          onCloseAutoFocus={keepEditorSelectionFocus(editor)}
        >
          <p className="editor-bubble-more-label">{t('toolbar.blockTypes.title')}</p>
          <div className="editor-bubble-more-swatches">
            <button
              type="button"
              className={cn('editor-bubble-chip', bubbleState.headingLevel == null && 'is-active')}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => editor.chain().focus().setParagraph().run()}
            >
              {t('toolbar.blockTypes.paragraph')}
            </button>
            {HEADING_LEVELS.slice(0, 3).map((level) => (
              <button
                key={level}
                type="button"
                className={cn('editor-bubble-chip', bubbleState.headingLevel === level && 'is-active')}
                onMouseDown={(event) => event.preventDefault()}
                onClick={() => editor.chain().focus().toggleHeading({ level }).run()}
              >
                H{level}
              </button>
            ))}
          </div>
          <p className="editor-bubble-more-label">{t('toolbar.actions.fontSize')}</p>
          <div className="editor-bubble-more-swatches">
            {FONT_SIZES.filter((size) => ['12px', '14px', '16px', '18px', '24px', '32px'].includes(size)).map((size) => (
              <button
                key={size}
                type="button"
                className={cn('editor-bubble-chip', bubbleState.fontSize === size && 'is-active')}
                onMouseDown={(event) => event.preventDefault()}
                onClick={() => editor.chain().focus().setFontSize(size).run()}
              >
                {size.replace('px', '')}
              </button>
            ))}
            <button
              type="button"
              className="editor-bubble-chip"
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => editor.chain().focus().unsetFontSize().run()}
            >
              {t('common.reset')}
            </button>
          </div>
          <p className="editor-bubble-more-label">{t('toolbar.actions.alignment')}</p>
          <div className="editor-bubble-more-swatches">
            <BubbleIcon
              label={t('toolbar.actions.alignLeft')}
              active={bubbleState.textAlign === 'left'}
              onClick={() => editor.chain().focus().setTextAlign('left').run()}
            >
              <AlignLeft className="h-3.5 w-3.5" />
            </BubbleIcon>
            <BubbleIcon
              label={t('toolbar.actions.alignCenter')}
              active={bubbleState.textAlign === 'center'}
              onClick={() => editor.chain().focus().setTextAlign('center').run()}
            >
              <AlignCenter className="h-3.5 w-3.5" />
            </BubbleIcon>
            <BubbleIcon
              label={t('toolbar.actions.alignRight')}
              active={bubbleState.textAlign === 'right'}
              onClick={() => editor.chain().focus().setTextAlign('right').run()}
            >
              <AlignRight className="h-3.5 w-3.5" />
            </BubbleIcon>
            <BubbleIcon
              label={t('toolbar.actions.alignJustify')}
              active={bubbleState.textAlign === 'justify'}
              onClick={() => editor.chain().focus().setTextAlign('justify').run()}
            >
              <AlignJustify className="h-3.5 w-3.5" />
            </BubbleIcon>
          </div>
          <DropdownMenuSeparator />
          <DropdownMenuItem onClick={() => editor.chain().focus().toggleSuperscript().run()}>
            <Superscript className="h-3.5 w-3.5" />
            {t('toolbar.actions.superscript')}
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => editor.chain().focus().toggleSubscript().run()}>
            <Subscript className="h-3.5 w-3.5" />
            {t('toolbar.actions.subscript')}
          </DropdownMenuItem>
          <DropdownMenuSeparator />
          <p className="editor-bubble-more-label">{t('toolbar.actions.textColor')}</p>
          <div className="editor-bubble-more-swatches">
            <ColorSwatchGrid
              colors={TEXT_COLORS}
              activeValue={currentTextColor}
              onPick={(value) => {
                if (!value) editor.chain().focus().unsetColor().run()
                else editor.chain().focus().setColor(value).run()
              }}
            />
            <CustomColorPicker label="+" onPick={(value) => editor.chain().focus().setColor(value).run()} />
          </div>
          <p className="editor-bubble-more-label">{t('toolbar.actions.highlight')}</p>
          <div className="editor-bubble-more-swatches">
            <ColorSwatchGrid
              colors={HIGHLIGHT_COLORS}
              onPick={(value) => editor.chain().focus().toggleHighlight({ color: value }).run()}
            />
            <CustomColorPicker label="+" onPick={(value) => editor.chain().focus().toggleHighlight({ color: value }).run()} />
            <IconTooltip label={t('editorActions.deleteHighlight')}>
              <button
                type="button"
                className={cn('editor-bubble-icon-btn', bubbleState.highlight && 'is-active')}
                aria-label={t('editorActions.deleteHighlight')}
                onMouseDown={(event) => event.preventDefault()}
                onClick={() => editor.chain().focus().unsetHighlight().run()}
              >
                <Highlighter className="h-3.5 w-3.5" />
              </button>
            </IconTooltip>
          </div>
          <p className="editor-bubble-more-label">{t('toolbar.actions.backgroundColor')}</p>
          <div className="editor-bubble-more-swatches">
            <ColorSwatchGrid
              colors={BACKGROUND_COLORS}
              activeValue={bubbleState.backgroundColor}
              onPick={(value) => {
                if (!value) editor.chain().focus().unsetBackgroundColor().run()
                else editor.chain().focus().setBackgroundColor(value).run()
              }}
            />
            <CustomColorPicker label="+" onPick={(value) => editor.chain().focus().setBackgroundColor(value).run()} />
            <IconTooltip label={t('toolbar.actions.resetBackgroundColor')}>
              <button
                type="button"
                className={cn('editor-bubble-icon-btn', Boolean(bubbleState.backgroundColor) && 'is-active')}
                aria-label={t('toolbar.actions.resetBackgroundColor')}
                onMouseDown={(event) => event.preventDefault()}
                onClick={() => editor.chain().focus().unsetBackgroundColor().run()}
              >
                <PaintBucket className="h-3.5 w-3.5" />
              </button>
            </IconTooltip>
          </div>
          <DropdownMenuSeparator />
          <DropdownMenuItem onClick={() => editor.chain().focus().unsetAllMarks().clearNodes().run()}>
            <Eraser className="h-3.5 w-3.5" />
            {t('editorActions.clearFormatting')}
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
    </BubbleMenu>
  )
}
