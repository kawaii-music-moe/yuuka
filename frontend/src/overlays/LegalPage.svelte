<script lang="ts">
// 利用規約・プライバシーポリシーの共通の枠。本文は children で渡す。
// 運営者の情報（OPERATOR_NAME / OPERATOR_CONTACT）を差し込み、運営者が自分のページを用意している
// （TERMS_URL / PRIVACY_POLICY_URL）ときは、そちらへ移る。

import { onMount, type Snippet } from "svelte";
import { authApi } from "$lib/api/services";
import { contactHref, externalLegalUrl, type LegalPath } from "$lib/legalUrls";
import GuidePage from "./GuidePage.svelte";

interface Props {
	icon: string;
	title: string;
	subtitle: string;
	path: LegalPath;
	children: Snippet;
}

let { icon, title, subtitle, path, children }: Props = $props();

let ready = $state(false);
let failed = $state(false);
let operatorName = $state("");
let operatorContact = $state("");
const contactLink = $derived(contactHref(operatorContact));

onMount(async () => {
	try {
		const legal = await authApi.legal();
		const external = externalLegalUrl(
			path === "/terms" ? legal.termsUrl : legal.privacyPolicyUrl,
			path,
			window.location.origin,
		);
		if (external) {
			window.location.replace(external);
			return;
		}
		operatorName = legal.operatorName;
		operatorContact = legal.operatorContact;
	} catch {
		failed = true;
	}
	ready = true;
});
</script>

{#if ready}
	<GuidePage {icon} {title} {subtitle} backLabel="ログイン画面に戻る" backTo="/login">
		<div class="usage-section">
			<p>
				この文面は、Yuuka に付属するテンプレートです。このサーバーの運営者が、内容を確認したうえで使うか、自分で用意したページに差し替えます。
			</p>
		</div>

		{@render children()}

		<div class="usage-section">
			<h3>運営者とお問い合わせ先</h3>
			{#if failed}
				<p>運営者の情報を取得できませんでした。時間をおいて開き直してください。</p>
			{:else}
				<ul>
					<li><strong>運営者:</strong> {operatorName || "未設定"}</li>
					<li>
						<strong>連絡先:</strong>
						{#if contactLink}
							<a href={contactLink}>{operatorContact}</a>
						{:else}
							{operatorContact || "未設定"}
						{/if}
					</li>
				</ul>
			{/if}
		</div>
	</GuidePage>
{/if}
