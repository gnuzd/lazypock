import type { Collection } from "$lib/api";
import CollectionEditor from "$lib/components/CollectionEditor.svelte";
import { drawer } from "$lib/utils/drawer.svelte";

/** Create (`null`) or edit a collection in the right-hand drawer. */
export function editCollection(collection: Collection | null) {
  drawer.open(CollectionEditor, {
    size: "md",
    title: collection ? `Edit ${collection.name}` : "New collection",
    flush: true,
    props: { collection },
  });
}
