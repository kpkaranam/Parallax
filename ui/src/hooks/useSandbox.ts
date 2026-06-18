import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { getEmulatorStatus, postSandboxSeed, postMaterialize } from '../api/client'
import type { MaterializeRequest, MaterializationReport, SandboxReport } from '../model/types'

export function useEmulatorStatus() {
  return useQuery({ queryKey: ['emulator-status'], queryFn: getEmulatorStatus })
}

export function useSandboxSeed() {
  const qc = useQueryClient()
  const m = useMutation<SandboxReport, Error, void>({
    mutationFn: () => postSandboxSeed(),
    onSuccess: () => qc.invalidateQueries({ queryKey: ['graph'] }),
  })
  return { seed: m.mutate, report: m.data, isPending: m.isPending, error: m.error }
}

export function useMaterialize() {
  const m = useMutation<MaterializationReport, Error, MaterializeRequest>({ mutationFn: postMaterialize })
  return { materialize: m.mutateAsync, report: m.data, isPending: m.isPending, error: m.error, reset: m.reset }
}
