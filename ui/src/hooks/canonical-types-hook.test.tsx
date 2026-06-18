import { describe, it, expect, vi, afterEach } from 'vitest'
import { renderHook, waitFor } from '@testing-library/react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import React from 'react'
import * as api from '../api/client'
import { useCanonicalTypes } from './useCanonicalTypes'
import { displayNameOf } from '../graph/categories'

function wrapper() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  return ({ children }: { children: React.ReactNode }) => <QueryClientProvider client={qc}>{children}</QueryClientProvider>
}
afterEach(() => vi.restoreAllMocks())

describe('useCanonicalTypes', () => {
  it('populates the registry from the API', async () => {
    vi.spyOn(api, 'getCanonicalTypes').mockResolvedValue({
      types: [{ id: 'cdn', display_name: 'Content Delivery Network', category: 'network', description: 'CDN.' }],
    })
    const { result } = renderHook(() => useCanonicalTypes(), { wrapper: wrapper() })
    await waitFor(() => expect(result.current.data?.types?.length).toBe(1))
    await waitFor(() => expect(displayNameOf('cdn')).toBe('Content Delivery Network'))
  })
})
