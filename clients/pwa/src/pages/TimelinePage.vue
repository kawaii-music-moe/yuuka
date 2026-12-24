<script setup lang="ts">
import { onMounted, type Ref, ref, watch } from "vue";
import {
	agentGateway,
	type TimelineDay,
	type TimelinePlanBlock,
	type TimelinePlanInput,
} from "@/api";
import { ApiError } from "@/api/http";
import AppIcon from "@/components/AppIcon.vue";
import PageState from "@/components/PageState.vue";
import TimelinePlanModal from "@/components/timeline/TimelinePlanModal.vue";
import TimelineRecordModal, {
	type TimelineRecordForm,
} from "@/components/timeline/TimelineRecordModal.vue";
import UiButton from "@/components/UiButton.vue";
import UiDialog from "@/components/UiDialog.vue";
import { useAsyncState } from "@/composables/useAsyncState";
import { openDatePicker } from "@/utils/datePicker";
import { localDateKey } from "@/utils/format";
import { readAsBase64, shrinkForUpload } from "@/utils/media";
import {
	planTimeRange,
	planTypeIcon,
	planTypeLabel,
	recordTime,
	recordTypeIcon,
	recordTypeLabel,
	timelineDayLabel,
	transitText,
} from "@/utils/timeline";

// デイリータイムライン（その日の計画と記録）。管理画面から移した。前後の矢印は計画か記録のある日へ飛ぶ。
const today = localDateKey(new Date());
const day = ref(today);
const view = ref<"plan" | "record">("plan");
const data = ref<TimelineDay>({ blocks: [], records: [] });
const neighbors = ref<{ prev: string | null; next: string | null }>({
	prev: null,
	next: null,
});
const { loading, error, run } = useAsyncState();

const planOpen = ref(false);
const editing = ref<TimelinePlanBlock | null>(null);
const recordOpen = ref(false);
const saving = ref(false);
const saveError = ref("");
const deleting = ref<{ kind: "plan" | "record"; id: number } | null>(null);
const deleteError = ref("");

async function loadDay() {
	const target = day.value;
	const result = await run(
		() => agentGateway.getTimelineDay(target),
		"タイムラインを取得できません。",
	);
	if (result && target === day.value) data.value = result;
}
async function loadNeighbors() {
	const target = day.value;
	neighbors.value = { prev: null, next: null };
	try {
		const result = await agentGateway.getTimelineNeighbors(target);
		// 連打で日付が進んでいたら古い応答は捨てる。
		if (target === day.value) neighbors.value = result;
	} catch {
		// 前後が分からなくても、日付の選択からは移動できる。
	}
}
onMounted(() => {
	loadDay();
	loadNeighbors();
});
watch(day, () => {
	loadDay();
	loadNeighbors();
});

function pick(event: Event) {
	const value = (event.target as HTMLInputElement).value;
	if (value) day.value = value;
}

function describe(cause: unknown, fallback: string) {
	return cause instanceof ApiError &&
		cause.status === 400 &&
		cause.serverMessage
		? `入力内容を確認してください（${cause.serverMessage}）。`
		: fallback;
}

function openPlan(block: TimelinePlanBlock | null) {
	editing.value = block;
	saveError.value = "";
	planOpen.value = true;
}
function openRecord() {
	saveError.value = "";
	recordOpen.value = true;
}

/** 保存して、フォーム（`open`）を閉じてその日を読み直す。失敗したら開いたまま、フォームに理由を出す。 */
async function submit(
	open: Ref<boolean>,
	action: () => Promise<unknown>,
	failureMessage: (cause: unknown) => string,
) {
	saving.value = true;
	saveError.value = "";
	try {
		await action();
		open.value = false;
		await loadDay();
	} catch (cause) {
		saveError.value = failureMessage(cause);
	} finally {
		saving.value = false;
	}
}

const savePlan = (plan: TimelinePlanInput) =>
	submit(
		planOpen,
		() =>
			editing.value
				? agentGateway.updateTimelinePlan(editing.value.id, plan)
				: agentGateway.addTimelinePlan(plan),
		(cause) => describe(cause, "計画を保存できませんでした。"),
	);

async function sendRecord(form: TimelineRecordForm) {
	if (form.kind === "media") {
		// 写真は送る前に縮小する（描画できない形式・動画はそのまま）。
		const file = form.file.type.startsWith("image/")
			? await shrinkForUpload(form.file)
			: form.file;
		await agentGateway.uploadTimelineMedia({
			date: day.value,
			base64: await readAsBase64(file),
			mimeType: file.type,
			title: form.title || undefined,
			location: form.location || undefined,
		});
	} else {
		await agentGateway.addTimelineRecord({
			date: day.value,
			type: form.type,
			title: form.title || undefined,
			content: form.content || undefined,
			location: form.location || undefined,
			amount: form.amount,
			category: form.category,
		});
	}
}
const saveRecord = (form: TimelineRecordForm) =>
	submit(
		recordOpen,
		() => sendRecord(form),
		(cause) =>
			cause instanceof ApiError && cause.status === 413
				? "ファイルが大きすぎます。"
				: describe(cause, "記録を追加できませんでした。"),
	);

function askDelete(kind: "plan" | "record", id: number) {
	deleteError.value = "";
	deleting.value = { kind, id };
}
async function confirmDelete() {
	const target = deleting.value;
	if (!target) return;
	try {
		if (target.kind === "plan")
			await agentGateway.deleteTimelinePlan(target.id);
		else await agentGateway.deleteTimelineRecord(target.id);
		deleting.value = null;
		planOpen.value = false;
		await loadDay();
	} catch {
		deleteError.value = "削除できませんでした。もう一度お試しください。";
	}
}
</script>

<template>
  <section class="timeline-page">
    <div class="day-nav">
      <button class="nav-button" type="button" aria-label="前の日" :title="neighbors.prev ? undefined : 'これより前の計画・記録はありません'" :disabled="!neighbors.prev" @click="day = neighbors.prev ?? day">
        <AppIcon name="chevron_left" />
      </button>
      <label class="day-picker">
        <AppIcon name="calendar_month" />
        <span>{{ timelineDayLabel(day) }}</span>
        <input type="date" :value="day" aria-label="表示する日" @click="openDatePicker" @change="pick" />
      </label>
      <button class="nav-button" type="button" aria-label="次の日" :title="neighbors.next ? undefined : 'これより後の計画・記録はありません'" :disabled="!neighbors.next" @click="day = neighbors.next ?? day">
        <AppIcon name="chevron_right" />
      </button>
      <UiButton v-if="day !== today" variant="text" class="today" @click="day = today">今日</UiButton>
    </div>

    <div class="toolbar">
      <div class="tabs" role="tablist" aria-label="表示">
        <button type="button" role="tab" :aria-selected="view === 'plan'" :class="{ active: view === 'plan' }" @click="view = 'plan'">計画</button>
        <button type="button" role="tab" :aria-selected="view === 'record'" :class="{ active: view === 'record' }" @click="view = 'record'">記録</button>
      </div>
      <UiButton v-if="view === 'plan'" icon="add" @click="openPlan(null)">計画を追加</UiButton>
      <UiButton v-else icon="add" @click="openRecord">記録を追加</UiButton>
    </div>

    <PageState :loading="loading" :error="error" />
    <template v-if="!loading && !error">
      <ul v-if="view === 'plan'" class="items">
        <li v-if="!data.blocks.length" class="state-text">計画はまだありません。</li>
        <li v-for="block in data.blocks" :key="block.id">
          <button type="button" class="item plan" @click="openPlan(block)">
            <AppIcon :name="planTypeIcon(block.type)" class="item-icon" />
            <span class="item-body">
              <span class="item-meta">{{ [planTimeRange(block.start_time, block.end_time), planTypeLabel(block.type)].filter(Boolean).join(' · ') }}</span>
              <strong>{{ block.title }}</strong>
              <span v-if="block.type === 'transit' && (block.transit_from || block.transit_to)" class="item-text">{{ transitText(block.transit_from, block.transit_to, block.transit_line) }}</span>
              <span v-if="block.description" class="item-text">{{ block.description }}</span>
            </span>
          </button>
        </li>
      </ul>
      <ul v-else class="items">
        <li v-if="!data.records.length" class="state-text">記録はまだありません。</li>
        <li v-for="record in data.records" :key="record.id" class="item record">
          <AppIcon :name="recordTypeIcon(record.type)" class="item-icon" />
          <div class="item-body">
            <span class="item-meta">{{ [recordTime(record.recorded_at), recordTypeLabel(record.type)].filter(Boolean).join(' · ') }}</span>
            <strong v-if="record.title">{{ record.title }}</strong>
            <span v-if="record.type === 'expense' && record.amount != null" class="item-text">¥{{ Number(record.amount).toLocaleString() }} · {{ record.expense_category ?? '' }}</span>
            <span v-if="record.content" class="item-text">{{ record.content }}</span>
            <template v-if="record.media_path">
              <!-- 記録の動画に字幕は無い -->
              <video v-if="record.media_type === 'video'" class="media" :src="agentGateway.timelineMediaUrl(record.media_path)" controls muted preload="metadata"></video>
              <a v-else :href="agentGateway.timelineMediaUrl(record.media_path)" target="_blank" rel="noopener"><img class="media" :src="agentGateway.timelineMediaUrl(record.media_path)" :alt="record.title ?? '写真'" loading="lazy" /></a>
            </template>
            <span v-if="record.location" class="item-text location"><AppIcon name="place" />{{ record.location }}</span>
          </div>
          <button type="button" class="icon-button delete" aria-label="この記録を削除" title="削除" @click="askDelete('record', record.id)"><AppIcon name="delete" /></button>
        </li>
      </ul>
    </template>
  </section>

  <TimelinePlanModal :open="planOpen" :date="day" :editing="editing" :saving="saving" :error="saveError" @close="planOpen = false" @save="savePlan" @delete="(id) => askDelete('plan', id)" />
  <TimelineRecordModal :open="recordOpen" :saving="saving" :error="saveError" @close="recordOpen = false" @save="saveRecord" />
  <UiDialog :open="deleting !== null" @close="deleting = null">
    <div class="confirm">
      <p>{{ deleting?.kind === 'plan' ? 'この計画を削除しますか？' : 'この記録を削除しますか？' }}</p>
      <p v-if="deleteError" class="error">{{ deleteError }}</p>
      <div class="confirm-actions">
        <UiButton variant="secondary" @click="deleting = null">キャンセル</UiButton>
        <UiButton class="danger" @click="confirmDelete">削除</UiButton>
      </div>
    </div>
  </UiDialog>
</template>

<style scoped>
.timeline-page { max-width: 820px; margin: 0 auto; }
.day-nav { display: flex; align-items: center; justify-content: center; gap: 8px; border-bottom: 1px solid var(--line); padding-bottom: 10px; position: relative; }
.nav-button { display: grid; place-items: center; width: 36px; height: 36px; border: 0; border-radius: 50%; background: transparent; color: var(--text-high); }
.nav-button:disabled { color: var(--text-medium); opacity: .4; }
.day-picker { position: relative; display: flex; align-items: center; gap: 6px; font-weight: 600; font-size: 15px; color: var(--primary); cursor: pointer; padding: 0 8px; }
.day-picker input { position: absolute; inset: 0; opacity: 0; cursor: pointer; }
.today { position: absolute; right: 0; }
.toolbar { display: flex; align-items: center; justify-content: space-between; gap: 12px; margin: 14px 0; }
.tabs { display: flex; gap: 4px; }
.tabs button { padding: 8px 16px; border: 0; border-radius: 18px; background: transparent; color: var(--text-medium); font-weight: 600; font-size: 14px; }
.tabs button.active { color: var(--primary); background: var(--primary-soft); }
.items { list-style: none; margin: 0; padding: 0; display: grid; gap: 8px; }
.item { display: flex; align-items: flex-start; gap: 12px; width: 100%; padding: 14px; border: 1px solid var(--line); border-radius: 6px; background: var(--surface-1); color: var(--text-high); text-align: left; font: inherit; }
button.item:hover { border-color: var(--primary); }
.item-icon { color: var(--primary); flex: none; margin-top: 2px; }
.item-body { display: grid; gap: 4px; min-width: 0; flex: 1; }
.item-body strong { font-size: 15px; overflow-wrap: anywhere; }
.item-meta { font-size: 12px; color: var(--text-medium); }
.item-text { font-size: 13px; color: var(--text-medium); white-space: pre-wrap; overflow-wrap: anywhere; }
.location { display: inline-flex; align-items: center; gap: 4px; }
.location :deep(.material-symbols-outlined) { font-size: 16px; }
.media { display: block; max-width: 100%; max-height: 320px; margin-top: 6px; border-radius: 6px; }
.icon-button.delete { flex: none; width: 36px; height: 36px; display: grid; place-items: center; border: 0; border-radius: 50%; background: transparent; color: var(--text-medium); }
.icon-button.delete:hover { color: #cf6679; background: rgba(255,255,255,.06); }
.confirm { padding: 20px; }
.confirm p { margin: 0 0 10px; }
.confirm-actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: 16px; }
.danger { background: #cf6679; border-color: #cf6679; }
@media (max-width: 640px) {
  .toolbar .ui-button { min-height: 38px; }
}
</style>
