<script setup lang="ts">
import { ref, watch } from "vue";
import type {
	TimelinePlanBlock,
	TimelinePlanInput,
	TimelinePlanType,
} from "@/api";
import { PLAN_TYPES } from "@/utils/timeline";
import AlertModal from "../AlertModal.vue";
import FormDialog from "../FormDialog.vue";
import FormField from "../FormField.vue";
import UiButton from "../UiButton.vue";
import TypeChips from "./TypeChips.vue";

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
  <FormDialog :open="open" :title="editing ? '計画を編集' : '計画を追加'" submit-label="保存" :saving="saving" :error="error" @close="emit('close')" @submit="save">
    <TypeChips v-model="form.type" :options="PLAN_TYPES" />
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
    <template #actions>
      <UiButton v-if="editing" variant="text" class="delete" :disabled="saving" @click="emit('delete', editing.id)">削除</UiButton>
    </template>
  </FormDialog>
  <AlertModal v-model="validationError" />
</template>

<style scoped>
.time-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }
.delete { color: #cf6679; margin-right: auto; }
</style>
