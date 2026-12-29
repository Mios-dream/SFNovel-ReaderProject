<script setup lang="ts">
withDefaults(
  defineProps<{
    label: string;
    variant?: "soft" | "plain";
    size?: "sm" | "md";
    active?: boolean;
  }>(),
  { variant: "soft", size: "md", active: false },
);
</script>

<template>
  <button
    class="ui-icon-button"
    :class="[
      `ui-icon-button--${variant}`,
      `ui-icon-button--${size}`,
      { 'ui-icon-button--active': active },
    ]"
    type="button"
    :title="label"
    :aria-label="label"
  >
    <slot />
  </button>
</template>

<style scoped>
.ui-icon-button {
  display: inline-grid;
  width: 40px;
  height: 40px;
  flex: none;
  padding: 0;
  border: 0;
  border-radius: 50%;
  place-items: center;
  transition:
    color var(--duration-fast) var(--ease-out),
    background-color var(--duration-fast) var(--ease-out),
    border-color var(--duration-fast) var(--ease-out),
    transform var(--duration-fast) var(--ease-out);
}
.ui-icon-button--sm {
  width: 32px;
  height: 32px;
}
.ui-icon-button--soft {
  color: var(--gray-11);
  background: var(--gray-3);
}
.ui-icon-button--soft:hover:not(:disabled) {
  color: var(--brand-11);
  background: var(--brand-4);
}
.ui-icon-button--plain {
  color: var(--gray-11);
  background: transparent;
}
.ui-icon-button--plain:hover:not(:disabled) {
  color: var(--brand-11);
  background: var(--brand-4);
}
.ui-icon-button--active,
.ui-icon-button--active:hover:not(:disabled) {
  color: var(--on-brand);
  background: var(--brand-9);
}
.ui-icon-button:active:not(:disabled) {
  transform: scale(0.94);
}
.ui-icon-button:focus-visible {
  outline: 2px solid var(--brand-9);
  outline-offset: 2px;
}
.ui-icon-button:disabled {
  cursor: not-allowed;
  opacity: 0.45;
}
@media (prefers-reduced-motion: reduce) {
  .ui-icon-button {
    transition: none;
  }
}
</style>
