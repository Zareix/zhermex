export interface SyntaxThemeColors {
  plain: number
  comment: number
  keyword: number
  string: number
  number: number
  function: number
  type: number
  operator: number
  punctuation: number
  property: number
  inserted: number
  deleted: number
}

export interface ThemeColors {
  background: number
  surface: number
  surfaceMuted: number
  border: number
  text: number
  textMuted: number
  accent: number
  accentText: number
  userBubble: number
  userBubbleText: number
  toolSurface: number
  success: number
  warning: number
  error: number
  link: number
  inlineCodeBg: number
  inlineCodeText: number
  codeBg: number
  codeHeaderBg: number
  tableHeaderBg: number
  tableRowAltBg: number
  blockquoteBar: number
  syntax: SyntaxThemeColors
}

export const LIGHT_THEME: ThemeColors = {
  background: 0xfafaf9ff, // stone-50
  surface: 0xffffffff,
  surfaceMuted: 0xf5f5f4ff, // stone-100
  border: 0xe7e5e4ff, // stone-200
  text: 0x1c1917ff, // stone-900
  textMuted: 0x78716cff, // stone-500
  accent: 0x1c1917ff, // stone-900
  accentText: 0xfafaf9ff, // stone-50
  userBubble: 0x1c1917ff, // stone-900
  userBubbleText: 0xfafaf9ff, // stone-50
  toolSurface: 0xf5f5f4ff, // stone-100
  success: 0x15803dff, // green-700
  warning: 0xb45309ff, // amber-700
  error: 0xb91c1cff, // red-700
  link: 0x2563ebff, // blue-600
  inlineCodeBg: 0xe7e5e4ff, // stone-200
  inlineCodeText: 0x1c1917ff, // stone-900
  codeBg: 0xf5f5f4ff, // stone-100
  codeHeaderBg: 0xedeae7ff,
  tableHeaderBg: 0xf5f5f4ff, // stone-100
  tableRowAltBg: 0xfafaf9ff, // stone-50
  blockquoteBar: 0xa8a29eff, // stone-400
  syntax: {
    plain: 0x1c1917ff,
    comment: 0x78716cff,
    keyword: 0x7c3aedff,
    string: 0x15803dff,
    number: 0xb45309ff,
    function: 0x1d4ed8ff,
    type: 0x0f766eff,
    operator: 0x57534eff,
    punctuation: 0x78716cff,
    property: 0x0369a1ff,
    inserted: 0x15803dff,
    deleted: 0xb91c1cff,
  },
}

export const DARK_THEME: ThemeColors = {
  background: 0x0c0a09ff, // stone-950
  surface: 0x1c1917ff, // stone-900
  surfaceMuted: 0x292524ff, // stone-800
  border: 0x44403cff, // stone-700
  text: 0xfafaf9ff, // stone-50
  textMuted: 0xa8a29eff, // stone-400
  accent: 0xfafaf9ff, // stone-50
  accentText: 0x0c0a09ff, // stone-950
  userBubble: 0xe7e5e4ff, // stone-200
  userBubbleText: 0x0c0a09ff, // stone-950
  toolSurface: 0x292524ff, // stone-800
  success: 0x4ade80ff, // green-400
  warning: 0xfbbf24ff, // amber-400
  error: 0xf87171ff, // red-400
  link: 0x60a5faff, // blue-400
  inlineCodeBg: 0x292524ff, // stone-800
  inlineCodeText: 0xf5f5f4ff, // stone-100
  codeBg: 0x161413ff,
  codeHeaderBg: 0x221f1dff,
  tableHeaderBg: 0x24211fff,
  tableRowAltBg: 0x141210ff,
  blockquoteBar: 0x57534eff, // stone-600
  syntax: {
    plain: 0xf5f5f4ff,
    comment: 0x78716cff,
    keyword: 0xc4b5fdff,
    string: 0x86efacff,
    number: 0xfcd34dff,
    function: 0x93c5fdff,
    type: 0x5eead4ff,
    operator: 0xd6d3d1ff,
    punctuation: 0xa8a29eff,
    property: 0x7dd3fcff,
    inserted: 0x4ade80ff,
    deleted: 0xf87171ff,
  },
}
