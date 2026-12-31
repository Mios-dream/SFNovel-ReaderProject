/**
 * 作品搜索状态域。
 *
 * 通过单调递增的请求序号淘汰过期响应，并在同步认证前快照关键词，避免连续搜索
 * 或清空搜索后被旧响应回填。
 */
import { invoke } from "@tauri-apps/api/core";
import { ref } from "vue";
import type { Novel } from "../../types";
import { nativeErrorMessage } from "../../utils/native";
import type { Notify } from "../../composables/useToast";

type SearchDeskOptions = {
  refreshAuthStatus: () => Promise<void>;
  notify: Notify;
};

/** 创建作品搜索域上下文。 */
export function createSearchDesk({
  refreshAuthStatus,
  notify,
}: SearchDeskOptions) {
  const query = ref("");
  const results = ref<Novel[]>([]);
  const loading = ref(false);
  const searched = ref(false);
  let searchRequestId = 0;

  /** 按当前输入框关键词发起搜索；在途请求被新搜索或清空作废后不写回状态。 */
  async function search() {
    const keyword = query.value.trim();
    if (!keyword) return;
    const requestId = ++searchRequestId;
    loading.value = true;
    searched.value = true;
    try {
      await refreshAuthStatus();
      if (requestId !== searchRequestId) return;
      const items = await invoke<Novel[]>("search_novels", {
        query: keyword,
      });
      if (requestId !== searchRequestId) return;
      results.value = items;
    } catch (error) {
      if (requestId !== searchRequestId) return;
      notify(nativeErrorMessage(error, "搜索失败"), "error");
    } finally {
      if (requestId === searchRequestId) loading.value = false;
    }
  }

  /** 清空搜索词与结果，并作废任何进行中的搜索请求。 */
  function clearSearch() {
    searchRequestId += 1;
    query.value = "";
    results.value = [];
    loading.value = false;
    searched.value = false;
  }

  return { query, results, loading, searched, search, clearSearch };
}

/** 该域对外暴露的完整上下文；页面只应通过 `useSearch` 取用。 */
export type SearchDesk = ReturnType<typeof createSearchDesk>;
