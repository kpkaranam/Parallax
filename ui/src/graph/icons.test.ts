import { describe, it, expect } from 'vitest'
import { iconFor } from './icons'

describe('iconFor', () => {
  it('resolves a provider-specific icon distinct from aws', () => {
    const aws = iconFor('relational_db', 'aws')
    const gcp = iconFor('relational_db', 'gcp')
    expect(gcp).toBeTruthy()
    expect(gcp).not.toBe(aws)
    expect(gcp).toContain('gcp')
  })
  it('falls back to the aws icon for a provider without its own set', () => {
    expect(iconFor('relational_db', 'floci')).toBe(iconFor('relational_db', 'aws'))
  })
  it('returns a url for every provider', () => {
    for (const p of ['aws', 'gcp', 'azure', 'oci']) {
      expect(iconFor('virtual_machine', p).length).toBeGreaterThan(0)
    }
  })
})
