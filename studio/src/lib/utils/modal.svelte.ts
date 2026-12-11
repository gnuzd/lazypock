import type { Component } from "svelte";

export type ModalSize = "sm" | "md" | "lg" | "xl" | "full";

export type ModalOptions = {
  title?: string;
  size?: ModalSize;
  dismissible?: boolean;
  /** No card around the content: for pictures and media that sit on the backdrop. */
  bare?: boolean;
  /** Leave the body padding off: the content brings its own edges. */
  flush?: boolean;
  props?: Record<string, unknown>;
  onDismiss?: () => void;
};

export type ModalInstance = {
  id: string;
  // eslint-disable-next-line @typescript-eslint/no-explicit-any -- every modal passes its own props
  component: Component<any>;
  options: Required<Pick<ModalOptions, "size" | "dismissible" | "bare">> & ModalOptions;
};

class ModalManager {
  instances = $state<ModalInstance[]>([]);

  /** Opens `component` in a modal; every modal component receives `onClose`. */
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  open(component: Component<any>, options: ModalOptions = {}): string {
    const id = Math.random().toString(36).substring(2, 9);
    this.instances.push({
      id,
      component,
      options: { size: "md", dismissible: true, bare: false, ...options },
    });
    return id;
  }

  close(id?: string) {
    const index =
      id === undefined ? this.instances.length - 1 : this.instances.findIndex((m) => m.id === id);
    if (index === -1) return;
    this.instances[index].options.onDismiss?.();
    this.instances.splice(index, 1);
  }

  closeAll() {
    [...this.instances].forEach((instance) => this.close(instance.id));
  }
}

export const modal = new ModalManager();
