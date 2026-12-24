<script lang="ts" generics="T">
	import { Button, Spinner, StatusMessage } from '@lithium/ui'
	import type { Paged } from '../paged.svelte'

	let { list, empty }: { list: Paged<T>; empty: string } = $props()

	/** 接近底部時自動載入下一頁；載入後若仍在畫面內會繼續載入 */
	function autoload(node: HTMLElement) {
		void list.items
		const observer = new IntersectionObserver(
			([entry]) => {
				if (entry.isIntersecting) void list.more()
			},
			{ rootMargin: '600px' }
		)
		observer.observe(node)
		return () => observer.disconnect()
	}
</script>

{#if list.error}
	<StatusMessage kind="error" title="載入失敗" message={list.error} />
	<div class="mt-4 flex justify-center">
		<Button onclick={() => list.more()}>再試一次</Button>
	</div>
{:else if list.loading}
	<Spinner />
{:else if list.hasMore}
	<div {@attach autoload} class="h-px"></div>
{:else if !list.items.length}
	<StatusMessage title={empty} />
{/if}
