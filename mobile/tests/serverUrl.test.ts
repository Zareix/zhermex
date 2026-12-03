import { describe, expect, test } from 'bun:test'
import { isInsecureServerUrl, normalizeServerUrl } from '../src/lib/serverUrl'

describe('normalizeServerUrl', () => {
  test('keeps schemes, trims slashes, defaults to localhost', () => {
    expect(normalizeServerUrl('https://zhermex.example.com/')).toBe('https://zhermex.example.com')
    expect(normalizeServerUrl(' zhermex.example.com ')).toBe('http://zhermex.example.com')
    expect(normalizeServerUrl('   ')).toBe('http://localhost:8787')
  })
})

describe('isInsecureServerUrl', () => {
  test('flags plain HTTP outside loopback only', () => {
    expect(isInsecureServerUrl('http://zhermex.example.com')).toBe(true)
    expect(isInsecureServerUrl('http://192.168.1.20:8787')).toBe(true)
    expect(isInsecureServerUrl('zhermex.example.com')).toBe(true)
    expect(isInsecureServerUrl('http://localhost:8787')).toBe(false)
    expect(isInsecureServerUrl('http://127.0.0.1:8787')).toBe(false)
    expect(isInsecureServerUrl('http://[::1]:8787')).toBe(false)
    expect(isInsecureServerUrl('https://zhermex.example.com')).toBe(false)
    expect(isInsecureServerUrl('https://localhost:8787')).toBe(false)
  })
})
