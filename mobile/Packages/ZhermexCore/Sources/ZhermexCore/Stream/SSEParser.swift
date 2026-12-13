import Foundation

/// A single Server-Sent Events frame parsed from an event stream.
public struct SSEFrame: Sendable, Equatable {
  public let id: String?
  public let event: String?
  public let data: String
  public let retry: Int?

  public init(
    id: String? = nil,
    event: String? = nil,
    data: String,
    retry: Int? = nil
  ) {
    self.id = id
    self.event = event
    self.data = data
    self.retry = retry
  }
}

/// Decodes a JSON `SessionEvent` payload from an SSE frame's `data` field.
public func decodeSessionEvent(from data: String) -> SessionEvent? {
  guard !data.isEmpty, let jsonData = data.data(using: .utf8) else {
    return nil
  }
  return try? JSONDecoder().decode(SessionEvent.self, from: jsonData)
}

/// Incremental UTF-8 Server-Sent Events parser compliant with the WHATWG SSE framing rules.
///
/// Handles `\r\n`, `\n`, and `\r` line endings (including across chunk boundaries),
/// multi-line `data:` fields, `:` comments, `id:`, `event:`, `retry:`, blank-line
/// dispatch, and `flush()` at EOF.
public struct SSEParser: Sendable {
  public private(set) var lastEventId: String?

  private var byteBuffer = Data()
  private var pendingCR = false
  private var didCheckBOM = false

  private var currentId: String?
  private var currentEvent: String?
  private var currentRetry: Int?
  private var dataLines: [String] = []

  public init() {}

  /// Feed raw UTF-8 bytes into the parser and return any complete SSE frames.
  public mutating func feed(_ data: Data) -> [SSEFrame] {
    guard !data.isEmpty else { return [] }
    var frames: [SSEFrame] = []

    for byte in data {
      if pendingCR {
        pendingCR = false
        if byte == 0x0A {
          // Second byte of a `\r\n` sequence; already dispatched on `\r`.
          continue
        }
      }

      if byte == 0x0D || byte == 0x0A {
        let line = decodeCurrentLine()
        if let frame = processLine(line) {
          frames.append(frame)
        }
        if byte == 0x0D {
          pendingCR = true
        }
      } else {
        byteBuffer.append(byte)
      }
    }

    return frames
  }

  /// Feed a UTF-8 string chunk into the parser and return any complete SSE frames.
  public mutating func feed(_ string: String) -> [SSEFrame] {
    feed(Data(string.utf8))
  }

  /// Flush any pending line or frame at EOF.
  public mutating func flush() -> SSEFrame? {
    pendingCR = false
    if !byteBuffer.isEmpty {
      let trailingLine = decodeCurrentLine()
      if let frame = processLine(trailingLine) {
        return frame
      }
    }
    return dispatchFrame()
  }

  /// Convenience wrapper around `decodeSessionEvent(from:)`.
  public static func decodeSessionEvent(from data: String) -> SessionEvent? {
    ZhermexCore.decodeSessionEvent(from: data)
  }

  // MARK: - Line & Frame Parsing

  private mutating func decodeCurrentLine() -> String {
    if !didCheckBOM {
      didCheckBOM = true
      if byteBuffer.count >= 3,
        byteBuffer[byteBuffer.startIndex] == 0xEF,
        byteBuffer[byteBuffer.index(after: byteBuffer.startIndex)] == 0xBB,
        byteBuffer[byteBuffer.index(byteBuffer.startIndex, offsetBy: 2)] == 0xBF
      {
        byteBuffer.removeFirst(3)
      }
    }

    let line = String(decoding: byteBuffer, as: UTF8.self)
    byteBuffer.removeAll(keepingCapacity: true)
    return line
  }

  private mutating func processLine(_ line: String) -> SSEFrame? {
    if line.isEmpty {
      return dispatchFrame()
    }

    // Comment line (heartbeats / keep-alives).
    if line.hasPrefix(":") {
      return nil
    }

    let field: String
    let value: String
    if let colonIndex = line.firstIndex(of: ":") {
      field = String(line[..<colonIndex])
      let afterColon = line.index(after: colonIndex)
      if afterColon < line.endIndex, line[afterColon] == " " {
        value = String(line[line.index(after: afterColon)...])
      } else {
        value = String(line[afterColon...])
      }
    } else {
      field = line
      value = ""
    }

    switch field {
    case "data":
      dataLines.append(value)
    case "event":
      currentEvent = value
    case "id":
      if !value.contains("\0") {
        currentId = value
        lastEventId = value
      }
    case "retry":
      if !value.isEmpty,
        value.utf8.allSatisfy({ $0 >= 0x30 && $0 <= 0x39 }),
        let ms = Int(value)
      {
        currentRetry = ms
      }
    default:
      break
    }

    return nil
  }

  private mutating func dispatchFrame() -> SSEFrame? {
    defer {
      currentId = nil
      currentEvent = nil
      currentRetry = nil
      dataLines.removeAll(keepingCapacity: true)
    }

    guard !dataLines.isEmpty else { return nil }
    let payload = dataLines.joined(separator: "\n")
    guard !payload.isEmpty else { return nil }

    return SSEFrame(
      id: currentId,
      event: currentEvent,
      data: payload,
      retry: currentRetry
    )
  }
}
