import type { Severity } from '../model/types'

export function severityColor(s: Severity): string {
  return `var(--sev-${s.replaceAll('_', '-')})`
}

export function severityLabel(s: Severity): string {
  return s === 'at_risk' ? 'at risk' : s
}
