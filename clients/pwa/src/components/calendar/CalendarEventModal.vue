<script setup lang="ts">
import { ref, watch } from "vue";
import { agentGateway, type CalendarEvent } from "@/api";
import { ApiError } from "@/api/http";
import { localDateTimeKey } from "@/utils/format";
import AlertModal from "../AlertModal.vue";
import FormDialog from "../FormDialog.vue";
import FormField from "../FormField.vue";

// 予定の追加フォーム。`date` が入ったら開く。`YYYY-MM-DD` ならその日の 09:00〜10:00、
// `YYYY-MM-DDTHH:MM` ならその時刻から 1 時間を初期値にする。
const date = defineModel<string>("date", { default: "" });
const emit = defineEmits<{ created: [event: CalendarEvent] }>();

const form = ref({ title: "", startsAt: "", endsAt: "", description: "" });
const saving = ref(false);
const saveError = ref("");
const validationError = ref("");

watch(date, (value, previous) => {
	if (!value || previous) return;
	form.value = {
		title: "",
		startsAt: value.includes("T") ? value : `${value}T09:00`,
		endsAt: "",
		description: "",
	};
	handleStartChange();
	saveError.value = "";
});

function close() {
	date.value = "";
}

// 開始時刻を動かしたら、終了が開始より前にならないよう 1 時間後へ寄せる。
function handleStartChange() {
	const { startsAt, endsAt } = form.value;
	if (!startsAt || (endsAt && endsAt > startsAt)) return;
	const end = new Date(startsAt);
	end.setHours(end.getHours() + 1);
	form.value.endsAt = localDateTimeKey(end);
}

async function save() {
	const { title, startsAt, endsAt, description } = form.value;
	const missing = [
		!title.trim() && "タイトルを入力してください。",
		!startsAt && "開始日時を入力してください。",
		startsAt &&
			endsAt &&
			endsAt < startsAt &&
			"終了日時は開始日時より後にしてください。",
	].filter(Boolean);
	if (missing.length) {
		validationError.value = missing.join("\n");
		return;
	}
	saving.value = true;
	saveError.value = "";
	try {
		const created = await agentGateway.createCalendarEvent({
			title: title.trim(),
			startsAt,
			endsAt: endsAt || undefined,
			description: description.trim() || undefined,
		});
		emit("created", created);
		close();
	} catch (cause) {
		saveError.value =
			cause instanceof ApiError && cause.status === 400
				? "入力内容を確認してください。"
				: "予定を追加できませんでした。もう一度お試しください。";
	} finally {
		saving.value = false;
	}
}
</script>

<template>
  <FormDialog :open="Boolean(date)" title="予定を追加" submit-label="追加" saving-label="追加中…" :saving="saving" :error="saveError" @close="close" @submit="save">
    <FormField label="タイトル"><input v-model="form.title" placeholder="例: 打ち合わせ" /></FormField>
    <div class="time-grid">
      <FormField label="開始"><input v-model="form.startsAt" type="datetime-local" @change="handleStartChange" /></FormField>
      <FormField label="終了"><input v-model="form.endsAt" type="datetime-local" /></FormField>
    </div>
    <FormField label="メモ（任意）"><textarea v-model="form.description" class="memo" /></FormField>
  </FormDialog>
  <AlertModal v-model="validationError" />
</template>

<style scoped>
.time-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }
@media (max-width: 480px) { .time-grid { grid-template-columns: 1fr; } }
</style>
