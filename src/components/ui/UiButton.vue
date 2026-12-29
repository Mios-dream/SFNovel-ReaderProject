<script setup lang="ts">
withDefaults(
  defineProps<{
    variant?: "primary" | "secondary" | "ghost" | "danger";
    block?: boolean;
    type?: "button" | "submit";
  }>(),
  { variant: "secondary", block: false, type: "button" },
);
</script>

<template>
  <button
    class="ui-button"
    :class="[`ui-button--${variant}`, { 'ui-button--block': block }]"
    :type="type"
  >
    <slot />
  </button>
</template>

<style scoped>
.ui-button {
  display: inline-flex;
  min-height: 40px;
  align-items: center;
  justify-content: center;
  gap: 6px;
  padding: 0 16px;
  border: 1px solid transparent;
  border-radius: var(--radius-md);
  font-size: 13px;
  font-weight: 600;
  line-height: 1;
  white-space: nowrap;
  transition:
    color var(--duration-fast) var(--ease-out),
    background-color var(--duration-fast) var(--ease-out),
    border-color var(--duration-fast) var(--ease-out),
    transform var(--duration-fast) var(--ease-out);
}
.ui-button--block {
  width: 100%;
}
.ui-button:active:not(:disabled) {
  transform: scale(0.97);
}
.ui-button:focus-visible {
  outline: 2px solid var(--brand-9);
  outline-offset: 2px;
}
.ui-button:disabled {
  cursor: not-allowed;
  opacity: 0.5;
}
.ui-button--primary {
  color: var(--on-brand);
  background: var(--brand-9);
  box-shadow: 0 6px 14px -6px color-mix(in srgb, var(--brand-10) 60%, transparent);
}
.ui-button--primary:hover:not(:disabled) {
  background: var(--brand-10);
}
.ui-button--secondary {
  border-color: var(--gray-6);
  color: var(--gray-11);
  background: var(--gray-1);
}
.ui-button--secondary:hover:not(:disabled) {
  border-color: var(--brand-7);
  color: var(--brand-11);
  background: var(--brand-2);
}
.ui-button--ghost {
  color: var(--brand-11);
  background: transparent;
}
.ui-button--ghost:hover:not(:disabled) {
  background: var(--brand-3);
}
.ui-button--danger {
  color: #fff;
  background: var(--danger-9);
}
.ui-button--danger:hover:not(:disabled) {
  background: var(--danger-10);
}
@media (prefers-reduced-motion: reduce) {
  .ui-button {
    transition: none;
  }
}
</style>
