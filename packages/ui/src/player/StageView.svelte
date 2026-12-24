<script lang="ts">
	import { untrack } from 'svelte'
	import { coverPalette, LITHIUM } from '../stage/palette'
	import { StageRenderer, type SceneName } from '../stage/renderer'
	import { buildTimeline } from '../stage/timeline'
	import type { Playback } from './types'

	let { playback, scene }: { playback: Playback; scene: SceneName } = $props()

	let canvas = $state<HTMLCanvasElement>()
	let renderer = $state.raw<StageRenderer>()
	/** 尺寸、顏色等改變時，暫停中也要重畫 */
	let version = $state(0)

	// 在 effect 裡遞增會讀到自己而無限重跑
	const redraw = () => untrack(() => version++)

	const lines = $derived(playback.lines)
	const totalTime = $derived(playback.totalTime)
	const cover = $derived(playback.coverSmall)
	const timeline = $derived(buildTimeline(lines, totalTime))
	const intro = $derived(!timeline.length || playback.currentTime < timeline[0].show)

	$effect(() => {
		if (!canvas) return
		const created = new StageRenderer(canvas)
		const motion = matchMedia('(prefers-reduced-motion: reduce)')
		const onMotion = () => {
			created.calm = motion.matches
			redraw()
		}
		onMotion()
		motion.addEventListener('change', onMotion)
		const observer = new ResizeObserver(([entry]) => {
			const { width, height } = entry.contentRect
			created.resize(width, height, devicePixelRatio)
			redraw()
		})
		observer.observe(canvas)
		renderer = created
		return () => {
			observer.disconnect()
			motion.removeEventListener('change', onMotion)
		}
	})

	$effect(() => {
		renderer?.setLines(timeline)
	})

	$effect(() => {
		const target = renderer
		if (!target) return
		let stale = false
		const load = cover ? coverPalette(cover) : Promise.resolve(LITHIUM)
		load.then((palette) => {
			if (stale) return
			target.setPalette(palette)
			redraw()
		})
		return () => (stale = true)
	})

	$effect(() => {
		void version
		void timeline
		if (!renderer) return
		renderer.scene = scene
		renderer.draw(playback.currentTime)
	})
</script>

<canvas bind:this={canvas} class="absolute inset-0 h-full w-full" aria-hidden="true"></canvas>
<p class="sr-only" aria-live="polite">{playback.lines[playback.activeIndex]?.text ?? ''}</p>

{#if intro}
	<div
		class="absolute inset-0 flex flex-col items-center justify-center gap-4 px-8 pb-16 text-center"
	>
		<h1 class="text-4xl font-bold drop-shadow-lg md:text-6xl">{playback.track?.title ?? ''}</h1>
		<p class="text-xl text-white/70 drop-shadow-sm">{playback.track?.artist ?? ''}</p>
	</div>
{/if}
