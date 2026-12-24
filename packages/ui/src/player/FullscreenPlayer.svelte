<script lang="ts">
	import {
		Play,
		Pause,
		SkipBack,
		SkipForward,
		ChevronDown,
		Maximize,
		Minimize,
		Settings2,
		Volume2,
		VolumeX
	} from 'lucide-svelte'
	import { onMount, type Snippet } from 'svelte'
	import { formatTime } from '../utils/time'
	import type { DisplaySettings, Playback } from './types'
	import LyricsView from './LyricsView.svelte'
	import ArtView from './ArtView.svelte'
	import PanelView from './PanelView.svelte'
	import StageView from './StageView.svelte'

	let {
		playback,
		volume,
		volumeDisabled = false,
		display,
		onSeek,
		onTogglePlay,
		onPrevious,
		onNext,
		onVolume,
		onMode,
		onClose,
		settingsMenu
	}: {
		playback: Playback
		volume: number
		/** 位元完美輸出時音量固定為 100% */
		volumeDisabled?: boolean
		display: DisplaySettings
		onSeek: (time: number) => void
		onTogglePlay: () => void
		onPrevious: () => void
		onNext: () => void
		onVolume: (volume: number) => void
		onMode: (mode: DisplaySettings['mode']) => void
		onClose: () => void
		settingsMenu?: Snippet
	} = $props()

	const HIDE_UI_DELAY = 3000

	let showUI = $state(true)
	let settingsOpen = $state(false)
	let isFullscreen = $state(false)
	let isWideCover = $state(true)

	const { track, currentTime, totalTime, isPlaying, coverLarge } = $derived(playback)

	const view = $derived.by(() => {
		if (display.mode === 'art') return display.artLyrics ? 'panel' : 'art'
		// 沒有時間軸就沒辦法演出，改用一般歌詞畫面
		return display.mode === 'stage' && display.scene && playback.lines.length ? 'stage' : 'lyrics'
	})
	const customBackground = $derived(display.background?.url ?? null)
	const backgroundUrl = $derived(customBackground ?? coverLarge)
	const backgroundType = $derived(display.background?.type ?? 'image')

	const textFirst = $derived(view === 'lyrics' || view === 'stage')
	const sharpBackground = $derived(!textFirst && (!!customBackground || isWideCover))
	/** 放大一點，模糊的邊緣才不會露出來 */
	const backgroundStyle = $derived(
		display.blur === undefined
			? ''
			: `filter: blur(${display.blur}px); transform: scale(${1 + display.blur / 250})`
	)
	const overlay = $derived(
		view === 'lyrics'
			? 'bg-black/60'
			: view === 'stage'
				? 'bg-black/45'
				: view === 'panel'
					? 'bg-black/15'
					: 'bg-black/0'
	)

	let hideTimer: ReturnType<typeof setTimeout>
	function wakeUI() {
		showUI = true
		clearTimeout(hideTimer)
		hideTimer = setTimeout(() => {
			if (isPlaying && !settingsOpen) showUI = false
		}, HIDE_UI_DELAY)
	}

	onMount(() => {
		wakeUI()
		const onFullscreenChange = () => (isFullscreen = !!document.fullscreenElement)
		document.addEventListener('fullscreenchange', onFullscreenChange)
		return () => {
			clearTimeout(hideTimer)
			document.removeEventListener('fullscreenchange', onFullscreenChange)
			if (document.fullscreenElement) document.exitFullscreen().catch(() => {})
		}
	})

	function seekTo(time: number) {
		onSeek(Math.max(0, Math.min(time, totalTime || time)))
	}

	let lastVolume = 1
	function setVolume(value: number) {
		// 避免浮點誤差讓音量停在 0.0000001，看起來不是靜音
		if (!volumeDisabled) onVolume(Math.round(Math.min(Math.max(value, 0), 1) * 100) / 100)
	}

	function toggleMute() {
		if (volume > 0) lastVolume = volume
		setVolume(volume > 0 ? 0 : lastVolume)
	}

	function toggleFullscreen() {
		if (document.fullscreenElement) document.exitFullscreen().catch(() => {})
		else document.documentElement.requestFullscreen().catch(() => {})
	}

	function onKeydown(e: KeyboardEvent) {
		if ((e.target as HTMLElement)?.closest('input[type=text], input[type=url], textarea')) return
		wakeUI()
		switch (e.key) {
			case ' ':
				e.preventDefault()
				onTogglePlay()
				break
			case 'ArrowLeft':
				seekTo(currentTime - 5)
				break
			case 'ArrowRight':
				seekTo(currentTime + 5)
				break
			case 'ArrowUp':
				e.preventDefault()
				setVolume(volume + 0.05)
				break
			case 'ArrowDown':
				e.preventDefault()
				setVolume(volume - 0.05)
				break
			case 'm':
			case 'M':
				toggleMute()
				break
			case 'l':
			case 'L':
				onMode(
					display.mode === 'art'
						? 'lyrics'
						: display.mode === 'lyrics' && display.scene
							? 'stage'
							: 'art'
				)
				break
			case 'f':
			case 'F':
				toggleFullscreen()
				break
			case 'Escape':
				if (settingsOpen) settingsOpen = false
				else if (!document.fullscreenElement) onClose()
				break
		}
	}

	function onCoverLoad(e: Event) {
		if (customBackground) return
		const img = e.currentTarget as HTMLImageElement
		isWideCover = img.naturalWidth / img.naturalHeight >= 1.4
	}

	const roundButton =
		'grid h-10 w-10 place-items-center rounded-full border border-white/10 bg-black/45 text-white/70 backdrop-blur-xl transition-colors hover:bg-black/70 hover:text-white'
</script>

<svelte:window onkeydown={onKeydown} />

<!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
<div
	class="fixed inset-0 z-[60] overflow-hidden bg-[#050507] text-white select-none {showUI
		? ''
		: 'cursor-none'}"
	onpointermove={wakeUI}
	onpointerdown={wakeUI}
	onclick={() => (settingsOpen = false)}
>
	<!-- 背景 -->
	<div class="absolute inset-0" style="filter: brightness({display.brightness})">
		{#if backgroundUrl}
			{#key backgroundUrl}
				{#if backgroundType === 'video'}
					<video
						src={backgroundUrl}
						autoplay
						muted
						loop
						playsinline
						style={backgroundStyle}
						class="absolute inset-0 h-full w-full object-cover transition-[filter,transform] duration-700 {sharpBackground
							? ''
							: 'scale-110 blur-2xl'}"
					></video>
				{:else}
					<img
						src={backgroundUrl}
						alt=""
						referrerpolicy="no-referrer"
						onload={onCoverLoad}
						style={backgroundStyle}
						class="absolute inset-0 h-full w-full object-cover transition-[filter,transform] duration-700 {sharpBackground
							? ''
							: 'scale-125 blur-3xl'}"
					/>
				{/if}
			{/key}
		{/if}
		<div class="absolute inset-0 transition-colors duration-700 {overlay}"></div>
		<div class="vignette absolute inset-0 {view === 'art' ? 'vignette-art' : ''}"></div>
	</div>

	{#key view}
		<div class="fade-in absolute inset-0">
			{#if view === 'lyrics'}
				<LyricsView {playback} onSeek={seekTo} />
			{:else if view === 'stage' && display.scene}
				<StageView {playback} scene={display.scene} />
			{:else if view === 'art'}
				<ArtView {playback} {showUI} showSquareCover={!customBackground && !isWideCover} />
			{:else}
				<PanelView
					{playback}
					{volume}
					{volumeDisabled}
					onSeek={seekTo}
					{onTogglePlay}
					{onPrevious}
					{onNext}
					{onVolume}
				/>
			{/if}
		</div>
	{/key}

	{#if view !== 'panel'}
		<div
			class="absolute bottom-8 left-1/2 flex w-[min(80vw,30rem)] -translate-x-1/2 items-center gap-4 rounded-full border border-white/10 bg-black/55 py-2.5 pr-5 pl-2.5 shadow-2xl backdrop-blur-xl transition-all duration-300 {showUI
				? 'translate-y-0 opacity-100'
				: 'pointer-events-none translate-y-4 opacity-0'}"
		>
			<button
				class="grid h-12 w-12 shrink-0 place-items-center rounded-full bg-white text-black transition-transform hover:scale-105 active:scale-95"
				onclick={onTogglePlay}
				aria-label={isPlaying ? '暫停' : '播放'}
			>
				{#if isPlaying}
					<Pause class="h-5 w-5" fill="currentColor" />
				{:else}
					<Play class="ml-0.5 h-5 w-5" fill="currentColor" />
				{/if}
			</button>

			<div class="min-w-0 flex-1">
				<div class="flex items-center justify-center gap-2">
					<button
						class="text-white/50 transition-colors hover:text-white"
						onclick={onPrevious}
						aria-label="上一首"
					>
						<SkipBack class="h-3.5 w-3.5" fill="currentColor" />
					</button>
					<p class="truncate text-sm font-semibold">{track?.title ?? ''}</p>
					<button
						class="text-white/50 transition-colors hover:text-white"
						onclick={onNext}
						aria-label="下一首"
					>
						<SkipForward class="h-3.5 w-3.5" fill="currentColor" />
					</button>
				</div>
				<div class="mt-1.5 flex items-center gap-3 font-mono text-[10px] text-white/50">
					<span>{formatTime(currentTime)}</span>
					<input
						type="range"
						min="0"
						max={totalTime || 0}
						step="0.1"
						value={currentTime}
						oninput={(e) => seekTo(Number(e.currentTarget.value))}
						class="pill-range flex-1"
						style="--progress: {playback.progress * 100}%"
						aria-label="播放進度"
					/>
					<span>{formatTime(totalTime)}</span>
				</div>
			</div>
		</div>
	{/if}

	{#if view !== 'panel'}
		<div
			class="absolute bottom-8 left-6 hidden h-10 items-center gap-2 rounded-full border border-white/10 bg-black/45 pr-4 pl-1 backdrop-blur-xl transition-all duration-300 md:flex {showUI ||
			settingsOpen
				? 'opacity-100'
				: 'pointer-events-none opacity-0'}"
			title={volumeDisabled ? '位元完美輸出時不能調整音量' : '音量 (↑ ↓)，靜音 (M)'}
			onwheel={(e) => setVolume(volume - Math.sign(e.deltaY) * 0.05)}
		>
			<button
				class="grid h-8 w-8 place-items-center rounded-full text-white/70 hover:text-white disabled:opacity-40"
				disabled={volumeDisabled}
				onclick={toggleMute}
				aria-label={volume === 0 ? '取消靜音' : '靜音'}
			>
				{#if volume === 0}<VolumeX class="h-4 w-4" />{:else}<Volume2 class="h-4 w-4" />{/if}
			</button>
			<input
				type="range"
				min="0"
				max="1"
				step="0.01"
				value={volume}
				disabled={volumeDisabled}
				oninput={(e) => setVolume(Number(e.currentTarget.value))}
				onpointerup={(e) => e.currentTarget.blur()}
				onkeydown={(e) => {
					// 用鍵盤操作這個滑桿時，左右鍵不要變成快轉
					if (!e.key.startsWith('Arrow')) return
					e.stopPropagation()
					wakeUI()
				}}
				class="pill-range w-20 disabled:opacity-40"
				style="--progress: {volume * 100}%"
				aria-label="音量"
			/>
		</div>
	{/if}

	<div
		class="absolute right-6 bottom-8 flex items-center gap-2 transition-all duration-300 {showUI ||
		settingsOpen
			? 'opacity-100'
			: 'pointer-events-none opacity-0'}"
	>
		<button
			class="{roundButton} {settingsOpen
				? 'bg-white text-black hover:bg-white hover:text-black'
				: ''}"
			onclick={(e) => {
				e.stopPropagation()
				settingsOpen = !settingsOpen
			}}
			title="顯示設定"
		>
			<Settings2 class="h-4 w-4" />
		</button>
		<button class={roundButton} onclick={toggleFullscreen} title="全螢幕 (F)">
			{#if isFullscreen}
				<Minimize class="h-4 w-4" />
			{:else}
				<Maximize class="h-4 w-4" />
			{/if}
		</button>
		<button class={roundButton} onclick={onClose} title="收起 (Esc)">
			<ChevronDown class="h-4 w-4" />
		</button>
	</div>

	{#if settingsOpen}
		{@render settingsMenu?.()}
	{/if}
</div>

<style>
	.vignette {
		background: radial-gradient(ellipse at center, transparent 35%, rgba(0, 0, 0, 0.65) 100%);
	}

	.vignette-art {
		background:
			linear-gradient(to top, rgba(0, 0, 0, 0.7), transparent 45%),
			linear-gradient(to bottom, rgba(0, 0, 0, 0.35), transparent 25%);
	}

	.fade-in {
		animation: fade-in 0.5s ease-out;
	}
	@keyframes fade-in {
		from {
			opacity: 0;
		}
	}

	.pill-range {
		appearance: none;
		height: 4px;
		border-radius: 9999px;
		background: linear-gradient(
			to right,
			white var(--progress),
			rgba(255, 255, 255, 0.2) var(--progress)
		);
		cursor: pointer;
	}
	.pill-range::-webkit-slider-thumb {
		appearance: none;
		width: 10px;
		height: 10px;
		border-radius: 9999px;
		background: white;
		opacity: 0;
		transition: opacity 0.2s;
	}
	.pill-range:hover::-webkit-slider-thumb {
		opacity: 1;
	}
	.pill-range::-moz-range-thumb {
		width: 10px;
		height: 10px;
		border: none;
		border-radius: 9999px;
		background: white;
	}
</style>
