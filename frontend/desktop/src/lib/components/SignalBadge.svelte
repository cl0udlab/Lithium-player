<script lang="ts">
	import { formatQuality, formatRate } from '../format'
	import { player } from '../stores/player.svelte'

	const signal = $derived(player.signal)
	const label = $derived.by(() => {
		if (!signal) return ''
		if (signal.bitPerfect) return '位元完美'
		return signal.output.exclusive ? '獨佔' : '共享'
	})
	const detail = $derived(
		signal
			? `${formatQuality(signal.source)} → ${signal.output.device}，${formatRate(signal.output.sampleRate)}`
			: ''
	)
</script>

{#if signal}
	<a
		href="#/audio"
		title={detail}
		class="hidden shrink-0 rounded-md border px-2 py-1 text-[11px] leading-none font-medium whitespace-nowrap lg:block {signal.bitPerfect
			? 'border-success/40 text-success'
			: 'border-line/15 text-fg-muted hover:text-fg'}"
	>
		{label} · {formatRate(signal.output.sampleRate)}
	</a>
{/if}
