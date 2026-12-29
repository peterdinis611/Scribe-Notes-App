import { describe, expect, it } from 'vitest'
import {
  filterInsertableTextPaths,
  isInsertableTextPath,
  nodesFromConvertedTextFile,
} from '@/lib/editor/insert-text-file'

describe('insert text files', () => {
  it('accepts txt csv tsv xml paths', () => {
    expect(isInsertableTextPath('/tmp/notes.txt')).toBe(true)
    expect(isInsertableTextPath('/tmp/table.CSV')).toBe(true)
    expect(isInsertableTextPath('C:\\Docs\\data.tsv')).toBe(true)
    expect(isInsertableTextPath('/tmp/feed.xml')).toBe(true)
    expect(isInsertableTextPath('/tmp/note.md')).toBe(true)
    expect(isInsertableTextPath('/tmp/sheet.xlsx')).toBe(true)
    expect(isInsertableTextPath('/tmp/config.yaml')).toBe(true)
    expect(isInsertableTextPath('/tmp/page.html')).toBe(true)
    expect(isInsertableTextPath('/tmp/main.rs')).toBe(true)
    expect(isInsertableTextPath('/tmp/app.dart')).toBe(true)
    expect(isInsertableTextPath('/tmp/photo.png')).toBe(false)
    expect(isInsertableTextPath('/tmp/report.docx')).toBe(false)
    expect(isInsertableTextPath('/tmp/note.scribe.json')).toBe(false)
    expect(isInsertableTextPath('/tmp/note.scribe')).toBe(false)
  })

  it('filters and dedupes insertable paths', () => {
    expect(
      filterInsertableTextPaths(['/a/a.txt', '/a/a.txt', '/a/pic.png', '  /b/x.csv  ', '/c/n.md', '']),
    ).toEqual(['/a/a.txt', '/b/x.csv', '/c/n.md'])
  })

  it('reads TipTap nodes from converted JSON', () => {
    expect(
      nodesFromConvertedTextFile({
        path: '/tmp/a.txt',
        fileName: 'a.txt',
        format: 'txt',
        contentJson: JSON.stringify({
          type: 'doc',
          content: [{ type: 'paragraph', content: [{ type: 'text', text: 'Hi' }] }],
        }),
      }),
    ).toEqual([{ type: 'paragraph', content: [{ type: 'text', text: 'Hi' }] }])
  })
})
