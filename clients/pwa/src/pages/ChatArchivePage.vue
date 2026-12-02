<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from "vue";
import { agentGateway, type ChatMessage } from "@/api";
import AppIcon from "@/components/AppIcon.vue";
import ChatMessageItem from "@/components/chat/ChatMessageItem.vue";
import PageState from "@/components/PageState.vue";
import { useAsyncState } from "@/composables/useAsyncState";
import {
	archiveDayLabel,
	defaultArchiveDay,
	localDateKey,
} from "@/utils/format";

// 過去の会話（読むだけ）。チャット欄は毎日 0 時に空になるので、前の日の発言は日付を選んでここで読む。
const days = ref<string[]>([]); // 発言のある日（新しい順）
const day = ref<string>();
const messages = ref<ChatMessage[]>([]);
const daysState = useAsyncState();
const { loading, error, run } = useAsyncState(false);
const thread = ref<HTMLElement>();

const index = computed(() => (day.value ? days.value.indexOf(day.value) : -1));
// days は新しい順なので、前の日は index + 1、次の日は index - 1（発言の無い日は飛ばす）。
const older = computed(() => {
	if (!day.value) return undefined;
	if (index.value >= 0) return days.value[index.value + 1];
	return days.value.find((d) => d < (day.value ?? ""));
});
const newer = computed(() => {
	if (!day.value) return undefined;
	if (index.value > 0) return days.value[index.value - 1];
	if (index.value === 0) return undefined;
	return [...days.value].reverse().find((d) => d > (day.value ?? ""));
});
const today = localDateKey(new Date());

onMounted(async () => {
	const result = await daysState.run(
		() => agentGateway.listChatDays(),
		"会話のある日を取得できません。",
	);
	if (!result) return;
	days.value = result;
	day.value = defaultArchiveDay(result, today);
});

watch(day, async (target) => {
	if (!target) return;
	const result = await run(
		() => agentGateway.listChatMessages(target),
		"この日の会話を取得できません。",
	);
	messages.value = result ?? [];
	// 古い順に並ぶので、開いたらその日の最後（いちばん新しい発言）を見せる。
	await nextTick();
	thread.value?.scrollTo({ top: thread.value.scrollHeight });
});

// デスクトップのブラウザは入力欄の文字部分を押しても日付選択が開かないので、明示的に開く。
function openPicker(event: Event) {
	try {
		(event.target as HTMLInputElement).showPicker?.();
	} catch {
		// 開けない環境（古いブラウザ等）は、そのまま入力欄として使う。
	}
}
function pick(event: Event) {
	const value = (event.target as HTMLInputElement).value;
	if (value) day.value = value;
}
</script>

<template>
  <section class="archive-page">
    <div class="day-nav">
      <button class="nav-button" type="button" aria-label="前の日" :disabled="!older" @click="day = older">
        <AppIcon name="chevron_left" />
      </button>
      <label class="day-picker">
        <AppIcon name="calendar_month" />
        <span>{{ day ? archiveDayLabel(day) : '日付を選ぶ' }}</span>
        <input
          type="date"
          :value="day"
          :min="days.at(-1)"
          :max="days[0] ?? today"
          aria-label="表示する日"
          @click="openPicker"
          @change="pick"
        />
      </label>
      <button class="nav-button" type="button" aria-label="次の日" :disabled="!newer" @click="day = newer">
        <AppIcon name="chevron_right" />
      </button>
    </div>
    <PageState :loading="daysState.loading.value || loading" :error="daysState.error.value || error" />
    <p v-if="!daysState.loading.value && !daysState.error.value && !days.length" class="state-text">まだ会話がありません。</p>
    <div v-else-if="day && !loading && !error" ref="thread" class="thread">
      <p v-if="!messages.length" class="state-text">この日の会話はありません。</p>
      <ChatMessageItem v-for="message in messages" :key="message.id" :message="message" />
    </div>
  </section>
</template>

<style scoped>
.archive-page { max-width: 820px; margin: 0 auto; }
.day-nav { display: flex; align-items: center; justify-content: space-between; gap: 8px; border-bottom: 1px solid var(--line); padding-bottom: 10px; }
.nav-button { display: grid; place-items: center; width: 36px; height: 36px; border: 0; border-radius: 50%; background: transparent; color: var(--text-high); }
.nav-button:disabled { color: var(--text-medium); opacity: .4; }
.day-picker { position: relative; display: flex; align-items: center; gap: 6px; font-weight: 600; font-size: 15px; color: var(--primary); cursor: pointer; }
/* 見た目は見出しのまま、押すとブラウザの日付選択を開く。 */
.day-picker input { position: absolute; inset: 0; opacity: 0; cursor: pointer; }
.thread { max-height: calc(100dvh - 150px); overflow-y: auto; padding: 18px 2px; }
@media (max-width: 640px) {
  .archive-page { margin: 0 -16px; }
  .day-nav { padding: 0 8px 8px; }
  .thread { padding: 16px; max-height: calc(100dvh - 110px); }
}
</style>
