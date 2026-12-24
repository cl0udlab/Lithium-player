<script lang="ts">
	import { SCENES, Slider, Switch } from '@lithium/ui'
	import { open } from '@tauri-apps/plugin-dialog'
	import { Check, Film, Plus, Trash2 } from 'lucide-svelte'
	import { fileUrl, invoke, message } from '../api'
	import { player } from '../stores/player.svelte'
	import { prefs } from '../stores/prefs.svelte'
	import type { Background } from '../types'

	const MODES = [
		{ value: 'stage', label: '演出' },
		{ value: 'lyrics', label: '歌詞' },
		{ value: 'art', label: '封面' }
	] as const

	let backgrounds = $state<Background[]>([])
	let error = $state('')
	let busy = $state(false)

	async function run(action: () => Promise<void>) {
		error = ''
		busy = true
		try {
			await action()
		} catch (e) {
			error = message(e)
		} finally {
			busy = false
		}
	}

	run(async () => {
		backgrounds = await invoke('backgrounds')
		if (!backgrounds.some((b) => b.id === prefs.background?.id)) prefs.background = null
	})

	const add = () =>
		run(async () => {
			const path = await open({
				title: '選擇背景',
				filters: [
					{
						name: '圖片或影片',
						extensions: 'jpg jpeg png webp avif gif bmp mp4 webm m4v'.split(' ')
					}
				]
			})
			if (!path) return
			const added = await invoke<Background>('add_background', { path })
			backgrounds = [added, ...backgrounds]
			prefs.background = added
		})

	const remove = (background: Background) =>
		run(async () => {
			// 先放掉正在播放的影片，Windows 才刪得掉檔案
			if (prefs.background?.id === background.id) prefs.background = null
			backgrounds = backgrounds.filter((b) => b.id !== background.id)
			await new Promise((done) => setTimeout(done, 200))
			try {
				await invoke('remove_background', { id: background.id })
			} finally {
				backgrounds = await invoke('backgrounds')
			}
		})

	const segment = (active: boolean) =>
		`flex-1 rounded-md py-1.5 transition-colors ${active ? 'bg-white text-black' : 'text-white/70 hover:bg-white/10'}`
	const heading = 'mt-4 mb-2 text-xs font-semibold text-white/50'
	const tile = 'relative aspect-video w-full overflow-hidden rounded-md bg-white/5'
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div
	class="absolute right-6 bottom-24 z-10 max-h-[calc(100vh-8rem)] w-80 overflow-y-auto rounded-2xl border border-white/10 bg-neutral-900/85 p-4 text-sm text-white shadow-2xl backdrop-blur-xl"
	onclick={(e) => e.stopPropagation()}
>
	<p class="mb-2 text-xs font-semibold text-white/50">顯示模式</p>
	<div class="flex gap-1 rounded-lg bg-white/5 p-1">
		{#each MODES as { value, label } (value)}
			<button
				class={segment(prefs.mode === value)}
				aria-pressed={prefs.mode === value}
				onclick={() => (prefs.mode = value)}>{label}</button
			>
		{/each}
	</div>

	{#if prefs.mode === 'stage'}
		<p class={heading}>演出效果</p>
		<div class="flex gap-1 rounded-lg bg-white/5 p-1">
			{#each SCENES as { value, label } (value)}
				<button
					class={segment(prefs.scene === value)}
					aria-pressed={prefs.scene === value}
					onclick={() => (prefs.scene = value)}>{label}</button
				>
			{/each}
		</div>
	{:else if prefs.mode === 'art'}
		<div class="mt-4 flex items-center justify-between">
			<span>封面模式顯示歌詞</span>
			<Switch bind:checked={prefs.artLyrics} label="封面模式顯示歌詞" />
		</div>
	{/if}

	<p class={heading}>背景</p>
	<div class="grid grid-cols-3 gap-2">
		<button
			class="{tile} text-xs text-white/70 hover:text-white {prefs.background
				? ''
				: 'ring-2 ring-white ring-inset'}"
			aria-pressed={!prefs.background}
			onclick={() => (prefs.background = null)}>專輯封面</button
		>
		{#each backgrounds as background (background.id)}
			{@const selected = prefs.background?.id === background.id}
			<div class="group relative">
				<button
					class={tile}
					aria-label="使用這個背景"
					aria-pressed={selected}
					onclick={() => (prefs.background = background)}
				>
					{#if background.type === 'video'}
						<video
							src={fileUrl(background.path)}
							muted
							preload="metadata"
							class="h-full w-full object-cover"
						></video>
						<Film class="absolute bottom-1 left-1 h-3 w-3 drop-shadow-sm" />
					{:else}
						<img src={fileUrl(background.path)} alt="" class="h-full w-full object-cover" />
					{/if}
					{#if selected}
						<span
							class="absolute inset-0 grid place-items-center rounded-md ring-2 ring-white ring-inset"
						>
							<Check class="h-5 w-5 drop-shadow-sm" />
						</span>
					{/if}
				</button>
				<button
					class="absolute top-1 right-1 rounded-sm bg-black/60 p-1 opacity-0 group-hover:opacity-100 hover:bg-red-600 focus-visible:opacity-100"
					onclick={() => remove(background)}
					disabled={busy}
					aria-label="刪除背景"
				>
					<Trash2 class="h-3 w-3" />
				</button>
			</div>
		{/each}
		<button
			class="grid aspect-video place-items-center rounded-md border border-dashed border-white/25 text-white/60 hover:border-white/60 hover:text-white disabled:opacity-40"
			onclick={add}
			disabled={busy}
			aria-label="加入圖片或影片"
			title="加入圖片或影片"
		>
			<Plus class="h-4 w-4" />
		</button>
	</div>
	{#if error}<p class="mt-2 text-xs text-red-300">{error}</p>{/if}

	<div class="mt-4 flex flex-col gap-2">
		<span>背景亮度</span>
		<Slider bind:value={prefs.brightness} min={0.2} max={1} step={0.05} label="背景亮度" />
	</div>
	{#if prefs.background}
		<div class="mt-3 flex flex-col gap-2">
			<span>背景模糊</span>
			<Slider bind:value={prefs.backgroundBlur} min={0} max={40} step={1} label="背景模糊" />
		</div>
	{/if}

	<div class="mt-4 flex items-center justify-between border-t border-white/10 pt-4">
		<span>線上尋找歌詞</span>
		<Switch
			bind:checked={
				() => prefs.onlineLyrics,
				(value) => {
					prefs.onlineLyrics = value
					player.reloadLyrics()
				}
			}
			label="線上尋找歌詞"
		/>
	</div>
	<p class="mt-1 text-xs text-white/50">
		來源沒有同步歌詞時，會把歌名、演出者、專輯與長度傳給 lrclib.net 和 amll.dev 查詢。
	</p>
</div>
