<script setup lang="ts">
/**
 * 应用主导航侧栏（窄屏下切换为底部导航栏），承接一级视图切换、设置与账号入口。
 */
import {
  BookMarked,
  BookOpen,
  ChevronRight,
  CircleUserRound,
  Compass,
  LibraryBig,
  Settings2,
} from "@lucide/vue";
import { computed, ref, watch } from "vue";
import type { AuthStatus, UserProfile, ViewName } from "../types";

const props = defineProps<{
  active: ViewName;
  bookshelfCount: number;
  libraryCount: number;
  auth: AuthStatus;
  profile?: UserProfile;
}>();
const emit = defineEmits<{
  navigate: [view: ViewName];
  account: [];
  settings: [];
}>();
const avatarFailed = ref(false);

const accountLabel = computed(
  () =>
    props.profile?.nickName ||
    (props.auth.authenticated ? "已登录 SF 账号" : "登录 SF 账号"),
);

watch(
  () => props.profile?.avatar,
  () => {
    avatarFailed.value = false;
  },
);
</script>

<template>
  <aside class="sidebar glass">
    <div class="brand">
      <span class="brand-mark"><BookOpen :size="22" /></span
      ><span>SF Novel Flow</span>
    </div>
    <nav aria-label="主导航">
      <button
        type="button"
        :class="{ active: active === 'discover' }"
        :aria-current="active === 'discover' ? 'page' : undefined"
        @click="emit('navigate', 'discover')"
      >
        <Compass :size="19" />发现小说
      </button>
      <button
        type="button"
        :class="{ active: active === 'bookshelf' }"
        :aria-current="active === 'bookshelf' ? 'page' : undefined"
        @click="emit('navigate', 'bookshelf')"
      >
        <BookMarked :size="19" />我的书架
        <span v-if="bookshelfCount" class="count">{{ bookshelfCount }}</span>
      </button>
      <button
        type="button"
        :class="{ active: active === 'library' }"
        :aria-current="active === 'library' ? 'page' : undefined"
        @click="emit('navigate', 'library')"
      >
        <LibraryBig :size="19" />本地书库
        <span v-if="libraryCount" class="count">{{ libraryCount }}</span>
      </button>
    </nav>
    <div class="sidebar-bottom">
      <button
        type="button"
        class="settings-button"
        title="应用设置"
        aria-label="应用设置"
        @click="emit('settings')"
      >
        <Settings2 :size="20" /><span>应用设置</span>
      </button>
      <button
        type="button"
        class="account-button"
        :title="accountLabel"
        :aria-label="accountLabel"
        @click="emit('account')"
      >
        <span
          v-if="auth.authenticated && profile?.avatar && !avatarFailed"
          class="account-avatar"
        >
          <img
            :src="profile.avatar"
            :alt="`${profile.nickName} 的头像`"
            @error="avatarFailed = true"
          />
        </span>
        <CircleUserRound v-else :size="20" /><span>{{ accountLabel }}</span
        ><ChevronRight :size="16" />
      </button>
    </div>
  </aside>
</template>

<style scoped>
.sidebar {
  position: sticky;
  top: 18px;
  z-index: 1;
  display: flex;
  flex-direction: column;
  height: calc(100vh - 36px);
  min-height: 0;
  padding: 22px 15px;
  border-radius: 22px;
}
.brand {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 0 4px 28px;
  color: var(--brand-10);
  font-family: KaTongFont, "Microsoft YaHei", sans-serif;
  font-size: 20px;
}
.brand-mark {
  display: grid;
  width: 36px;
  height: 36px;
  border-radius: 13px;
  color: var(--on-brand);
  background: var(--brand-9);
  box-shadow: 0 7px 14px color-mix(in srgb, var(--brand-9) 28%, transparent);
  place-items: center;
}
nav {
  display: grid;
  gap: 7px;
}
nav button,
.account-button {
  position: relative;
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 11px 12px;
  border: 0;
  border-radius: 12px;
  color: var(--gray-11);
  background: transparent;
  font-size: 14px;
  text-align: left;
  transition:
    color 150ms ease,
    background-color 150ms ease;
}
nav button:hover,
.account-button:hover {
  color: var(--brand-11);
  background: var(--brand-3);
}
nav button.active {
  color: var(--brand-11);
  background: var(--brand-4);
  box-shadow: inset 3px 0 0 var(--brand-9);
  font-weight: 600;
}
nav button:focus-visible,
.settings-button:focus-visible,
.account-button:focus-visible {
  outline: 2px solid var(--brand-9);
  outline-offset: 2px;
}
.count {
  margin-left: auto;
  padding: 2px 6px;
  border-radius: 6px;
  color: var(--brand-11);
  background: var(--brand-6);
  font: 12px monospace;
  line-height: 1.2;
}
.sidebar-bottom {
  margin-top: auto;
}
.account-button {
  width: 100%;
  margin-top: 10px;
  padding: 10px 12px;
}
.account-button span {
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.settings-button {
  display: flex;
  width: 100%;
  align-items: center;
  justify-content: center;
  gap: 8px;
  margin-top: 12px;
  padding: 10px 12px;
  border: 1px solid var(--brand-6);
  border-radius: 12px;
  color: var(--brand-11);
  background: var(--brand-2);
  font-size: 14px;
  transition:
    color 150ms ease,
    background-color 150ms ease,
    border-color 150ms ease;
}
.settings-button:hover {
  border-color: var(--brand-9);
  color: var(--on-brand);
  background: var(--brand-9);
}
.account-button .account-avatar {
  display: block;
  flex: 0 0 auto;
  width: 20px;
  height: 20px;
  overflow: hidden;
  border-radius: 50%;
  background: var(--brand-4);
}
.account-avatar img {
  display: block;
  width: 100%;
  height: 100%;
  object-fit: cover;
}
.account-button svg:last-child {
  margin-left: auto;
}

@media (max-width: 760px) {
  .sidebar {
    position: static;
    top: auto;
    display: flex;
    flex-direction: row;
    height: auto;
    min-height: auto;
    margin-bottom: 0;
    padding: 6px 0;
    border: 0;
    border-radius: 0;
    background: transparent;
    box-shadow: none;
    backdrop-filter: none;
  }
  .brand {
    gap: 8px;
    padding: 0;
    font-size: 18px;
  }
  .brand-mark {
    width: 34px;
    height: 34px;
    border-radius: 10px;
  }
  .sidebar nav {
    position: fixed;
    right: 0;
    bottom: 0;
    left: 0;
    z-index: 8;
    display: flex;
    gap: 2px;
    min-height: calc(64px + env(safe-area-inset-bottom));
    padding: 7px 12px calc(7px + env(safe-area-inset-bottom));
    border-top: 1px solid var(--gray-5);
    background: var(--gray-2);
    box-shadow: 0 -8px 24px rgba(var(--glass-ink), 0.1);
  }
  .sidebar nav button {
    position: relative;
    flex: 1 1 0;
    flex-direction: column;
    justify-content: center;
    gap: 2px;
    min-height: 50px;
    padding: 4px 6px;
    border-radius: 8px;
    font-size: 12px;
    text-align: center;
  }
  .sidebar nav button.active {
    box-shadow: none;
  }
  .sidebar nav .count {
    position: absolute;
    top: 3px;
    left: calc(50% + 10px);
    margin-left: 0;
    min-width: 18px;
    padding: 1px 4px;
    font-size: 12px;
    line-height: 1.1;
  }
  .sidebar-bottom {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0 0 0 auto;
  }
  .settings-button {
    display: grid;
    width: 40px;
    height: 40px;
    margin: 0;
    padding: 0;
    border: 0;
    border-radius: 12px;
    color: var(--gray-11);
    background: rgba(var(--glass-tint), 0.7);
    place-items: center;
  }
  .settings-button span {
    display: none;
  }
  .account-button {
    width: 40px;
    height: 40px;
    margin: 0;
    padding: 0;
    border-radius: 12px;
    justify-content: center;
    background: rgba(var(--glass-tint), 0.7);
  }
  .account-button span {
    display: none;
  }
  .account-button svg:last-child {
    display: none;
  }
}

@media (prefers-reduced-motion: reduce) {
  nav button,
  .account-button,
  .settings-button {
    transition: none;
  }
}
</style>
