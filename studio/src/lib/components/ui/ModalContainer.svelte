<script lang="ts">
  import { modal } from "$lib/utils/modal.svelte";
  import ModalWrapper from "./ModalWrapper.svelte";
</script>

{#each modal.instances as instance (instance.id)}
  {@const Comp = instance.component}
  {@const close = () => modal.close(instance.id)}

  <ModalWrapper
    open
    title={instance.options.title}
    size={instance.options.size}
    dismissible={instance.options.dismissible}
    bare={instance.options.bare}
    flush={instance.options.flush}
    onclose={close}
  >
    <Comp {...instance.options.props} onClose={close} />
  </ModalWrapper>
{/each}
