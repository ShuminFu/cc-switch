import { useCallback } from "react";
import {
  useFormContext,
  useWatch,
  type FieldPath,
  type FieldPathValue,
} from "react-hook-form";
import type { ProviderFormState } from "./formSchema";

type FormMetaPath = Extract<FieldPath<ProviderFormState>, `formMeta.${string}`>;

/**
 * REF-11: read / write one `formMeta` value of the surrounding
 * ProviderFormShell form, so field components take it from the form context
 * instead of a value + onChange prop pair.
 */
export function useFormMetaField<P extends FormMetaPath>(
  name: P,
  fallback: Exclude<FieldPathValue<ProviderFormState, P>, undefined>,
): [
  Exclude<FieldPathValue<ProviderFormState, P>, undefined>,
  (value: FieldPathValue<ProviderFormState, P>) => void,
] {
  const { control, setValue } = useFormContext<ProviderFormState>();
  const value = useWatch({ control, name });
  const set = useCallback(
    (next: FieldPathValue<ProviderFormState, P>) => setValue(name, next),
    [name, setValue],
  );
  return [value ?? fallback, set];
}
