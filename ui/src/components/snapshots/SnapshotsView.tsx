import { useEffect, useMemo, useState } from 'react'
import type { GraphSnapshot } from '../../model/types'
import { useSnapshots } from '../../hooks/useSnapshots'
import { useDiff } from '../../hooks/useDiff'
import { SnapshotsList } from './SnapshotsList'
import { StaleBreakdown } from './StaleBreakdown'
import { DiffControls } from './DiffControls'
import { DiffList } from './DiffList'

interface Props { graph: GraphSnapshot; onHighlightStale: () => void; onViewDiffOnMap: (from: string, to: string) => void }

export function SnapshotsView({ graph, onHighlightStale, onViewDiffOnMap }: Props) {
  const { data, isLoading } = useSnapshots()
  const activeId = graph.nodes[0]?.snapshot_id
  const snaps = useMemo(() => data?.snapshots ?? [], [data])

  // default: To = newest, From = second-newest
  const [from, setFrom] = useState('')
  const [to, setTo] = useState('')
  useEffect(() => {
    if (snaps.length >= 2 && (!from || !to)) {
      setTo(snaps[0].snapshot_id)
      setFrom(snaps[1].snapshot_id)
    }
  }, [snaps, from, to])

  const diff = useDiff(from || null, to || null)

  return (
    <div style={{ flex: 1, overflowY: 'auto', padding: 16 }}>
      <h3 style={{ marginTop: 0 }}>Snapshots</h3>
      <StaleBreakdown graph={graph} onHighlightStale={onHighlightStale} />

      <h4 style={{ margin: '16px 0 8px' }}>Compare</h4>
      <DiffControls snapshots={snaps} from={from} to={to} onChange={(f, t) => { setFrom(f); setTo(t) }} />
      {diff.isError && <div style={{ fontSize: 12, color: 'var(--sev-down)' }}>Diff failed: {(diff.error as Error).message}</div>}
      {diff.data && <DiffList diff={diff.data} onViewOnMap={() => onViewDiffOnMap(from, to)} />}

      <h4 style={{ margin: '16px 0 8px' }}>History</h4>
      {isLoading ? <div style={{ color: 'var(--muted)', fontSize: 12 }}>Loading…</div>
        : <SnapshotsList snapshots={snaps} activeId={activeId} />}
    </div>
  )
}
