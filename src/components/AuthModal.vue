<script setup lang="ts">
/**
 * 账号凭据弹窗：独立管理 App 登录与网站登录两种会话的接入、凭据导出与退出。
 */
import {
  ArrowLeft,
  CircleCheck,
  ClipboardPaste,
  Copy,
  Globe2,
  KeyRound,
  LoaderCircle,
  LogOut,
  Smartphone,
} from "@lucide/vue";
import { computed, onBeforeUnmount, reactive, ref, watch, type ComponentPublicInstance } from "vue";
import type { AuthStatus, CredentialKind } from "../types";
import DialogShell from "./DialogShell.vue";
import UiButton from "./ui/UiButton.vue";

const props = defineProps<{
  open: boolean;
  auth: AuthStatus;
  /** 打开时落在哪个页签：网站凭据或 App 凭据。 */
  initialTab: CredentialKind;
  busy: boolean;
}>();
const emit = defineEmits<{
  close: [];
  login: [username: string, password: string];
  loginWithCookie: [payload: string];
  copyCredentials: [kind: CredentialKind];
  browserLogin: [];
  logoutApp: [];
  logoutWeb: [];
}>();

const TAB_ORDER: CredentialKind[] = ["app", "web"];
const username = ref("");
const password = ref("");
/** 两个页签各自暂存粘贴内容，来回切换不会串。 */
const payloads = reactive<Record<CredentialKind, string>>({ web: "", app: "" });
const activeTab = ref<CredentialKind>("app");
/** 页签内是否切到「粘贴凭据」形态。 */
const pasting = ref(false);
/** 由当前面板量出来的高度，弹窗跟着它过渡。 */
const bodyHeight = ref<number>();
const tabButtons = ref<HTMLButtonElement[]>([]);

/** 记录页签按钮节点，供方向键切换时移动焦点。 */
function setTabButton(index: number, el: Element | ComponentPublicInstance | null) {
  if (el instanceof HTMLButtonElement) tabButtons.value[index] = el;
}

const tabPosition = computed(() => TAB_ORDER.indexOf(activeTab.value));
const connected = computed(() =>
  activeTab.value === "web"
    ? props.auth.webAuthenticated
    : props.auth.appAuthenticated,
);
/** 页签、形态、连接状态任一变化都换一张面板，统一走同一套过渡。 */
const panelKey = computed(() =>
  connected.value
    ? `${activeTab.value}-connected`
    : `${activeTab.value}-${pasting.value ? "paste" : "login"}`,
);

let observer: ResizeObserver | undefined;
let tracked: HTMLElement | undefined;

/** 清空内存中的明文密码与粘贴凭据，避免关闭或连接成功后残留。 */
function clearSensitiveInputs() {
  password.value = "";
  payloads.app = "";
  payloads.web = "";
}

/** 释放当前面板高度监听。 */
function stopTrackingPanel() {
  tracked = undefined;
  observer?.disconnect();
}

/**
 * 跟踪当前面板高度。
 *
 * 面板叠在同一个格子里淡入淡出，容器高度如果不显式给值，就会在两块内容之间
 * 取最大值再突跳；这里量出活动面板的真实高度写进容器，配合 CSS 过渡让弹窗
 * 平滑长缩。ResizeObserver 兜住字体加载、输入框手动拉伸这类非切换引起的变化。
 *
 * @param element 当前进入过渡的面板根节点。
 */
function trackPanel(element: unknown) {
  if (!(element instanceof HTMLElement)) return;
  tracked = element;
  bodyHeight.value = element.offsetHeight;
  if (!observer) {
    observer = new ResizeObserver(() => {
      if (tracked) bodyHeight.value = tracked.offsetHeight;
    });
  } else {
    observer.disconnect();
  }
  observer.observe(element);
}

/** 切换登录页签，并重置为默认登录表单。 */
function selectTab(tab: CredentialKind) {
  if (tab === activeTab.value) return;
  activeTab.value = tab;
  pasting.value = false;
}

/** 支持 tablist 左右方向键切换页签并同步移动焦点。 */
function handleTabKeydown(event: KeyboardEvent) {
  if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
  event.preventDefault();
  const offset = event.key === "ArrowRight" ? 1 : -1;
  const nextIndex = (tabPosition.value + offset + TAB_ORDER.length) % TAB_ORDER.length;
  selectTab(TAB_ORDER[nextIndex]);
  tabButtons.value[nextIndex]?.focus();
}

/** 连接成功后退出粘贴形态并清空敏感输入，避免退出登录时回落旧凭据。 */
watch(connected, (value) => {
  if (!value) return;
  pasting.value = false;
  clearSensitiveInputs();
});

/** 粘贴的凭据可能属于另一侧会话，desk 更新目标页签后跟着切过去。 */
watch(
  () => props.initialTab,
  (tab) => {
    if (props.open) selectTab(tab);
  },
);

watch(
  () => props.open,
  (open) => {
    if (!open) {
      stopTrackingPanel();
      clearSensitiveInputs();
      return;
    }
    // 重开时先交还自动高度，避免上一次面板的高度被当成过渡起点。
    bodyHeight.value = undefined;
    activeTab.value = props.initialTab;
    pasting.value = false;
  },
  { immediate: true },
);

onBeforeUnmount(() => {
  stopTrackingPanel();
  observer = undefined;
});

/** 提交账号密码登录；请求进行中时阻止重复提交。 */
function submitPassword() {
  if (props.busy) return;
  const trimmed = username.value.trim();
  if (!trimmed || !password.value) return;
  emit("login", trimmed, password.value);
}

/** 提交粘贴的凭据 JSON；保留输入直至连接成功或弹窗关闭，避免失败时重复粘贴。 */
function submitPayload() {
  if (props.busy) return;
  const payload = payloads[activeTab.value].trim();
  if (!payload) return;
  emit("loginWithCookie", payload);
}
</script>

<template>
  <DialogShell
    :open="open"
    title="SF 账号连接"
    description="App 与网站登录彼此独立，可单独连接。"
    @close="emit('close')"
  >
    <template #icon><KeyRound :size="20" /></template>
    <div
      class="login-tabs"
      :style="{ '--tab-index': String(tabPosition) }"
      role="tablist"
      aria-label="登录方式"
      @keydown="handleTabKeydown"
    >
      <span class="tab-indicator" aria-hidden="true"></span>
      <button
        v-for="(tab, index) in TAB_ORDER"
        :key="tab"
        :ref="(el) => setTabButton(index, el)"
        class="login-tab"
        :class="{ active: activeTab === tab }"
        role="tab"
        :aria-selected="activeTab === tab"
        :tabindex="activeTab === tab ? 0 : -1"
        type="button"
        @click="selectTab(tab)"
      >
        {{ tab === "app" ? "App 登录" : "网站登录" }}
      </button>
    </div>
    <div
      class="login-body"
      :style="bodyHeight ? { height: `${bodyHeight}px` } : undefined"
    >
      <Transition name="panel-fade" appear @enter="trackPanel">
        <div :key="panelKey" class="login-panel" role="tabpanel">
          <!-- App 登录 -->
          <template v-if="activeTab === 'app'">
            <div v-if="auth.appAuthenticated" class="connected-state">
              <span class="connection-icon app"><Smartphone :size="21" /></span>
              <div class="connection-copy">
                <strong>App 登录已连接</strong>
                <small>完整功能可用</small>
              </div>
              <CircleCheck class="connection-check" :size="20" />
              <button
                class="credential-button"
                type="button"
                :disabled="busy"
                @click="emit('copyCredentials', 'app')"
              >
                <Copy :size="15" />复制登录凭据
              </button>
              <button
                class="disconnect-button"
                type="button"
                :disabled="busy"
                @click="emit('logoutApp')"
              >
                <LogOut :size="16" />退出 App 凭证
              </button>
            </div>
            <template v-else-if="pasting">
              <p>请粘贴复制的凭据 JSON</p>
              <form class="login-form" @submit.prevent="submitPayload">
                <textarea
                  v-model="payloads.app"
                  aria-label="App 登录凭据 JSON"
                  autocomplete="off"
                  autocapitalize="off"
                  spellcheck="false"
                  rows="3"
                  placeholder='{ "cookie": "…", "deviceId": "…" }'
                  required
                ></textarea>
                <UiButton
                  class="full"
                  variant="primary"
                  block
                  type="submit"
                  :disabled="busy"
                >
                  <LoaderCircle v-if="busy" class="spin" :size="18" />{{
                    busy ? "正在连接" : "连接登录"
                  }}
                </UiButton>
              </form>
              <button
                class="toggle-button"
                type="button"
                @click="pasting = false"
              >
                <ArrowLeft :size="14" />返回密码登录
              </button>
            </template>
            <template v-else>
              <p>连接 App 凭证获取完整功能，但可能触发风控。</p>
              <form class="login-form" @submit.prevent="submitPassword">
                <input
                  v-model="username"
                  aria-label="账号"
                  autocomplete="username"
                  placeholder="账号"
                  required
                />
                <input
                  v-model="password"
                  aria-label="密码"
                  autocomplete="current-password"
                  placeholder="密码"
                  type="password"
                  required
                />
                <UiButton
                  class="full"
                  variant="primary"
                  block
                  type="submit"
                  :disabled="busy"
                >
                  <LoaderCircle v-if="busy" class="spin" :size="18" />{{
                    busy ? "正在连接" : "连接 App 登录"
                  }}
                </UiButton>
              </form>
              <button
                class="toggle-button"
                type="button"
                @click="pasting = true"
              >
                <ClipboardPaste :size="14" />通过 Cookie 登录
              </button>
            </template>
          </template>
          <!-- 网站登录 -->
          <template v-else>
            <div v-if="auth.webAuthenticated" class="connected-state">
              <span class="connection-icon web"><Globe2 :size="21" /></span>
              <div class="connection-copy">
                <strong>网站登录已连接</strong>
                <small>小说、书架等基础功能可用</small>
              </div>
              <CircleCheck class="connection-check" :size="20" />
              <button
                class="credential-button"
                type="button"
                :disabled="busy"
                @click="emit('copyCredentials', 'web')"
              >
                <Copy :size="15" />复制登录凭据
              </button>
              <button
                class="disconnect-button"
                type="button"
                :disabled="busy"
                @click="emit('logoutWeb')"
              >
                <LogOut :size="16" />退出网站凭证
              </button>
            </div>
            <template v-else-if="pasting">
              <p>请粘贴复制的凭据 JSON</p>
              <form class="login-form" @submit.prevent="submitPayload">
                <textarea
                  v-model="payloads.web"
                  aria-label="网站登录凭据 JSON"
                  autocomplete="off"
                  autocapitalize="off"
                  spellcheck="false"
                  rows="3"
                  placeholder='{ "cookie": "…", "deviceId": "…" }'
                  required
                ></textarea>
                <UiButton
                  class="full"
                  variant="primary"
                  block
                  type="submit"
                  :disabled="busy"
                >
                  <LoaderCircle v-if="busy" class="spin" :size="18" />{{
                    busy ? "正在连接" : "连接登录"
                  }}
                </UiButton>
              </form>
              <button
                class="toggle-button"
                type="button"
                @click="pasting = false"
              >
                <ArrowLeft :size="14" />返回网站登录
              </button>
            </template>
            <template v-else>
              <p>用于小说、书架等基础功能的访问。</p>
              <UiButton
                class="full"
                variant="primary"
                block
                :disabled="busy"
                @click="emit('browserLogin')"
              >
                <LoaderCircle v-if="busy" class="spin" :size="18" />{{
                  busy ? "正在等待官方登录" : "连接网站登录"
                }}
              </UiButton>
              <button
                class="toggle-button"
                type="button"
                @click="pasting = true"
              >
                <ClipboardPaste :size="14" />通过 Cookie 登录
              </button>
            </template>
          </template>
        </div>
      </Transition>
    </div>
  </DialogShell>
</template>

<style scoped>
.login-tabs {
  position: relative;
  display: grid;
  grid-template-columns: repeat(2, 1fr);
  margin: 0 0 15px;
  padding: 4px;
  border-radius: 12px;
  background: #f5e4db;
}
/* 选中底独立成一层：直接给按钮换背景是瞬切，平移过去才有「选中项在移动」的因果感。 */
.tab-indicator {
  position: absolute;
  top: 4px;
  bottom: 4px;
  left: 4px;
  width: calc(50% - 4px);
  border-radius: 9px;
  background: #fffaf7;
  box-shadow: 0 2px 6px rgba(117, 72, 56, 0.1);
  transform: translateX(calc(var(--tab-index, 0) * 100%));
  transition: transform 0.34s cubic-bezier(0.32, 0.72, 0.24, 1);
  will-change: transform;
}
.login-tab {
  position: relative;
  z-index: 1;
  min-height: 35px;
  padding: 0 8px;
  border: 0;
  border-radius: 9px;
  color: #a17367;
  background: transparent;
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
  transition: color 0.24s ease;
}
.login-tab.active {
  color: var(--theme-color-dark);
}
/*
 * 进出场的面板叠在同一格里，容器高度由脚本量出的活动面板高度驱动：
 * 高度自己过渡，两块内容交替时才不会先塌再撑。
 */
.login-body {
  display: grid;
  align-items: start;
  /* clip 而不是 hidden：输入框的焦点环画在边框外 1px，hidden 会把它切掉。 */
  overflow: clip;
  overflow-clip-margin: 4px;
  transition: height 0.32s cubic-bezier(0.32, 0.72, 0.24, 1);
}
.login-body > * {
  grid-area: 1 / 1;
}
/* 纯淡入淡出：进场略慢于出场，旧内容先让开，新内容再接上。 */
.panel-fade-enter-active {
  transition: opacity 0.26s ease;
}
.panel-fade-leave-active {
  transition: opacity 0.2s ease;
}
.panel-fade-enter-from,
.panel-fade-leave-to {
  opacity: 0;
}
.login-panel p {
  margin: 0 0 14px;
  color: #99766c;
  font-size: 12px;
  line-height: 1.7;
}
.login-form {
  display: grid;
  gap: 9px;
}
.login-form input,
.login-form textarea {
  width: 100%;
  min-height: 40px;
  padding: 0 12px;
  border: 1px solid #efd8cc;
  border-radius: 10px;
  color: #69453d;
  background: rgba(255, 255, 255, 0.8);
  box-sizing: border-box;
  font-size: 16px;
}

.login-form textarea {
  min-height: 76px;
  max-height: 100px;
  padding: 9px 12px;
  font-family: inherit;
  line-height: 1.5;
  resize: vertical;
  word-break: break-all;
}

.login-form input:focus,
.login-form textarea:focus {
  outline: 1px solid var(--theme-color);
}

.connected-state {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px;
  padding: 14px;
  border: 1px solid #efd1c2;
  border-radius: 10px;
  background: #fff7f1;
}
.connection-icon {
  display: grid;
  width: 40px;
  height: 40px;
  border-radius: 10px;
  place-items: center;
}
.connection-icon.app {
  color: #875a35;
  background: #fff0dc;
}
.connection-icon.web {
  color: #a6535c;
  background: #f8e5e4;
}
.connection-copy {
  flex: 1;
  min-width: 0;
}
.connection-copy strong,
.connection-copy small {
  display: block;
}
.connection-copy strong {
  color: #765047;
  font-size: 13px;
}
.connection-copy small {
  margin-top: 3px;
  color: #a57a6e;
  font-size: 11px;
  line-height: 1.45;
}
.connection-check {
  flex: 0 0 auto;
  color: var(--theme-color-dark);
}
.credential-button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  width: 100%;
  min-height: 34px;
  border: 1px solid #efd1c2;
  border-radius: 8px;
  color: #9b5b4a;
  background: #fffaf7;
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
  transition: 0.16s;
}
.credential-button:hover:not(:disabled) {
  border-color: #d79882;
  color: #7a4433;
}
.credential-button:disabled,
.disconnect-button:disabled {
  cursor: not-allowed;
  opacity: 0.6;
}
.disconnect-button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  width: 100%;
  min-height: 34px;
  border: 1px solid #e6c5b8;
  border-radius: 8px;
  color: #9b5b4a;
  background: #fffaf7;
  font-size: 12px;
  font-weight: 600;
}
.disconnect-button:hover:not(:disabled) {
  border-color: #d79882;
  color: #fff;
  background: #c96f48;
}
/* 卡片底部的轻量入口：不占视觉重心，点开才换成粘贴凭据的形态。 */
.toggle-button {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  margin: 10px auto 0;
  padding: 6px 10px;
  border: 0;
  border-radius: 8px;
  color: var(--muted);
  background: transparent;
  font-size: 12px;
  transition:
    color 0.2s ease,
    background 0.2s ease;
}
.toggle-button:hover {
  color: var(--theme-color-dark);
  background: rgba(255, 255, 255, 0.6);
}
.full {
  margin-top: 8px;
}

@media (prefers-reduced-motion: reduce) {
  .tab-indicator,
  .login-tab,
  .login-body,
  .panel-fade-enter-active,
  .panel-fade-leave-active,
  .credential-button,
  .disconnect-button,
  .toggle-button {
    transition: none;
  }
}
</style>
