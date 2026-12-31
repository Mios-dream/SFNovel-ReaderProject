<script setup lang="ts">
/**
 * 通用对话框外壳：基于 `ModalShell` 统一标题栏、说明、内容区、底部操作区与无障碍语义。
 */
import { useId } from "vue";
import { X } from "@lucide/vue";
import ModalShell from "./ModalShell.vue";
import IconButton from "./ui/IconButton.vue";

const props = withDefaults(
  defineProps<{
    open: boolean;
    title: string;
    description?: string;
    align?: "center" | "sheet";
    width?: "sm" | "md" | "lg";
    tone?: "default" | "danger";
    /** 透传到弹窗根节点的主题作用域。 */
    theme?: "dark";
    /** 进行中的任务不允许关闭：关闭按钮、遮罩、返回键都失效。 */
    closeDisabled?: boolean;
  }>(),
  { align: "center", width: "sm", tone: "default", closeDisabled: false },
);
const emit = defineEmits<{ close: [] }>();
const titleId = useId();
const descriptionId = useId();

/** 在未被禁用关闭时向父级派发关闭事件。 */
function close() {
  if (!props.closeDisabled) emit("close");
}
</script>

<template>
  <ModalShell :open="open" :align="align" :theme="theme" @close="close">
    <section
      class="ui-dialog glass"
      :class="[
        `ui-dialog--${width}`,
        `ui-dialog--${align}`,
        { 'ui-dialog--dark': theme === 'dark' },
      ]"
      role="dialog"
      aria-modal="true"
      :aria-labelledby="titleId"
      :aria-describedby="description ? descriptionId : undefined"
    >
      <header class="ui-dialog-header">
        <div
          class="ui-dialog-titlebar"
          :class="{
            'ui-dialog-titlebar--stacked': Boolean(description && $slots.icon),
          }"
        >
          <span
            v-if="$slots.icon"
            class="ui-dialog-icon"
            :class="{ 'ui-dialog-icon--danger': tone === 'danger' }"
          >
            <slot name="icon" />
          </span>
          <h2 :id="titleId">{{ title }}</h2>
          <IconButton
            class="ui-dialog-close"
            label="关闭"
            size="sm"
            :disabled="closeDisabled"
            @click="close"
          >
            <X :size="16" />
          </IconButton>
        </div>
        <p v-if="description" :id="descriptionId">{{ description }}</p>
        <slot name="header" />
      </header>
      <div v-if="$slots.default" class="ui-dialog-body"><slot /></div>
      <footer v-if="$slots.actions" class="ui-dialog-actions">
        <slot name="actions" />
      </footer>
    </section>
  </ModalShell>
</template>

<style scoped>
.ui-dialog {
  position: relative;
  display: flex;
  flex-direction: column;
  width: min(400px, 100%);
  max-height: calc(100dvh - 36px);
  overflow: hidden;
  border-radius: var(--radius-xl);
}
.ui-dialog--md {
  width: min(460px, 100%);
}
.ui-dialog--lg {
  width: min(680px, 100%);
}
.ui-dialog-header {
  flex: none;
  padding: 24px;
}
.ui-dialog-titlebar {
  display: flex;
  align-items: center;
  gap: 12px;
}
.ui-dialog-titlebar--stacked {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: start;
  row-gap: 14px;
}
.ui-dialog-titlebar--stacked .ui-dialog-icon {
  grid-column: 1;
  grid-row: 1;
}
.ui-dialog-titlebar--stacked .ui-dialog-close {
  grid-column: 2;
  grid-row: 1;
}
.ui-dialog-titlebar--stacked h2 {
  grid-column: 1 / -1;
  grid-row: 2;
}
.ui-dialog-icon {
  display: grid;
  width: 40px;
  height: 40px;
  flex: none;
  border-radius: var(--radius-md);
  color: var(--brand-10);
  background: var(--brand-4);
  place-items: center;
}
.ui-dialog-icon--danger {
  color: var(--danger-11);
  background: var(--danger-3);
}
h2 {
  min-width: 0;
  flex: 1 1 auto;
  margin: 0;
  color: #69453d;
  font-family: KaTongFont, "Microsoft YaHei", sans-serif;
  font-size: 20px;
  line-height: 1.3;
}
.ui-dialog--dark h2 {
  color: var(--gray-12);
}
.ui-dialog-header p {
  margin: 6px 0 0;
  color: var(--gray-11);
  font-size: 13px;
  line-height: 1.6;
}
.ui-dialog-body {
  min-height: 0;
  flex: 1 1 auto;
  margin-top: -8px;
  padding: 2px 24px 24px;
  overflow-y: auto;
  overscroll-behavior: contain;
}
.ui-dialog-body:empty {
  display: none;
}
.ui-dialog-actions {
  display: flex;
  flex: none;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: 8px;
  padding: 0 24px 24px;
}
@media (max-width: 680px) {
  .ui-dialog {
    max-height: calc(100dvh - 20px);
    border-radius: 20px;
  }
  .ui-dialog-header {
    padding: 20px;
  }
  .ui-dialog-titlebar {
    gap: 10px;
  }
  .ui-dialog-titlebar--stacked {
    row-gap: 10px;
  }
  .ui-dialog-icon {
    width: 36px;
    height: 36px;
    border-radius: 10px;
  }
  .ui-dialog-body {
    margin-top: -6px;
    padding: 2px 20px 20px;
  }
  .ui-dialog-actions {
    padding: 0 20px 20px;
  }
}
@media (max-width: 600px) {
  .ui-dialog--sheet {
    width: 100%;
    max-height: calc(100dvh - 24px);
    padding-bottom: env(safe-area-inset-bottom, 0px);
    border-right: 0;
    border-bottom: 0;
    border-left: 0;
    border-radius: var(--radius-xl) var(--radius-xl) 0 0;
  }
}
</style>
