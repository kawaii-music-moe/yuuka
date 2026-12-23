<script setup lang="ts">
import { onMounted, ref } from "vue";
import {
	disableOnThisDevice,
	enableOnThisDevice,
	getPushState,
	isThisDeviceRegistered,
	PushPermissionError,
	type PushState,
	pushSupport,
	removeAllDevices,
	savePushSettings,
} from "@/api/push";
import ContentSection from "./ContentSection.vue";
import UiButton from "./UiButton.vue";

// プッシュ通知の設定。変更はすぐに反映する（設定画面の「保存」とは別）。
const support = pushSupport();
const state = ref<PushState>();
const registered = ref(false);
const busy = ref(false);
const error = ref("");
// 失敗したら描き直して、チェックボックスの見た目をサーバーの設定に戻す。
const failures = ref(0);

async function load() {
	const next = await getPushState();
	registered.value = await isThisDeviceRegistered(next);
	state.value = next;
}

/** 操作して、結果をサーバーから読み直す。 */
async function change(action: () => Promise<void>) {
	busy.value = true;
	error.value = "";
	try {
		await action();
	} catch (cause) {
		failures.value += 1;
		error.value =
			cause instanceof PushPermissionError
				? "通知が許可されていません。ブラウザか端末の設定で、このサイトの通知を許可してください。"
				: "プッシュ通知の設定を変更できませんでした。もう一度お試しください。";
	}
	try {
		await load();
	} catch {
		error.value ||= "プッシュ通知の設定を取得できませんでした。";
	}
	busy.value = false;
}
onMounted(() => change(async () => {}));

const isChecked = (event: Event) => (event.target as HTMLInputElement).checked;
</script>

<template>
  <ContentSection title="プッシュ通知" description="PWA を閉じていても、リマインド・予定・定期報告などのお知らせを端末に届けます。">
    <p v-if="error" class="error push-error" role="alert">{{ error }}</p>
    <p v-if="state && !state.publicKey" class="hint">このサーバーではプッシュ通知を使えません。</p>
    <div v-else-if="state" :key="failures" class="push">
      <label class="push-check">
        <input type="checkbox" :checked="state.enabled" :disabled="busy" @change="change(() => savePushSettings({ enabled: isChecked($event) }))" />
        <span>プッシュ通知を受け取る</span>
      </label>
      <p v-if="state.discordLinked" class="hint">Discord と連携しているため、最初はオフになっています。オンにすると、Discord とこの通知の両方に届きます。</p>
      <template v-if="state.enabled">
        <div class="push-device">
          <div>
            <strong>{{ registered ? 'この端末で受け取っています' : 'この端末では受け取っていません' }}</strong>
            <p v-if="support === 'install'">iPhone・iPad では、共有メニューの「ホーム画面に追加」で追加した Yuuka を開くと設定できます。</p>
            <p v-else-if="support === 'unsupported'">このブラウザはプッシュ通知に対応していません。</p>
            <p v-else>登録済みの端末: {{ state.endpoints.length }} 台</p>
          </div>
          <UiButton v-if="registered" variant="secondary" :disabled="busy" @click="change(disableOnThisDevice)">受け取らない</UiButton>
          <UiButton v-else-if="support === 'ok'" variant="secondary" :disabled="busy" @click="change(() => enableOnThisDevice(state?.publicKey ?? ''))">この端末で受け取る</UiButton>
        </div>
        <label class="push-check">
          <input type="checkbox" :checked="state.hideContent" :disabled="busy" @change="change(() => savePushSettings({ hideContent: isChecked($event) }))" />
          <span>通知の内容を隠す</span>
        </label>
        <p class="hint">オンにすると、ロック画面などに予定や家計の内容を出さず、「新しいお知らせがあります。」とだけ表示します。</p>
      </template>
      <UiButton v-if="state.endpoints.length > 0" variant="text" class="push-remove" :disabled="busy" @click="change(removeAllDevices)">すべての端末の登録を外す</UiButton>
    </div>
  </ContentSection>
</template>

<style scoped>
.push { display: grid; gap: 10px; }
.push-check { display: flex; align-items: center; gap: 8px; font-size: 14px; color: var(--text-high); }
.push-check input { width: 18px; height: 18px; accent-color: var(--primary); }
.push-device { display: flex; justify-content: space-between; align-items: center; gap: 12px; background: var(--primary-soft); border-left: 3px solid var(--primary); padding: 13px; }
.push-device strong { font-size: 14px; }
.push-device p { font-size: 12px; color: var(--text-medium); margin: 4px 0 0; }
.push-device .ui-button { flex-shrink: 0; }
.hint { font-size: 12px; color: var(--text-medium); margin: 0; }
.push-error { font-size: 13px; margin: 0 0 10px; }
.push-remove { justify-self: start; }
</style>
