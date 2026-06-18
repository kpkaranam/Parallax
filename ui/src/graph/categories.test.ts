import { describe, it, expect } from 'vitest'
import { categoryOf, tintOf, CANONICAL_TYPES } from './categories'

describe('categories', () => {
  it('classifies representative types', () => {
    expect(categoryOf('virtual_network')).toBe('network')
    expect(categoryOf('serverless_function')).toBe('compute')
    expect(categoryOf('relational_db')).toBe('data')
    expect(categoryOf('iam')).toBe('security')
    expect(categoryOf('monitoring')).toBe('observability')
  })

  it('returns a tint css var per category', () => {
    expect(tintOf('relational_db')).toBe('var(--cat-data)')
  })

  it('covers all 20 canonical types', () => {
    expect(CANONICAL_TYPES).toHaveLength(20)
    for (const t of CANONICAL_TYPES) expect(categoryOf(t)).toBeTruthy()
  })
})
