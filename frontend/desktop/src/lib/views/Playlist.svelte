<script lang="ts">
	import { StatusMessage } from '@lithium/ui'
	import Detail from '../components/Detail.svelte'
	import Load from '../components/Load.svelte'
	import { sources } from '../stores/sources.svelte'

	let { source, id }: { source: string; id: string } = $props()
	const from = $derived(sources.get(source))
</script>

{#if from?.playlist}
	<Load load={() => from.playlist!(id)}>
		{#snippet children(playlist)}
			<Detail
				title={playlist.name}
				subtitle={from.name}
				cover={playlist.cover}
				tracks={playlist.tracks}
			/>
		{/snippet}
	</Load>
{:else}
	<StatusMessage title="這個音樂來源已經移除" />
{/if}
