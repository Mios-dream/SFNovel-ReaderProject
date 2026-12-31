/**
 * 变高行列表的虚拟滚动窗口计算。
 *
 * 通过前缀和数组与二分查找以 `O(log N)` 定位可见范围；视口高度由 `ResizeObserver`
 * 独占维护，滚动事件只读取 `scrollTop`，避免频繁触发布局回流。
 */
import { computed, onBeforeUnmount, ref, watch } from "vue";

/** 参与虚拟滚动的单行描述。 */
export type VirtualRow = {
  key: string | number;
  height: number;
};

/**
 * 为已知高度的列表计算当前视口可见窗口与上下占位高度。
 *
 * @param readRows 返回完整行列表的响应式读取函数。
 * @param overscan 可见区上下额外保留的缓冲行数，默认 6 行。
 * @returns 滚动容器引用、当前窗口切片及滚动/重置处理函数。
 */
export function useVirtualRows<Row extends VirtualRow>(
  readRows: () => Row[],
  overscan = 6,
) {
  const container = ref<HTMLElement>();
  const scrollTop = ref(0);
  const viewportHeight = ref(1200);
  const resizeObserver = new ResizeObserver(() => {
    if (container.value) viewportHeight.value = container.value.clientHeight;
  });
  watch(
    container,
    (element) => {
      resizeObserver.disconnect();
      if (!element) return;
      resizeObserver.observe(element);
      viewportHeight.value = element.clientHeight;
    },
    { flush: "post" },
  );
  onBeforeUnmount(() => resizeObserver.disconnect());

  const offsets = computed(() => {
    const result: number[] = [];
    let offset = 0;
    for (const row of readRows()) {
      result.push(offset);
      offset += row.height;
    }
    result.push(offset);
    return result;
  });

  const windowed = computed(() => {
    const rows = readRows();
    if (!rows.length) {
      return { rows: [] as Row[], top: 0, bottom: 0 };
    }
    const starts = offsets.value;
    const totalHeight = starts[rows.length];
    const maxScroll = Math.max(0, totalHeight - viewportHeight.value);
    const top = Math.min(Math.max(0, scrollTop.value), maxScroll);

    let low = 0;
    let high = rows.length - 1;
    while (low < high) {
      const mid = (low + high) >>> 1;
      if (starts[mid + 1] <= top) low = mid + 1;
      else high = mid;
    }
    const start = low;

    const bottomLimit = top + viewportHeight.value;
    low = start;
    high = rows.length;
    while (low < high) {
      const mid = (low + high) >>> 1;
      if (starts[mid] < bottomLimit) low = mid + 1;
      else high = mid;
    }
    const end = low;

    const from = Math.max(0, start - overscan);
    const to = Math.min(rows.length, end + overscan);
    return {
      rows: rows.slice(from, to),
      top: starts[from],
      bottom: totalHeight - starts[to],
    };
  });

  /** 同步滚动偏移量；视口高度由 `ResizeObserver` 维护，不在此处重读。 */
  function handleScroll() {
    const element = container.value;
    if (!element) return;
    scrollTop.value = element.scrollTop;
  }

  /** 将虚拟列表滚动位置重置到顶部。 */
  function reset() {
    scrollTop.value = 0;
    if (container.value) container.value.scrollTop = 0;
  }

  return { container, windowed, handleScroll, reset };
}
