<script lang="ts">
// cron 式ビルダーの右側。組み上がった式・フィールドごとの内訳・説明文を出す（表示だけ）。
import {
	buildCron,
	type CronState,
	describeCron,
	FIELDS,
	type FieldIndex,
	fieldExpr,
	hasDomAndDow,
} from "$lib/cronBuilder";

interface Props {
	schedule: CronState;
	/** 左で選んでいるフィールド（内訳で色を変える）。 */
	active: FieldIndex;
	onreset: () => void;
}

let { schedule, active, onreset }: Props = $props();

const expr = $derived(buildCron(schedule));
const description = $derived(describeCron(schedule));
</script>

<aside class="cb-summary" aria-label="生成された cron 式">
	<div class="cb-expression">
		<span class="cb-caption">CRON 式</span>
		<code>{expr}</code>
	</div>
	<dl class="cb-fields">
		{#each FIELDS as f, i (f.name)}
			<div class:current={i === active}>
				<dt>{f.name}</dt>
				<dd>{fieldExpr(schedule[i])}</dd>
			</div>
		{/each}
	</dl>
	<p class="cb-desc">{description}</p>
	{#if hasDomAndDow(schedule)}
		<p class="cb-notice">
			日と曜日を両方指定すると、どちらか一方が一致した日に実行されます。
		</p>
	{/if}
	<button type="button" class="cb-reset" onclick={onreset}>設定をリセット</button>
</aside>

<style>
	.cb-summary {
		display: flex;
		flex-direction: column;
		gap: 12px;
		min-width: 0;
	}
	.cb-expression {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 8px;
		padding: 14px;
		border-radius: var(--radius);
		background: var(--surface-1dp);
	}
	.cb-caption {
		font-size: 0.7rem;
		font-weight: 700;
		letter-spacing: 0.1em;
		color: var(--text-secondary);
	}
	.cb-expression code {
		font-family: var(--font-family-mono);
		font-size: 1.35rem;
		letter-spacing: 0.04em;
		color: var(--text-high);
		overflow-wrap: anywhere;
	}
	.cb-fields {
		display: grid;
		grid-template-columns: repeat(5, minmax(0, 1fr));
		gap: 4px;
		margin: 0;
		padding-bottom: 12px;
		border-bottom: 1px solid var(--border-divider);
		text-align: center;
	}
	.cb-fields dt {
		font-size: 0.7rem;
		color: var(--text-secondary);
	}
	.cb-fields dd {
		margin: 4px 0 0;
		font-family: var(--font-family-mono);
		font-size: 0.85rem;
		color: var(--text-primary);
		overflow-wrap: anywhere;
	}
	.cb-fields .current dt,
	.cb-fields .current dd {
		color: var(--color-primary);
		font-weight: 700;
	}
	.cb-desc {
		margin: 0;
		font-size: 0.88rem;
		line-height: 1.7;
		color: var(--text-primary);
	}
	.cb-notice {
		margin: 0;
		padding: 10px 12px;
		border-radius: var(--radius);
		background: color-mix(in srgb, #f5a623 14%, transparent);
		font-size: 0.78rem;
		line-height: 1.6;
		color: var(--text-primary);
	}
	.cb-reset {
		align-self: flex-start;
		padding: 0;
		border: 0;
		background: none;
		color: var(--text-secondary);
		font: inherit;
		font-size: 0.78rem;
		text-decoration: underline;
		cursor: pointer;
	}
</style>
