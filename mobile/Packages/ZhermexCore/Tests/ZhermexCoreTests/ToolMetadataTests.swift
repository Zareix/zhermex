import Testing

@testable import ZhermexCore

@Suite("ToolMetadata")
struct ToolMetadataTests {
  private func makeMessage(id: String, role: MessageRole, parts: [ContentPart]) -> MessageRecord {
    MessageRecord(
      id: id,
      sessionId: "sess_1",
      runId: "run_1",
      role: role,
      parts: parts,
      usage: nil,
      createdAt: "2026-01-01T00:00:00Z"
    )
  }

  @Test("Filters out live tool calls already committed in assistant messages")
  func filtersCommittedLiveToolCalls() {
    let messages = [
      makeMessage(id: "m1", role: .user, parts: [.text("check files")]),
      makeMessage(
        id: "m2",
        role: .assistant,
        parts: [
          .toolCall(id: "tc_1", name: "terminal", arguments: .object(["command": .string("ls")])),
          .toolCall(id: "tc_2", name: "read_file", arguments: .object(["path": .string("README.md")]))
        ]
      )
    ]

    let liveCalls = [
      LiveToolCall(
        id: "tc_1",
        name: "terminal",
        arguments: .object(["command": .string("ls")]),
        output: "ok",
        status: .done
      ),
      LiveToolCall(
        id: "tc_2",
        name: "read_file",
        arguments: .object(["path": .string("README.md")]),
        output: "",
        status: .running
      ),
      LiveToolCall(
        id: "tc_3",
        name: "search_files",
        arguments: .object(["pattern": .string("foo")]),
        output: "",
        status: .running
      )
    ]

    let committedIds = collectCommittedToolCallIds(messages)
    #expect(committedIds == Set(["tc_1", "tc_2"]))

    let uncommitted = filterUncommittedLiveToolCalls(liveCalls, committedToolCallIds: committedIds)
    #expect(uncommitted.map(\.id) == ["tc_3"])
  }

  @Test("Keeps live tool call before assistant message refresh completes")
  func keepsLiveToolCallBeforeCommit() {
    let messages = [
      makeMessage(id: "m1", role: .user, parts: [.text("run ls")])
    ]
    let liveCalls = [
      LiveToolCall(
        id: "tc_1",
        name: "terminal",
        arguments: .object(["command": .string("ls")]),
        output: "a\nb",
        status: .running
      )
    ]

    let committedIds = collectCommittedToolCallIds(messages)
    #expect(filterUncommittedLiveToolCalls(liveCalls, committedToolCallIds: committedIds) == liveCalls)
  }

  @Test("Resolves committed tool calls from persisted results first, then live state, then pending")
  func resolvesCommittedToolCallsPriority() {
    let persistedResults: [String: ToolResultEntry] = [
      "tc_1": ToolResultEntry(content: "persisted output", isError: false),
      "tc_err": ToolResultEntry(content: "boom", isError: true)
    ]

    let liveById: [String: LiveToolCall] = [
      "tc_1": LiveToolCall(
        id: "tc_1",
        name: "terminal",
        arguments: .object([:]),
        output: "stale live",
        status: .running
      ),
      "tc_2": LiveToolCall(
        id: "tc_2",
        name: "terminal",
        arguments: .object(["command": .string("pwd")]),
        output: "/tmp",
        status: .running
      ),
      "tc_3": LiveToolCall(
        id: "tc_3",
        name: "read_file",
        arguments: .object(["path": .string("a.txt")]),
        output: "hi",
        status: .done
      )
    ]

    #expect(
      resolveCommittedToolCall(
        id: "tc_1",
        name: "terminal",
        arguments: .object([:]),
        toolResults: persistedResults,
        liveToolsById: liveById
      )
        == ResolvedToolCall(
          id: "tc_1",
          name: "terminal",
          arguments: .object([:]),
          status: .done,
          output: "persisted output"
        )
    )

    #expect(
      resolveCommittedToolCall(
        id: "tc_err",
        name: "terminal",
        arguments: .object([:]),
        toolResults: persistedResults,
        liveToolsById: liveById
      )
        == ResolvedToolCall(
          id: "tc_err",
          name: "terminal",
          arguments: .object([:]),
          status: .error,
          output: "boom"
        )
    )

    #expect(
      resolveCommittedToolCall(
        id: "tc_2",
        name: "terminal",
        arguments: .object(["command": .string("pwd")]),
        toolResults: persistedResults,
        liveToolsById: liveById
      )
        == ResolvedToolCall(
          id: "tc_2",
          name: "terminal",
          arguments: .object(["command": .string("pwd")]),
          status: .running,
          output: "/tmp"
        )
    )

    #expect(
      resolveCommittedToolCall(
        id: "tc_3",
        name: "read_file",
        arguments: .object(["path": .string("a.txt")]),
        toolResults: persistedResults,
        liveToolsById: liveById
      )
        == ResolvedToolCall(
          id: "tc_3",
          name: "read_file",
          arguments: .object(["path": .string("a.txt")]),
          status: .done,
          output: "hi"
        )
    )

    #expect(
      resolveCommittedToolCall(
        id: "tc_4",
        name: "read_file",
        arguments: .object(["path": .string("b.txt")]),
        toolResults: persistedResults,
        liveToolsById: liveById
      )
        == ResolvedToolCall(
          id: "tc_4",
          name: "read_file",
          arguments: .object(["path": .string("b.txt")]),
          status: .pending,
          output: ""
        )
    )
  }

  @Test("Summarizes native and MCP tool calls and formats tool body")
  func summarizesAndFormatsToolMetadata() {
    #expect(
      summarizeToolCall(name: "terminal", arguments: .object(["command": .string("ls -la")]))
        == "Ran ls -la"
    )
    #expect(
      summarizeToolCall(name: "mcp__bladebro__open_url", arguments: .object([:]))
        == "MCP bladebro · open_url"
    )
    #expect(formatToolBody(arguments: .object([:]), output: "hello") == "Output:\nhello")
  }

  @Test("Groups sequential tool-calling assistant turns and merges live uncommitted tools")
  func groupsSequentialToolCallsInTimeline() {
    let messages = [
      makeMessage(id: "m1", role: .user, parts: [.text("plan routine")]),
      makeMessage(
        id: "m2",
        role: .assistant,
        parts: [
          .thinking("checking workouts"),
          .toolCall(
            id: "tc_1",
            name: "read_file",
            arguments: .object(["path": .string("training/november-workouts.csv")])
          )
        ]
      ),
      makeMessage(
        id: "m3",
        role: .tool,
        parts: [.toolResult(toolCallId: "tc_1", content: "csv", isError: false)]
      ),
      makeMessage(
        id: "m4",
        role: .assistant,
        parts: [
          .toolCall(id: "tc_2", name: "mcp__google_calendar__list", arguments: .object([:]))
        ]
      ),
      makeMessage(
        id: "m5",
        role: .tool,
        parts: [.toolResult(toolCallId: "tc_2", content: "events", isError: false)]
      ),
      makeMessage(id: "m6", role: .assistant, parts: [.text("Here is your plan.")])
    ]

    let result = buildChatTimeline(messages: messages)
    #expect(result.items.count == 3)
    #expect(result.items[0].id == "m1")
    #expect(result.items[1].id == "tool-group-tc_1")
    #expect(result.items[2].id == "m6")
    if case .toolGroup(_, let steps, let toolCount, let lastMessageId) = result.items[1] {
      #expect(toolCount == 2)
      #expect(lastMessageId == "m4")
      #expect(steps.count == 3)
    } else {
      Issue.record("Expected toolGroup at index 1")
    }
  }

  @Test("Appends live uncommitted tools to open trailing tool group")
  func appendsLiveToolsToTrailingGroup() {
    let messages = [
      makeMessage(
        id: "m1",
        role: .assistant,
        parts: [.toolCall(id: "tc_1", name: "read_file", arguments: .object([:]))]
      )
    ]
    let live = [
      LiveToolCall(
        id: "tc_2",
        name: "web_search",
        arguments: .object(["query": .string("running plan")]),
        output: "",
        status: .running
      )
    ]

    let result = buildChatTimeline(
      messages: messages,
      liveUncommittedTools: live,
      includeLiveTools: true
    )
    #expect(result.consumedLiveTools == true)
    #expect(result.items.count == 1)
    if case .toolGroup(let id, _, let toolCount, _) = result.items[0] {
      #expect(id == "tool-group-tc_1")
      #expect(toolCount == 2)
    } else {
      Issue.record("Expected merged toolGroup")
    }
  }

  @Test("Summarizes tool groups and splits tool display parts")
  func summarizesToolGroupsAndDisplayParts() {
    #expect(
      summarizeToolGroupNames(["read_file", "mcp__gcal__list", "mcp__gcal__schedule"])
        == "Read a file and made 2 tool calls"
    )
    #expect(summarizeToolGroupNames(["read_file", "read_file"]) == "Read 2 files")
    #expect(summarizeToolGroupNames(["mcp__a__x", "mcp__b__y"]) == "Used 2 tools")
    #expect(summarizeToolGroupNames(["read_file", "write_file", "terminal"]) == "Used 3 tools")

    let readParts = toolDisplayParts(
      name: "read_file",
      arguments: .object(["path": .string("training/november-workouts.csv")])
    )
    #expect(readParts == ToolDisplayParts(action: "Read file", detail: "training/november-workouts.csv"))

    let mcpParts = toolDisplayParts(
      name: "mcp__google_calendar__list_events",
      arguments: .object(["range": .string("next week")])
    )
    #expect(mcpParts.action == "Google calendar")
    #expect(mcpParts.detail == "list events · next week")
  }
}
