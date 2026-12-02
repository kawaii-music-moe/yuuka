<script setup lang="ts">
import { ref, watch } from "vue";
import type {
	TimelinePlanBlock,
	TimelinePlanInput,
	TimelinePlanType,
} from "@/api";
import { PLAN_TYPES } from "@/utils/timeline";
import AlertModal from "../AlertModal.vue";
import FormField from "../FormField.vue";
import UiButton from "../UiButton.vue";
import UiDialog from "../UiDialog.vue";

// 計画の追加・編集。`editing` があれば編集（削除もここから）、無ければ追加。保存・削除の通信は親が行う。
const props = defineProps<{
	open: boolean;
	date: string;
	editing: TimelinePlanBlock | null;
	saving: boolean;
	error: string;
}>();
const emit = defineEmits<{
	close: [];
	save: [plan: TimelinePlanInput];
	delete: [id: number];
}>();

const form = ref({
	type: "event" as TimelinePlanType,
	title: "",
	startTime: "",
	endTime: "",
	description: "",
	transitFrom: "",
	transitTo: "",
	transitLine: "",
});
const validationError = ref("");

// 開くたびに、編集する計画（無ければ空）で埋め直す。
watch(
	() => props.open,
	(open) => {
		if (!open) return;
		const block = props.editing;
		const type = PLAN_TYPES.some((item) => item.value === block?.type)
			? (block?.type as TimelinePlanType)
			: "event";
		form.value = {
			type,
			title: block?.title ?? "",
			startTime: block?.start_time ?? "",
			endTime: block?.end_time ?? "",
			description: block?.description ?? "",
			transitFrom: block?.transit_from ?? "",
			transitTo: block?.transit_to ?? "",
			transitLine: block?.transit_line ?? "",
		};
	},
	{ immediate: true },
);

function save() {
	const value = form.value;
	if (!value.title.trim()) {
		validationError.value = "タイトルを入力してください。";
		return;
	}
	const transit = value.type === "transit";
	const optional = (text: string) => text.trim() || undefined;
	emit("save", {
		date: props.date,
		type: value.type,
		title: value.title.trim(),
		startTime: value.startTime || undefined,
		endTime: value.endTime || undefined,
		description: optional(value.description),
		transitFrom: transit ? optional(value.transitFrom) : undefined,
		transitTo: transit ? optional(value.transitTo) : undefined,
		transitLine: transit ? optional(value.transitLine) : undefined,
	});
}
</script>

<template>
  <UiDialog :open="open" :width="480" @close="emit('close')">
    <form class="plan-form" novalidate @submit.prevent="save">
      <h2>{{ editing ? '計画を編集' : '計画を追加' }}</h2>
      <div class="type-chips" role="radiogroup" aria-label="種類">
        <button v-for="item in PLAN_TYPES" :key="item.value" type="button" class="chip" role="radio" :aria-checked="form.type === item.value" :class="{ active: form.type === item.value }" @click="form.type = item.value">{{ item.label }}</button>
      </div>
      <FormField label="タイトル"><input v-model="form.title" placeholder="例: 打ち合わせ" /></FormField>
      <div class="time-grid">
        <FormField label="開始（任意）"><input v-model="form.startTime" type="time" /></FormField>
        <FormField label="終了（任意）"><input v-model="form.endTime" type="time" /></FormField>
      </div>
      <template v-if="form.type === 'transit'">
        <div class="time-grid">
          <FormField label="出発地"><input v-model="form.transitFrom" /></FormField>
          <FormField label="到着地"><input v-model="form.transitTo" /></FormField>
        </div>
        <FormField label="路線（任意）"><input v-model="form.transitLine" /></FormField>
      </template>
      <FormField label="メモ（任意）"><textarea v-model="form.description" class="memo" /></FormField>
      <p v-if="error" class="error form-error">{{ error }}</p>
      <div class="actions">
        <UiButton v-if="editing" variant="text" class="delete" :disabled="saving" @click="emit('delete', editing.id)">削除</UiButton>
        <span class="spacer" />
        <UiButton variant="secondary" @click="emit('close')">キャンセル</UiButton>
        <UiButton type="submit" :disabled="saving">{{ saving ? '保存中…' : '保存' }}</UiButton>
      </div>
    </form>
  </UiDialog>
  <AlertModal v-model="validationError" />
</template>

<style scoped>
.plan-form { padding: 20px; display: grid; gap: 14px; }
.plan-form h2 { margin: 0; font-size: 16px; }
.type-chips { display: flex; flex-wrap: wrap; gap: 6px; }
.chip { padding: 6px 12px; border: 1px solid var(--line); border-radius: 16px; background: transparent; color: var(--text-medium); font-size: 13px; }
.chip.active { color: var(--primary); border-color: var(--primary); background: var(--primary-soft); }
.time-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }
.plan-form :deep(textarea.memo) { min-height: 80px; }
.form-error { margin: 0; font-size: 13px; }
.actions { display: flex; align-items: center; gap: 8px; }
.spacer { flex: 1; }
.delete { color: #cf6679; }
</style>
