import { useMemo } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { sessionsApi, type SessionAnnotation } from "@/lib/api/sessions";
import { toAnnotationMap } from "@/components/sessions/annotations";

export const sessionAnnotationsKey = ["sessions", "annotations"] as const;

/** AG-11: session pins, notes and tags with an optimistic save. */
export function useSessionAnnotations() {
  const queryClient = useQueryClient();
  const { data } = useQuery({
    queryKey: sessionAnnotationsKey,
    queryFn: sessionsApi.annotations,
    staleTime: 60_000,
  });
  const map = useMemo(() => toAnnotationMap(data ?? []), [data]);

  const mutation = useMutation({
    mutationFn: sessionsApi.setAnnotation,
    onMutate: async (next: SessionAnnotation) => {
      await queryClient.cancelQueries({ queryKey: sessionAnnotationsKey });
      const previous = queryClient.getQueryData<SessionAnnotation[]>(
        sessionAnnotationsKey,
      );
      queryClient.setQueryData<SessionAnnotation[]>(
        sessionAnnotationsKey,
        (current) => [
          ...(current ?? []).filter(
            (a) =>
              a.providerId !== next.providerId ||
              a.sessionId !== next.sessionId,
          ),
          next,
        ],
      );
      return { previous };
    },
    onError: (_e, _v, context) => {
      if (context?.previous) {
        queryClient.setQueryData(sessionAnnotationsKey, context.previous);
      }
    },
    onSettled: () =>
      queryClient.invalidateQueries({ queryKey: sessionAnnotationsKey }),
  });

  return { annotations: map, save: mutation.mutateAsync };
}
