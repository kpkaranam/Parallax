import { describe, it, expect } from 'vitest'
import { categoryOf, displayNameOf, descriptionOf, setCanonicalRegistry } from './categories'

describe('canonical registry cache', () => {
  it('falls back to the static map before the registry loads', () => {
    expect(categoryOf('relational_db')).toBe('data')
    expect(displayNameOf('relational_db')).toBe('relational_db') // raw id fallback
    expect(descriptionOf('relational_db')).toBeUndefined()
  })
  it('uses fetched metadata after setCanonicalRegistry', () => {
    setCanonicalRegistry([
      { id: 'relational_db', display_name: 'Relational Database', category: 'data', description: 'SQL db.' },
    ])
    expect(displayNameOf('relational_db')).toBe('Relational Database')
    expect(descriptionOf('relational_db')).toBe('SQL db.')
    expect(categoryOf('relational_db')).toBe('data')
  })
})
