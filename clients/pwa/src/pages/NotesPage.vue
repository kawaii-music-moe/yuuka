<script setup lang="ts">
import { onMounted, ref } from "vue";
import { useRoute, useRouter } from "vue-router";
import { agentGateway } from "@/api";
import FormField from "@/components/FormField.vue";
import PageState from "@/components/PageState.vue";
import PageTitle from "@/components/PageTitle.vue";
import UiButton from "@/components/UiButton.vue";
import { useAsyncState } from "@/composables/useAsyncState";
import { useSavedNotice } from "@/composables/useSavedNotice";

const note = ref<{ title: string; body: string }>();
const { loading, error, run } = useAsyncState();
const { visible: saved, show: showSaved } = useSavedNotice();
const saveError = ref("");
const router = useRouter();
const route = useRoute();

async function load() {
	const result = await run(
		() => agentGateway.getSharedNote(),
		"共有ノートを取得できません。",
	);
	if (result) note.value = { title: result.title, body: result.body };
}

async function save() {
	if (!note.value) return;
	saveError.value = "";
	try {
		const result = await agentGateway.saveSharedNote(note.value);
		note.value = { title: result.title, body: result.body };
		showSaved();
		// 保存したら開いた元（設定・チャット）へ戻る。
		await router.push(route.query.from === "settings" ? "/settings" : "/chat");
	} catch {
		saveError.value =
			"共有ノートを保存できませんでした。もう一度お試しください。";
	}
}

onMounted(load);
</script>

<template>
  <section>
    <PageTitle title="共有ノート" description="エージェントと共有する長期メモです">
      <template #actions><UiButton :disabled="!note" @click="save">保存</UiButton></template>
    </PageTitle>
    <PageState :loading="loading" :error="error" />
    <form v-if="note" class="note-form" @submit.prevent="save">
      <FormField label="タイトル"><input v-model="note.title" /></FormField>
      <FormField label="本文（Markdown）"><textarea v-model="note.body" spellcheck="false" /></FormField>
      <p v-if="saved" class="saved">保存しました。</p>
      <p v-if="saveError" class="error save-error">{{ saveError }}</p>
    </form>
  </section>
</template>

<style scoped>
.note-form { max-width: 850px; display: grid; gap: 16px; }
.note-form textarea { min-height: 430px; font-family: ui-monospace, SFMono-Regular, Consolas, monospace; font-size: 13px; }
.saved { color: var(--primary); font-size: 13px; margin: 0; }
.save-error { font-size: 13px; margin: 0; }
</style>
