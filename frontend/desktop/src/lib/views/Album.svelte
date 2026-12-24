<script lang="ts">
	import { StatusMessage } from '@lithium/ui'
	import Detail from '../components/Detail.svelte'
	import Load from '../components/Load.svelte'
	import { sources } from '../stores/sources.svelte'

	let { source, id }: { source: string; id: string } = $props()
	const from = $derived(sources.get(source))
</script>

{#if from}
	<Load load={() => from.album(id)}>
		{#snippet children(album)}
			<Detail
				title={album.title}
				subtitle={[album.artist, album.year].filter(Boolean).join(' · ')}
				cover={album.cover}
				tracks={album.tracks}
				album
			/>
		{/snippet}
	</Load>
{:else}
	<StatusMessage title="這個音樂來源已經移除" />
{/if}
