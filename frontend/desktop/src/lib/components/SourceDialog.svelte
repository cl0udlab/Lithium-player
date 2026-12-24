<script lang="ts">
	import { Button, Dialog, Input, Select, toast } from '@lithium/ui'
	import { message } from '../api'
	import { sources } from '../stores/sources.svelte'
	import type { AuthMode, SourceConfig, SourceKind } from '../types'

	let {
		open = $bindable(),
		kind,
		existing
	}: { open: boolean; kind: SourceKind; existing: SourceConfig | null } = $props()

	const product = $derived(kind === 'subsonic' ? 'Subsonic' : 'Lithium')

	let name = $state('')
	let url = $state('')
	let username = $state('')
	let secret = $state('')
	let auth = $state<AuthMode>('token')
	let busy = $state(false)
	let error = $state('')

	$effect(() => {
		if (!open) return
		name = existing?.name ?? ''
		url = existing?.url ?? ''
		username = existing?.username ?? ''
		auth = existing?.auth ?? 'token'
		secret = ''
		error = ''
	})

	const secretLabel = $derived(auth === 'apiKey' ? 'API key' : '密碼')

	async function submit(event: SubmitEvent) {
		event.preventDefault()
		busy = true
		error = ''
		try {
			await sources.save({
				id: existing?.id ?? null,
				kind,
				name: name.trim() || product,
				url: url.trim(),
				username: username.trim(),
				secret,
				auth
			})
			toast.success(existing ? '已更新來源' : `已連接 ${name.trim() || product}`)
			open = false
		} catch (e) {
			error = message(e)
		} finally {
			busy = false
		}
	}
</script>

<Dialog bind:open title={existing ? `編輯「${existing.name}」` : `連接 ${product}`}>
	<form id="source" class="flex flex-col gap-4 text-sm" onsubmit={submit}>
		<label class="flex flex-col gap-1.5">
			伺服器網址
			<Input
				bind:value={url}
				required
				placeholder={kind === 'subsonic'
					? 'https://music.example.com'
					: 'https://lithium.example.com'}
			/>
		</label>
		<label class="flex flex-col gap-1.5">
			顯示名稱（可留空）
			<Input bind:value={name} placeholder={product} />
		</label>
		{#if kind === 'subsonic'}
			<div class="flex flex-col gap-1.5">
				登入方式
				<Select
					label="登入方式"
					value={auth}
					options={[
						{ value: 'token', label: '密碼（以 token 登入，建議）' },
						{ value: 'password', label: '密碼（舊版相容）' },
						{ value: 'apiKey', label: 'API key（OpenSubsonic）' }
					]}
					onchange={(value) => (auth = value)}
				/>
				{#if auth === 'password'}
					<p class="text-xs text-fg-muted">
						密碼會隨每個請求送出，只在伺服器不支援 token 登入時使用。
					</p>
				{/if}
			</div>
		{/if}
		{#if auth !== 'apiKey'}
			<label class="flex flex-col gap-1.5">
				帳號
				<Input bind:value={username} required autocomplete="off" />
			</label>
		{/if}
		<label class="flex flex-col gap-1.5">
			{secretLabel}
			<Input
				type="password"
				bind:value={secret}
				required={!existing}
				placeholder={existing ? '留空代表不變更' : ''}
				autocomplete="off"
			/>
		</label>
		{#if error}<p class="text-danger" role="alert">{error}</p>{/if}
	</form>
	{#snippet footer()}
		<Button onclick={() => (open = false)}>取消</Button>
		<Button variant="primary" type="submit" form="source" disabled={busy}>
			{busy ? '連線中…' : '測試並儲存'}
		</Button>
	{/snippet}
</Dialog>
