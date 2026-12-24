import { LITHIUM, pickPalette } from '../../../packages/ui/src/stage/palette.ts'
import { buildTimeline } from '../../../packages/ui/src/stage/timeline.ts'
import { parseLyrics, plainLyrics } from '../../../packages/ui/src/utils/lyrics.ts'
import { loadLyrics } from '../src/lib/lyrics.ts'
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { dedupeTracks } from '../src/lib/dedupe.ts'
import { nextIndex, ordered, shuffled, without, type Queue } from '../src/lib/queue.ts'
import { createLithiumSource, parseOrigin } from '../src/lib/sources/lithium.ts'
import { createSubsonicSource, toLrc } from '../src/lib/sources/subsonic.ts'
import type { SourceConfig, Track } from '../src/lib/types.ts'

const config = (
	id: string,
	kind: 'subsonic' | 'lithium',
	identity: string | null
): SourceConfig => ({
	id,
	kind,
	name: id,
	url: '',
	username: '',
	auth: 'token',
	identity
})
const direct = config('sub', 'subsonic', 'abc')
const backend = config('lit', 'lithium', null)

test('同一台 Subsonic 從兩條路徑看到的歌只留直連版本', async () => {
	const song = { id: 'a/1', title: '夜', artist: 'x' }
	const fromSubsonic = await createSubsonicSource(
		direct,
		async () =>
			({
				searchResult3: { song: [song, { id: '2', title: '只在直連' }] }
			}) as never
	).search('夜')
	const fromLithium = await createLithiumSource(
		backend,
		async (path) =>
			({
				total: 3,
				items: path.endsWith('tracks')
					? [
							{ id: 1, title: '夜', kind: 'stream', url: 'subsonic://abc/a%2F1' },
							{ id: 1, title: '夜', kind: 'music', url: null },
							{ id: 9, title: '別台', kind: 'stream', url: 'subsonic://other/9' }
						]
					: []
			}) as never
	).search('夜')
	const all = [...fromLithium.tracks, ...fromSubsonic.tracks]
	assert.equal(new Set(all.map((t) => t.key)).size, all.length, 'key 不可重複')
	assert.deepEqual(
		dedupeTracks(all, [direct, backend]).map((t) => t.key),
		['lit:music-1', 'lit:stream-9', 'sub:a/1', 'sub:2']
	)
	assert.equal(dedupeTracks(fromLithium.tracks, [backend]).length, 3, '沒有直連時全部保留')
})

test('網址寫法不同時仍能用 ID 與歌名認出同一首', () => {
	const track = (source: string, server: string, title: string) =>
		({ key: source, source, title, origin: { server, id: '7' } }) as Track
	const sources = [direct, backend]
	assert.equal(
		dedupeTracks([track('sub', 'lan', 'A'), track('lit', 'wan', 'A')], sources).length,
		1
	)
	assert.equal(
		dedupeTracks([track('sub', 'lan', 'A'), track('lit', 'wan', 'B')], sources).length,
		2
	)
})

test('後端的來源網址解析', () => {
	assert.deepEqual(parseOrigin('subsonic://abc/x%20y'), { server: 'abc', id: 'x y' })
	assert.equal(parseOrigin('https://youtu.be/x'), undefined)
	assert.equal(parseOrigin(null), undefined)
})

test('Lithium 封面與播放清單', async () => {
	const source = createLithiumSource(
		backend,
		async () =>
			({
				name: '清單',
				tracks: [
					{ track: { id: 1, title: 'a', cover_art: 'x.jpg' } },
					{ streamtrack: { id: 1, title: 'b', cover_art: 'https://i.ytimg.com/1.jpg' } },
					{ track: null, streamtrack: null }
				]
			}) as never
	)
	const { tracks } = await source.playlist!('1')
	assert.deepEqual(
		tracks.map((t) => t.id),
		['music-1', 'stream-1']
	)
	assert.deepEqual(tracks[0].cover, { source: 'lit', id: 'x.jpg' })
	assert.deepEqual(tracks[1].cover, { url: 'https://i.ytimg.com/1.jpg' })
})

test('Subsonic 影片不會混進歌曲，但不影響是否有下一頁', async () => {
	const song = Array.from({ length: 100 }, (_, i) => ({ id: `${i}`, isVideo: i === 0 }))
	const page = await createSubsonicSource(
		direct,
		async () => ({ searchResult3: { song } }) as never
	).tracks('', 0)
	assert.equal(page.items.length, 99)
	assert.equal(page.hasMore, true)
})

test('歌詞優先用有時間軸的，並套用 offset', () => {
	assert.equal(
		toLrc([
			{ synced: false, line: [{ value: '純文字' }] },
			{
				synced: true,
				offset: 500,
				line: [
					{ start: 61_500, value: '一' },
					{ start: 100, value: '二' }
				]
			}
		]),
		'[01:01.00]一\n[00:00.00]二'
	)
	assert.equal(toLrc([{ synced: true, line: [{ start: 0, value: ' ' }] }]), null)
})

test('線上歌詞只補來源沒有的', async () => {
	const track = { title: 'a', artist: '未知演出者', album: 'c', duration: 9 } as Track
	const own = (text: string | null) => Promise.resolve(text)
	const never = async () => assert.fail('不該上網')
	assert.equal(await loadLyrics(track, own('[00:01]x'), never), '[00:01]x')
	assert.equal(await loadLyrics(track, own('純文字'), null), '純文字')
	assert.equal(await loadLyrics(track, own('純文字'), async () => '[00:01]y'), '[00:01]y')
	assert.equal(await loadLyrics(track, own('純文字'), async () => '別的純文字'), '純文字')
	assert.equal(await loadLyrics(track, Promise.reject(new Error()), async (q) => q.artist), null)
	const down = () => Promise.reject(new Error('down'))
	assert.equal(await loadLyrics(track, own('純文字'), down), '純文字')
	await assert.rejects(loadLyrics(track, own(null), down))
})

test('逐字歌詞與演出時間軸', () => {
	const lines = parseLyrics(
		'[00:10.000]<00:10.000>Hel<00:10.500>lo <00:11.000>你<00:12.000>\n[00:10.000]翻譯\n[00:14.00]第二句。\n[00:16.00]'
	)
	assert.equal(lines[0].text, 'Hello 你')
	assert.deepEqual(lines[0].translations, ['翻譯'])
	assert.deepEqual(lines[0].words?.at(-1), { time: 11, end: 12, text: '你' })
	const [first, second] = buildTimeline(lines, 200)
	assert.equal(first.units.map((u) => u.text).join(''), 'Hello 你')
	assert.equal(first.units.at(-1)!.end, 12)
	assert.ok(first.hide >= first.end && first.hide <= second.show + 0.06)
	assert.equal(second.units.at(-1)!.breakable, false, '句號不能放在行首')
	assert.ok(second.end <= 16)
	assert.equal(plainLyrics('[ar:某人]\n一\n\n二'), '一\n\n二')
})

test('封面取色', () => {
	const fill = (...rgb: number[]) =>
		new Uint8ClampedArray(
			Array(64)
				.fill([...rgb, 255])
				.flat()
		)
	assert.deepEqual(pickPalette(fill(128, 128, 128)), LITHIUM)
	const [hue] = pickPalette(fill(20, 40, 200)).main
	assert.ok(hue > 215 && hue < 250, String(hue))
})

test('沒有 getLyricsBySongId 的伺服器改用 getLyrics', async () => {
	const source = createSubsonicSource(direct, async (method) => {
		if (method === 'getLyricsBySongId') throw new Error('not found')
		return { lyrics: { value: 'hi' } } as never
	})
	assert.equal(await source.lyrics({ id: '1', artist: 'a', title: 'b' } as Track), 'hi')
})

const queue = (n: number, index: number): Queue => ({
	items: Array.from({ length: n }, (_, uid) => ({ uid, track: {} as Track })),
	index
})

test('下一首', () => {
	assert.equal(nextIndex(queue(3, 0), 'off'), 1)
	assert.equal(nextIndex(queue(3, 2), 'off'), -1)
	assert.equal(nextIndex(queue(3, 2), 'all'), 0)
	assert.equal(nextIndex(queue(3, 1), 'one'), 1)
	assert.equal(nextIndex(queue(0, -1), 'all'), -1)
})

test('隨機後可還原，且目前歌曲不變', () => {
	const before = queue(20, 7)
	const mixed = shuffled(before)
	assert.equal(mixed.items[mixed.index].uid, 7)
	assert.equal(new Set(mixed.items.map((i) => i.uid)).size, 20)
	assert.deepEqual(ordered(mixed), before)
})

test('移除佇列項目時目前歌曲不變', () => {
	assert.equal(without(queue(4, 2), 0).index, 1)
	assert.equal(without(queue(4, 2), 3).index, 2)
	assert.equal(without(queue(4, 2), 2).items.length, 4)
})
