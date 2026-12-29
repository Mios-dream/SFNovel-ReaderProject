<script setup lang="ts">
import { ChevronLeft } from "@lucide/vue";

withDefaults(
  defineProps<{
    variant?: "surface" | "overlay" | "hero";
    iconOnly?: boolean;
  }>(),
  { variant: "surface", iconOnly: false },
);
</script>

<template>
  <button
    class="ui-back-button"
    :class="[
      `ui-back-button--${variant}`,
      { 'ui-back-button--icon': iconOnly },
    ]"
    type="button"
  >
    <ChevronLeft :size="20" aria-hidden="true" />
    <span class="ui-back-button-label">返回</span>
  </button>
</template>

<style scoped>
.ui-back-button {
  display: inline-flex;
  min-height: 40px;
  flex: none;
  align-items: center;
  justify-content: center;
  gap: 2px;
  padding: 0 14px 0 8px;
  border: 0;
  border-radius: 999px;
  font-size: 13px;
  font-weight: 600;
  line-height: 1;
  transition:
    color var(--duration-fast) var(--ease-out),
    background-color var(--duration-fast) var(--ease-out),
    box-shadow var(--duration-fast) var(--ease-out),
    transform var(--duration-fast) var(--ease-out);
}
.ui-back-button--surface,
.ui-back-button--hero {
  color: var(--gray-11);
  background: rgba(255, 253, 251, 0.88);
  box-shadow:
    inset 0 0 0 1px var(--gray-5),
    0 1px 2px rgba(67, 48, 43, 0.06);
}
.ui-back-button--surface:hover:not(:disabled),
.ui-back-button--hero:hover:not(:disabled) {
  color: var(--brand-11);
  background: var(--brand-2);
  box-shadow:
    inset 0 0 0 1px var(--brand-6),
    0 1px 2px rgba(67, 48, 43, 0.06);
}
.ui-back-button--overlay {
  color: #fff;
  background: rgba(32, 24, 20, 0.36);
  box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.22);
  backdrop-filter: blur(12px);
}
.ui-back-button--overlay:hover:not(:disabled) {
  background: rgba(32, 24, 20, 0.5);
}
.ui-back-button:active:not(:disabled) {
  transform: scale(0.96);
}
.ui-back-button:focus-visible {
  outline: 2px solid var(--brand-9);
  outline-offset: 2px;
}
.ui-back-button--icon {
  width: 40px;
  padding: 0;
}
.ui-back-button--icon svg {
  margin-left: -2px;
}
.ui-back-button--icon .ui-back-button-label {
  position: absolute;
  width: 1px;
  height: 1px;
  overflow: hidden;
  clip: rect(0 0 0 0);
  white-space: nowrap;
}
@media (max-width: 900px) {
  .ui-back-button--hero {
    width: 44px;
    height: 44px;
    padding: 0;
    color: #fff;
    background: rgba(32, 24, 20, 0.4);
    box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.22);
    backdrop-filter: blur(12px);
  }
  .ui-back-button--hero:hover:not(:disabled) {
    color: #fff;
    background: rgba(32, 24, 20, 0.5);
    box-shadow: inset 0 0 0 1px rgba(255, 255, 255, 0.22);
  }
  .ui-back-button--hero svg {
    margin-left: -2px;
  }
  .ui-back-button--hero .ui-back-button-label {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
    white-space: nowrap;
  }
}
@media (prefers-reduced-motion: reduce) {
  .ui-back-button {
    transition: none;
  }
}
</style>
