/** The document formats: what each is called, which editor opens it, and whether a new one can be made. */
export const KINDS = [
  { id: 'docx', label: '워드', app: 'wordcraft', group: 'document', extensions: ['docx', 'docm', 'dotx', 'doc', 'odt', 'rtf'], create: true },
  { id: 'xlsx', label: '엑셀', app: 'gridcraft', group: 'sheet', extensions: ['xlsx', 'xlsm', 'xltx', 'xls', 'ods', 'csv'], create: true },
  { id: 'pptx', label: '파워포인트', short: 'PPT', app: 'deckcraft', group: 'slides', extensions: ['pptx', 'potx', 'ppsx', 'ppt'], create: true },
  { id: 'pdf', label: 'PDF', app: 'pdfcraft', group: 'document', extensions: ['pdf'], create: false },
  { id: 'hwp', label: '한글', app: 'rhwp', group: 'document', extensions: ['hwp', 'hwpx'], create: true },
  { id: 'md', label: '마크다운', app: 'hubedit', group: 'document', extensions: ['md', 'markdown'], create: true },
  { id: 'html', label: 'HTML', app: 'hubedit', group: 'document', extensions: ['html', 'htm'], create: true },
  { id: 'mindmap', label: '마인드맵', app: 'hubedit', group: 'drawing', extensions: ['xmind'], create: true },
  { id: 'diagram', label: '다이어그램', app: 'drawio', group: 'drawing', extensions: ['drawio', 'dio'], create: true },
  { id: 'whiteboard', label: '화이트보드', app: 'hubedit', group: 'drawing', extensions: ['whiteboard'], create: true },
]

export const extensionOf = (name) => /\.([^.\\/]+)$/.exec(name)?.[1].toLowerCase() ?? ''
export const kindOf = (name) => KINDS.find((kind) => kind.extensions.includes(extensionOf(name)))
export const fileIcon = (kind) => `files/file-${kind.id}.svg`
