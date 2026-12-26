<script setup lang="ts">
import { computed } from "vue";
import type { ChatReference } from "@/api";
import type { IconName } from "@/icons";
import AppIcon from "./AppIcon.vue";

/**
 * 関連する画面へのカード。登録・変更した記録なら、サーバーが作った「何をしたか・タイトル・日時や金額」を出す。
 * 日付のある予定は、アイコンの代わりに日めくりを出す。
 */
const props = defineProps<{ reference: ChatReference }>();
const icons: Record<ChatReference["type"], IconName> = {
	todo: "check_circle",
	calendar: "calendar_month",
	finance: "account_balance_wallet",
	note: "description",
};
const day = computed(() => {
	if (props.reference.type !== "calendar" || !props.reference.date) return;
	const [, month, date] = props.reference.date.split("-").map(Number);
	return { month, date };
});
const to = computed(() => ({
	path: props.reference.href,
	query: {
		from: "chat",
		...(props.reference.date ? { date: props.reference.date } : {}),
	},
}));
</script>
<template>
  <RouterLink :to="to" class="reference-card" :class="reference.type">
    <span v-if="day" class="tile day" aria-hidden="true"><small>{{ day.month }}月</small><b>{{ day.date }}</b></span>
    <span v-else class="tile"><AppIcon :name="icons[reference.type]" /></span>
    <span class="text">
      <small v-if="reference.meta">{{ reference.meta }}</small>
      <strong>{{ reference.title }}</strong>
      <em>{{ reference.description }}</em>
    </span>
    <AppIcon name="chevron_right" />
  </RouterLink>
</template>
<style scoped>
.reference-card { --accent: var(--primary); display: flex; align-items: center; gap: 12px; margin-top: 8px; padding: 10px 10px 10px 12px; border: 1px solid var(--line); border-radius: 12px; background: var(--surface-1); color: var(--text-high); }
.reference-card:hover { border-color: var(--accent); }
.reference-card.calendar { --accent: #8ab4f8; }
.reference-card.finance { --accent: #81c995; }
.reference-card.note { --accent: #fdd663; }
.tile { flex: none; width: 42px; height: 42px; display: grid; place-items: center; border-radius: 10px; color: var(--accent); background: color-mix(in srgb, var(--accent) 16%, transparent); }
.tile.day { align-content: center; line-height: 1.1; }
.tile.day small { font-size: 10px; }
.tile.day b { font-size: 18px; color: var(--text-high); }
.text { display: grid; gap: 2px; min-width: 0; flex: 1; }
.text small { color: var(--accent); font-size: 11px; font-weight: 600; }
.text strong { font-size: 14px; font-weight: 600; overflow-wrap: anywhere; }
.text em { font-size: 12px; color: var(--text-medium); font-style: normal; overflow-wrap: anywhere; }
.reference-card>.material-symbols-outlined { color: var(--text-medium); }
</style>
