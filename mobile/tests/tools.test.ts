import { describe, expect, test } from 'bun:test'
import type { LiveToolCall, MessageRecord } from '../src/api/types'
import {
  collectCommittedToolCallIds,
  filterUncommittedLiveToolCalls,
  resolveCommittedToolCall,
  type ToolResultEntry,
} from '../src/lib/tools'

function makeMessage(id: string, role: MessageRecord['role'], parts: MessageRecord['parts']): MessageRecord {
  return {
    id,
    session_id: 'sess_1',
    run_id: 'run_1',
    role,
    parts,
    usage: null,
    created_at: '2026-01-01T00:00:00Z',
  }
}

describe('mobile tool call deduplication and live resolution', () => {
  test('filters out live tool calls already committed in assistant messages', () => {
    const messages: MessageRecord[] = [
      makeMessage('m1', 'user', [{ type: 'text', text: 'check files' }]),
      makeMessage('m2', 'assistant', [
        { type: 'tool_call', id: 'tc_1', name: 'terminal', arguments: { command: 'ls' } },
        { type: 'tool_call', id: 'tc_2', name: 'read_file', arguments: { path: 'README.md' } },
      ]),
    ]

    const liveCalls: LiveToolCall[] = [
      { id: 'tc_1', name: 'terminal', arguments: { command: 'ls' }, output: 'ok', status: 'done' },
      { id: 'tc_2', name: 'read_file', arguments: { path: 'README.md' }, output: '', status: 'running' },
      { id: 'tc_3', name: 'search_files', arguments: { pattern: 'foo' }, output: '', status: 'running' },
    ]

    const committedIds = collectCommittedToolCallIds(messages)
    expect(committedIds).toEqual(new Set(['tc_1', 'tc_2']))

    const uncommitted = filterUncommittedLiveToolCalls(liveCalls, committedIds)
    expect(uncommitted.map((t) => t.id)).toEqual(['tc_3'])
  })

  test('keeps live tool call before assistant message refresh completes', () => {
    const messages: MessageRecord[] = [
      makeMessage('m1', 'user', [{ type: 'text', text: 'run ls' }]),
    ]
    const liveCalls: LiveToolCall[] = [
      { id: 'tc_1', name: 'terminal', arguments: { command: 'ls' }, output: 'a\nb', status: 'running' },
    ]

    const committedIds = collectCommittedToolCallIds(messages)
    expect(filterUncommittedLiveToolCalls(liveCalls, committedIds)).toEqual(liveCalls)
  })

  test('resolves committed tool calls from persisted results first, then live state, then pending', () => {
    const persistedResults = new Map<string, ToolResultEntry>([
      ['tc_1', { content: 'persisted output', is_error: false }],
      ['tc_err', { content: 'boom', is_error: true }],
    ])

    const liveById = new Map<string, LiveToolCall>([
      [
        'tc_1',
        { id: 'tc_1', name: 'terminal', arguments: {}, output: 'stale live', status: 'running' },
      ],
      [
        'tc_2',
        { id: 'tc_2', name: 'terminal', arguments: { command: 'pwd' }, output: '/tmp', status: 'running' },
      ],
      [
        'tc_3',
        { id: 'tc_3', name: 'read_file', arguments: { path: 'a.txt' }, output: 'hi', status: 'done' },
      ],
    ])

    expect(
      resolveCommittedToolCall(
        { id: 'tc_1', name: 'terminal', arguments: {} },
        persistedResults,
        liveById,
      ),
    ).toEqual({
      id: 'tc_1',
      name: 'terminal',
      arguments: {},
      status: 'done',
      output: 'persisted output',
    })

    expect(
      resolveCommittedToolCall(
        { id: 'tc_err', name: 'terminal', arguments: {} },
        persistedResults,
        liveById,
      ),
    ).toEqual({
      id: 'tc_err',
      name: 'terminal',
      arguments: {},
      status: 'error',
      output: 'boom',
    })

    expect(
      resolveCommittedToolCall(
        { id: 'tc_2', name: 'terminal', arguments: { command: 'pwd' } },
        persistedResults,
        liveById,
      ),
    ).toEqual({
      id: 'tc_2',
      name: 'terminal',
      arguments: { command: 'pwd' },
      status: 'running',
      output: '/tmp',
    })

    expect(
      resolveCommittedToolCall(
        { id: 'tc_3', name: 'read_file', arguments: { path: 'a.txt' } },
        persistedResults,
        liveById,
      ),
    ).toEqual({
      id: 'tc_3',
      name: 'read_file',
      arguments: { path: 'a.txt' },
      status: 'done',
      output: 'hi',
    })

    expect(
      resolveCommittedToolCall(
        { id: 'tc_4', name: 'read_file', arguments: { path: 'b.txt' } },
        persistedResults,
        liveById,
      ),
    ).toEqual({
      id: 'tc_4',
      name: 'read_file',
      arguments: { path: 'b.txt' },
      status: 'pending',
      output: '',
    })
  })
})
