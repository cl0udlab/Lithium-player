<script lang="ts">
	import AlbumCard from '../components/AlbumCard.svelte'
	import BrowseHeader from '../components/BrowseHeader.svelte'
	import More from '../components/More.svelte'
	import { Paged } from '../paged.svelte'
	import { prefs } from '../stores/prefs.svelte'
	import { scan } from '../stores/scan.svelte'
	import { sources } from '../stores/sources.svelte'
	import { ALBUM_PAGE, type Album } from '../types'

	let query = $state('')
	const list = new Paged<Album>(ALBUM_PAGE)
	const source = $derived(sources.get(prefs.source) ?? sources.all[0])

	$effect(() => {
		void scan.version
		const [current, text] = [source, query]
		list.reset((offset) => current.albums(text, offset))
	})
</script>

<BrowseHeader title="專輯" total={list.total} unit="張" bind:query />
<div class="grid grid-cols-[repeat(auto-fill,minmax(10rem,1fr))] gap-x-5 gap-y-7">
	{#each list.items as album, i (`${album.id}@${i}`)}
		<AlbumCard {album} />
	{/each}
</div>
<More {list} empty={query ? '沒有符合的專輯' : '這個來源還沒有專輯'} />
