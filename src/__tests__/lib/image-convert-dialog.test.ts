import { describe, expect, it } from 'vitest'
import {
  addImageConvertPaths,
  closeImageConvertDialog,
  getImageConvertDialogState,
  openImageConvertDialog,
  setImageConvertPaths,
} from '@/lib/image-convert-dialog'

describe('image convert dialog store', () => {
  it('opens with unique paths and accepts dropped files while open', () => {
    openImageConvertDialog(['/tmp/a.png', '/tmp/a.png', ' /tmp/b.jpg '])
    expect(getImageConvertDialogState()).toEqual({
      open: true,
      paths: ['/tmp/a.png', '/tmp/b.jpg'],
      replaceSrc: null,
    })
    addImageConvertPaths(['/tmp/b.jpg', '/tmp/c.webp'])
    expect(getImageConvertDialogState()).toEqual({
      open: true,
      paths: ['/tmp/a.png', '/tmp/b.jpg', '/tmp/c.webp'],
      replaceSrc: null,
    })
    setImageConvertPaths(['/tmp/c.webp'])
    expect(getImageConvertDialogState()).toEqual({
      open: true,
      paths: ['/tmp/c.webp'],
      replaceSrc: null,
    })
    openImageConvertDialog(['/tmp/note.png'], { replaceSrc: '/tmp/note.png' })
    expect(getImageConvertDialogState()).toEqual({
      open: true,
      paths: ['/tmp/note.png'],
      replaceSrc: '/tmp/note.png',
    })
    closeImageConvertDialog()
    expect(getImageConvertDialogState()).toEqual({ open: false })
  })
})
