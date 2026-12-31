/**
 * 章节购买状态管理组合式函数。
 *
 * 供小说阅读页、漫画阅读页与有声播放页共用，统一维护未解锁章节的批量汇总、
 * 购买确认弹窗状态以及带防重入锁的购买提交流程。
 */

import { computed, ref } from "vue";
import type { PurchaseScope } from "../components/ChapterPurchaseCard.vue";
import { useAuth, useOnline } from "../desk";
import type { MediaType } from "../types";
import { nativeErrorMessage } from "../utils/native";
import { showToast } from "./useToast";

/** 可供发起购买的锁定章节摘要。 */
export interface LockedChapterItem {
  /** 章节唯一标识。 */
  id: number;
  /** 章节标题。 */
  title: string;
  /** 折后所需火券。 */
  price: number;
  /** 原价火券（不低于 `price`）。 */
  originPrice: number;
  /** 所属卷标题（可选）。 */
  volume?: string;
}

/** 待用户确认的一次购章请求。 */
export interface ChapterPurchaseRequest {
  /** 单章或全本未购章节。 */
  scope: PurchaseScope;
  /** 购买完成后需要继续打开或播放的章节标识。 */
  resumeChapterId: number;
  /** 本次提交的章节标识列表。 */
  chapterIds: number[];
  /** 本次提交的章节数量。 */
  chapterCount: number;
  /** 单章购买时的章节标题。 */
  chapterTitle?: string;
  /** 应付火券总额。 */
  totalPrice: number;
  /** 优惠前原价总额。 */
  originTotalPrice: number;
}

/** `useChapterPurchase` 的配置参数。 */
export interface UseChapterPurchaseOptions {
  /** 购买目标对应的媒体类型。 */
  mediaType: MediaType;
  /** 返回当前作品所有可购买的未解锁章节列表。 */
  lockedChapters: () => LockedChapterItem[];
  /** 购买成功后的收尾动作（由各页面负责重新打开或续播章节）。 */
  onPurchased: (request: ChapterPurchaseRequest) => Promise<void> | void;
}

/**
 * 创建阅读器/播放器共用的 VIP 章节购买控制器。
 *
 * @param options 媒体类型、锁章列表读取器与购后回调。
 * @returns 锁章统计、确认弹窗状态与发起/确认/关闭方法。
 */
export function useChapterPurchase(options: UseChapterPurchaseOptions) {
  const auth = useAuth();
  const reading = useOnline();

  const purchaseRequest = ref<ChapterPurchaseRequest | null>(null);
  const purchasing = ref(false);

  const allLockedCount = computed(() => options.lockedChapters().length);
  const allLockedPrice = computed(() =>
    options
      .lockedChapters()
      .reduce((sum, item) => sum + Math.max(0, item.price), 0),
  );
  const allLockedOriginPrice = computed(() =>
    options
      .lockedChapters()
      .reduce(
        (sum, item) => sum + Math.max(Math.max(0, item.price), item.originPrice),
        0,
      ),
  );

  /**
   * 生成购章确认请求并打开确认弹窗；若已登录 App 同步刷新火券余额。
   *
   * @param target 触发购买的当前锁定章节。
   * @param scope 购买范围：`"single"` 单章或 `"all"` 全部未购章节。
   */
  function requestPurchase(
    target: LockedChapterItem,
    scope: PurchaseScope = "single",
  ): void {
    const lockedList = options.lockedChapters();
    if (scope === "all" && lockedList.length > 1) {
      purchaseRequest.value = {
        scope: "all",
        resumeChapterId: target.id,
        chapterIds: lockedList.map((item) => item.id),
        chapterCount: lockedList.length,
        totalPrice: allLockedPrice.value,
        originTotalPrice: allLockedOriginPrice.value,
      };
    } else {
      const price = Math.max(0, target.price);
      purchaseRequest.value = {
        scope: "single",
        resumeChapterId: target.id,
        chapterIds: [target.id],
        chapterCount: 1,
        chapterTitle: target.title,
        totalPrice: price,
        originTotalPrice: Math.max(price, target.originPrice),
      };
    }
    if (auth.auth.value.appAuthenticated) {
      void auth.loadAccountProfile(true);
    }
  }

  /** 关闭确认弹窗（提交过程中忽略关闭，避免重复操作）。 */
  function clearPurchaseRequest(): void {
    if (purchasing.value) return;
    purchaseRequest.value = null;
  }

  /** 提交当前购章请求，成功后提示并执行各页回调。 */
  async function confirmPurchase(): Promise<void> {
    const request = purchaseRequest.value;
    const currentBook = reading.onlineBook.value;
    if (!request || !currentBook || purchasing.value) return;
    purchasing.value = true;
    try {
      const result = await reading.purchaseChapters(
        currentBook,
        options.mediaType,
        request.chapterIds,
      );
      if (!result) return;
      purchaseRequest.value = null;
      if (result.refreshError) {
        showToast(
          nativeErrorMessage(
            result.refreshError,
            "章节已购买，但刷新目录失败，请手动刷新",
          ),
          "error",
        );
        return;
      }
      showToast(
        request.scope === "all"
          ? `已购买全部 ${request.chapterCount} 章`
          : "购买成功",
      );
      try {
        await options.onPurchased(request);
      } catch (error) {
        showToast(
          nativeErrorMessage(error, "章节已购买，但刷新内容失败，请稍后重试"),
          "error",
        );
      }
    } catch (error) {
      showToast(nativeErrorMessage(error, "购买章节失败"), "error");
    } finally {
      purchasing.value = false;
    }
  }

  return {
    purchaseRequest,
    purchasing,
    allLockedCount,
    allLockedPrice,
    allLockedOriginPrice,
    requestPurchase,
    confirmPurchase,
    clearPurchaseRequest,
  };
}
