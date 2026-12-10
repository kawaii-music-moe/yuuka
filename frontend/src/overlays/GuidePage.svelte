<script lang="ts">
// 公開ルートの読み物ページ（利用ガイド・利用規約・プライバシーポリシー・タスクガイド）の共通の枠。
// 見出し（アイコン・英字タイトル・副題）と本文の器、戻るボタンを持つ。本文は children で渡す。

import type { Snippet } from "svelte";
import { Icon } from "$lib/components/ui";
import { goto } from "$lib/router";

interface Props {
	/** 見出しの Material Symbols アイコン名 */
	icon: string;
	title: string;
	subtitle: string;
	/** 戻るボタンの文言と遷移先 */
	backLabel: string;
	backTo: string;
	/** 戻るボタンの行を縦並びの flex にする（利用ガイドの既存の見た目） */
	stackFooter?: boolean;
	children: Snippet;
}

let {
	icon,
	title,
	subtitle,
	backLabel,
	backTo,
	stackFooter = false,
	children,
}: Props = $props();
</script>

<div class="overlay active">
	<div class="usage-card">
		<div class="login-header">
			<div class="usage-title-row">
				<div class="logo-icon-container">
					<Icon name={icon} class="usage-title-icon" />
				</div>
				<h1 class="usage-title">{title}</h1>
			</div>
			<p class="usage-subtitle">{subtitle}</p>
		</div>

		<div class="usage-content">
			{@render children()}
		</div>

		<div class="usage-footer" class:usage-footer-stack={stackFooter}>
			<button
				type="button"
				class="btn btn-secondary usage-back-btn"
				onclick={() => goto(backTo)}>{backLabel}</button
			>
		</div>
	</div>
</div>

<style>
	.usage-title-row {
		display: flex;
		align-items: center;
		justify-content: center;
		gap: 12px;
		margin-bottom: 12px;
	}
	.logo-icon-container {
		width: 48px;
		height: 48px;
		display: flex;
		align-items: center;
		justify-content: center;
		background-color: var(--surface-1dp);
		border: 1px solid var(--border-matte);
		border-radius: 50%;
	}
	.usage-title-row :global(.usage-title-icon) {
		font-size: 24px;
		color: var(--color-primary);
	}
	.usage-title {
		font-size: 1.5rem;
		margin: 0;
		text-transform: uppercase;
		letter-spacing: 0.05em;
	}
	.usage-subtitle {
		margin-bottom: 16px;
	}
	.usage-footer {
		margin-top: 24px;
		text-align: center;
	}
	.usage-footer-stack {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 12px;
	}
	.usage-back-btn {
		min-width: 150px;
	}
</style>
