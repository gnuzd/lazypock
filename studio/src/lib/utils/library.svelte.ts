import { api, type FileItem } from "$lib/api";

/** The library as a list: newest first, a page at a time, with an uploader. */
export function library(url: () => string) {
  let items = $state<FileItem[]>([]);
  let loading = $state(false);
  let uploading = $state(false);
  let done = $state(false);
  let error = $state("");
  let page = 0;
  let seq = 0;

  async function more() {
    const mine = ++seq;
    loading = true;
    error = "";
    try {
      const next = await api.listFiles(url(), page + 1);
      if (mine !== seq) return;
      items = page === 0 ? next.items : [...items, ...next.items];
      page = next.page;
      done = items.length >= next.totalItems;
    } catch (cause) {
      if (mine === seq) error = String(cause);
    } finally {
      if (mine === seq) loading = false;
    }
  }

  async function reload() {
    page = 0;
    done = false;
    await more();
  }

  async function upload(file: File) {
    uploading = true;
    error = "";
    try {
      const row = await api.uploadFile(url(), file);
      await reload();
      return row;
    } catch (cause) {
      error = String(cause);
      return null;
    } finally {
      uploading = false;
    }
  }

  /** Deletes one upload and drops it from the list; the caller reports failures. */
  async function remove(name: string) {
    await api.deleteFile(url(), name);
    items = items.filter((item) => item.name !== name);
  }

  return {
    get items() {
      return items;
    },
    get loading() {
      return loading;
    },
    get uploading() {
      return uploading;
    },
    get done() {
      return done;
    },
    get error() {
      return error;
    },
    more,
    reload,
    upload,
    remove,
  };
}
