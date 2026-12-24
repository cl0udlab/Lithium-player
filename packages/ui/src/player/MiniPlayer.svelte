<script lang="ts">
	import {
		Play,
		Pause,
		SkipBack,
		SkipForward,
		Volume2,
		VolumeX,
		Maximize2,
		Disc3
	} from 'lucide-svelte'
	import type { Snippet } from 'svelte'
	import { formatTime } from '../utils/time'
	import Slider from '../components/Slider.svelte'

	let {
		title,
		artist,
		cover,
		currentTime,
		duration,
		isPlaying,
		volume,
		volumeDisabled = false,
		onTogglePlay,
		onPrevious,
		onNext,
		onSeek,
		onVolume,
		onExpand,
		before,
		after,
		extra
	}: {
		title: string
		artist: string
		cover: string | null
		currentTime: number
		duration: number
		isPlaying: boolean
		volume: number
		/** 位元完美輸出時音量固定為 100% */
		volumeDisabled?: boolean
		onTogglePlay: () => void
		onPrevious: () => void
		onNext: () => void
		onSeek: (time: number) => void
		onVolume: (volume: number) => void
		onExpand: () => void
		/** 播放鍵左右兩側的額外控制 */
		before?: Snippet
		after?: Snippet
		/** 音量左側的額外控制 */
		extra?: Snippet
	} = $props()

	let lastVolume = 1
	const muted = $derived(volume === 0)

	function toggleMute() {
		if (muted) onVolume(lastVolume || 1)
		else {
			lastVolume = volume
			onVolume(0)
		}
	}
</script>

<div
	class="grid h-[76px] grid-cols-[minmax(0,1fr)_minmax(0,2fr)_minmax(0,1fr)] items-center gap-4 rounded-2xl border border-line/10 bg-surface px-3"
>
	<!-- 曲目資訊 -->
	<button class="flex min-w-0 items-center gap-3 text-left" onclick={onExpand} title="展開播放器">
		<div class="relative h-14 w-14 shrink-0 overflow-hidden rounded-lg bg-surface-3">
			{#if cover}
				<img src={cover} alt="" referrerpolicy="no-referrer" class="h-full w-full object-cover" />
			{:else}
				<Disc3 class="m-auto h-full w-6 text-fg-subtle" />
			{/if}
		</div>
		<div class="min-w-0">
			<p class="truncate text-sm font-semibold">{title}</p>
			<p class="truncate text-xs text-fg-muted">{artist}</p>
		</div>
	</button>

	<!-- 控制 + 進度 -->
	<div class="flex flex-col items-center gap-1">
		<div class="flex items-center gap-3">
			{@render before?.()}
			<button
				class="grid h-8 w-8 place-items-center rounded-full text-fg-muted hover:text-fg"
				onclick={onPrevious}
				aria-label="上一首"
			>
				<SkipBack class="h-4 w-4" fill="currentColor" />
			</button>
			<button
				class="grid h-9 w-9 place-items-center rounded-full bg-fg text-bg transition-transform hover:scale-105 active:scale-95"
				onclick={onTogglePlay}
				aria-label={isPlaying ? '暫停' : '播放'}
			>
				{#if isPlaying}
					<Pause class="h-4 w-4" fill="currentColor" />
				{:else}
					<Play class="ml-0.5 h-4 w-4" fill="currentColor" />
				{/if}
			</button>
			<button
				class="grid h-8 w-8 place-items-center rounded-full text-fg-muted hover:text-fg"
				onclick={onNext}
				aria-label="下一首"
			>
				<SkipForward class="h-4 w-4" fill="currentColor" />
			</button>
			{@render after?.()}
		</div>
		<div class="flex w-full max-w-xl items-center gap-2 font-mono text-[10px] text-fg-subtle">
			<span class="w-9 text-right">{formatTime(currentTime)}</span>
			<Slider
				value={currentTime}
				max={duration || 1}
				step={0.5}
				label="播放進度"
				onchange={onSeek}
			/>
			<span class="w-9">{formatTime(duration)}</span>
		</div>
	</div>

	<!-- 音量 + 展開 -->
	<div class="flex items-center justify-end gap-2">
		{@render extra?.()}
		<button
			class="grid h-8 w-8 place-items-center rounded-full text-fg-muted hover:text-fg disabled:opacity-40"
			disabled={volumeDisabled}
			onclick={toggleMute}
			aria-label={muted ? '取消靜音' : '靜音'}
		>
			{#if muted}
				<VolumeX class="h-4 w-4" />
			{:else}
				<Volume2 class="h-4 w-4" />
			{/if}
		</button>
		<Slider
			class="hidden max-w-28 min-w-16 md:flex {volumeDisabled
				? 'pointer-events-none opacity-40'
				: ''}"
			value={volumeDisabled ? 1 : volume}
			label="音量"
			onchange={onVolume}
		/>
		<button
			class="grid h-8 w-8 place-items-center rounded-full text-fg-muted hover:text-fg"
			onclick={onExpand}
			aria-label="展開播放器"
		>
			<Maximize2 class="h-4 w-4" />
		</button>
	</div>
</div>
