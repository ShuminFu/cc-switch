import {
  useMutation,
  type DefaultError,
  type QueryClient,
  type UseMutationOptions,
  type UseMutationResult,
} from "@tanstack/react-query";

/**
 * `useMutation` with the app's error policy (CCS-1025).
 *
 * The global MutationCache toasts every failed mutation unless its meta is
 * silent. A mutation that passes its own `onError` reports the failure
 * itself, so it is made silent here; one without `onError` keeps the
 * global toast. Either way each failure shows exactly one toast.
 */
export function useAppMutation<
  TData = unknown,
  TError = DefaultError,
  TVariables = void,
  TContext = unknown,
>(
  options: UseMutationOptions<TData, TError, TVariables, TContext>,
  queryClient?: QueryClient,
): UseMutationResult<TData, TError, TVariables, TContext> {
  const meta = options.onError
    ? { ...options.meta, silent: true }
    : options.meta;
  return useMutation({ ...options, meta }, queryClient);
}
