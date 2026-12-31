<script lang="ts">
/**
 * 弹窗外壳：遮罩、层级、进出场动画与全部交互都在这里定义，使用方只提供内容。
 *
 * - 遮罩颜色、模糊、内边距、z-index 全站统一，不接受外部传入
 * - 层经 `Teleport` 挂到 `body`：页面里带 `transform` / `filter` / `backdrop-filter`
 *   的容器会替换 `position: fixed` 的包含块，留在原地会让抽屉缩在容器内、四周露出缝隙
 * - 打开期间锁住页面滚动，关闭后原地恢复（按层计数，嵌套弹窗不会提前解锁）
 * - 滚轮与触摸在层内没有可滚动容器时不再落到背后页面；层内滚动到边界靠
 *   `[data-modal-layer] * { overscroll-behavior: contain }` 兜住惯性
 * - 每层在打开期间注册进全局返回栈，返回键/Esc 只关最上层
 * - Tab 焦点收在层内，关闭后焦点还给触发元素
 * - 只有按下与抬手都在遮罩上、且位移不超过 8px 才算点击遮罩
 *
 * 由 `open` 驱动挂载，进出场动画在组件内部完成，调用方不要再套 `<Transition>`。
 */

const FOCUSABLE =
  'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

/**
 * 已挂载的 DOM 层记录，末位是最上层。
 *
 * 除滚动锁计数与焦点环绕外，还保存每层关闭后的返回焦点，以便在弹窗切换时将
 * 返回焦点转交给上层弹窗，避免退场弹窗把焦点抢回背景触发按钮。
 */
type ModalLayerEntry = {
  element: HTMLElement;
  restoreFocus: HTMLElement | null;
};

const domLayers: ModalLayerEntry[] = [];
/** 递增打开序号，确保后打开的弹窗始终高于先打开的弹窗（即使 Teleport 顺序靠前）。 */
let nextLayerOrder = 0;

function syncPageLock() {
  document.documentElement.classList.toggle(
    "modal-open",
    domLayers.length > 0,
  );
}

function isScrollable(element: HTMLElement) {
  if (
    element.scrollHeight <= element.clientHeight + 1 &&
    element.scrollWidth <= element.clientWidth + 1
  ) {
    return false;
  }
  const style = getComputedStyle(element);
  return (
    (/(auto|scroll)/.test(style.overflowY) &&
      element.scrollHeight > element.clientHeight + 1) ||
    (/(auto|scroll)/.test(style.overflowX) &&
      element.scrollWidth > element.clientWidth + 1)
  );
}

/** 事件目标到遮罩之间是否存在能自行消费滚动的容器。 */
function consumesScroll(target: EventTarget | null, root: HTMLElement) {
  if (!(target instanceof Element) || !root.contains(target)) return false;
  let node: Element | null = target;
  while (node) {
    if (node instanceof HTMLElement && isScrollable(node)) return true;
    if (node === root) break;
    node = node.parentElement;
  }
  return false;
}
</script>

<script setup lang="ts">
import { nextTick, onBeforeUnmount, ref, watch } from "vue";
import { useBackLayer } from "../desk/backLayers";

const props = withDefaults(
  defineProps<{
    /** 打开状态由父级驱动，关闭时组件内部播放完退场动画再卸载。 */
    open: boolean;
    /**
     * 面板落点。只表达位置差异，样式与动画仍由组件统一提供：
     * `sheet` 桌面居中、窄屏贴底；`page` 桌面居中、窄屏占满视口作为独立页面；
     * `start` 左侧抽屉；`end` 右侧抽屉（窄屏贴底）；`bottom` 贴底抽屉。
     */
    align?: "center" | "sheet" | "page" | "start" | "end" | "bottom";
    /** 透传到 Teleport 根节点的主题作用域，让内部组件共享暗色 Token。 */
    theme?: "dark";
  }>(),
  { align: "center" },
);
const emit = defineEmits<{ close: [] }>();

/** 打开即入返回栈；关闭时立即出栈，退场动画期间不再占用一次返回。 */
useBackLayer(
  () => props.open,
  () => emit("close"),
);

const root = ref<HTMLElement | null>(null);
/** 当前弹窗的动态层级，打开或未退场前重开时递增，压过页面内既有弹窗。 */
const layerZIndex = ref(100);
/** 当前已挂到层栈上的元素，退场阶段仍需能摘掉监听。 */
let attached: HTMLElement | null = null;
let downOnBackdrop = false;
let downX = 0;
let downY = 0;

function onWheel(event: WheelEvent) {
  if (!root.value) return;
  if (!consumesScroll(event.target, root.value)) event.preventDefault();
}

function onTouchMove(event: TouchEvent) {
  if (!root.value) return;
  if (!consumesScroll(event.target, root.value)) event.preventDefault();
}

function onPointerDown(event: PointerEvent) {
  downOnBackdrop = event.target === root.value;
  downX = event.clientX;
  downY = event.clientY;
}

function onClick(event: MouseEvent) {
  if (!downOnBackdrop || event.target !== root.value) return;
  if (Math.hypot(event.clientX - downX, event.clientY - downY) > 8) return;
  emit("close");
}

/** Esc 由应用级返回入口统一处理；这里只负责最上层的焦点环绕。 */
function onKeydown(event: KeyboardEvent) {
  const element = root.value;
  if (!element || domLayers[domLayers.length - 1]?.element !== element) return;
  if (event.key !== "Tab") return;
  const items = Array.from(
    element.querySelectorAll<HTMLElement>(FOCUSABLE),
  ).filter((item) => item.getClientRects().length > 0);
  if (!items.length) {
    event.preventDefault();
    return;
  }
  const active = document.activeElement;
  const inside = active instanceof HTMLElement && element.contains(active);
  if (event.shiftKey) {
    if (!inside || active === items[0] || active === element) {
      event.preventDefault();
      items[items.length - 1].focus();
    }
    return;
  }
  if (!inside || active === items[items.length - 1]) {
    event.preventDefault();
    items[0].focus();
  }
}

/**
 * 将弹窗层挂入全局层栈并接管滚轮、触摸与焦点环绕。
 *
 * 若退场尚未结束就再次打开，会将该层移到栈顶并重新获取焦点。
 *
 * @param element 当前弹窗根节点。
 */
function attach(element: HTMLElement) {
  if (attached === element) {
    const existingIndex = domLayers.findIndex(
      (item) => item.element === element,
    );
    if (existingIndex >= 0 && existingIndex < domLayers.length - 1) {
      const [entry] = domLayers.splice(existingIndex, 1);
      domLayers.push(entry);
    }
    element.focus({ preventScroll: true });
    return;
  }
  detach();
  attached = element;
  const restoreFocus =
    document.activeElement instanceof HTMLElement
      ? document.activeElement
      : null;
  domLayers.push({ element, restoreFocus });
  syncPageLock();
  element.addEventListener("wheel", onWheel, { passive: false });
  element.addEventListener("touchmove", onTouchMove, { passive: false });
  document.addEventListener("keydown", onKeydown, true);
  element.focus({ preventScroll: true });
}

/**
 * 从全局层栈移除当前弹窗，并在合适的时机恢复焦点。
 *
 * 弹窗间切换（旧弹窗退场期间新弹窗已打开）时，把旧弹窗记录的返回焦点转交给
 * 新弹窗，避免旧弹窗退场结束后把焦点抢回背景触发按钮。
 */
function detach() {
  const element = attached;
  if (!element) return;
  attached = null;
  document.removeEventListener("keydown", onKeydown, true);
  element.removeEventListener("wheel", onWheel);
  element.removeEventListener("touchmove", onTouchMove);
  const index = domLayers.findIndex((item) => item.element === element);
  const wasTop = index === domLayers.length - 1;
  const entry = index >= 0 ? domLayers.splice(index, 1)[0] : undefined;
  const fallbackFocus = entry?.restoreFocus ?? null;
  for (const layer of domLayers) {
    if (
      layer.restoreFocus &&
      (element === layer.restoreFocus || element.contains(layer.restoreFocus))
    ) {
      layer.restoreFocus = fallbackFocus;
    }
  }
  syncPageLock();
  if (domLayers.length === 0) {
    nextLayerOrder = 0;
    if (fallbackFocus?.isConnected) {
      fallbackFocus.focus({ preventScroll: true });
    }
  } else if (wasTop) {
    const top = domLayers[domLayers.length - 1];
    if (fallbackFocus?.isConnected && top.element.contains(fallbackFocus)) {
      fallbackFocus.focus({ preventScroll: true });
    } else if (top.element.isConnected) {
      top.element.focus({ preventScroll: true });
    }
  }
}

/** 退场动画结束后才真正解除滚动锁与焦点限制。 */
function onAfterLeave() {
  if (!props.open) detach();
}

watch(
  () => props.open,
  async (open) => {
    if (!open) return;
    layerZIndex.value = 100 + ++nextLayerOrder;
    await nextTick();
    if (!props.open || !root.value) return;
    attach(root.value);
  },
  { immediate: true, flush: "post" },
);

onBeforeUnmount(detach);
</script>

<template>
  <Teleport to="body">
    <Transition name="modal-shell" appear @after-leave="onAfterLeave">
      <div
        v-if="open"
        ref="root"
        class="modal-shell"
        :class="`modal-shell--${align}`"
        :style="{ zIndex: layerZIndex }"
        :data-theme="theme"
        data-modal-layer
        tabindex="-1"
        @pointerdown="onPointerDown"
        @click="onClick"
      >
        <slot />
      </div>
    </Transition>
  </Teleport>
</template>

<style scoped>
/* 全站统一的遮罩：暖黑色 + 轻微背景虚化，与 glass 面板的暖色调一致。 */
.modal-shell {
  position: fixed;
  inset: 0;
  z-index: 100;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 18px;
  background: rgba(34, 25, 20, 0.34);
  backdrop-filter: blur(4px);
  outline: none;
}
@media (max-width: 680px) {
  .modal-shell {
    padding: 10px;
  }
}

/*
 * 抽屉类落点贴齐视口，内边距恒为 0。这组规则必须排在居中内边距与其窄屏
 * 覆盖之后：三者权重相同，靠源码顺序取胜，否则会被上面 10px 的覆盖撑出缝。
 */
.modal-shell--start,
.modal-shell--end,
.modal-shell--bottom {
  padding: 0;
}
.modal-shell--start {
  justify-content: flex-start;
}
.modal-shell--end {
  justify-content: flex-end;
}
.modal-shell--bottom {
  align-items: flex-end;
}

/* 设置、更新这类长内容在窄屏改成贴底部弹出。 */
@media (max-width: 600px) {
  .modal-shell--sheet {
    align-items: flex-end;
    padding: 0;
  }
}
/* 章节下载这类长列表在手机端切为独立全屏页。 */
@media (max-width: 760px) {
  .modal-shell.modal-shell--page {
    align-items: stretch;
    justify-content: stretch;
    padding: 0;
    background: transparent;
    backdrop-filter: none;
  }
}
/* 右侧面板在窄屏没有侧边空间，改成贴底部。 */
@media (max-width: 900px) {
  .modal-shell--end {
    align-items: flex-end;
  }
}

/*
 * 进出场节奏：
 * - 进场慢、出场快，出场曲线加速（ease-in），符合「打开是展开内容、关闭是让路」的心理模型
 * - 只动合成层属性（transform / opacity），不碰 layout
 * - 动画开始前声明 will-change，让层在首帧之前完成提升，否则提升动作本身要吃一帧
 * - 遮罩比面板先到位（200ms 对 260ms），面板落在一层已经变暗、变模糊的背景上
 *
 * 位移量由落点通过 `--modal-in-transform` / `--modal-out-transform` 给出，
 * 玻璃面板再把它覆盖成 `none`：背投模糊的采样区域随位移每帧变化，实测带位移会掉
 * 5%~13% 的帧，只留透明度则零丢帧（dpr 3、336×520 面板、120Hz）。
 */
.modal-shell-enter-active {
  animation: modal-scrim-in 250ms cubic-bezier(0.22, 0.68, 0.24, 1);
  will-change: opacity;
}
.modal-shell-leave-active {
  animation: modal-scrim-out 200ms cubic-bezier(0.4, 0, 1, 1);
  will-change: opacity;
}
.modal-shell-enter-active :deep(> *) {
  animation: modal-panel-in 250ms cubic-bezier(0.22, 0.72, 0.18, 1);
  will-change: transform, opacity;
}
.modal-shell-leave-active :deep(> *) {
  animation: modal-panel-out 200ms cubic-bezier(0.4, 0, 1, 1);
  will-change: transform, opacity;
}
/* 入场方向由落点决定，其余表现一致。
   抽屉与贴底面板整幅滑入：起始位置在视口外，光栅化发生在不可见的那几帧里，
   动画本身只剩合成，实测零丢帧；改成 28px 小位移反而会在可见区域首帧光栅，掉 3~5 帧。
   这类纯位移不叠加淡入，避免「边滑边亮」。 */
.modal-shell--start.modal-shell-enter-active :deep(> *) {
  --modal-in-opacity: 1;
  --modal-in-transform: translateX(-100%);
}
.modal-shell--start.modal-shell-leave-active :deep(> *) {
  --modal-out-opacity: 1;
  --modal-out-transform: translateX(-100%);
}
.modal-shell--end.modal-shell-enter-active :deep(> *) {
  --modal-in-opacity: 1;
  --modal-in-transform: translateX(100%);
}
.modal-shell--end.modal-shell-leave-active :deep(> *) {
  --modal-out-opacity: 1;
  --modal-out-transform: translateX(100%);
}
.modal-shell--bottom.modal-shell-enter-active :deep(> *) {
  --modal-in-opacity: 1;
  --modal-in-transform: translateY(100%);
}
.modal-shell--bottom.modal-shell-leave-active :deep(> *) {
  --modal-out-opacity: 1;
  --modal-out-transform: translateY(100%);
}
/* 玻璃面板退化成纯淡入淡出，必须排在方向规则之后：权重相同，靠顺序取胜。 */
.modal-shell.modal-shell-enter-active :deep(> .glass) {
  --modal-in-opacity: 0;
  --modal-in-transform: none;
}
.modal-shell.modal-shell-leave-active :deep(> .glass) {
  --modal-out-opacity: 0;
  --modal-out-transform: none;
}
/* 窄屏下右侧抽屉改成贴底、长弹窗（sheet）改成贴底：都走整幅上滑。 */
@media (max-width: 900px) {
  .modal-shell--end.modal-shell-enter-active :deep(> *) {
    --modal-in-transform: translateY(100%);
  }
  .modal-shell--end.modal-shell-leave-active :deep(> *) {
    --modal-out-transform: translateY(100%);
  }
  .modal-shell.modal-shell--end.modal-shell-enter-active :deep(> .glass) {
    --modal-in-opacity: 0;
    --modal-in-transform: none;
  }
  .modal-shell.modal-shell--end.modal-shell-leave-active :deep(> .glass) {
    --modal-out-opacity: 0;
    --modal-out-transform: none;
  }
}
@media (max-width: 760px) {
  /* 使用等长占位动画，避免 Vue Transition 按 0ms 提前中止子面板水平滑入/滑出。 */
  .modal-shell--page.modal-shell-enter-active {
    animation: modal-page-hold 250ms linear;
  }
  .modal-shell--page.modal-shell-leave-active {
    animation: modal-page-hold 200ms linear;
  }
  .modal-shell.modal-shell--page.modal-shell-enter-active :deep(> *),
  .modal-shell.modal-shell--page.modal-shell-enter-active :deep(> .glass) {
    --modal-in-opacity: 1;
    --modal-in-transform: translateX(100%);
    animation-duration: 250ms;
    animation-timing-function: cubic-bezier(0.22, 1, 0.36, 1);
  }
  .modal-shell.modal-shell--page.modal-shell-leave-active :deep(> *),
  .modal-shell.modal-shell--page.modal-shell-leave-active :deep(> .glass) {
    --modal-out-opacity: 1;
    --modal-out-transform: translateX(100%);
    animation-duration: 200ms;
    animation-timing-function: cubic-bezier(0.4, 0, 1, 1);
  }
}
@media (max-width: 600px) {
  .modal-shell--sheet.modal-shell-enter-active :deep(> *) {
    --modal-in-opacity: 1;
    --modal-in-transform: translateY(100%);
  }
  .modal-shell--sheet.modal-shell-leave-active :deep(> *) {
    --modal-out-opacity: 1;
    --modal-out-transform: translateY(100%);
  }
  .modal-shell.modal-shell--sheet.modal-shell-enter-active :deep(> .glass) {
    --modal-in-opacity: 0;
    --modal-in-transform: none;
  }
  .modal-shell.modal-shell--sheet.modal-shell-leave-active :deep(> .glass) {
    --modal-out-opacity: 0;
    --modal-out-transform: none;
  }
}

@keyframes modal-scrim-in {
  0% {
    opacity: 0;
  }
  78%,
  100% {
    opacity: 1;
  }
}
@keyframes modal-scrim-out {
  to {
    opacity: 0;
  }
}
@keyframes modal-page-hold {
  from,
  to {
    opacity: 1;
  }
}
@keyframes modal-panel-in {
  from {
    opacity: var(--modal-in-opacity, 0);
    transform: var(--modal-in-transform, scale(0.96) translateY(6px));
  }
}
@keyframes modal-panel-out {
  to {
    opacity: var(--modal-out-opacity, 0);
    transform: var(--modal-out-transform, scale(0.98));
  }
}

@media (prefers-reduced-motion: reduce) {
  .modal-shell-enter-active,
  .modal-shell-leave-active,
  .modal-shell-enter-active :deep(> *),
  .modal-shell-leave-active :deep(> *) {
    animation: none;
    will-change: auto;
  }
}
</style>
