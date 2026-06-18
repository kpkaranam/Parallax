import { useCallback, useEffect, useRef, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { postDiscover, getDiscovery } from '../api/client'
import type { DiscoverRequest, DiscoveryStatus } from '../model/types'

const POLL_MS = 1000

export function useDiscovery() {
  const qc = useQueryClient()
  // A fresh object per run so the polling effect re-fires on every start, even
  // if the backend were ever to reuse a run id.
  const [run, setRun] = useState<{ id: string } | null>(null)
  const [status, setStatus] = useState<DiscoveryStatus | null>(null)
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null)

  const isPolling = status?.state === 'running'

  const start = useCallback(async (req: DiscoverRequest) => {
    setStatus({ state: 'running' })
    try {
      const accepted = await postDiscover(req)
      setRun({ id: accepted.run_id })
      return accepted
    } catch (e) {
      setStatus({ state: 'failed', error: e instanceof Error ? e.message : 'discovery failed to start' })
      return null
    }
  }, [])

  useEffect(() => {
    if (!run) return
    let cancelled = false
    const tick = async () => {
      try {
        const s = await getDiscovery(run.id)
        if (cancelled) return
        setStatus(s)
        if (s.state === 'completed') {
          qc.invalidateQueries({ queryKey: ['graph'] })
          return
        }
        if (s.state === 'failed') return
        timer.current = setTimeout(tick, POLL_MS)
      } catch {
        if (!cancelled) setStatus({ state: 'failed', error: 'status poll failed' })
      }
    }
    void tick()
    return () => { cancelled = true; if (timer.current) clearTimeout(timer.current) }
  }, [run, qc])

  return { start, status, run, isPolling }
}
