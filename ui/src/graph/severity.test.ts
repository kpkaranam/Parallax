import { describe, it, expect } from 'vitest'
import { severityColor, severityLabel } from './severity'

describe('severity', () => {
  it('maps each severity to its css token', () => {
    expect(severityColor('down')).toBe('var(--sev-down)')
    expect(severityColor('degraded')).toBe('var(--sev-degraded)')
    expect(severityColor('at_risk')).toBe('var(--sev-at-risk)')
  })
  it('gives a human label', () => {
    expect(severityLabel('at_risk')).toBe('at risk')
    expect(severityLabel('down')).toBe('down')
  })
})
