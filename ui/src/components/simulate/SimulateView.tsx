import { useMemo, useState } from 'react'
import type { CanonicalResource, GraphSnapshot, Severity } from '../../model/types'
import { TwinMap } from '../TwinMap'
import { useSimulation } from '../../hooks/useSimulation'
import { SimulatePanel } from './SimulatePanel'
import { ImpactedList } from './ImpactedList'
import { SeverityLegend } from './SeverityLegend'

interface Props { snapshot: GraphSnapshot }

export function SimulateView({ snapshot }: Props) {
  const { run, result, isPending, error, reset } = useSimulation()
  const [nodeHint, setNodeHint] = useState<string | undefined>(undefined)

  const severityById = useMemo<Record<string, Severity> | undefined>(() => {
    if (!result) return undefined
    const m: Record<string, Severity> = {}
    for (const r of result.impacted) m[r.native_id] = r.severity
    return m
  }, [result])

  const onSelect = (res: CanonicalResource) => setNodeHint(res.native_id)

  const clear = () => { reset(); setNodeHint(undefined) }

  return (
    <div style={{ display: 'flex', flex: 1, minWidth: 0 }}>
      <SimulatePanel
        nodeHint={nodeHint}
        isPending={isPending}
        onRun={run}
        onClear={clear}
        hasResult={!!result}
      />
      <div style={{ flex: 1, display: 'flex', flexDirection: 'column', minWidth: 0 }}>
        <div style={{ padding: '6px 12px', borderBottom: '1px solid var(--border)' }}><SeverityLegend /></div>
        {error && <div style={{ padding: 10, color: 'var(--sev-down)', fontSize: 12 }}>Simulation failed: {error.message}</div>}
        <TwinMap snapshot={snapshot} onSelect={onSelect} severityById={severityById} />
      </div>
      {result && <ImpactedList result={result} />}
    </div>
  )
}
