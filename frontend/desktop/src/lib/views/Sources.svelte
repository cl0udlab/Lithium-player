<script lang="ts">
	import { Button, ConfirmDialog, PageHeader, toast } from '@lithium/ui'
	import { open as pick } from '@tauri-apps/plugin-dialog'
	import { Folder, FolderPlus, Pencil, RefreshCw, Server, Trash2 } from 'lucide-svelte'
	import { message } from '../api'
	import SourceDialog from '../components/SourceDialog.svelte'
	import { scan } from '../stores/scan.svelte'
	import { sources } from '../stores/sources.svelte'
	import type { SourceConfig, SourceKind } from '../types'

	let dialog = $state<{ open: boolean; kind: SourceKind; existing: SourceConfig | null }>({
		open: false,
		kind: 'subsonic',
		existing: null
	})
	let removing = $state<SourceConfig | null>(null)
	let confirming = $state(false)

	async function addFolder() {
		const path = await pick({ directory: true, title: '選擇音樂資料夾' })
		if (!path) return
		try {
			await scan.add(path)
		} catch (e) {
			toast.error('無法加入資料夾', message(e))
		}
	}

	async function run(work: Promise<void>, title: string) {
		try {
			await work
		} catch (e) {
			toast.error(title, message(e))
		}
	}

	const row = 'flex items-center gap-4 border-b border-line/5 py-3 last:border-0'
</script>

<div class="max-w-3xl">
	<PageHeader title="音樂來源" />

	<section class="mb-12">
		<div class="mb-3 flex items-center justify-between gap-4">
			<div>
				<h2 class="text-lg font-bold">本機音樂</h2>
				<p class="text-sm text-fg-muted">只會讀取資料夾裡的檔案，不會修改或搬動。</p>
			</div>
			<div class="flex gap-2">
				{#if scan.folders.length}
					<Button size="sm" disabled={scan.running} onclick={() => scan.start()}>
						<RefreshCw class="h-3.5 w-3.5 {scan.running ? 'animate-spin' : ''}" />重新掃描
					</Button>
				{/if}
				<Button size="sm" variant="primary" disabled={scan.running} onclick={addFolder}>
					<FolderPlus class="h-3.5 w-3.5" />加入資料夾
				</Button>
			</div>
		</div>
		{#each scan.folders as folder (folder)}
			<div class={row}>
				<Folder class="h-5 w-5 shrink-0 text-fg-subtle" />
				<p class="min-w-0 flex-1 truncate text-sm" title={folder}>{folder}</p>
				<Button
					variant="ghost"
					size="icon-sm"
					disabled={scan.running}
					aria-label="移除資料夾 {folder}"
					onclick={() => run(scan.remove(folder), '無法移除資料夾')}
				>
					<Trash2 class="h-4 w-4" />
				</Button>
			</div>
		{:else}
			<p class="py-3 text-sm text-fg-subtle">還沒有加入資料夾。</p>
		{/each}

		<div class="mt-3 text-sm text-fg-muted" aria-live="polite">
			{#if scan.running}
				{scan.progress.total
					? `正在掃描 ${scan.progress.done} / ${scan.progress.total}`
					: '正在尋找檔案…'}
			{:else if scan.report}
				{@const { added, updated, removed, failed, unavailable } = scan.report}
				<p>新增 {added} 首，更新 {updated} 首，移除 {removed} 首。</p>
				{#if unavailable.length}
					<p class="mt-1">無法存取 {unavailable.join('、')}，這些歌曲先保留在音樂庫。</p>
				{/if}
				{#if failed.length}
					<details class="mt-1">
						<summary>{failed.length} 個檔案無法讀取</summary>
						<ul class="mt-2 max-h-48 overflow-y-auto text-xs break-all">
							{#each failed as file (file)}<li class="py-0.5">{file}</li>{/each}
						</ul>
					</details>
				{/if}
			{/if}
		</div>
	</section>

	<section>
		<div class="mb-3 flex items-center justify-between gap-4">
			<div>
				<h2 class="text-lg font-bold">伺服器</h2>
				<p class="text-sm text-fg-muted">
					可以同時連接多台。同一首歌在 Subsonic 與 Lithium 都找得到時，搜尋只會顯示直接連線的版本。
				</p>
			</div>
			<div class="flex shrink-0 gap-2">
				<Button
					size="sm"
					onclick={() => (dialog = { open: true, kind: 'subsonic', existing: null })}
				>
					連接 Subsonic
				</Button>
				<Button
					size="sm"
					onclick={() => (dialog = { open: true, kind: 'lithium', existing: null })}
				>
					連接 Lithium
				</Button>
			</div>
		</div>
		{#each sources.configs as config (config.id)}
			<div class={row}>
				<Server class="h-5 w-5 shrink-0 text-fg-subtle" />
				<div class="min-w-0 flex-1">
					<p class="truncate text-sm font-medium">{config.name}</p>
					<p class="truncate text-xs text-fg-muted">
						{[config.kind === 'subsonic' ? 'Subsonic' : 'Lithium', config.username, config.url]
							.filter(Boolean)
							.join(' · ')}
					</p>
				</div>
				<Button
					variant="ghost"
					size="icon-sm"
					aria-label="編輯 {config.name}"
					onclick={() => (dialog = { open: true, kind: config.kind, existing: config })}
				>
					<Pencil class="h-4 w-4" />
				</Button>
				<Button
					variant="ghost"
					size="icon-sm"
					aria-label="移除 {config.name}"
					onclick={() => {
						removing = config
						confirming = true
					}}
				>
					<Trash2 class="h-4 w-4" />
				</Button>
			</div>
		{:else}
			<p class="py-3 text-sm text-fg-subtle">還沒有連接伺服器。</p>
		{/each}
	</section>
</div>

<SourceDialog bind:open={dialog.open} kind={dialog.kind} existing={dialog.existing} />
<ConfirmDialog
	bind:open={confirming}
	title="移除「{removing?.name}」？"
	message="會刪除這台電腦上的連線設定與密碼，伺服器上的音樂不受影響。"
	confirmLabel="移除"
	onconfirm={() => run(sources.remove(removing!.id), '無法移除來源')}
/>
