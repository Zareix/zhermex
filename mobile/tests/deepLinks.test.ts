import { describe, expect, test } from 'bun:test'
import { parseZhermexDeepLink } from '../src/lib/deepLinks'

describe('parseZhermexDeepLink', () => {
  test('parses bare new chat URLs and aliases', () => {
    expect(parseZhermexDeepLink('zhermex://new')).toEqual({
      type: 'new_chat',
      prompt: undefined,
      autoSend: false,
      modelOverride: undefined,
      profileSlug: undefined,
    })

    expect(parseZhermexDeepLink('zhermex://chat')).toEqual({
      type: 'new_chat',
      prompt: undefined,
      autoSend: false,
      modelOverride: undefined,
      profileSlug: undefined,
    })
  })

  test('parses new chat with prompt, auto_send, model, and profile', () => {
    expect(
      parseZhermexDeepLink(
        'zhermex://new?prompt=R%C3%A9sume+ce+texte&auto_send=1&model=claude-sonnet-4&profile=work',
      ),
    ).toEqual({
      type: 'new_chat',
      prompt: 'Résume ce texte',
      autoSend: true,
      modelOverride: 'claude-sonnet-4',
      profileSlug: 'work',
    })
  })

  test('parses session deep links for Shortcuts and Bark notifications', () => {
    expect(
      parseZhermexDeepLink('zhermex://session/sess_abc123?title=Brief%20matin&profile=perso'),
    ).toEqual({
      type: 'open_session',
      sessionId: 'sess_abc123',
      title: 'Brief matin',
      profileSlug: 'perso',
    })

    expect(parseZhermexDeepLink('zhermex://chat/sess_xyz789')).toEqual({
      type: 'open_session',
      sessionId: 'sess_xyz789',
      title: undefined,
      profileSlug: undefined,
    })

    expect(parseZhermexDeepLink('zhermex://new?session_id=sess_query')).toEqual({
      type: 'open_session',
      sessionId: 'sess_query',
      title: undefined,
      profileSlug: undefined,
    })
  })

  test('ignores non-zhermex or malformed URLs', () => {
    expect(parseZhermexDeepLink('https://example.com/session/123')).toBeNull()
    expect(parseZhermexDeepLink('zhermex://session/')).toBeNull()
    expect(parseZhermexDeepLink('zhermex://unknown/path')).toBeNull()
  })
})
