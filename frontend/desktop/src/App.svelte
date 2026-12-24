<script lang="ts">
	import { Spinner, StatusMessage, Toaster } from '@lithium/ui'
	import { message } from './lib/api'
	import { route } from './lib/router.svelte'
	import { audio } from './lib/stores/audio.svelte'
	import { initMedia } from './lib/stores/media.svelte'
	import { player } from './lib/stores/player.svelte'
	import { scan } from './lib/stores/scan.svelte'
	import { sources } from './lib/stores/sources.svelte'
	import NowPlaying from './lib/components/NowPlaying.svelte'
	import PlayerBar from './lib/components/PlayerBar.svelte'
	import Sidebar from './lib/components/Sidebar.svelte'
	import Album from './lib/views/Album.svelte'
	import Albums from './lib/views/Albums.svelte'
	import AudioSettings from './lib/views/AudioSettings.svelte'
	import Home from './lib/views/Home.svelte'
	import Playlist from './lib/views/Playlist.svelte'
	import Playlists from './lib/views/Playlists.svelte'
	import Queue from './lib/views/Queue.svelte'
	import Search from './lib/views/Search.svelte'
	import Songs from './lib/views/Songs.svelte'
	import Sources from './lib/views/Sources.svelte'

	const ready = Promise.all([sources.load(), audio.load(), scan.init(), player.init()])
	initMedia().catch(console.error)

	let expanded = $state(false)
	const [page = '', source = '', id = ''] = $derived(route.parts)

	function onKeydown(event: KeyboardEvent) {
		const target = event.target as HTMLElement
		if (expanded || target.closest('input, textarea, select, button, a, dialog, [role=slider]'))
			return
		if (event.key === ' ') {
			event.preventDefault()
			player.toggle()
		}
	}
</script>

<svelte:window onkeydown={onKeydown} />
<svelte:head>
	<title
		>{player.current
			? `${player.current.title} – ${player.current.artist}`
			: 'Lithium Player'}</title
	>
</svelte:head>

<Sidebar {page} />

<main class="min-h-screen pl-60">
	<div class="px-8 pt-8 {player.current ? 'pb-32' : 'pb-10'}">
		{#await ready}
			<Spinner />
		{:then}
			{#if page === ''}
				<Home />
			{:else if page === 'search'}
				<Search />
			{:else if page === 'songs'}
				<Songs />
			{:else if page === 'albums'}
				<Albums />
			{:else if page === 'album'}
				{#key `${source}/${id}`}<Album {source} {id} />{/key}
			{:else if page === 'playlists'}
				<Playlists />
			{:else if page === 'playlist'}
				{#key `${source}/${id}`}<Playlist {source} {id} />{/key}
			{:else if page === 'queue'}
				<Queue />
			{:else if page === 'sources'}
				<Sources />
			{:else if page === 'audio'}
				<AudioSettings />
			{:else}
				<StatusMessage title="找不到這個頁面" />
			{/if}
		{:catch error}
			<StatusMessage kind="error" title="啟動失敗" message={message(error)} />
		{/await}
	</div>
</main>

{#if player.current}
	{#if expanded}
		<NowPlaying onClose={() => (expanded = false)} />
	{:else}
		<div class="fixed right-3 bottom-3 left-[252px] z-40 animate-slide-up">
			<PlayerBar onExpand={() => (expanded = true)} />
		</div>
	{/if}
{/if}

<Toaster />
