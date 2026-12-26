<script lang="ts">
// ─────────────────────────────────────────────────────────────────────────
// メールタブ。Gmail に届いたメールを要約して報告する機能の設定と結果（issue #263 の最初の版）。
//   - 設定: 有効化（説明への同意つき）・まとめの時刻・急ぎの通知・保存日数・状態
//   - 除外ルール: 要約しないメールの条件
//   - メール: 受信したメールと要約の一覧
// Gmail のメールそのもの（既読・ラベル・受信箱）は変えない。
// ─────────────────────────────────────────────────────────────────────────
import { PageTabs } from "$lib/components/ui";
import { activeBot } from "$lib/stores/activeBot";
import MailList from "./mail/MailList.svelte";
import MailRules from "./mail/MailRules.svelte";
import MailSettings from "./mail/MailSettings.svelte";

const TABS = [
	{ id: "settings", label: "設定", icon: "settings" },
	{ id: "rules", label: "除外ルール", icon: "filter_alt" },
	{ id: "messages", label: "メール", icon: "mail" },
];
let active = $state("settings");
</script>

<section class="tab-view">
	<PageTabs tabs={TABS} bind:active label="メールの項目" />
	<!-- Bot を切り替えたら、入力中の内容や一覧を引き継がずに作り直す -->
	{#key $activeBot?.id}
		{#if active === "settings"}
			<MailSettings />
		{:else if active === "rules"}
			<MailRules />
		{:else}
			<MailList />
		{/if}
	{/key}
</section>
