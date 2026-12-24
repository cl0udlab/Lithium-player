<script lang="ts">
	import { Button, PageHeader, Select, Slider, Switch } from '@lithium/ui'
	import { ArrowRight } from 'lucide-svelte'
	import type { Snippet } from 'svelte'
	import { formatQuality, formatRate } from '../format'
	import { audio } from '../stores/audio.svelte'
	import { player } from '../stores/player.svelte'

	const s = $derived(audio.settings!)
	const signal = $derived(player.signal)

	const BANDS = [
		'31 Hz',
		'62 Hz',
		'125 Hz',
		'250 Hz',
		'500 Hz',
		'1 kHz',
		'2 kHz',
		'4 kHz',
		'8 kHz',
		'16 kHz'
	]
	const PRESETS: { label: string; bands: number[] }[] = [
		{ label: '平坦', bands: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0] },
		{ label: '低音增強', bands: [6, 5, 4, 2, 0, 0, 0, 0, 0, 0] },
		{ label: '人聲', bands: [-2, -2, -1, 0, 2, 3, 3, 2, 0, -1] },
		{ label: '高音增強', bands: [0, 0, 0, 0, 0, 1, 2, 3, 4, 5] }
	]
	const RATES = [44100, 48000, 88200, 96000, 176400, 192000, 352800, 384000]

	const db = (value: number) => `${value > 0 ? '+' : ''}${value} dB`
	const options = <T,>(values: T[], label: (value: T) => string) =>
		values.map((value) => ({ value, label: label(value) }))

	// 開啟頁面時重新列出，才看得到剛插上的 DAC
	$effect(() => void audio.loadDevices().catch(() => {}))

	const devices = $derived([
		{ value: null as string | null, label: '系統預設' },
		...audio.devices.map((d) => ({ value: d.id as string | null, label: d.name })),
		...(s.deviceId && !audio.devices.some((d) => d.id === s.deviceId)
			? [{ value: s.deviceId as string | null, label: '先前選擇的裝置（未連接）' }]
			: [])
	])

	/** 為什麼現在不是位元完美，列出每一個原因 */
	const alterations = $derived.by(() => {
		if (!signal || signal.bitPerfect) return []
		return [
			!signal.output.exclusive && '共享模式會經過系統混音器',
			signal.resampled &&
				`重新取樣 ${formatRate(signal.source.sampleRate)} → ${formatRate(signal.output.sampleRate)}`,
			!signal.source.lossless && '音源是有損壓縮格式',
			signal.replayGainDb !== 0 && `ReplayGain ${db(Number(signal.replayGainDb.toFixed(1)))}`,
			signal.equalizer && '等化器已啟用'
		].filter((reason) => typeof reason === 'string')
	})

	function setBand(index: number, value: number) {
		audio.patch({ equalizer: { ...s.equalizer, bandsDb: s.equalizer.bandsDb.with(index, value) } })
	}
</script>

{#snippet setting(title: string, description: string, control: Snippet)}
	<div class="flex items-center justify-between gap-8 border-b border-line/5 py-4 last:border-0">
		<div class="min-w-0">
			<p class="text-sm font-medium">{title}</p>
			{#if description}<p class="mt-0.5 text-xs leading-relaxed text-fg-muted">
					{description}
				</p>{/if}
		</div>
		<div class="flex w-64 shrink-0 justify-end">{@render control()}</div>
	</div>
{/snippet}

<div class="max-w-3xl">
	<PageHeader title="音訊輸出" />

	{#if signal}
		<section class="mb-10 rounded-xl bg-surface p-5" aria-label="目前的訊號路徑">
			<div class="grid grid-cols-[1fr_auto_1fr] items-center gap-4 text-sm">
				<div class="min-w-0">
					<p class="text-xs text-fg-subtle">音源</p>
					<p class="mt-1 font-medium">{formatQuality(signal.source)}</p>
				</div>
				<ArrowRight class="h-4 w-4 text-fg-subtle" />
				<div class="min-w-0">
					<p class="truncate text-xs text-fg-subtle" title={signal.output.device}>
						{signal.output.device}
					</p>
					<p class="mt-1 font-medium">
						{signal.output.exclusive ? '獨佔' : '共享'} · {signal.output.bits} bit{signal.output
							.float
							? ' 浮點'
							: ''} · {formatRate(signal.output.sampleRate)}
						{#if signal.output.bufferMs}· 緩衝 {Math.round(signal.output.bufferMs)} ms{/if}
					</p>
				</div>
			</div>
			<p class="mt-4 text-sm {signal.bitPerfect ? 'text-success' : 'text-fg-muted'}">
				{signal.bitPerfect
					? '位元完美：送到裝置的資料與檔案完全相同。'
					: alterations.length
						? `訊號有經過處理：${alterations.join('、')}。`
						: '訊號有經過處理：音量不是 100%。'}
			</p>
		</section>
	{/if}

	<section class="mb-10">
		<h2 class="mb-1 text-lg font-bold">輸出裝置</h2>
		{@render setting('裝置', '', device)}
		{#snippet device()}
			<Select
				class="w-full"
				label="裝置"
				value={s.deviceId}
				options={devices}
				onchange={(deviceId) => audio.patch({ deviceId })}
			/>
		{/snippet}

		{@render setting(
			'獨佔模式',
			'略過 Windows 混音器，直接以音源的取樣率輸出。播放時其他程式不會有聲音。',
			exclusive
		)}
		{#snippet exclusive()}
			<Switch
				label="獨佔模式"
				bind:checked={() => s.exclusive, (exclusive) => audio.patch({ exclusive })}
			/>
		{/snippet}

		{#if s.exclusive}
			{@render setting('取樣率', '固定取樣率會讓其他取樣率的歌曲重新取樣。', rate)}
			{#snippet rate()}
				<Select
					class="w-full"
					label="取樣率"
					value={s.sampleRate}
					options={options([null, ...RATES], (r) => (r ? formatRate(r) : '跟隨音源（建議）'))}
					onchange={(sampleRate) => audio.patch({ sampleRate })}
				/>
			{/snippet}
			{@render setting('位元深度', '裝置不支援時會自動改用其他格式。', depth)}
			{#snippet depth()}
				<Select
					class="w-full"
					label="位元深度"
					value={s.bitDepth}
					options={options([null, 16, 24, 32], (b) => (b ? `${b} bit` : '裝置支援的最高值'))}
					onchange={(bitDepth) => audio.patch({ bitDepth })}
				/>
			{/snippet}
			{@render setting('傳送時序', '事件驅動的延遲較低。USB DAC 出現斷續時改用輪詢。', timing)}
			{#snippet timing()}
				<Select
					class="w-full"
					label="傳送時序"
					value={s.exclusiveTiming}
					options={[
						{ value: 'event' as const, label: '事件驅動' },
						{ value: 'polling' as const, label: '輪詢' }
					]}
					onchange={(exclusiveTiming) => audio.patch({ exclusiveTiming })}
				/>
			{/snippet}
		{/if}

		{@render setting(
			'位元完美',
			'停用音量、等化器與 ReplayGain。要搭配獨佔模式才能完整生效；音量請在 DAC 或擴大機上調整。',
			perfect
		)}
		{#snippet perfect()}
			<Switch
				label="位元完美"
				bind:checked={() => s.bitPerfect, (bitPerfect) => audio.patch({ bitPerfect })}
			/>
		{/snippet}
	</section>

	<section class="mb-10">
		<h2 class="mb-1 text-lg font-bold">緩衝</h2>
		{@render setting('裝置緩衝', '越小延遲越低，太小會爆音。', deviceBuffer)}
		{#snippet deviceBuffer()}
			<Select
				class="w-full"
				label="裝置緩衝"
				value={s.deviceBufferMs}
				options={options([0, 5, 10, 20, 50, 100, 200, 500], (ms) =>
					ms ? `${ms} ms` : '由驅動程式決定'
				)}
				onchange={(deviceBufferMs) => audio.patch({ deviceBufferMs })}
			/>
		{/snippet}
		{@render setting('解碼緩衝', '預先解碼的長度。電腦忙碌時會斷續就調大。', decodeBuffer)}
		{#snippet decodeBuffer()}
			<Select
				class="w-full"
				label="解碼緩衝"
				value={s.decodeBufferMs}
				options={options([500, 1000, 2000, 5000, 10000, 30000], (ms) => `${ms / 1000} 秒`)}
				onchange={(decodeBufferMs) => audio.patch({ decodeBufferMs })}
			/>
		{/snippet}
		{@render setting(
			'網路緩衝',
			'串流開始播放前先下載的量。網路不穩時調大，但開始播放會變慢。',
			network
		)}
		{#snippet network()}
			<Select
				class="w-full"
				label="網路緩衝"
				value={s.networkBufferKb}
				options={options([64, 256, 1024, 4096, 16384], (kb) =>
					kb < 1024 ? `${kb} KB` : `${kb / 1024} MB`
				)}
				onchange={(networkBufferKb) => audio.patch({ networkBufferKb })}
			/>
		{/snippet}
	</section>

	<section class="mb-10">
		<h2 class="mb-1 text-lg font-bold">串流音質</h2>
		{@render setting(
			'最高位元率',
			'超過時由伺服器轉檔，從下一首開始生效。只適用於直接連接的 Subsonic；Lithium 一律傳送原始檔案。',
			bitrate
		)}
		{#snippet bitrate()}
			<Select
				class="w-full"
				label="最高位元率"
				value={s.maxBitrate}
				options={options([0, 320, 256, 192, 128, 96, 64], (k) => (k ? `${k} kbps` : '原始檔案'))}
				onchange={(maxBitrate) => audio.patch({ maxBitrate })}
			/>
		{/snippet}
		{#if s.maxBitrate}
			{@render setting('轉檔格式', '伺服器必須設定好對應的轉檔器。', format)}
			{#snippet format()}
				<Select
					class="w-full"
					label="轉檔格式"
					value={s.transcodeFormat}
					options={[
						{ value: 'mp3', label: 'MP3' },
						{ value: 'opus', label: 'Opus' },
						{ value: 'aac', label: 'AAC' }
					]}
					onchange={(transcodeFormat) => audio.patch({ transcodeFormat })}
				/>
			{/snippet}
		{/if}
	</section>

	<section class="mb-10">
		<h2 class="mb-1 text-lg font-bold">播放</h2>
		{@render setting('無縫播放', '曲目之間不留空白，適合現場錄音與古典樂。', gapless)}
		{#snippet gapless()}
			<Switch
				label="無縫播放"
				bind:checked={() => s.gapless, (gapless) => audio.patch({ gapless })}
			/>
		{/snippet}
		{@render setting('ReplayGain', '依檔案標籤平衡不同歌曲的音量。', gain)}
		{#snippet gain()}
			<Select
				class="w-full"
				label="ReplayGain"
				value={s.replayGain}
				disabled={s.bitPerfect}
				options={[
					{ value: 'off' as const, label: '關閉' },
					{ value: 'track' as const, label: '以單曲為準' },
					{ value: 'album' as const, label: '以專輯為準' }
				]}
				onchange={(replayGain) => audio.patch({ replayGain })}
			/>
		{/snippet}
		{#if s.replayGain !== 'off' && !s.bitPerfect}
			{@render setting('ReplayGain 前級增益', '會自動限制，不會造成破音。', gainPreamp)}
			{#snippet gainPreamp()}
				<div class="flex w-full items-center gap-3">
					<Slider
						value={s.replayGainPreampDb}
						min={-15}
						max={15}
						step={0.5}
						label="ReplayGain 前級增益"
						onchange={(replayGainPreampDb) => audio.patch({ replayGainPreampDb })}
					/>
					<span class="w-16 text-right text-xs tabular-nums">{db(s.replayGainPreampDb)}</span>
				</div>
			{/snippet}
		{/if}
	</section>

	<section class={s.bitPerfect ? 'pointer-events-none opacity-40' : ''} inert={s.bitPerfect}>
		<div class="mb-4 flex items-center justify-between">
			<h2 class="text-lg font-bold">等化器</h2>
			<Switch
				label="等化器"
				bind:checked={
					() => s.equalizer.enabled,
					(enabled) => audio.patch({ equalizer: { ...s.equalizer, enabled } })
				}
			/>
		</div>
		{#if s.equalizer.enabled}
			<div class="mb-5 flex gap-2">
				{#each PRESETS as preset (preset.label)}
					<Button
						size="sm"
						onclick={() => {
							// 前級降低最大增益的量，避免破音
							const preampDb = -Math.max(0, ...preset.bands)
							audio.patch({ equalizer: { enabled: true, preampDb, bandsDb: preset.bands } })
						}}
					>
						{preset.label}
					</Button>
				{/each}
			</div>
			<div
				class="grid grid-cols-[4.5rem_1fr_4rem] items-center gap-x-4 gap-y-3 text-xs tabular-nums"
			>
				<span class="font-medium">前級</span>
				<Slider
					value={s.equalizer.preampDb}
					min={-15}
					max={15}
					step={0.5}
					label="等化器前級"
					onchange={(preampDb) => audio.patch({ equalizer: { ...s.equalizer, preampDb } })}
				/>
				<span class="text-right">{db(s.equalizer.preampDb)}</span>
				{#each BANDS as band, i (band)}
					<span class="text-fg-muted">{band}</span>
					<Slider
						value={s.equalizer.bandsDb[i]}
						min={-15}
						max={15}
						step={0.5}
						label={band}
						onchange={(value) => setBand(i, value)}
					/>
					<span class="text-right">{db(s.equalizer.bandsDb[i])}</span>
				{/each}
			</div>
		{/if}
	</section>
</div>
