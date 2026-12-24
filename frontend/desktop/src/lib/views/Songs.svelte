<script lang="ts">
	import BrowseHeader from '../components/BrowseHeader.svelte'
	import More from '../components/More.svelte'
	import Tracks from '../components/Tracks.svelte'
	import { Paged } from '../paged.svelte'
	import { prefs } from '../stores/prefs.svelte'
	import { scan } from '../stores/scan.svelte'
	import { sources } from '../stores/sources.svelte'
	import { TRACK_PAGE, type Track } from '../types'

	let query = $state('')
	const list = new Paged<Track>(TRACK_PAGE)
	const source = $derived(sources.get(prefs.source) ?? sources.all[0])

	$effect(() => {
		void scan.version
		const [current, text] = [source, query]
		list.reset((offset) => current.tracks(text, offset))
	})
</script>

<BrowseHeader title="歌曲" total={list.total} unit="首" bind:query />
{#if list.items.length}<Tracks tracks={list.items} />{/if}
<More {list} empty={query ? '沒有符合的歌曲' : '這個來源還沒有歌曲'} />
