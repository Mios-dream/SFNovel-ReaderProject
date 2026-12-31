<script setup lang="ts">
/**
 * 全局轻提示宿主：按队列展示状态/告警通知，移动端保留充足关闭点击热区。
 */
import {
  CheckCircle2,
  CircleAlert,
  Info,
  TriangleAlert,
  X,
} from "@lucide/vue";
import { useToast, type ToastType } from "../composables/useToast";

const { toasts, dismissToast } = useToast();
const icons = {
  info: Info,
  success: CheckCircle2,
  warning: TriangleAlert,
  error: CircleAlert,
} satisfies Record<ToastType, typeof Info>;
</script>

<template>
  <div class="toast-host" aria-live="polite" aria-atomic="false">
    <TransitionGroup name="toast" tag="div" class="toast-list">
      <article
        v-for="toast in toasts"
        :key="toast.id"
        class="toast"
        :class="`toast--${toast.type}`"
        :role="toast.type === 'error' ? 'alert' : 'status'"
      >
        <span class="toast-icon" aria-hidden="true">
          <component :is="icons[toast.type]" :size="15" :stroke-width="2.2" />
        </span>
        <p class="toast-message">{{ toast.message }}</p>
        <button
          class="toast-dismiss"
          type="button"
          aria-label="关闭提示"
          title="关闭提示"
          @click="dismissToast(toast.id)"
        >
          <X :size="14" />
        </button>
      </article>
    </TransitionGroup>
  </div>
</template>

<style scoped>
.toast-host {
  position: fixed;
  top: max(18px, env(safe-area-inset-top));
  left: 50%;
  z-index: 1000;
  width: min(400px, calc(100vw - 32px));
  transform: translateX(-50%);
  pointer-events: none;
}

.toast-list {
  position: relative;
  display: grid;
  justify-items: center;
  gap: 8px;
}

.toast {
  --toast-accent: var(--brand-10);
  --toast-icon-background: var(--brand-3);
  display: grid;
  grid-template-columns: auto minmax(0, 1fr) auto;
  align-items: center;
  gap: 9px;
  width: fit-content;
  max-width: 100%;
  min-width: 0;
  padding: 8px;
  border: 1px solid var(--glass-border);
  border-radius: 22px;
  color: var(--gray-12);
  background: rgba(var(--glass-tint), 0.92);
  box-shadow:
    inset 0 1px 0 var(--glass-border),
    0 0 0 1px rgba(var(--glass-ink), 0.06),
    0 12px 30px -6px rgba(var(--glass-ink), 0.18),
    0 2px 6px rgba(var(--glass-ink), 0.06);
  backdrop-filter: blur(20px) saturate(1.2);
  pointer-events: auto;
}

.toast--success {
  --toast-accent: var(--success-11);
  --toast-icon-background: var(--success-3);
}

.toast--warning {
  --toast-accent: #b47620;
  --toast-icon-background: #fff4da;
}

.toast--error {
  --toast-accent: var(--danger-11);
  --toast-icon-background: var(--danger-3);
}

.toast-icon {
  display: inline-flex;
  width: 26px;
  height: 26px;
  align-items: center;
  justify-content: center;
  flex: 0 0 auto;
  border-radius: 999px;
  color: var(--toast-accent);
  background: var(--toast-icon-background);
}

.toast-message {
  min-width: 0;
  max-height: 4.2em;
  margin: 0;
  overflow: hidden;
  color: var(--gray-12);
  font-size: 13px;
  font-weight: 500;
  line-height: 1.4;
  overflow-wrap: anywhere;
}

.toast-dismiss {
  display: inline-flex;
  width: 26px;
  height: 26px;
  align-items: center;
  justify-content: center;
  flex: 0 0 auto;
  padding: 0;
  border: 0;
  border-radius: 999px;
  color: var(--gray-11);
  background: transparent;
  transition:
    color 140ms ease,
    background-color 140ms ease;
}

.toast-dismiss:hover {
  color: var(--gray-12);
  background: var(--gray-3);
}

.toast-dismiss:focus-visible {
  outline: 2px solid color-mix(in srgb, var(--brand-9) 60%, transparent);
  outline-offset: 1px;
}

.toast-enter-active {
  transition:
    opacity 220ms ease-out,
    transform 260ms linear(0, 0.36 14%, 0.78 34%, 0.97 56%, 1.02 74%, 1);
}

.toast-leave-active {
  position: absolute;
  right: 0;
  left: 0;
  margin: 0 auto;
  transition:
    opacity 180ms ease-in,
    transform 200ms ease-in;
}

.toast-move {
  transition: transform 220ms var(--ease-out);
}

.toast-enter-from {
  opacity: 0;
  transform: translateY(-10px) scale(0.96);
}

.toast-leave-to {
  opacity: 0;
  transform: translateY(-6px) scale(0.97);
}

@media (max-width: 760px) {
  .toast-host {
    top: auto;
    bottom: calc(88px + env(safe-area-inset-bottom));
    width: min(340px, calc(100vw - 28px));
  }

  .toast {
    gap: 8px;
    padding: 7px;
    border-radius: 19px;
    backdrop-filter: blur(16px) saturate(1.15);
  }

  .toast-icon {
    width: 22px;
    height: 22px;
  }

  .toast-icon :deep(svg) {
    width: 13px;
    height: 13px;
  }

  .toast-message {
    max-height: 2.8em;
    font-size: 12px;
  }

  .toast-dismiss {
    width: 32px;
    height: 32px;
  }

  .toast-dismiss :deep(svg) {
    width: 14px;
    height: 14px;
  }

  .toast-enter-from {
    opacity: 0;
    transform: translateY(10px) scale(0.96);
  }

  .toast-leave-to {
    opacity: 0;
    transform: translateY(6px) scale(0.97);
  }
}

@media (prefers-reduced-motion: reduce) {
  .toast-dismiss,
  .toast-enter-active,
  .toast-leave-active,
  .toast-move {
    transition: none;
  }
}
</style>
