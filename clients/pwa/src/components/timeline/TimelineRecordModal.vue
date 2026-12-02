<script setup lang="ts">
import { ref, watch } from "vue";
import type { TimelineRecordType } from "@/api";
import { EXPENSE_CATEGORIES, RECORD_TYPES } from "@/utils/timeline";
import AlertModal from "../AlertModal.vue";
import FormField from "../FormField.vue";
import UiButton from "../UiButton.vue";
import UiDialog from "../UiDialog.vue";

/** 記録の入力内容。写真・動画（`media`）はファイルを渡し、親が読み込んで送る。 */
export type TimelineRecordForm =
	| {
			kind: "record";
			type: Exclude<TimelineRecordType, "media">;
			title: string;
			content: string;
			location: string;
			amount?: number;
			category?: string;
	  }
	| { kind: "media"; file: File; title: string; location: string };

const props = defineProps<{ open: boolean; saving: boolean; error: string }>();
const emit = defineEmits<{ close: []; save: [record: TimelineRecordForm] }>();

const type = ref<TimelineRecordType>("memo");
const title = ref("");
const content = ref("");
const location = ref("");
const amount = ref<number | null>(null);
const category = ref(EXPENSE_CATEGORIES[0]);
const file = ref<File | null>(null);
const fileInput = ref<HTMLInputElement>();
const validationError = ref("");

// 開くたびに空にする。
watch(
	() => props.open,
	(open) => {
		if (!open) return;
		type.value = "memo";
		title.value = "";
		content.value = "";
		location.value = "";
		amount.value = null;
		category.value = EXPENSE_CATEGORIES[0];
		file.value = null;
		if (fileInput.value) fileInput.value.value = "";
	},
);

function pickFile(event: Event) {
	file.value = (event.target as HTMLInputElement).files?.[0] ?? null;
}

function save() {
	if (type.value === "media") {
		if (!file.value) {
			validationError.value = "写真か動画を選んでください。";
			return;
		}
		emit("save", {
			kind: "media",
			file: file.value,
			title: title.value.trim(),
			location: location.value.trim(),
		});
		return;
	}
	if (type.value === "expense" && !(amount.value && amount.value > 0)) {
		validationError.value = "金額を入力してください。";
		return;
	}
	if (
		type.value !== "expense" &&
		!title.value.trim() &&
		!content.value.trim() &&
		!location.value.trim()
	) {
		validationError.value = "タイトルか内容を入力してください。";
		return;
	}
	emit("save", {
		kind: "record",
		type: type.value,
		title: title.value.trim(),
		content: content.value.trim(),
		location: location.value.trim(),
		...(type.value === "expense"
			? { amount: amount.value ?? 0, category: category.value }
			: {}),
	});
}
</script>

<template>
  <UiDialog :open="open" :width="480" @close="emit('close')">
    <form class="record-form" novalidate @submit.prevent="save">
      <h2>記録を追加</h2>
      <div class="type-chips" role="radiogroup" aria-label="種類">
        <button v-for="item in RECORD_TYPES" :key="item.value" type="button" class="chip" role="radio" :aria-checked="type === item.value" :class="{ active: type === item.value }" @click="type = item.value">{{ item.label }}</button>
      </div>
      <FormField v-if="type === 'media'" label="写真・動画">
        <input ref="fileInput" type="file" accept="image/*,video/*" @change="pickFile" />
      </FormField>
      <div v-if="type === 'expense'" class="field-grid">
        <FormField label="金額（円）"><input v-model.number="amount" type="number" min="1" inputmode="numeric" /></FormField>
        <FormField label="分類">
          <select v-model="category"><option v-for="name in EXPENSE_CATEGORIES" :key="name" :value="name">{{ name }}</option></select>
        </FormField>
      </div>
      <FormField :label="type === 'expense' ? '内容（任意）' : 'タイトル'"><input v-model="title" /></FormField>
      <FormField v-if="type !== 'media'" label="メモ（任意）"><textarea v-model="content" class="memo" /></FormField>
      <FormField label="場所（任意）"><input v-model="location" /></FormField>
      <p v-if="error" class="error form-error">{{ error }}</p>
      <div class="actions">
        <UiButton variant="secondary" @click="emit('close')">キャンセル</UiButton>
        <UiButton type="submit" :disabled="saving">{{ saving ? '保存中…' : '追加' }}</UiButton>
      </div>
    </form>
  </UiDialog>
  <AlertModal v-model="validationError" />
</template>

<style scoped>
.record-form { padding: 20px; display: grid; gap: 14px; }
.record-form h2 { margin: 0; font-size: 16px; }
.type-chips { display: flex; flex-wrap: wrap; gap: 6px; }
.chip { padding: 6px 12px; border: 1px solid var(--line); border-radius: 16px; background: transparent; color: var(--text-medium); font-size: 13px; }
.chip.active { color: var(--primary); border-color: var(--primary); background: var(--primary-soft); }
.field-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }
.record-form :deep(textarea.memo) { min-height: 80px; }
.form-error { margin: 0; font-size: 13px; }
.actions { display: flex; justify-content: flex-end; gap: 8px; }
</style>
