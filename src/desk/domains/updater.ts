/**
 * 应用版本检查与发布页跳转状态域。
 *
 * 自动检查进行中若用户手动触发检查，会将该次在途检查升级为手动模式以立即给出
 * 弹窗和反馈。
 */
import { invoke, isTauri } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import { ref } from "vue";
import { nativeErrorMessage } from "../../utils/native";
import type { Notify } from "../../composables/useToast";

/** 更新检查状态。 */
export type UpdateStatus = "idle" | "checking" | "available" | "error";

/** 远端发现的新版本摘要。 */
export type UpdateInfo = {
  currentVersion: string;
  version: string;
  notes?: string;
  releaseUrl: string;
};

const RELEASES_URL =
  "https://github.com/Mios-dream/SFNovel-ReaderProject/releases";

type UpdaterDeskOptions = {
  notify: Notify;
  /** 由设置页触发检查时先收起设置弹窗。 */
  closeSettings: () => void;
};

/** 创建应用更新域上下文。 */
export function createUpdaterDesk({
  notify,
  closeSettings,
}: UpdaterDeskOptions) {
  const currentVersion = ref("未知");
  const status = ref<UpdateStatus>("idle");
  const info = ref<UpdateInfo>();
  const error = ref("");
  const modalOpen = ref(false);
  /** 当前在途检查是否需要按手动模式向用户展示结果弹窗或提示。 */
  let manualPending = false;

  /** 读取当前运行时版本号。 */
  async function loadCurrentVersion() {
    if (!isTauri()) return;
    try {
      currentVersion.value = await invoke<string>("app_runtime_version");
    } catch {
      currentVersion.value = "未知";
    }
  }

  /**
   * 检查 GitHub Release 更新。
   *
   * 若启动自动检查仍在进行且本次为手动触发，直接把在途检查升级为手动模式并展开弹窗，
   * 避免用户点击「检查更新」后毫无反馈。
   *
   * @param manual 是否为用户主动触发；默认 `true`。
   */
  async function checkForUpdate(manual = true) {
    if (!isTauri()) {
      if (manual) await openReleases();
      return;
    }
    if (status.value === "checking") {
      if (manual) {
        manualPending = true;
        modalOpen.value = true;
      }
      return;
    }
    manualPending = manual;
    error.value = "";
    info.value = undefined;
    status.value = "checking";
    if (manualPending) modalOpen.value = true;
    try {
      const found = await invoke<UpdateInfo | null>("check_update");
      info.value = found ?? undefined;
      if (found) {
        status.value = "available";
        modalOpen.value = true;
      } else {
        status.value = "idle";
        if (manualPending) {
          modalOpen.value = false;
          notify("当前已是最新版本");
        }
      }
    } catch (cause) {
      console.error("[SF Novel Flow] 检查更新失败", cause);
      status.value = "error";
      error.value = "无法获取更新信息，请前往 GitHub 查看最新版本";
      if (manualPending) modalOpen.value = true;
    } finally {
      manualPending = false;
    }
  }

  /** 在系统浏览器中打开 GitHub Release 页面。 */
  async function openReleases() {
    try {
      await openUrl(info.value?.releaseUrl ?? RELEASES_URL);
    } catch (cause) {
      notify(nativeErrorMessage(cause, "无法打开 GitHub"), "error");
    }
  }

  /** 打开更新提示弹窗。 */
  function showUpdate() {
    modalOpen.value = true;
  }

  /** 关闭更新提示弹窗。 */
  function closeModal() {
    modalOpen.value = false;
  }

  /** 设置页的「检查更新」：先关闭设置，再按用户主动触发的方式检查。 */
  function checkFromSettings() {
    closeSettings();
    void checkForUpdate(true);
  }

  return {
    currentVersion,
    status,
    info,
    error,
    modalOpen,
    loadCurrentVersion,
    checkForUpdate,
    openReleases,
    showUpdate,
    closeModal,
    checkFromSettings,
  };
}

/** 该域对外暴露的完整上下文；页面只应通过 `useUpdater` 取用。 */
export type UpdaterDesk = ReturnType<typeof createUpdaterDesk>;
