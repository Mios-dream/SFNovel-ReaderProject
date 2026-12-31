/**
 * 全局轻提示队列管理。
 *
 * 最多同时展示 4 条提示：同文案同类型去重并刷新自动关闭计时，超限淘汰最旧提示时
 * 同步清理其定时器，避免泄漏。
 */
import { ref } from "vue";
import { messageOf } from "../utils/native";

/** 提示语义级别。 */
export type ToastType = "info" | "success" | "warning" | "error";

/** 域注入的提示函数；默认实现是 `showToast`，测试或预览可替换。 */
export type Notify = (message: string, type?: ToastType) => void;

/** 队列中的单条提示项。 */
export type ToastItem = {
  id: number;
  message: string;
  type: ToastType;
};

const MAX_TOASTS = 4;
const toasts = ref<ToastItem[]>([]);
const timers = new Map<number, number>();
let nextToastId = 0;

function clearToastTimer(id: number) {
  const timer = timers.get(id);
  if (timer === undefined) return;
  window.clearTimeout(timer);
  timers.delete(id);
}

function scheduleDismiss(id: number, duration: number) {
  clearToastTimer(id);
  timers.set(
    id,
    window.setTimeout(() => dismissToast(id), duration),
  );
}

/**
 * 关闭指定编号的提示并清理对应定时器。
 *
 * @param id 提示项编号。
 */
export function dismissToast(id: number) {
  clearToastTimer(id);
  toasts.value = toasts.value.filter((toast) => toast.id !== id);
}

/**
 * 弹出一条轻提示。
 *
 * 空白消息直接忽略；若存在相同内容与类型的未关闭提示，则续期其自动关闭定时器而
 * 不重复堆叠；队列达到上限时淘汰最早条目并清理其定时器。
 *
 * @param message 展示文案。
 * @param type 提示级别，默认 `"info"`。
 * @param duration 自动关闭时长（毫秒）；错误提示默认 5600ms，其余 3200ms。
 * @returns 展示或续期的提示编号；空白消息时返回 `undefined`。
 */
export function showToast(
  message: string,
  type: ToastType = "info",
  duration = type === "error" ? 5600 : 3200,
) {
  const text = message.trim();
  if (!text) return;

  const duplicate = toasts.value.find(
    (toast) => toast.message === text && toast.type === type,
  );
  if (duplicate) {
    scheduleDismiss(duplicate.id, duration);
    return duplicate.id;
  }

  const id = ++nextToastId;
  const keepCount = MAX_TOASTS - 1;
  if (toasts.value.length > keepCount) {
    for (const evicted of toasts.value.slice(0, toasts.value.length - keepCount)) {
      clearToastTimer(evicted.id);
    }
  }
  toasts.value = [...toasts.value.slice(-keepCount), { id, message: text, type }];
  scheduleDismiss(id, duration);
  return id;
}

/**
 * 记录异常日志并弹出错误轻提示。
 *
 * @param error 捕获到的异常值。
 * @param fallback 无法从异常中提取文案时的兜底提示。
 * @returns 提示项编号。
 */
export function reportError(error: unknown, fallback: string) {
  const message = messageOf(error, fallback);
  console.error(`[SF Novel Flow] ${fallback}`, error);
  return showToast(message, "error");
}

/** 提供响应式提示列表与操作函数，供 `ToastHost` 与组件使用。 */
export function useToast() {
  return { toasts, showToast, dismissToast };
}
