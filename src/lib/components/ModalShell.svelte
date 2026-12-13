<script lang="ts">
  import type { Snippet } from "svelte";

  let {
    isOpen = false,
    onClose,
    ariaLabel = undefined,
    ariaLabelledby = undefined,
    backdropClass = "fixed inset-0 bg-black/60 backdrop-blur-xs z-50 flex items-center justify-center p-4",
    panelClass = "w-full max-w-2xl bg-surface border border-theme-default rounded-2xl shadow-2xl overflow-hidden flex flex-col max-h-[85vh]",
    closeOnBackdrop = true,
    closeOnEsc = true,
    onEscapeAttempt = undefined,
    onBackdropMouseDown = undefined,
    onBackdropClick = undefined,
    panelEl = $bindable<HTMLDivElement | null>(null),
    children,
  }: {
    isOpen: boolean;
    onClose: () => void;
    ariaLabel?: string;
    ariaLabelledby?: string;
    backdropClass?: string;
    panelClass?: string;
    closeOnBackdrop?: boolean;
    closeOnEsc?: boolean;
    onEscapeAttempt?: () => void;
    onBackdropMouseDown?: (e: MouseEvent) => void;
    onBackdropClick?: (e: MouseEvent) => void;
    panelEl?: HTMLDivElement | null;
    children: Snippet;
  } = $props();

  function handleWindowKeyDown(e: KeyboardEvent) {
    if (!isOpen || !closeOnEsc || e.key !== "Escape" || e.defaultPrevented) return;
    if (onEscapeAttempt) {
      onEscapeAttempt();
    } else {
      onClose();
    }
  }

  function handleBackdropClickInternal(e: MouseEvent) {
    if (onBackdropClick) {
      onBackdropClick(e);
      return;
    }
    if (closeOnBackdrop && e.target === e.currentTarget) {
      onClose();
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeyDown} />

{#if isOpen}
  <div
    class={backdropClass}
    onmousedown={onBackdropMouseDown}
    onclick={handleBackdropClickInternal}
    onkeydown={(e) => {
      if (e.key === "Escape" && closeOnEsc) {
        if (onEscapeAttempt) onEscapeAttempt();
        else onClose();
      }
    }}
    role="presentation"
  >
    <div
      bind:this={panelEl}
      class={panelClass}
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.stopPropagation()}
      role="dialog"
      aria-modal="true"
      aria-label={ariaLabel}
      aria-labelledby={ariaLabelledby}
      tabindex="-1"
    >
      {@render children()}
    </div>
  </div>
{/if}
