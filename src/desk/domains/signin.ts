/**
 * 每日签到与连签奖励状态域。
 *
 * 自动签到开关的真相在设置域；本域负责签到概览、手工补签、领奖及开启自动签到后的
 * 短轮询。弹窗关闭、关闭开关或账号切换时统一作废在途请求与轮询定时器。
 */
import { invoke } from "@tauri-apps/api/core";
import { computed, onBeforeUnmount, ref, watch, type Ref } from "vue";
import type {
  AuthStatus,
  SigninNotice,
  SigninOverview,
  SigninReward,
} from "../../types";
import {
  beijingToday,
  calendarDateKey,
  isSameCalendarDay,
  type CalendarDate,
} from "../../utils/date";
import { nativeErrorMessage } from "../../utils/native";
import type { Notify } from "../../composables/useToast";
import type { SettingsDesk } from "./settings";

const DEFAULT_PLACEHOLDER_USER = "已登录 SF 账号";

type SigninDeskOptions = {
  auth: Ref<AuthStatus>;
  settings: SettingsDesk;
  notify: Notify;
};

/**
 * 签到与连签奖励。
 *
 * 自动签到开关的真相在设置域：这里只读取 `settings.settings` 并调用
 * `settings.setAutoSignin`，不另存一份布尔值，否则两个弹窗会各显示一个答案。
 * 后台权限同样只在设置域维护，这里只读它的结论。
 */
export function createSigninDesk({
  auth,
  settings,
  notify,
}: SigninDeskOptions) {
  const overview = ref<SigninOverview>();
  const today = ref<CalendarDate>(beijingToday());
  const loading = ref(false);
  const signing = ref(false);
  const claimingConfigId = ref<number>();
  const autoSigninSaving = ref(false);
  const notice = ref<SigninNotice>();

  /** 请求代次：关闭弹窗或切号后旧请求的结果不再回填。 */
  let generation = 0;
  /** 后台试签轮询代次与可取消定时器，避免弹窗关闭或切开关后继续轮询。 */
  let pollGeneration = 0;
  let pollTimer: ReturnType<typeof setTimeout> | undefined;
  let cancelPollWait: (() => void) | undefined;

  function cancelAutoSigninPoll() {
    pollGeneration += 1;
    if (pollTimer !== undefined) {
      clearTimeout(pollTimer);
      pollTimer = undefined;
    }
    cancelPollWait?.();
    cancelPollWait = undefined;
  }

  function waitPollDelay(ms: number) {
    return new Promise<void>((resolve) => {
      cancelPollWait = resolve;
      pollTimer = setTimeout(() => {
        pollTimer = undefined;
        cancelPollWait = undefined;
        resolve();
      }, ms);
    });
  }

  const autoSigninEnabled = computed(
    () => settings.settings.value.signin.autoSigninEnabled,
  );

  /**
   * 后台权限是否确有缺失。
   *
   * 只有读到明确结论时才提示：没读到（非 Android、或读取失败）不能断定缺权限，
   * 让用户白跑一趟设置页更糟。厂商的自启动开关查不到，因此不参与判断。
   */
  const backgroundPermissionMissing = computed(() => {
    const value = settings.backgroundPermissions.value;
    return Boolean(
      value && (!value.notifications || !value.batteryOptimizations),
    );
  });

  /** 签到页展示的一行结论；不是当天的记录带上日期，避免误读。 */
  const noticeText = computed(() => {
    const value = notice.value;
    if (!value) return "";
    return isSameCalendarDay(value.day, today.value)
      ? value.message
      : `${value.day} ${value.message}`;
  });

  function isToday(value: string) {
    return isSameCalendarDay(value, today.value);
  }

  function canClaim(reward: SigninReward) {
    return reward.status === 0 && !reward.isFinish && reward.configId > 0;
  }

  /** 拉取最新签到概览；被新请求或关闭弹窗作废时直接放弃写入。 */
  async function refresh() {
    const request = ++generation;
    today.value = beijingToday();
    loading.value = true;
    try {
      const value = await invoke<SigninOverview>("get_signin_overview");
      if (request === generation) overview.value = value;
    } catch (error) {
      if (request === generation)
        notify(nativeErrorMessage(error, "读取签到信息失败"), "error");
    } finally {
      if (request === generation) loading.value = false;
    }
  }

  /** 读取最近一次自动签到结果，供签到页展示；不消费启动提示。 */
  async function loadNotice() {
    const request = generation;
    try {
      const value =
        (await invoke<SigninNotice | null>("signin_notice", {
          consume: false,
        })) ?? undefined;
      if (request === generation) notice.value = value;
    } catch {
      // 提示属于附加信息，读取失败不打扰用户。
    }
  }

  /** 启动时提示一次尚未展示的自动签到结果。 */
  async function announceAutoSignin() {
    try {
      const value = await invoke<SigninNotice | null>("signin_notice", {
        consume: true,
      });
      if (!value) return;
      notify(value.message, value.success ? "success" : "error");
    } catch {
      // 未登录或记录不可读时静默跳过。
    }
  }

  /** 提交今日手动签到并刷新签到概览与状态文案。 */
  async function submit() {
    if (signing.value || loading.value) return;
    const date = calendarDateKey(today.value);
    if (overview.value?.week.some((item) => isToday(item.date) && item.isSignIn))
      return;
    signing.value = true;
    try {
      await invoke("submit_signin", { date });
      notify("签到成功", "success");
      await Promise.all([refresh(), loadNotice()]);
    } catch (error) {
      notify(nativeErrorMessage(error, "签到失败"), "error");
    } finally {
      signing.value = false;
    }
  }

  /** 领取单条可领取的连签奖励。 */
  async function claim(reward: SigninReward) {
    if (!canClaim(reward) || claimingConfigId.value !== undefined) return;
    claimingConfigId.value = reward.configId;
    try {
      await invoke("claim_signin_reward", { configId: reward.configId });
      notify("奖励已领取", "success");
      await refresh();
    } catch (error) {
      notify(nativeErrorMessage(error, "领取签到奖励失败"), "error");
    } finally {
      claimingConfigId.value = undefined;
    }
  }

  /**
   * 等一次后台试签的结果。
   *
   * 打开开关后后端立刻试签，但要等网络往返与落盘，命令返回时结果还没写。
   * 这里以可取消定时器轮询本地记录，拿到当天成功记录后再刷新一次签到状态；
   * 弹窗关闭、关闭开关或再次开启时会立即中止旧轮询。
   */
  async function awaitAutoSigninResult() {
    cancelAutoSigninPoll();
    const currentPoll = pollGeneration;
    for (let attempt = 0; attempt < 5; attempt += 1) {
      await waitPollDelay(1_000);
      if (currentPoll !== pollGeneration) return;
      await loadNotice();
      if (currentPoll !== pollGeneration) return;
      if (notice.value?.success && isToday(notice.value.day)) break;
    }
    if (currentPoll !== pollGeneration) return;
    await refresh();
  }

  /** 切换自动签到。权限不在这里要：签到页只提示，入口统一在设置页。 */
  async function toggleAutoSignin() {
    if (autoSigninSaving.value) return;
    const next = !autoSigninEnabled.value;
    autoSigninSaving.value = true;
    try {
      await settings.setAutoSignin(next);
      notify(
        next ? "已开启自动签到，正在试签今天" : "已关闭自动签到",
        "success",
      );
      if (next) void awaitAutoSigninResult();
      else cancelAutoSigninPoll();
    } catch (error) {
      notify(nativeErrorMessage(error, "更新自动签到设置失败"), "error");
    } finally {
      autoSigninSaving.value = false;
    }
  }

  /** 打开弹窗：先确保设置已加载，核对代数未关闭后再读取签到状态。 */
  async function open() {
    const request = ++generation;
    await Promise.all([
      settings.ensureSettings().catch((error) => {
        if (request === generation) {
          notify(nativeErrorMessage(error, "读取自动签到设置失败"), "error");
        }
      }),
      settings.loadBackgroundPermissions(),
    ]);
    if (request !== generation) return;
    await Promise.all([refresh(), loadNotice()]);
  }

  /** 关闭弹窗：作废进行中的请求与试签轮询，下次打开重新读取。 */
  function dismiss() {
    cancelAutoSigninPoll();
    generation += 1;
    loading.value = false;
  }

  watch(
    [() => auth.value.appAuthenticated, () => auth.value.userName],
    ([appAuthenticated, userName], [previousApp, previousUser]) => {
      const authChanged = appAuthenticated !== previousApp;
      const switchedUser =
        Boolean(previousUser) &&
        Boolean(userName) &&
        previousUser !== DEFAULT_PLACEHOLDER_USER &&
        userName !== previousUser;
      if (!authChanged && !switchedUser) return;
      cancelAutoSigninPoll();
      generation += 1;
      loading.value = false;
      overview.value = undefined;
      notice.value = undefined;
    },
  );

  onBeforeUnmount(cancelAutoSigninPoll);

  return {
    overview,
    today,
    loading,
    signing,
    claimingConfigId,
    autoSigninSaving,
    autoSigninEnabled,
    backgroundPermissionMissing,
    noticeText,
    isToday,
    canClaim,
    open,
    refresh,
    loadNotice,
    announceAutoSignin,
    submit,
    claim,
    toggleAutoSignin,
    dismiss,
  };
}

/** 该域对外暴露的完整上下文；页面只应通过 `useSignin` 取用。 */
export type SigninDesk = ReturnType<typeof createSigninDesk>;
