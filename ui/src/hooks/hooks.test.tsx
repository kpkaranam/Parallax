import { describe, it, expect, vi, afterEach, beforeEach } from 'vitest'
import { renderHook, waitFor, act } from '@testing-library/react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import React from 'react'
import * as api from '../api/client'
import { useGraph } from './useGraph'
import { useDiscovery } from './useDiscovery'

function wrapper() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  return ({ children }: { children: React.ReactNode }) => (
    <QueryClientProvider client={qc}>{children}</QueryClientProvider>
  )
}

afterEach(() => vi.restoreAllMocks())
beforeEach(() => vi.useRealTimers())

describe('useGraph', () => {
  it('loads the graph', async () => {
    vi.spyOn(api, 'getGraph').mockResolvedValue({ nodes: [], edges: [], org_nodes: [], account_edges: [] })
    const { result } = renderHook(() => useGraph(), { wrapper: wrapper() })
    await waitFor(() => expect(result.current.data).toBeDefined())
    expect(result.current.data!.nodes).toEqual([])
  })
})

describe('useDiscovery', () => {
  it('starts a run and polls to completion', async () => {
    vi.spyOn(api, 'postDiscover').mockResolvedValue({ run_id: 'r1', accounts_included: 1, total_discovered: 0, capped: false })
    const getDiscovery = vi.spyOn(api, 'getDiscovery')
      .mockResolvedValueOnce({ state: 'running' })
      .mockResolvedValue({ state: 'completed', report: {} })
    const { result } = renderHook(() => useDiscovery(), { wrapper: wrapper() })
    await act(async () => { await result.current.start({ accounts: [], region: 'us-east-1' }) })
    await waitFor(() => expect(result.current.status?.state).toBe('completed'), { timeout: 4000 })
    expect(getDiscovery).toHaveBeenCalledWith('r1')
  })

  it('invalidates the graph query when a run completes', async () => {
    vi.spyOn(api, 'postDiscover').mockResolvedValue({ run_id: 'r1', accounts_included: 1, total_discovered: 0, capped: false })
    vi.spyOn(api, 'getDiscovery').mockResolvedValue({ state: 'completed', report: {} })
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    const invalidate = vi.spyOn(qc, 'invalidateQueries')
    const wrap = ({ children }: { children: React.ReactNode }) => (
      <QueryClientProvider client={qc}>{children}</QueryClientProvider>
    )
    const { result } = renderHook(() => useDiscovery(), { wrapper: wrap })
    await act(async () => { await result.current.start({ accounts: [], region: 'us-east-1' }) })
    await waitFor(() => expect(invalidate).toHaveBeenCalledWith({ queryKey: ['graph'] }), { timeout: 4000 })
  })

  it('reports failed when starting the run throws', async () => {
    vi.spyOn(api, 'postDiscover').mockRejectedValue(new Error('boom'))
    const { result } = renderHook(() => useDiscovery(), { wrapper: wrapper() })
    await act(async () => { await result.current.start({ accounts: [], region: 'us-east-1' }) })
    await waitFor(() => expect(result.current.status?.state).toBe('failed'))
  })
})
