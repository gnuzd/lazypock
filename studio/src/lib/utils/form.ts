import { z } from "zod";

export type FormErrors<T> = Partial<Record<keyof T, string>> & { _form?: string };

export type SubmitResult = {
  success: boolean;
  errors?: Partial<Record<string, string>> & { _form?: string };
  message?: string;
};

export type SubmitHandler<T> = (values: T) => Promise<SubmitResult | void> | SubmitResult | void;

/** First issue per field, plus the form-wide messages under `_form`. */
export function formatZodError<T>(error: z.ZodError): FormErrors<T> {
  const flat = z.flattenError(error) as {
    formErrors: string[];
    fieldErrors: Record<string, string[] | undefined>;
  };
  const out: FormErrors<T> = {};
  if (flat.formErrors.length > 0) out._form = flat.formErrors[0];
  for (const [key, messages] of Object.entries(flat.fieldErrors)) {
    if (messages?.[0]) (out as Record<string, string>)[key] = messages[0];
  }
  return out;
}
