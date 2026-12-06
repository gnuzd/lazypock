export type ToastKind = "info" | "error";

export type Toast = { id: number; message: string; kind: ToastKind };

class ToastManager {
  items = $state<Toast[]>([]);
  #next = 0;

  /** Shows a toast for `timeout` ms; 0 keeps it until dismissed. */
  show(message: string, kind: ToastKind = "info", timeout = 3800): number {
    const id = ++this.#next;
    this.items.push({ id, message, kind });
    if (timeout > 0) setTimeout(() => this.dismiss(id), timeout);
    return id;
  }

  success(message: string): number {
    return this.show(message);
  }

  error(message: string): number {
    return this.show(message, "error");
  }

  dismiss(id?: number) {
    this.items = id === undefined ? [] : this.items.filter((toast) => toast.id !== id);
  }
}

export const toast = new ToastManager();
