import { useMutation } from '@tanstack/react-query'
import { postSimulate } from '../api/client'
import type { SimulationInput, SimulationResult } from '../model/types'

export function useSimulation() {
  const m = useMutation<SimulationResult, Error, SimulationInput>({ mutationFn: postSimulate })
  return { run: m.mutate, result: m.data, isPending: m.isPending, error: m.error, reset: m.reset }
}
