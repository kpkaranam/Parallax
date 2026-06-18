import { describe, it, expect, vi, afterEach } from 'vitest'
import { renderHook, waitFor } from '@testing-library/react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import React from 'react'
import * as api from '../api/client'
import { useSnapshotResources } from './useSnapshotResources'
import { useDiff } from './useDiff'

function wrapper() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  return ({ children }: { children: React.ReactNode }) => <QueryClientProvider client={qc}>{children}</QueryClientProvider>
}
afterEach(() => vi.restoreAllMocks())

describe('useSnapshotResources', () => {
  it('does not fetch when id is null', () => {
    const spy = vi.spyOn(api, 'getSnapshotResources')
    const { result } = renderHook(() => useSnapshotResources(null), { wrapper: wrapper() })
    expect(result.current.fetchStatus).toBe('idle')
    expect(spy).not.toHaveBeenCalled()
  })
  it('fetches when id is set', async () => {
    vi.spyOn(api, 'getSnapshotResources').mockResolvedValue({ snapshot_id: 's1', discovered_at: 't', provenance: { covered_account_ids: [], skipped_account_ids: [] }, resources: [], edges: [] })
    const { result } = renderHook(() => useSnapshotResources('s1'), { wrapper: wrapper() })
    await waitFor(() => expect(result.current.data?.snapshot_id).toBe('s1'))
  })
})

describe('useDiff', () => {
  it('does not fetch when from===to', () => {
    const spy = vi.spyOn(api, 'getDiff')
    const { result } = renderHook(() => useDiff('s1', 's1'), { wrapper: wrapper() })
    expect(result.current.fetchStatus).toBe('idle')
    expect(spy).not.toHaveBeenCalled()
  })
  it('fetches a diff for distinct ids', async () => {
    vi.spyOn(api, 'getDiff').mockResolvedValue({ from: { snapshot_id: 's1', discovered_at: 't1', provenance: { covered_account_ids: [], skipped_account_ids: [] } }, to: { snapshot_id: 's2', discovered_at: 't2', provenance: { covered_account_ids: [], skipped_account_ids: [] } }, added: [], removed: [], changed: [], edges: { added: [], removed: [] } })
    const { result } = renderHook(() => useDiff('s1', 's2'), { wrapper: wrapper() })
    await waitFor(() => expect(result.current.data?.to.snapshot_id).toBe('s2'))
  })
})
