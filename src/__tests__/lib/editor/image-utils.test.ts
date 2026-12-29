import { describe, expect, it } from 'vitest'
import { isImagePath, isLikelyImageUrl, isSavedDocumentAsset } from '@/lib/editor/image-utils'

describe('isLikelyImageUrl', () => {
  it('accepts common image extensions', () => {
    expect(isLikelyImageUrl('https://cdn.example.com/photo.png')).toBe(true)
    expect(isLikelyImageUrl('https://cdn.example.com/a/b.jpeg?w=800')).toBe(true)
    expect(isLikelyImageUrl('https://cdn.example.com/x.webp#frag')).toBe(true)
    expect(isLikelyImageUrl('https://cdn.example.com/loop.gif')).toBe(true)
  })

  it('accepts known image hosts without extension', () => {
    expect(isLikelyImageUrl('https://images.unsplash.com/photo-123')).toBe(true)
    expect(isLikelyImageUrl('https://i.imgur.com/abc')).toBe(true)
  })

  it('rejects non-http and non-image urls', () => {
    expect(isLikelyImageUrl('ftp://x.com/a.png')).toBe(false)
    expect(isLikelyImageUrl('https://example.com/page')).toBe(false)
    expect(isLikelyImageUrl('not a url')).toBe(false)
  })
})

describe('isImagePath', () => {
  it('accepts photos including HEIC and BMP', () => {
    expect(isImagePath('/tmp/foto.HEIC')).toBe(true)
    expect(isImagePath('/tmp/scan.bmp')).toBe(true)
    expect(isImagePath('/tmp/pic.jpeg')).toBe(true)
  })

  it('rejects documents', () => {
    expect(isImagePath('/tmp/note.md')).toBe(false)
    expect(isImagePath('/tmp/folder')).toBe(false)
  })
})

describe('isSavedDocumentAsset', () => {
  it('recognizes photos already stored for the note', () => {
    expect(isSavedDocumentAsset('/Users/me/Scribe/assets/doc-123/abc.png', 'doc-123')).toBe(true)
    expect(isSavedDocumentAsset('C:\\Scribe\\assets\\doc-123\\abc.png', 'doc-123')).toBe(true)
    expect(isSavedDocumentAsset('/tmp/foto.png', 'doc-123')).toBe(false)
  })
})
