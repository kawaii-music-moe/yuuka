<script setup lang="ts">
import { onMounted, ref } from "vue";
import { type AgentSettings, agentGateway } from "@/api";
import {
	ANDROID_APK_URL,
	type AndroidAppInfo,
	formatBytes,
	getAndroidAppInfo,
} from "@/api/androidApp";
import { GEMINI_MODELS } from "@/api/models";
import ContentSection from "@/components/ContentSection.vue";
import FormField from "@/components/FormField.vue";
import PageState from "@/components/PageState.vue";
import PageTitle from "@/components/PageTitle.vue";
import PushSettings from "@/components/PushSettings.vue";
import SettingRow from "@/components/SettingRow.vue";
import UiButton from "@/components/UiButton.vue";
import { useAsyncState } from "@/composables/useAsyncState";
import { useSavedNotice } from "@/composables/useSavedNotice";

const settings = ref<AgentSettings>();
const { loading, error, run } = useAsyncState();
const { visible: saved, show: showSaved } = useSavedNotice();
const saveError = ref("");
// Android アプリ（APK）の配布情報。未配置なら null（案内だけ出す）。取得の失敗は設定画面の他の機能に影響させない。
const androidApp = ref<AndroidAppInfo | null>();
onMounted(async () => {
	try {
		androidApp.value = await getAndroidAppInfo();
	} catch {
		androidApp.value = null;
	}
});
onMounted(async () => {
	settings.value = await run(
		() => agentGateway.getSettings(),
		"設定を取得できません。",
	);
});
async function save() {
	if (!settings.value) return;
	saveError.value = "";
	try {
		settings.value = await agentGateway.saveSettings(settings.value);
		showSaved();
	} catch {
		saveError.value = "設定を保存できませんでした。もう一度お試しください。";
	}
}
async function authorize() {
	saveError.value = "";
	try {
		const result = await agentGateway.startGoogleAuthorization();
		window.open(result.authorizationUrl, "_blank", "noopener,noreferrer");
	} catch {
		saveError.value =
			"Google 連携を開始できませんでした。もう一度お試しください。";
	}
}
</script>
<template>
  <section>
    <PageTitle title="設定" description="エージェントの連携と応答方針を管理します">
      <template #actions><UiButton :disabled="!settings" @click="save">保存</UiButton></template>
    </PageTitle>
    <PageState :loading="loading" :error="error"/>
    <form v-if="settings" class="settings-form" @submit.prevent="save">
      <p v-if="saved" class="saved">保存しました。</p>
      <p v-if="saveError" class="error save-error">{{ saveError }}</p>
      <ContentSection title="Google 連携">
        <SettingRow :title="settings.googleConnected ? '接続済み' : '未接続'">
          <p>{{ settings.googleAccount ?? 'カレンダーとタスクの連携を有効にします。' }}</p>
          <template #action><UiButton variant="secondary" @click="authorize">{{ settings.googleConnected ? '再認証' : '連携する' }}</UiButton></template>
        </SettingRow>
      </ContentSection>
      <ContentSection title="AI 応答">
        <div class="field-grid">
          <FormField label="使用モデル">
            <select v-model="settings.model">
              <option v-for="modelName in GEMINI_MODELS" :key="modelName" :value="modelName">{{ modelName }}</option>
            </select>
          </FormField>
        </div>
        <p class="hint">管理画面の「あなたの設定 › AI モデル」と同じ設定です。秘書の Bot はこのモデルで応答します。</p>
      </ContentSection>
      <PushSettings />
      <ContentSection title="共有ノート">
        <SettingRow title="エージェントと共有する長期メモ">
          <p>好み・決まりごとなど、エージェントに覚えておいてほしいことを書いておけます。</p>
          <template #action><UiButton variant="secondary" to="/notes?from=settings">開く</UiButton></template>
        </SettingRow>
      </ContentSection>
      <ContentSection title="Android アプリ">
        <SettingRow :title="androidApp ? `バージョン ${androidApp.versionName}（${formatBytes(androidApp.size)}）` : '配信されていません'">
          <p v-if="androidApp">インストールして開き、「ログイン」からこのアカウントで承認してください。</p>
          <p v-else-if="androidApp === null">このサーバーには APK が置かれていません（本番のデプロイ時に JDK と Android SDK があればビルドされます）。</p>
          <template #action><UiButton v-if="androidApp" variant="secondary" icon="download" :href="ANDROID_APK_URL">ダウンロード</UiButton></template>
        </SettingRow>
      </ContentSection>
    </form>
  </section>
</template>
<style scoped>
.settings-form { max-width: 760px; }
.field-grid { display: grid; grid-template-columns: repeat(3,1fr); gap: 14px; }
.hint { font-size: 12px; color: var(--text-medium); margin: 8px 0 0; }
.saved { color: var(--primary); font-size: 13px; margin: 0 0 14px; }
.save-error { font-size: 13px; margin: 0 0 14px; }
@media (max-width: 640px) {
  .field-grid { grid-template-columns: 1fr; }
}
</style>
