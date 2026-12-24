import { hsla, LITHIUM, type Palette } from './palette'
import { random, type StageLine, type Unit } from './timeline'

/**
 * 歌詞演出。以鋰的三種樣貌為題：焰色、結晶、軌域。
 * 每一幀只由播放時間決定，沒有累積狀態，跳轉與暫停時畫面才會一致。
 */
export type SceneName = 'flame' | 'crystal' | 'orbital'

export const SCENES: { value: SceneName; label: string }[] = [
	{ value: 'flame', label: '焰色' },
	{ value: 'crystal', label: '結晶' },
	{ value: 'orbital', label: '軌域' }
]

interface Glyph extends Unit {
	x: number
	y: number
	width: number
	/** 白色與發光兩種版本，每幀重畫模糊太慢 */
	plain: HTMLCanvasElement
	lit: HTMLCanvasElement
}

interface Layout {
	line: StageLine
	glyphs: Glyph[]
	size: number
	bottom: number
	rows: { y: number; left: number; right: number }[]
}

const FONT = `'Noto Sans TC', 'Noto Sans JP', Inter, 'PingFang TC', 'Microsoft JhengHei', system-ui, sans-serif`
const TAU = Math.PI * 2

const clamp = (x: number) => Math.min(Math.max(x, 0), 1)
const outCubic = (x: number) => 1 - (1 - clamp(x)) ** 3
const inOut = (x: number) => ((x = clamp(x)), x * x * (3 - 2 * x))
const mix = (a: number, b: number, t: number) => a + (b - a) * t

export class StageRenderer {
	palette: Palette = LITHIUM
	scene: SceneName = 'flame'
	/** 使用者偏好減少動態時只淡入淡出 */
	calm = false

	#context: CanvasRenderingContext2D
	#lines: StageLine[] = []
	#layouts = new Map<StageLine, Layout>()
	#width = 0
	#height = 0
	#ratio = 1

	constructor(private canvas: HTMLCanvasElement) {
		this.#context = canvas.getContext('2d')!
	}

	setLines(lines: StageLine[]) {
		this.#lines = lines
		this.#layouts.clear()
	}

	setPalette(palette: Palette) {
		this.palette = palette
		this.#layouts.clear()
	}

	resize(width: number, height: number, ratio: number) {
		// 4K 螢幕全解析度繪製太吃力
		this.#ratio = Math.min(ratio, 2, 2560 / Math.max(width, 1))
		this.#width = width
		this.#height = height
		this.canvas.width = Math.round(width * this.#ratio)
		this.canvas.height = Math.round(height * this.#ratio)
		this.#layouts.clear()
	}

	draw(time: number) {
		const c = this.#context
		c.setTransform(this.#ratio, 0, 0, this.#ratio, 0, 0)
		c.clearRect(0, 0, this.#width, this.#height)
		if (!this.#width) return
		const visible = this.#lines.filter((l) => time >= l.show && time < l.hide + l.exit)
		if (!this.calm) this.#backdrop(time, visible.at(-1))
		for (const line of visible) {
			const layout = this.#layout(line)
			// 等上一句退得差不多才進來，兩句才不會疊在一起
			const lead = Math.max(line.start - line.show, 0.1)
			const enter = inOut((time - line.show - lead * 0.2) / Math.min(lead * 0.8, 0.45))
			const leave = clamp((time - line.hide) / line.exit)
			if (this.calm) this.#still(layout, time, enter * (1 - leave))
			else if (this.scene === 'flame') this.#flame(layout, time, enter, leave)
			else if (this.scene === 'crystal') this.#crystal(layout, time, enter, leave)
			else this.#orbital(layout, time, enter, leave)
			this.#translation(layout, enter * (1 - leave))
		}
		// 只留畫面上的幾句，長歌也不會一直佔用記憶體
		if (this.#layouts.size > 6) {
			for (const line of this.#layouts.keys()) {
				if (!visible.includes(line)) this.#layouts.delete(line)
			}
		}
		c.globalAlpha = 1
	}

	#font(size: number) {
		return `800 ${size}px ${FONT}`
	}

	#layout(line: StageLine): Layout {
		const cached = this.#layouts.get(line)
		if (cached) return cached
		const c = this.#context
		const maxWidth = this.#width * 0.8
		let size = Math.min(this.#width * 0.075, this.#height * 0.15, 120)
		let rows: Unit[][]
		for (;;) {
			c.font = this.#font(size)
			rows = this.#wrap(line.units, maxWidth)
			const widest = Math.max(...rows.map((row) => this.#measure(row)))
			if ((rows.length <= 3 && widest <= maxWidth) || size < 18) break
			size *= 0.88
		}
		const height = size * 1.32
		const top = this.#height * 0.46 - (height * (rows.length - 1)) / 2
		const glyphs: Glyph[] = []
		const bounds: Layout['rows'] = []
		rows.forEach((row, r) => {
			const y = top + r * height
			const total = this.#measure(row)
			const left = (this.#width - total) / 2
			bounds.push({ y, left, right: left + total })
			let before = ''
			for (const unit of row) {
				c.font = this.#font(size)
				// 量整段前綴而不是逐字相加，才會保留字距微調
				const offset = c.measureText(before).width
				before += unit.text
				const width = c.measureText(before).width - offset
				if (unit.space) continue
				const x = line.rtl ? left + total - offset - width / 2 : left + offset + width / 2
				const plain = this.#sprite(unit.text, size, width, null)
				const lit = this.#sprite(unit.text, size, width, hsla(this.palette.main, 0.9))
				glyphs.push({ ...unit, x, y, width, plain, lit })
			}
		})
		const layout = { line, glyphs, size, rows: bounds, bottom: top + (rows.length - 1) * height }
		this.#layouts.set(line, layout)
		return layout
	}

	#measure(row: Unit[]) {
		return this.#context.measureText(row.map((u) => u.text).join('')).width
	}

	#wrap(units: Unit[], maxWidth: number): Unit[][] {
		const words: Unit[][] = []
		for (const unit of units) {
			if (!words.length || unit.breakable) words.push([])
			words.at(-1)!.push(unit)
		}
		const rows: Unit[][] = [[]]
		for (const word of words) {
			const row = rows.at(-1)!
			if (row.length && this.#measure([...row, ...word]) > maxWidth) rows.push([...word])
			else row.push(...word)
		}
		for (const row of rows) while (row.at(-1)?.space) row.pop()
		return rows
	}

	#sprite(text: string, size: number, width: number, glow: string | null) {
		const padding = size * 0.5
		const sprite = document.createElement('canvas')
		sprite.width = Math.ceil((width + padding * 2) * this.#ratio)
		sprite.height = Math.ceil((size * 1.3 + padding * 2) * this.#ratio)
		const c = sprite.getContext('2d')!
		c.scale(this.#ratio, this.#ratio)
		c.font = this.#font(size)
		c.textAlign = 'center'
		c.textBaseline = 'middle'
		c.fillStyle = '#fff'
		c.shadowColor = glow ?? 'rgba(0,0,0,0.55)'
		c.shadowBlur = size * (glow ? 0.34 : 0.1) * this.#ratio
		const [x, y] = [width / 2 + padding, size * 0.65 + padding]
		c.fillText(text, x, y)
		if (glow) {
			c.shadowBlur = 0
			c.fillStyle = hsla(this.palette.main, 1, 12)
			c.fillText(text, x, y)
		}
		return sprite
	}

	/** 以字的中心為原點畫；part 只畫左邊（或 RTL 的右邊）一部分 */
	#stamp(sprite: HTMLCanvasElement, alpha: number, part = 1, rtl = false) {
		if (alpha <= 0.003 || part <= 0) return
		const c = this.#context
		const [w, h] = [sprite.width / this.#ratio, sprite.height / this.#ratio]
		const cut = sprite.width * part
		const from = rtl ? sprite.width - cut : 0
		c.globalAlpha = clamp(alpha)
		c.drawImage(
			sprite,
			from,
			0,
			cut,
			sprite.height,
			-w / 2 + from / this.#ratio,
			-h / 2,
			w * part,
			h
		)
	}

	#sung(glyph: Glyph, time: number) {
		return clamp((time - glyph.start) / Math.max(glyph.end - glyph.start, 0.08))
	}

	/** 字圖四周有留白，換算成包含留白的比例 */
	#wipe(glyph: Glyph, sung: number) {
		const full = glyph.lit.width / this.#ratio
		return sung >= 1 ? 1 : sung <= 0 ? 0 : ((full - glyph.width) / 2 + glyph.width * sung) / full
	}

	#still({ glyphs, line }: Layout, time: number, alpha: number) {
		const c = this.#context
		for (const glyph of glyphs) {
			c.save()
			c.translate(glyph.x, glyph.y)
			this.#stamp(glyph.plain, alpha * 0.4)
			this.#stamp(glyph.lit, alpha, this.#wipe(glyph, this.#sung(glyph, time)), line.rtl)
			c.restore()
		}
	}

	#dot(x: number, y: number, radius: number, color: string, alpha: number) {
		if (alpha <= 0.01 || radius <= 0) return
		const c = this.#context
		c.globalAlpha = clamp(alpha)
		c.fillStyle = color
		c.beginPath()
		c.arc(x, y, radius, 0, TAU)
		c.fill()
	}

	/** 焰色：字像鉑絲上的鹽，唱到時點燃，火星帶著顏色往上飄 */
	#flame({ glyphs, size, line, rows }: Layout, time: number, enter: number, leave: number) {
		const c = this.#context
		const alpha = enter * (1 - leave)
		for (const row of rows) {
			const lit = glyphs.filter((g) => g.y === row.y)
			const done = lit.reduce((sum, g) => sum + g.width * this.#sung(g, time), 0)
			const share = clamp(done / (lit.reduce((sum, g) => sum + g.width, 0) || 1))
			const y = row.y + size * 0.68
			const [from, to] = line.rtl ? [row.right, row.left] : [row.left, row.right]
			c.globalAlpha = alpha * 0.22
			c.strokeStyle = '#fff'
			c.lineWidth = 1
			c.beginPath()
			c.moveTo(from, y)
			c.lineTo(mix(from, to, enter), y)
			c.stroke()
			c.globalAlpha = alpha * 0.9
			c.strokeStyle = hsla(this.palette.main, 1)
			c.lineWidth = 2
			c.beginPath()
			c.moveTo(from, y)
			c.lineTo(mix(from, to, share), y)
			c.stroke()
			if (share > 0 && share < 1) {
				const x = mix(from, to, share)
				this.#dot(x, y, size * 0.1, hsla(this.palette.main, 1), alpha * 0.35)
				this.#dot(x, y, size * 0.04, '#fff', alpha)
			}
		}
		for (const g of glyphs) {
			const sung = this.#sung(g, time)
			const since = time - g.start
			const heat = since > 0 ? Math.exp(-since * 1.1) : 0
			const gone = clamp(leave * 1.6 - g.seed * 0.6)
			const flicker = Math.sin(time * 11 + g.seed * 40) * heat
			c.save()
			c.translate(
				g.x + Math.sin(gone * 3 + g.seed * TAU) * gone * size * 0.35,
				g.y + (1 - enter) * size * 0.35 - heat * size * 0.07 - gone * gone * size * 1.1
			)
			c.rotate((g.seed - 0.5) * gone * 0.9)
			c.scale(1 - gone * 0.3, 1 + heat * 0.08 + flicker * 0.025)
			this.#stamp(g.plain, enter * (1 - gone) * mix(0.34, 1, sung))
			c.globalCompositeOperation = 'lighter'
			this.#stamp(g.lit, (1 - gone) * mix(0.55, 1, heat), this.#wipe(g, sung), line.rtl)
			c.restore()
			this.#embers(g, size, time, leave)
		}
	}

	#embers(g: Glyph, size: number, time: number, leave: number) {
		const c = this.#context
		if (time < g.start || time > g.end + 2.6) return
		c.globalCompositeOperation = 'lighter'
		for (let k = 0; k < 7; k++) {
			const [a, b, d] = [1, 2, 3].map((n) => random(g.seed * 1000 + k * 7 + n))
			const age = time - g.start - a * Math.max(g.end - g.start, 0.25)
			const life = 1.1 + b * 1.2
			if (age < 0 || age > life) continue
			const p = age / life
			const sway = Math.sin(age * (2 + d * 3) + b * TAU) * size * 0.16 * p
			const color = p < 0.35 ? hsla(this.palette.second, 1, 18) : hsla(this.palette.main, 1)
			this.#dot(
				g.x + (a - 0.5) * g.width + sway + (d - 0.5) * size * p,
				g.y - size * 0.2 - outCubic(p) * size * (0.8 + b * 1.3),
				size * (0.018 + d * 0.03) * (1 - p * 0.6),
				color,
				(1 - p) * (1 - leave * 0.6)
			)
		}
		c.globalCompositeOperation = 'source-over'
	}

	/** 結晶：字先是散開的碎片，唱到時沿著晶格對齊，帶一道折射的閃光 */
	#crystal({ glyphs, size, line }: Layout, time: number, enter: number, leave: number) {
		const c = this.#context
		for (const g of glyphs) {
			const joined = outCubic((time - g.start + 0.12) / 0.32)
			const gone = clamp(leave * 1.5 - g.seed * 0.5)
			const flash = time > g.start ? Math.exp(-(time - g.start) * 4.5) : 0
			c.save()
			c.translate(g.x, g.y)
			if (joined >= 1 && gone <= 0) {
				this.#stamp(g.plain, enter)
				c.globalCompositeOperation = 'lighter'
				this.#stamp(
					g.lit,
					enter * (0.4 + flash * 0.6),
					this.#wipe(g, this.#sung(g, time)),
					line.rtl
				)
			} else {
				const [w, h] = [g.plain.width / this.#ratio / 2, g.plain.height / this.#ratio / 2]
				const cx = (g.seed - 0.5) * g.width * 0.5
				const cy = (random(g.seed * 50) - 0.5) * size * 0.5
				const corners = [
					[-w, -h],
					[w, -h],
					[w, h],
					[-w, h]
				]
				corners.forEach(([ax, ay], i) => {
					const [bx, by] = corners[(i + 1) % 4]
					const angle = Math.atan2((ay + by) / 2 - cy, (ax + bx) / 2 - cx)
					const wild = random(g.seed * 90 + i)
					const spread =
						size * ((1 - joined) * (0.07 + 0.05 * wild) + (1 - enter) * 0.6 + gone * (0.5 + wild))
					c.save()
					c.translate(Math.cos(angle) * spread, Math.sin(angle) * spread + gone * gone * size * 0.5)
					c.rotate((wild - 0.5) * ((1 - joined) * 0.22 + (1 - enter) + gone * 1.6))
					c.beginPath()
					c.moveTo(cx, cy)
					c.lineTo(ax, ay)
					c.lineTo(bx, by)
					c.closePath()
					c.clip()
					this.#stamp(g.plain, enter * (1 - gone) * mix(0.42, 1, joined))
					if (joined > 0) this.#stamp(g.lit, (1 - gone) * joined * 0.5)
					c.restore()
				})
			}
			c.restore()
			if (flash > 0.03) {
				c.globalCompositeOperation = 'lighter'
				c.strokeStyle = hsla(this.palette.second, 1, 12)
				c.lineWidth = 1.5
				c.globalAlpha = flash * (1 - leave) * 0.8
				this.#hexagon(g.x, g.y, size * (0.55 + (1 - flash) * 0.55))
				c.stroke()
				c.globalCompositeOperation = 'source-over'
			}
		}
	}

	#hexagon(x: number, y: number, radius: number) {
		const c = this.#context
		c.beginPath()
		for (let i = 0; i < 6; i++) {
			const angle = (i * TAU) / 6 + TAU / 12
			c.lineTo(x + Math.cos(angle) * radius, y + Math.sin(angle) * radius)
		}
		c.closePath()
	}

	/** 軌域：字是電子，唱到之前繞著軌道，輪到時躍遷到句子裡的位置 */
	#orbital({ glyphs, size, line }: Layout, time: number, enter: number, leave: number) {
		const c = this.#context
		glyphs.forEach((g, i) => {
			const jump = 0.55
			const landed = inOut((time - g.start + jump) / jump)
			const gone = inOut(leave * 1.4 - (i / glyphs.length) * 0.4)
			const ring = i % 3
			const home = this.#orbit(ring, time * (0.35 + ring * 0.08) + (i / glyphs.length) * TAU * 2)
			const place = (p: number) => {
				// 走弧線而不是直線
				const bend = Math.sin(p * Math.PI) * size * (g.seed - 0.5) * 2.4
				return { x: mix(home.x, g.x, p) + bend, y: mix(home.y, g.y, p) - Math.abs(bend) * 0.5 }
			}
			const at = place(landed)
			if (landed > 0 && landed < 1) {
				c.globalCompositeOperation = 'lighter'
				for (let k = 1; k <= 8; k++) {
					const tail = place(inOut((time - k * 0.018 - g.start + jump) / jump))
					this.#dot(
						tail.x,
						tail.y,
						size * 0.05 * (1 - k / 9),
						hsla(this.palette.main, 1),
						0.5 * (1 - k / 9)
					)
				}
				c.globalCompositeOperation = 'source-over'
			}
			const sung = this.#sung(g, time)
			const pulse = time > g.start ? Math.exp(-(time - g.start) * 5) : 0
			c.save()
			c.translate(mix(at.x, home.x, gone), mix(at.y, home.y, gone))
			c.scale(1, 1)
			const scale = mix(mix(0.3, 1, landed) + pulse * 0.12, 0.2, gone)
			c.scale(scale, scale)
			this.#stamp(g.plain, enter * (1 - gone) * mix(0.55, 1, landed))
			c.globalCompositeOperation = 'lighter'
			this.#stamp(g.lit, (1 - gone) * (0.5 + pulse * 0.5), this.#wipe(g, sung), line.rtl)
			c.restore()
			if (pulse > 0.03) {
				c.globalAlpha = pulse * (1 - leave) * 0.6
				c.strokeStyle = hsla(this.palette.second, 1)
				c.lineWidth = 1.5
				c.beginPath()
				c.arc(g.x, g.y, size * (0.4 + (1 - pulse) * 0.7), 0, TAU)
				c.stroke()
			}
		})
	}

	#orbit(ring: number, angle: number) {
		const tilt = [-0.32, 0.26, 0.02][ring]
		const rx = this.#width * [0.36, 0.4, 0.44][ring]
		const ry = this.#height * [0.3, 0.33, 0.38][ring]
		const [x, y] = [Math.cos(angle) * rx, Math.sin(angle) * ry]
		return {
			x: this.#width / 2 + x * Math.cos(tilt) - y * Math.sin(tilt),
			y: this.#height * 0.46 + x * Math.sin(tilt) + y * Math.cos(tilt)
		}
	}

	#backdrop(time: number, line: StageLine | undefined) {
		const c = this.#context
		const [w, h] = [this.#width, this.#height]
		if (this.scene === 'flame') {
			// 底部的餘燼光，唱到新的一句時亮一下
			const beat = line && time > line.start ? Math.exp(-(time - line.start) * 1.2) : 0
			const glow = c.createRadialGradient(w / 2, h * 1.15, 0, w / 2, h * 1.15, h * 0.9)
			glow.addColorStop(0, hsla(this.palette.main, 0.34 + beat * 0.2))
			glow.addColorStop(1, hsla(this.palette.main, 0))
			c.globalAlpha = 1
			c.fillStyle = glow
			c.fillRect(0, 0, w, h)
		} else if (this.scene === 'crystal') {
			const singing = line && this.#layout(line).glyphs.findLast((g) => time >= g.start - 0.1)
			const focus = singing ?? { x: w / 2, y: h * 0.46 }
			const radius = Math.max(w, h) / 22
			const step = radius * Math.sqrt(3)
			c.strokeStyle = hsla(this.palette.main, 1)
			c.lineWidth = 1
			for (let row = 0; row * radius * 1.5 < h + radius; row++) {
				for (let column = 0; column * step < w + step; column++) {
					const x = column * step + (row % 2 ? step / 2 : 0)
					const y = row * radius * 1.5
					const near = Math.exp(-((x - focus.x) ** 2 + (y - focus.y) ** 2) / (h * 0.32) ** 2)
					const twinkle = 0.5 + 0.5 * Math.sin(time * 0.8 + random(row * 31 + column) * TAU)
					const alpha = near * 0.3 + twinkle * 0.05
					if (alpha < 0.02) continue
					c.globalAlpha = alpha
					this.#hexagon(x, y, radius * 0.94)
					c.stroke()
				}
			}
		} else {
			for (let ring = 0; ring < 3; ring++) {
				c.globalAlpha = 0.2
				c.strokeStyle = hsla(ring === 1 ? this.palette.second : this.palette.main, 1)
				c.lineWidth = 1
				c.beginPath()
				for (let i = 0; i <= 72; i++) {
					const { x, y } = this.#orbit(ring, (i / 72) * TAU)
					c.lineTo(x, y)
				}
				c.stroke()
				const electron = this.#orbit(ring, -time * (0.5 + ring * 0.17) + ring * 2)
				this.#dot(electron.x, electron.y, 9, hsla(this.palette.main, 1), 0.25)
				this.#dot(electron.x, electron.y, 3, '#fff', 0.9)
			}
		}
	}

	#translation({ line, size, bottom }: Layout, alpha: number) {
		if (!line.translation || alpha <= 0.01) return
		const c = this.#context
		const fontSize = Math.max(Math.min(size * 0.34, 30), 15)
		c.font = `500 ${fontSize}px ${FONT}`
		c.textAlign = 'center'
		c.textBaseline = 'middle'
		c.globalAlpha = alpha * 0.78
		c.fillStyle = '#fff'
		c.fillText(
			line.translation,
			this.#width / 2,
			bottom + size * 0.95 + fontSize * 0.5,
			this.#width * 0.85
		)
	}
}
