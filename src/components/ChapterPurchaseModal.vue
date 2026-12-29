<script setup lang="ts">
import { computed } from "vue";
import { Flame, LoaderCircle } from "@lucide/vue";
import type { UserProfile } from "../types";
import DialogShell from "./DialogShell.vue";
import UiButton from "./ui/UiButton.vue";

const props = withDefaults(
  defineProps<{
    open: boolean;
    title?: string;
    bookTitle?: string;
    chapterCount: number;
    chapterTitle?: string;
    totalPrice: number;
    originTotalPrice?: number;
    profile?: UserProfile;
    profileLoading?: boolean;
    purchasing?: boolean;
    confirmLabel?: string;
    dark?: boolean;
  }>(),
  {
    title: "确认购买章节",
    bookTitle: "",
    chapterTitle: "",
    originTotalPrice: 0,
    profileLoading: false,
    purchasing: false,
    confirmLabel: "确认购买",
    dark: false,
  },
);

const emit = defineEmits<{
  close: [];
  confirm: [];
}>();

const formatter = new Intl.NumberFormat("zh-CN");
const normalizedPrice = computed(() => Math.max(0, props.totalPrice || 0));
const normalizedOriginPrice = computed(() =>
  Math.max(normalizedPrice.value, props.originTotalPrice || 0),
);
const savedAmount = computed(() =>
  Math.max(0, normalizedOriginPrice.value - normalizedPrice.value),
);

const totalBalance = computed(() => {
  const profile = props.profile;
  if (!profile) return null;
  if (profile.fireMoneyRemain === null && profile.couponsRemain === null)
    return null;
  return (profile.fireMoneyRemain ?? 0) + (profile.couponsRemain ?? 0);
});

const insufficientBalance = computed(
  () =>
    totalBalance.value !== null &&
    normalizedPrice.value > 0 &&
    totalBalance.value < normalizedPrice.value,
);

const targetLabel = computed(() =>
  props.chapterCount === 1 && props.chapterTitle
    ? props.chapterTitle
    : `共 ${props.chapterCount} 章未购章节`,
);

function formatValue(value: number | null | undefined) {
  return value == null ? "--" : formatter.format(value);
}
</script>

<template>
  <DialogShell
    :open="open"
    :title="title"
    :theme="dark ? 'dark' : undefined"
    :close-disabled="purchasing"
    @close="emit('close')"
  >
    <template #icon><Flame :size="20" /></template>

    <div class="confirm-summary">
      <div v-if="bookTitle" class="confirm-row">
        <span class="confirm-label">所属作品</span>
        <strong class="confirm-value">{{ bookTitle }}</strong>
      </div>
      <div class="confirm-row">
        <span class="confirm-label">购买内容</span>
        <strong class="confirm-value">{{ targetLabel }}</strong>
      </div>
      <div class="confirm-divider" aria-hidden="true" />
      <div v-if="savedAmount > 0" class="confirm-row">
        <span class="confirm-label">已享优惠</span>
        <div class="confirm-discount">
          <del>{{ formatValue(normalizedOriginPrice) }} 火券</del>
          <span>已省 {{ formatValue(savedAmount) }} 火券</span>
        </div>
      </div>
      <div class="confirm-row">
        <span class="confirm-label">所需火券</span>
        <strong class="confirm-price">
          <Flame :size="14" aria-hidden="true" />
          <span>{{ formatValue(normalizedPrice) }}</span>
          <small>火券</small>
        </strong>
      </div>
      <div class="confirm-row">
        <span class="confirm-label">账号余额</span>
        <span v-if="profileLoading && !profile" class="confirm-loading">
          <LoaderCircle class="spin" :size="14" />读取中
        </span>
        <div v-else-if="profile" class="confirm-balances">
          <span>火券 <strong>{{ formatValue(profile.fireMoneyRemain) }}</strong></span>
          <span>代券 <strong>{{ formatValue(profile.couponsRemain) }}</strong></span>
        </div>
        <span v-else class="confirm-loading">暂未获取</span>
      </div>
    </div>

    <p v-if="insufficientBalance" class="confirm-notice confirm-notice--danger" role="alert">
      当前余额不足，请先充值后再购买。
    </p>
    <p v-else class="confirm-notice">
      确认后将扣除对应火券，购买完成后不可撤销。
    </p>

    <template #actions>
      <UiButton variant="ghost" :disabled="purchasing" @click="emit('close')">
        取消
      </UiButton>
      <UiButton
        variant="primary"
        :disabled="purchasing || insufficientBalance"
        @click="emit('confirm')"
      >
        <LoaderCircle v-if="purchasing" class="spin" :size="15" />
        {{ purchasing ? "正在购买" : confirmLabel }}
      </UiButton>
    </template>
  </DialogShell>
</template>

<style scoped>
.confirm-summary {
  padding: 12px 14px;
  border: 1px solid var(--gray-5);
  border-radius: 12px;
  background: var(--gray-2);
}
.confirm-row {
  display: flex;
  min-height: 28px;
  align-items: center;
  justify-content: space-between;
  gap: 14px;
}
.confirm-divider {
  height: 1px;
  margin: 8px 0;
  background: var(--gray-4);
}
.confirm-label {
  flex: none;
  color: var(--gray-11);
  font-size: 12px;
}
.confirm-value {
  min-width: 0;
  overflow: hidden;
  color: var(--gray-12);
  font-size: 13px;
  font-weight: 600;
  text-align: right;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.confirm-price {
  display: inline-flex;
  align-items: baseline;
  gap: 4px;
  color: var(--brand-11);
  font-size: 16px;
  font-weight: 700;
  font-variant-numeric: tabular-nums;
  line-height: 1;
}
.confirm-price svg {
  align-self: center;
}
.confirm-price small {
  font-size: 12px;
  font-weight: 600;
}
.confirm-discount {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}
.confirm-discount del {
  color: var(--gray-11);
  text-decoration-thickness: 1px;
}
.confirm-discount span {
  padding: 2px 7px;
  border-radius: 999px;
  color: var(--brand-11);
  background: var(--brand-3);
  font-weight: 600;
}
.confirm-balances {
  display: inline-flex;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: 12px;
  color: var(--gray-11);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}
.confirm-balances strong {
  color: var(--gray-12);
  font-size: 13px;
  font-weight: 600;
}
.confirm-loading {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: var(--gray-11);
  font-size: 12px;
}
.confirm-notice {
  margin: 12px 2px 0;
  color: var(--gray-11);
  font-size: 12px;
  line-height: 1.5;
}
.confirm-notice--danger {
  color: var(--danger-11);
}
</style>
