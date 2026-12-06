import type { z } from "zod";
import { formatZodError, type FormErrors, type SubmitHandler } from "./form";

/**
 * A zod-backed form: `bind:value={form.form.name}`, `use:form.enhance` on the
 * form, and `form.errors.name` / `form.errors._form` under the inputs.
 */
export function createForm<S extends z.ZodObject<z.ZodRawShape>>(
  schema: S,
  initialData: z.infer<S>,
  options: { onSubmit?: SubmitHandler<z.infer<S>> } = {},
) {
  type Values = z.infer<S>;
  type Key = keyof Values;

  let form = $state<Values>({ ...initialData });
  let errors = $state<FormErrors<Values>>({});
  let touched = $state<Partial<Record<Key, boolean>>>({});
  let submitting = $state(false);
  let message = $state<string | undefined>();

  const isValid = $derived(Object.values(errors).every((entry) => !entry));

  async function validateAll(): Promise<boolean> {
    const result = await schema.safeParseAsync(form);
    if (!result.success) {
      errors = formatZodError<Values>(result.error);
      return false;
    }
    errors = {};
    form = { ...result.data };
    return true;
  }

  async function validateField(key: Key): Promise<void> {
    touched[key] = true;
    const field = (schema.shape as Record<string, z.ZodType>)[key as string];
    if (!field) return;
    const result = await field.safeParseAsync(form[key]);
    (errors as Record<string, string | undefined>)[key as string] = result.success
      ? undefined
      : result.error.issues[0]?.message;
  }

  function reset(): void {
    form = { ...initialData };
    errors = {};
    touched = {};
    message = undefined;
  }

  function setError(key: Key | "_form", msg: string): void {
    (errors as Record<string, string>)[key as string] = msg;
  }

  /** Svelte action for `<form use:form.enhance>`: validate, then hand the values on. */
  function enhance(node: HTMLFormElement) {
    async function handle(event: SubmitEvent) {
      event.preventDefault();
      for (const key of Object.keys(form) as Key[]) touched[key] = true;
      if (!(await validateAll())) return;
      if (!options.onSubmit) return;
      submitting = true;
      try {
        const result = await options.onSubmit(form);
        if (result) {
          errors = result.success ? {} : ((result.errors ?? {}) as FormErrors<Values>);
          message = result.message;
        }
      } finally {
        submitting = false;
      }
    }
    node.addEventListener("submit", handle);
    return { destroy: () => node.removeEventListener("submit", handle) };
  }

  return {
    get form() {
      return form;
    },
    set form(value: Values) {
      form = value;
    },
    get errors() {
      return errors;
    },
    get touched() {
      return touched;
    },
    get submitting() {
      return submitting;
    },
    get message() {
      return message;
    },
    get isValid() {
      return isValid;
    },
    validateAll,
    validateField,
    reset,
    setError,
    enhance,
  };
}
