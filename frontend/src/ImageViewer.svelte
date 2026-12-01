<script lang="ts">
  import { onMount, tick } from 'svelte';
  import Icon from './Icon.svelte';
  import { anchoredScroll, shownSize, zoomText, zoomable, type Size, type ViewerMode } from './imageViewer';
  import { isolate } from './people';

  // A drawn timeline image at full size, above the whole window. It draws a
  // copy of the timeline's canvas, so nothing is fetched or decoded again.
  // The owner closes it when the timeline image goes away. When the image is
  // larger than the window, a click on it switches between full size and fit
  // to the window; the bar's button does the same from the keyboard. Escape
  // and the close button close it.
  let {
    source,
    name,
    onclose
  }: {
    // The timeline's drawn canvas. It is copied once, when the viewer opens.
    source: HTMLCanvasElement;
    // The sender's file name: untrusted, shown as isolated text only.
    name: string;
    onclose: () => void;
  } = $props();

  let dialog = $state<HTMLDialogElement | null>(null);
  let stage = $state<HTMLDivElement | null>(null);
  let picture = $state<HTMLDivElement | null>(null);
  let canvas = $state<HTMLCanvasElement | null>(null);
  let closeButton = $state<HTMLButtonElement | null>(null);
  let area = $state<Size>({ width: 0, height: 0 });
  let mode = $state<ViewerMode>('full');
  let open = true;

  const image = $derived({ width: source.width, height: source.height });
  const canZoom = $derived(zoomable(image, area));
  const shown = $derived(shownSize(image, area, mode));
  const label = $derived('Image: ' + isolate(name));

  function closed() {
    if (!open) return;
    open = false;
    onclose();
  }

  // The stage's outer size, scroll bars included, so it does not change when
  // full size adds scroll bars.
  function measure() {
    if (!stage) return;
    const width = stage.offsetWidth;
    const height = stage.offsetHeight;
    if (width !== area.width || height !== area.height) area = { width, height };
  }

  // After the next layout, scroll so that the point at (x, y) of the image,
  // as fractions of its size, is at (left, top) of the stage.
  async function anchor(x: number, y: number, left: number, top: number) {
    await tick();
    if (!stage || !picture) return;
    stage.scrollLeft = anchoredScroll(picture.offsetLeft, picture.offsetWidth, x, left);
    stage.scrollTop = anchoredScroll(picture.offsetTop, picture.offsetHeight, y, top);
  }

  function centre() {
    if (stage) void anchor(0.5, 0.5, stage.clientWidth / 2, stage.clientHeight / 2);
  }

  // A click on the picture keeps the clicked point under the pointer. The
  // bar's button and the keyboard zoom on the centre.
  function toggle(event?: MouseEvent) {
    if (!canZoom || !stage || !picture) return;
    if (mode === 'full') {
      mode = 'fit';
      return;
    }
    mode = 'full';
    if (!event || event.detail === 0) {
      centre();
      return;
    }
    const box = picture.getBoundingClientRect();
    const view = stage.getBoundingClientRect();
    void anchor(
      (event.clientX - box.left) / box.width,
      (event.clientY - box.top) / box.height,
      event.clientX - view.left,
      event.clientY - view.top
    );
  }

  onMount(() => {
    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const context = canvas?.getContext('2d');
    if (!context) {
      closed();
      return;
    }
    context.drawImage(source, 0, 0);
    dialog?.showModal();
    closeButton?.focus();
    measure();
    centre();
    const observer = new ResizeObserver(measure);
    if (stage) observer.observe(stage);
    return () => {
      open = false;
      observer.disconnect();
      dialog?.close();
      previous?.focus();
    };
  });
</script>

<!-- Escape cancels the dialog, which closes it; `close` tells the owner. -->
<dialog class="image-viewer" aria-label={label} bind:this={dialog} onclose={closed}>
  <header class="image-viewer-bar">
    <p class="image-viewer-name"><bdi>{name}</bdi></p>
    <p class="image-viewer-size">{image.width} × {image.height} · {zoomText(image, shown)}</p>
    {#if canZoom}
      <button type="button" class="secondary" onclick={() => toggle()}>
        {mode === 'full' ? 'Fit to window' : 'Full size'}
      </button>
    {/if}
    <button type="button" class="icon-button" aria-label="Close image" bind:this={closeButton} onclick={closed}>
      <Icon name="close" />
    </button>
  </header>
  <div class="image-viewer-stage" bind:this={stage}>
    <!-- The bar's button gives the same switch to the keyboard. -->
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
    <div
      class="image-viewer-picture"
      class:zoom-in={canZoom && mode === 'fit'}
      class:zoom-out={canZoom && mode === 'full'}
      role="img"
      aria-label={label}
      bind:this={picture}
      onclick={toggle}
    >
      <canvas
        bind:this={canvas}
        width={image.width}
        height={image.height}
        style:width="{shown.width}px"
        style:height="{shown.height}px"
        aria-hidden="true"
      ></canvas>
    </div>
  </div>
</dialog>
