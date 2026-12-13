import Testing

@testable import ZhermexCore

@Suite("ServerURL")
struct ServerURLTests {
  @Test("Keeps schemes, trims trailing slashes, and defaults to localhost")
  func normalizeValues() {
    #expect(normalizeServerUrl("https://zhermex.example.com/") == "https://zhermex.example.com")
    #expect(normalizeServerUrl(" zhermex.example.com ") == "http://zhermex.example.com")
    #expect(normalizeServerUrl("   ") == "http://localhost:8787")
    #expect(ServerURL.normalize("http://localhost:8787///") == "http://localhost:8787")
  }

  @Test("Flags plain HTTP outside loopback only")
  func insecureServerUrlDetection() {
    #expect(isInsecureServerUrl("http://zhermex.example.com") == true)
    #expect(isInsecureServerUrl("http://192.168.1.20:8787") == true)
    #expect(isInsecureServerUrl("zhermex.example.com") == true)
    #expect(isInsecureServerUrl("http://localhost:8787") == false)
    #expect(isInsecureServerUrl("http://127.0.0.1:8787") == false)
    #expect(isInsecureServerUrl("http://[::1]:8787") == false)
    #expect(isInsecureServerUrl("https://zhermex.example.com") == false)
    #expect(isInsecureServerUrl("https://localhost:8787") == false)
  }
}
