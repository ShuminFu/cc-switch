import type { UseFormReturn } from "react-hook-form";
import { FormField, FormItem, FormMessage } from "@/components/ui/form";
import type { ProviderFormData } from "@/lib/schemas/provider";

/** Shows the form-level validation message for settingsConfig. */
export function SettingsConfigErrorField({
  form,
}: {
  form: UseFormReturn<ProviderFormData>;
}) {
  return (
    <FormField
      control={form.control}
      name="settingsConfig"
      render={() => (
        <FormItem className="space-y-0">
          <FormMessage />
        </FormItem>
      )}
    />
  );
}
