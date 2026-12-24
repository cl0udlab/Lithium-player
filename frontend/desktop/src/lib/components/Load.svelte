<script lang="ts" generics="T">
	import { Button, Spinner, StatusMessage } from '@lithium/ui'
	import type { Snippet } from 'svelte'
	import { message } from '../api'

	let { load, children }: { load: () => Promise<T>; children: Snippet<[T]> } = $props()

	let attempt = $state(0)
	const promise = $derived.by(() => {
		void attempt
		return load()
	})
</script>

{#await promise}
	<Spinner />
{:then value}
	{@render children(value)}
{:catch error}
	<StatusMessage kind="error" title="載入失敗" message={message(error)} />
	<div class="mt-4 flex justify-center"><Button onclick={() => attempt++}>再試一次</Button></div>
{/await}
