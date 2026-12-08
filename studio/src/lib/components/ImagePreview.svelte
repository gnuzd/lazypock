<script lang="ts">
  import { fileSrc, type FileItem } from "$lib/api";

  let { file }: { file: FileItem; onClose: () => void } = $props();
</script>

<figure class="flex flex-col items-center gap-2">
  <img
    src={fileSrc(file.url)}
    alt={file.name}
    class="max-h-[80vh] max-w-[86vw] rounded-box object-contain shadow-2xl"
  />
  <figcaption class="rounded-field bg-black/40 px-2 py-1 text-[11px] text-white/85">
    {file.name}{file.width ? ` · ${file.width}×${file.height}` : ""}
  </figcaption>
</figure>
