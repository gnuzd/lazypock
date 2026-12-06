import type { Component } from "svelte";

export type DrawerSize = "sm" | "md" | "lg" | "xl" | "full";
export type DrawerPosition = "left" | "right";

export type DrawerOptions = {
  title?: string;
  size?: DrawerSize;
  position?: DrawerPosition;
  dismissible?: boolean;
  flush?: boolean;
  props?: Record<string, unknown>;
  onDismiss?: () => void;
};

export type DrawerInstance = {
  id: string;
  // eslint-disable-next-line @typescript-eslint/no-explicit-any -- every drawer passes its own props
  component: Component<any>;
  options: Required<Pick<DrawerOptions, "size" | "position" | "dismissible">> & DrawerOptions;
};

class DrawerManager {
  instances = $state<DrawerInstance[]>([]);

  /** Opens `component` in a drawer; every drawer component receives `onClose`. */
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  open(component: Component<any>, options: DrawerOptions = {}): string {
    const id = Math.random().toString(36).substring(2, 9);
    this.instances.push({
      id,
      component,
      options: { size: "md", position: "right", dismissible: true, ...options },
    });
    return id;
  }

  close(id?: string) {
    const index = id === undefined ? this.instances.length - 1 : this.instances.findIndex((d) => d.id === id);
    if (index === -1) return;
    this.instances[index].options.onDismiss?.();
    this.instances.splice(index, 1);
  }

  closeAll() {
    [...this.instances].forEach((instance) => this.close(instance.id));
  }
}

export const drawer = new DrawerManager();
