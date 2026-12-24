<script lang="ts">
	import { Button, StatusMessage, formatDuration } from '@lithium/ui'
	import { ArrowLeft, Disc3, ListEnd, Play, Shuffle } from 'lucide-svelte'
	import { coverUrl } from '../api'
	import { player } from '../stores/player.svelte'
	import type { CoverRef, Track } from '../types'
	import Tracks from './Tracks.svelte'

	let {
		title,
		subtitle,
		cover,
		tracks,
		album = false
	}: {
		title: string
		subtitle: string
		cover: CoverRef | null
		tracks: Track[]
		album?: boolean
	} = $props()

	const image = $derived(coverUrl(cover, 600))
	const total = $derived(tracks.reduce((sum, t) => sum + t.duration, 0))
	const quality = $derived.by(() => {
		const all = new Set(tracks.map((t) => t.quality).filter(Boolean))
		return album && all.size === 1 ? [...all][0] : null
	})
</script>

<Button variant="ghost" size="sm" onclick={() => history.back()}>
	<ArrowLeft class="h-4 w-4" />返回
</Button>
<div class="mt-4 mb-8 flex items-end gap-6">
	<div class="grid h-48 w-48 shrink-0 place-items-center overflow-hidden rounded-xl bg-surface-3">
		{#if image}
			<img src={image} alt="" referrerpolicy="no-referrer" class="h-full w-full object-cover" />
		{:else}
			<Disc3 class="h-16 w-16 text-fg-subtle" />
		{/if}
	</div>
	<div class="min-w-0">
		<h1 class="line-clamp-2 text-3xl font-bold tracking-tight">{title}</h1>
		<p class="mt-2 truncate text-fg-muted">{subtitle}</p>
		<p class="mt-1 text-sm text-fg-subtle">
			{tracks.length} 首歌，{formatDuration(total)}{quality ? ` · ${quality}` : ''}
		</p>
		<div class="mt-5 flex gap-2">
			<Button variant="primary" disabled={!tracks.length} onclick={() => player.playList(tracks)}>
				<Play class="h-4 w-4" fill="currentColor" />播放
			</Button>
			<Button disabled={!tracks.length} onclick={() => player.shuffleList(tracks)}>
				<Shuffle class="h-4 w-4" />隨機播放
			</Button>
			<Button disabled={!tracks.length} onclick={() => player.add(tracks, 'end')}>
				<ListEnd class="h-4 w-4" />加入佇列
			</Button>
		</div>
	</div>
</div>
{#if tracks.length}
	<Tracks {tracks} showCover={!album} showAlbum={!album} />
{:else}
	<StatusMessage title="這裡沒有歌曲" />
{/if}
