<script setup lang="ts">
import { ref, watch } from "vue";
import type { TimelineRecordType } from "@/api";
import { cameraCaptureAvailable } from "@/utils/camera";
import { EXPENSE_CATEGORIES, RECORD_TYPES } from "@/utils/timeline";
import AlertModal from "../AlertModal.vue";
import FormDialog from "../FormDialog.vue";
import FormField from "../FormField.vue";
import UiButton from "../UiButton.vue";
import TypeChips from "./TypeChips.vue";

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
/** 写真を撮る（スマホ・タブレットだけ）。 */
const cameraInput = ref<HTMLInputElement>();
const canCapture = cameraCaptureAvailable();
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
	},
);

/** 選んだ（撮った）ファイルにする。選ばずに閉じたときは、前に選んだものを残す。 */
function pickFile(event: Event) {
	const target = event.target as HTMLInputElement;
	const picked = target.files?.[0];
	target.value = ""; // 同じファイルを選び直しても change が発火するようにする
	if (picked) file.value = picked;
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
  <FormDialog :open="open" title="記録を追加" submit-label="追加" :saving="saving" :error="error" @close="emit('close')" @submit="save">
    <TypeChips v-model="type" :options="RECORD_TYPES" />
    <div v-if="type === 'media'" class="media-pick">
      <UiButton variant="secondary" icon="photo_library" @click="fileInput?.click()"><span class="file-name">{{ file?.name ?? '写真・動画を選ぶ' }}</span></UiButton>
      <UiButton v-if="canCapture" variant="secondary" icon="photo_camera" @click="cameraInput?.click()">写真を撮る</UiButton>
      <input ref="fileInput" class="file-input" type="file" accept="image/*,video/*" @change="pickFile" />
      <input v-if="canCapture" ref="cameraInput" class="file-input" type="file" accept="image/*" capture="environment" @change="pickFile" />
    </div>
    <div v-if="type === 'expense'" class="field-grid">
      <FormField label="金額（円）"><input v-model.number="amount" type="number" min="1" inputmode="numeric" /></FormField>
      <FormField label="分類">
        <select v-model="category"><option v-for="name in EXPENSE_CATEGORIES" :key="name" :value="name">{{ name }}</option></select>
      </FormField>
    </div>
    <FormField :label="type === 'expense' ? '内容（任意）' : 'タイトル'"><input v-model="title" /></FormField>
    <FormField v-if="type !== 'media'" label="メモ（任意）"><textarea v-model="content" class="memo" /></FormField>
    <FormField label="場所（任意）"><input v-model="location" /></FormField>
  </FormDialog>
  <AlertModal v-model="validationError" />
</template>

<style scoped>
.field-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }
.media-pick { display: grid; gap: 8px; }
.media-pick > * { min-width: 0; }
.file-name { min-width: 0; overflow: hidden; text-overflow: ellipsis; }
.file-input { display: none; }
</style>
