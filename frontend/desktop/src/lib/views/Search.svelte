<script lang="ts">
	import { Input, PageHeader, Shelf, Spinner, StatusMessage } from '@lithium/ui'
	import { Search } from 'lucide-svelte'
	import { onMount } from 'svelte'
	import { message } from '../api'
	import AlbumCard from '../components/AlbumCard.svelte'
	import Tracks from '../components/Tracks.svelte'
	import { dedupeTracks } from '../dedupe'
	import { route } from '../router.svelte'
	import { sources } from '../stores/sources.svelte'
	import type { Album, Track } from '../types'

	let input = $state<HTMLInputElement>()
	let text = $state(route.query.get('q') ?? '')
	let query = $state('')
	let pending = $state(0)
	let albums = $state.raw<Album[]>([])
	let found = $state.raw<Track[]>([])
	let failures = $state.raw<string[]>([])
	const tracks = $derived(dedupeTracks(found, sources.configs))

	onMount(() => input?.focus())

	$effect(() => {
		const value = text.trim()
		const timer = setTimeout(() => {
			query = value
			// 留在網址裡，從專輯頁返回時結果還在
			history.replaceState(null, '', value ? `#/search?q=${encodeURIComponent(value)}` : '#/search')
		}, 300)
		return () => clearTimeout(timer)
	})

	/** 各來源同時搜尋、先到先顯示，其中一台連不上不影響其他結果 */
	$effect(() => {
		const all = sources.all
		let stale = false
		albums = []
		found = []
		failures = []
		pending = query ? all.length : 0
		if (!query) return
		for (const source of all) {
			source
				.search(query)
				.then((result) => {
					if (stale) return
					albums = [...albums, ...result.albums]
					found = [...found, ...result.tracks]
				})
				.catch((e) => {
					if (!stale) failures = [...failures, `${source.name}：${message(e)}`]
				})
				.finally(() => {
					if (!stale) pending--
				})
		}
		return () => (stale = true)
	})
</script>

<PageHeader title="搜尋" />
<Input
	bind:ref={input}
	bind:value={text}
	icon={Search}
	class="mb-8 max-w-xl"
	placeholder="在所有來源搜尋歌曲、專輯或演出者"
	aria-label="搜尋"
/>

{#each failures as failure (failure)}
	<p class="mb-4 rounded-lg bg-danger/10 px-4 py-2 text-sm text-danger">{failure}</p>
{/each}

{#if albums.length}
	<div class="mb-10">
		<Shelf title="專輯">
			{#snippet children(itemClass)}
				{#each albums as album (`${album.source}:${album.id}`)}
					<AlbumCard {album} class={itemClass} badge={sources.name(album.source)} />
				{/each}
			{/snippet}
		</Shelf>
	</div>
{/if}
{#if tracks.length}
	<h2 class="mb-4 text-lg font-bold">歌曲</h2>
	<Tracks {tracks} />
{/if}
{#if pending > 0}
	<Spinner />
{:else if query && !albums.length && !tracks.length && !failures.length}
	<StatusMessage title="沒有找到「{query}」" />
{/if}
