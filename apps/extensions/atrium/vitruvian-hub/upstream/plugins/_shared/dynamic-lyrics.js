const clamp = (x, min = 0, max = 1) => Math.min(max, Math.max(min, x));
const SPLITS = ["diagonal", "columns", "answer"];
const WORD_GAP = 0.38;
const ACCENTS = ["outline", "stamp", "cut", "stack", "hollow", "fold", "duotone"];
const ACCENT_WEIGHTS = {
	soft: [4, 1, 1, 1, 7, 3, 7],
	balanced: [4, 3, 3, 3, 4, 4, 4],
	rhythm: [2, 3, 8, 5, 1, 5, 2],
	strong: [1, 6, 6, 6, 1, 4, 2],
};
const SPLIT_WEIGHTS = [3, 3, 3];
const AUDIO_CHARACTERS = { burst: "strong", pulse: "rhythm", hush: "soft", deep: "soft" };
const liveAccents = new WeakMap();
const canonical = (text) =>
	text
		.normalize("NFKC")
		.toLowerCase()
		.replace(/[^\p{L}\p{N}]+/gu, " ")
		.trim();
const hash = (text) => {
	let value = 2166136261;
	for (let i = 0; i < text.length; i++) value = Math.imul(value ^ text.charCodeAt(i), 16777619);
	return value >>> 0;
};

function weightedPick(options, weights, seed, previous) {
	seed = Math.imul(seed ^ (seed >>> 16), 0x7feb352d);
	seed = Math.imul(seed ^ (seed >>> 15), 0x846ca68b);
	const fraction = ((seed ^ (seed >>> 16)) >>> 0) / 4294967296;
	const weight = (i) => (options[i] === previous ? weights[i] * 0.18 : weights[i]);
	let draw = fraction * weights.reduce((sum, _, i) => sum + weight(i), 0);
	for (let i = 0; i < options.length - 1; i++) {
		draw -= weight(i);
		if (draw < 0) return options[i];
	}
	return options[options.length - 1];
}

export function pickAccent(seed, character, previous) {
	return weightedPick(ACCENTS, ACCENT_WEIGHTS[character], seed, previous);
}

function estimate(text, start, end) {
	const parts = text.match(/\S+\s*/gu) ?? [];
	const total = parts.reduce((sum, part) => sum + part.trim().length, 0);
	let at = start;
	return parts.map((part) => {
		const next = at + ((end - start) * part.trim().length) / total;
		const word = [at, next, part];
		at = next;
		return word;
	});
}

function wordsOf(text, timed, start, end, explicit, whole) {
	const lanes = [[], []];
	const open = [null, null];
	let depth = 0;
	// With "whole line" on, a line without word timing is not spread over guessed times: every word comes in with the line.
	const together = whole && !timed.length ? Math.min(end, start + 0.2) : 0;
	let parts = timed.length ? timed : together ? (text.match(/\S+\s*/gu) ?? []).map((part) => [start, together, part]) : estimate(text, start, end);
	if (
		!explicit &&
		timed.length &&
		text.replace(/\s/g, "") ===
			timed
				.map((part) => part[2])
				.join("")
				.replace(/\s/g, "")
	) {
		let length = 0;
		const boundaries = new Set((text.match(/\S+/gu) ?? []).map((part) => (length += part.length)));
		length = 0;
		parts = timed.map((part) => {
			length += part[2].replace(/\s/g, "").length;
			return boundaries.has(length) && !/\s$/.test(part[2]) ? [part[0], part[1], part[2] + " ", part[3]] : part;
		});
	}
	parts.forEach(([first, last, value, backing], i) => {
		if (!(last > first)) last = Math.max(first + 0.075, parts[i + 1]?.[0] ?? end);
		const tokens = value.match(explicit ? /\S+|\s+/gu : /[()]|[^\s()]+|\s+/gu) ?? [];
		const units = tokens.reduce((sum, token) => sum + (/\s/.test(token) || (!explicit && /^[()]$/.test(token)) ? 0 : token.length), 0);
		let at = first;
		for (const token of tokens) {
			if (/\s/.test(token)) {
				open.fill(null);
				continue;
			}
			if (!explicit && /^[()]$/.test(token)) {
				depth = Math.max(0, depth + (token === "(" ? 1 : -1));
				if (!depth || token === "(") open.fill(null);
				continue;
			}
			const lane = Number(Boolean(backing || depth));
			const until = at + ((last - first) * token.length) / units;
			let word = open[lane];
			if (!word || at - word.end > 0.24) {
				word = { text: "", start: at, end: until, syllables: [], repeat: 1 };
				lanes[lane].push(word);
			}
			word.text += token;
			word.end = Math.max(word.end, until);
			word.syllables.push({ start: at, end: until, endChar: word.text.length });
			open[lane] = word;
			at = until;
		}
	});
	return lanes;
}

function chorusPatterns(phrases) {
	const patterns = new Map();
	for (let length = 1; length <= 3; length++) {
		for (let i = 0; i + length <= phrases.length; i++) {
			const start = phrases[i].start;
			const section = phrases.slice(i, i + length);
			const key = section.map((phrase) => phrase.text).join("|");
			if (key.length < 5 || section.some((phrase, j) => j && phrase.start - section[j - 1].end > 3)) continue;
			const entries = patterns.get(key) ?? [];
			if (!entries.length || start - phrases[entries[entries.length - 1] + length - 1].end > 2) entries.push(i);
			patterns.set(key, entries);
		}
	}
	const refrain = new Map();
	for (const [key, entries] of patterns) {
		if (entries.length < 2) continue;
		key.split("|").forEach((_, offset) =>
			entries.forEach((start, occurrence) => {
				refrain.set(phrases[start + offset], { key, offset, occurrence });
			})
		);
	}
	return refrain;
}

function splitPoint(words) {
	const total = words.reduce((sum, word) => sum + word.text.length + 1, 0);
	let best = Infinity,
		used = 0,
		pivot = 1;
	for (let i = 1; i < words.length; i++) {
		const text = words[i - 1].text;
		used += text.length + 1;
		const balance = Math.abs(total - used * 2) - (/[,;:!?]$/.test(text) ? 5 : 0);
		if (balance < best) {
			best = balance;
			pivot = i;
		}
	}
	return pivot;
}

export function layoutPhrase(advances, width, height, ideal, minimum, requestedSplit, pivot) {
	const total = advances.reduce((sum, advance) => sum + advance, 0);
	const longest = advances.reduce((max, advance) => Math.max(max, advance), 0);
	const maxFont = Math.min(ideal, width / longest, height / 1.24);
	const floor = Math.min(minimum, maxFont);
	const oneLine = Math.min(maxFont, width / total);
	const whole = [[0, advances.length]];
	if (oneLine >= floor) return { font: oneLine, split: "", pages: whole };

	function lineBreaks(font, room, from = 0, to = advances.length) {
		const breaks = [];
		let remaining = room;
		for (let i = from; i < to; i++) {
			const length = advances[i] * font;
			if (i > from && length > remaining) {
				breaks.push(i);
				remaining = room;
			}
			remaining -= length;
		}
		return breaks;
	}

	const rows = (font) => Math.max(1, Math.floor(height / (font * 1.24)));
	const breaks = lineBreaks(floor, width);
	const rowLimit = rows(floor);
	if (breaks.length + 1 > rowLimit) {
		const pages = [];
		let from = 0;
		for (let i = rowLimit - 1; i < breaks.length; i += rowLimit) {
			pages.push([from, breaks[i]]);
			from = breaks[i];
		}
		pages.push([from, advances.length]);
		return { font: floor, split: "", pages };
	}

	const fitsSplit = (font) => {
		const columns = requestedSplit === "columns";
		const room = columns ? width * 0.46 : width;
		if (longest * font > room) return false;
		const a = lineBreaks(font, room, 0, pivot).length + 1;
		const b = lineBreaks(font, room, pivot).length + 1;
		return (columns ? Math.max(a, b) : a + b) <= rows(font);
	};
	const split = requestedSplit && fitsSplit(floor) ? requestedSplit : "";
	let low = floor,
		high = maxFont;
	for (let i = 0; i < 7; i++) {
		const mid = (low + high) / 2;
		if (split ? fitsSplit(mid) : lineBreaks(mid, width).length + 1 <= rows(mid)) low = mid;
		else high = mid;
	}
	return { font: low, split, pages: whole };
}

export function planLyrics(data, whole = false) {
	const phrases = [];
	const explicit = Boolean(data.voices?.length);
	const entries = explicit ? data.voices : data.lines.map(([start, text, timed, duet]) => [start, null, text, timed, duet ? "duet" : "lead", null]);
	const ordered = entries.filter(([start, , text]) => Number.isFinite(start) && text?.trim()).sort((a, b) => a[0] - b[0]);
	ordered.forEach(([start, end, text, timed = [], role, agent, declared], index) => {
		const next = ordered[index + 1]?.[0] ?? start + 5;
		const fallback = start + clamp(0.65 + text.length * 0.094, 0.6, 4.8);
		end = Number.isFinite(end) && end > start ? end : Math.min(next > start ? next : fallback, fallback);
		const [main, back] = wordsOf(text, timed, start, end, role === "back" || declared === true, whole);
		[main, back].forEach((words, lane) => {
			if (!words.length) return;
			words.sort((a, b) => a.start - b.start);
			const before = lane || role === "back" ? words[0].start : Math.min(start, words[0].start);
			const finish = words.reduce((latest, word) => Math.max(latest, word.end), !lane && !timed.length ? end : 0);
			phrases.push({ words, start: before, end: finish, whole: whole && !timed.length, role: lane ? "back" : role, agent, text: canonical(words.map((word) => word.text).join(" ")) });
		});
	});

	const refrain = chorusPatterns(phrases.filter((phrase) => phrase.role === "lead"));
	const following = new Map();
	const splitStyles = new Map();
	const accentStyles = new Map();
	let lastSplit, lastAccent, lastZigzag = false;
	for (let i = phrases.length - 1; i >= 0; i--) {
		const phrase = phrases[i];
		const lane = phrase.role + "|" + (phrase.agent ?? "");
		phrase.next = following.get(lane);
		following.set(lane, phrase.start);
	}
	const cues = [];
	for (const phrase of phrases) {
		const identity = refrain.get(phrase);
		const pace = phrase.words.length / Math.max(0.25, phrase.end - phrase.start);
		const signature = hash(identity ? identity.key + "|" + identity.offset : phrase.text);
		const layout = identity ? "anthem" : pace > 3.35 ? "rhythm" : pace < 1.65 ? "drift" : phrase.words.length > 1 && signature % 2 ? "split" : "wave";
		let split = "";
		if (layout === "split" && phrase.role === "lead") {
			split = splitStyles.get(signature) ?? weightedPick(SPLITS, SPLIT_WEIGHTS, signature, lastSplit);
			splitStyles.set(signature, split);
			lastSplit = split;
		}
		const zigzag = layout === "rhythm" && phrase.role === "lead" && phrase.words.length <= 6 && !lastZigzag && signature % 4 === 0;
		if (phrase.role === "lead") lastZigzag = zigzag;
		const character = pace > 3.35 ? "rhythm" : pace < 1.65 ? "soft" : identity && pace > 2.4 ? "strong" : "balanced";
		const accent = accentStyles.get(signature) ?? pickAccent(signature, character, lastAccent);
		if (phrase.role !== "back") {
			accentStyles.set(signature, accent);
			lastAccent = accent;
		}
		let previous = "",
			repeat = 0;
		let previousEffect = accent;
		for (const [i, word] of phrase.words.entries()) {
			const key = canonical(word.text);
			repeat = key && key === previous ? repeat + 1 : 1;
			word.repeat = Math.min(3, repeat);
			word.seed = hash(signature + ":" + i + ":" + key);
			word.effect = repeat > 1 ? pickAccent(word.seed, character, previousEffect) : accent;
			previous = key;
			previousEffect = word.effect;
		}
		const gap = (phrase.next ?? Infinity) - phrase.end;
		const hold = gap <= 0 ? 0 : gap <= 2.45 ? gap : 0.88;
		const { words, start, end: sungEnd, role, agent, whole: together } = phrase;
		const end = role === "back" ? Math.max(sungEnd + 0.32, start + Math.min(1.25, 0.76 + 0.09 * words.length)) : sungEnd + hold;
		cues.push({
			words,
			start,
			sungEnd,
			end: Math.max(start + 0.075, end),
			role,
			agent,
			signature,
			chorus: Boolean(identity),
			encore: Math.min(2, identity?.occurrence ?? 0),
			pace,
			layout,
			split,
			zigzag,
			pivot: split ? splitPoint(words) : words.length,
			whole: together,
		});
	}

	const events = cues
		.flatMap((cue) => [
			[cue.start, cue, true],
			[cue.end, cue, false],
		])
		.sort((a, b) => a[0] - b[0]);
	const active = new Set(),
		timeline = [];
	const backingEnds = [-Infinity, -Infinity];
	for (const cue of cues.filter((cue) => cue.role === "back").sort((a, b) => a.start - b.start)) {
		let slot = cue.signature % 2;
		if (backingEnds[slot] > cue.start && backingEnds[1 - slot] <= cue.start) slot = 1 - slot;
		cue.slot = slot;
		backingEnds[slot] = Math.max(backingEnds[slot], cue.end);
	}
	for (let i = 0; i < events.length; ) {
		const time = events[i][0];
		do {
			const [, cue, enters] = events[i++];
			if (enters) active.add(cue);
			else active.delete(cue);
		} while (events[i]?.[0] === time);
		const chosen = [...active];
		const main = chosen.filter((cue) => cue.role !== "back").sort((a, b) => Number(a.role === "duet") - Number(b.role === "duet") || b.start - a.start);
		const voices = main.filter((cue, j) => !j || cue.agent !== main[0].agent || cue.role !== main[0].role || cue.sungEnd > time);
		const backing = chosen.filter((cue) => cue.role === "back").sort((a, b) => a.start - b.start);
		if (voices.length) {
			if (voices.length > 1) voices[0].hasPartner = true;
			if (backing.length) voices[0].hasBacking = true;
		}
		timeline.push({ time, cues: [...voices.slice(0, 2), ...backing.slice(-2)] });
	}
	return { cues, timeline };
}

const EMPTY = [];
export function compositionAt({ timeline }, pos) {
	let low = 0,
		high = timeline.length;
	while (low < high) {
		const mid = (low + high) >>> 1;
		if (timeline[mid].time <= pos) low = mid + 1;
		else high = mid;
	}
	return timeline[low - 1]?.cues ?? EMPTY;
}

function syllableProgress(word, pos) {
	let before = 0;
	for (const part of word.syllables) {
		if (pos < part.end) return (before + (part.endChar - before) * clamp((pos - part.start) / Math.max(0.04, part.end - part.start))) / word.text.length;
		before = part.endChar;
	}
	return 1;
}

const audio = {
	users: 0,
	source: null,
	frames: [],
	subscribe() {
		if (++this.users === 1) {
			this.source = new EventSource("/api/audio");
			this.source.addEventListener("audio", ({ data }) => {
				const values = JSON.parse(data);
				if (values.length !== 14) return;
				this.frames.push(values);
				if (this.frames.length > 12) this.frames.shift();
			});
		}
		return () => {
			if (--this.users) return;
			this.source.close();
			this.source = null;
			this.frames.length = 0;
		};
	},
	at(key, now, since, bands) {
		let earlier, later;
		const time = now - 0.18;
		for (const frame of this.frames) {
			if (frame[0] !== key || frame[1] < since) continue;
			if (frame[1] <= time) earlier = frame;
			else if (earlier) {
				later = frame;
				break;
			}
		}
		if (!earlier || time - earlier[1] > 0.45) return false;
		const blend = later ? clamp((time - earlier[1]) / (later[1] - earlier[1])) : 0;
		for (let i = 0; i < bands.length; i++) bands[i] = earlier[i + 2] * (1 - blend) + (later?.[i + 2] ?? 0) * blend;
		return true;
	},
};

function node(parent, className) {
	const el = document.createElement("span");
	el.className = className;
	parent.appendChild(el);
	return el;
}

function paintTransform(el, x, y, angle, scaleX, scaleY, alpha) {
	const transform = "translate3d(" + x.toFixed(1) + "px," + y.toFixed(1) + "px,0) rotate(" + angle.toFixed(1) + "deg) scale(" + scaleX.toFixed(3) + "," + scaleY.toFixed(3) + ")";
	if (el.style.transform !== transform) el.style.transform = transform;
	const opacity = clamp(alpha).toFixed(2);
	if (el.style.opacity !== opacity) el.style.opacity = opacity;
}

function laneAt(stage, kind, measure) {
	const el = node(stage, "dy-lane dy-" + kind);
	el.hidden = true;
	const first = node(el, "dy-part"),
		second = node(el, "dy-part");
	return { kind, el, first, second, measure, cue: null, words: [], shown: EMPTY };
}

function setLane(lane, cue, width, height, pos, solo, withBacking = false) {
	if (cue !== lane.cue) {
		lane.cue = cue;
		lane.el.hidden = !cue;
		lane.page = null;
		if (!cue) return;
		lane.el.dataset.layout = cue.layout;
		lane.el.dataset.voice = cue.role;
		lane.el.dir = "auto";
	}
	if (!cue) return;
	if (lane.width !== width || lane.height !== height || lane.sizedCue !== cue || lane.solo !== solo || lane.withBacking !== withBacking) {
		lane.width = width;
		lane.height = height;
		lane.sizedCue = cue;
		lane.solo = solo;
		lane.withBacking = withBacking;
		const back = lane.kind.startsWith("back");
		const partner = lane.kind === "partner";
		const side = cue.signature % 2 ? 1 : -1;
		const x = back ? side * 0.07 : partner ? side * -0.065 : 0;
		const y = back ? (lane.kind === "back-top" ? -0.31 : 0.31) : partner ? 0.16 : solo ? 0 : -0.1;
		lane.el.style.transform = "translate(" + (width * x).toFixed(1) + "px," + (height * y).toFixed(1) + "px)";
		const ideal = Math.min(back ? 44 : partner ? 51 : 108, height * (back ? 0.115 : partner ? 0.135 : 0.205));
		const room = height * (back ? 0.2 : partner ? 0.19 : !solo ? 0.31 : withBacking ? 0.46 : 0.68);
		lane.inkWidths = cue.words.map((word) => lane.measure(word.text, back, cue.layout === "anthem"));
		const advance = lane.inkWidths.map((width) => width + WORD_GAP);
		lane.fit = layoutPhrase(advance, width * (back || partner ? 0.71 : 0.76), room, ideal, clamp(ideal * 0.66, 9, back ? 30 : 24), lane.kind === "main" ? cue.split : "", cue.pivot);
		lane.size = lane.fit.font;
		lane.el.style.fontSize = lane.size.toFixed(1) + "px";
		lane.split = lane.fit.split;
		if (lane.split) lane.el.dataset.split = lane.split;
		else delete lane.el.dataset.split;
	}
	const pages = lane.fit.pages;
	let page = pages[0];
	// A whole line that needs several pages has no word times to turn them on, so they share its length equally.
	const turns = (i) => (cue.whole ? cue.start + ((cue.sungEnd - cue.start) * i) / pages.length : cue.words[pages[i][0]].start);
	for (let i = 1; i < pages.length && turns(i) <= pos; i++) page = pages[i];
	if (page === lane.page) return;
	lane.page = page;
	lane.shown = cue.words.slice(...page);
	lane.pivot = lane.split ? cue.pivot : lane.shown.length;
	const focus = lane.shown.reduce((best, word, i, words) => (word.end - word.start > words[best].end - words[best].start ? i : best), 0);
	const elements = lane.shown.map((word, i) => {
		let visual = lane.words[i];
		if (!visual) {
			const element = node(lane.first, "dy-word");
			const echo = node(element, "dy-echo");
			const label = node(element, "dy-label");
			echo.setAttribute("aria-hidden", "true");
			visual = lane.words[i] = { element, echo, label };
		}
		visual.phase = -1;
		visual.effect = "";
		delete visual.element.dataset.effect;
		visual.focus = i === focus;
		visual.label.textContent = visual.echo.textContent = word.text;
		visual.element.classList.toggle("dy-repeat", word.repeat > 1);
		return visual.element;
	});
	lane.first.replaceChildren(...elements.slice(0, lane.pivot));
	lane.second.replaceChildren(...elements.slice(lane.pivot));
}

function paintLane(lane, pos, beat, energy, air, rise, mood, quality, reduced, heardCharacter) {
	const cue = lane.cue;
	if (!cue) return;
	const age = pos - cue.start;
	const left = cue.end - pos;
	const low = cue.layout === "drift";
	const fast = cue.layout === "rhythm";
	const back = lane.kind.startsWith("back");
	const partner = lane.kind === "partner";
	const flip = cue.signature % 2 ? 1 : -1;
	const entry = clamp(age / (back ? 0.14 : low ? 0.34 : 0.18));
	const exit = pos < cue.sungEnd ? 1 : clamp(left / (back ? 0.24 : low ? 0.22 : 0.15));
	const easing = (1 - entry) ** 2;
	const strength = mood === "burst" ? 1.15 : mood === "hush" ? 0.48 : 0.82;
	const opacity = ((reduced ? 1 : Math.min(entry * 4 + 0.22, exit * (back ? 1 : 3))) * (back ? 0.94 : 1)).toFixed(2);
	if (lane.el.style.opacity !== opacity) lane.el.style.opacity = opacity;

	const accents = !reduced && !back && !partner;
	let lastAccent = -1;
	if (accents) {
		for (let i = 0; i < lane.shown.length; i++) {
			const word = lane.shown[i];
			if (word.start > pos) break;
			if (!liveAccents.has(word) && (word.repeat > 1 || (lane.words[i].focus && (cue.chorus || word.end - word.start >= 0.48 || (pos < word.end && mood === "burst"))))) {
				const picked = heardCharacter && !cue.chorus && pos - word.start < 0.2 ? pickAccent(word.seed, heardCharacter) : word.effect;
				liveAccents.set(word, picked);
			}
			if (liveAccents.has(word)) lastAccent = i;
		}
	}

	for (let i = 0; i < lane.shown.length; i++) {
		const word = lane.shown[i];
		const visual = lane.words[i];
		const { element, echo, focus } = visual;
		const since = pos - word.start;
		const duration = word.end - word.start;
		const phase = since < 0 ? 0 : since < duration ? 1 : 2;
		const picked = accents && phase > 0 ? liveAccents.get(word) : "";
		const retained = i === lastAccent;
		const lastingOutline = picked === "outline" && quality > 0;
		const settleTime = picked === "cut" ? 0.2 : picked === "fold" ? 0.28 : 0;
		const effect = picked && (retained || ((phase === 1 || lastingOutline) && (!settleTime || since < settleTime))) ? picked : "";
		const moving = !reduced && (phase === 1 || Boolean(effect && since < settleTime));
		if (!moving && !visual.moving && phase === visual.phase && visual.reduced === reduced && visual.quality === quality && visual.effect === effect) continue;
		visual.moving = moving;
		visual.reduced = reduced;
		visual.quality = quality;
		if (visual.phase !== phase) {
			visual.phase = phase;
			element.dataset.phase = phase;
		}
		if (visual.effect !== effect) {
			visual.effect = effect;
			if (effect) element.dataset.effect = effect;
			else delete element.dataset.effect;
		}
		const showEcho = effect === "outline" || effect === "cut";
		if (echo.hidden === showEcho) echo.hidden = !showEcho;
		if (phase === 0) {
			continue;
		}
		if (reduced) {
			paintTransform(element, 0, 0, 0, 1, 1, 1);
			continue;
		}
		const appear = clamp(since / (low ? 0.29 : 0.16));
		const spring = Math.sin(appear * Math.PI) * (1 - appear * 0.5);
		const progress = phase === 2 ? 1 : syllableProgress(word, pos);
		const hold = clamp((duration - 0.55) / 2.1) * progress * (phase === 2 && !retained ? 0.54 : 1);
		const impact = (spring * (0.24 + strength * 0.28) + (phase === 1 ? beat * 0.11 + energy * 0.04 : 0)) * (back ? 0.54 : 1);
		const stagger = i % 2 ? 1 : -1;
		const wave = quality && cue.layout === "wave" ? Math.sin(i * 1.5 + age * 5) * 0.12 : 0;
		const lift = (cue.zigzag ? stagger * 0.14 : wave) + (focus && !back && !fast ? -0.09 : 0);
		const half = i < lane.pivot ? -1 : 1;
		const slide = lane.split === "columns" ? half * 0.4 : lane.split === "diagonal" ? half * 0.21 : flip * (fast ? 0.32 : 0.12);
		const entryY =
			lane.split === "answer"
				? half > 0
					? 0.5
					: -0.18
				: lane.split === "diagonal"
					? half * 0.3
					: lane.split === "columns"
						? half * -0.13
						: back
							? -0.26
							: cue.zigzag
								? stagger * 0.26
								: 0.24;
		const scale = 1 + impact - easing * 0.07;
		const x = (1 - appear) * slide;
		const angle = cue.zigzag ? stagger * (1 + spring * 5) : back ? stagger * 3 : stagger * spring * 4;
		const scaleX = scale + hold * 0.23;
		const sideRoom = WORD_GAP * (effect === "stamp" || effect === "cut" || effect === "stack" ? 0.18 : 0.33);
		const overhang = Math.abs(x) + Math.abs(angle) * 0.02 +
			Math.max(0, scaleX - 1) * lane.inkWidths[lane.page[0] + i] / 2;
		const horizontal = lane.shown.length > 1 ? sideRoom / Math.max(sideRoom, overhang) : 1;
		paintTransform(
			element,
			lane.size * x * horizontal,
			lane.size * (lift + (1 - appear) * entryY - (phase === 1 ? rise * 0.28 : 0)),
			angle * horizontal,
			1 + (scaleX - 1) * horizontal,
			scale - hold * 0.13,
			phase === 2 && !retained ? 0.91 : 1
		);
		if (effect === "outline") {
			const distance = 0.28 + 0.095 * (word.repeat + cue.encore) + spring * 0.32;
			paintTransform(echo, flip * lane.size * (0.03 + air * 0.04), -lane.size * distance, flip * -2, 1, 1.1 + 0.06 * cue.encore, 0.29 + beat * 0.23);
		} else if (effect === "cut") {
			paintTransform(echo, flip * lane.size * (0.09 - clamp(since / 0.2) * 0.06), 0, 0, 1, 1, 1);
		} else if (effect === "fold") {
			element.style.setProperty("--dy-fold", Math.round(12 + 46 * (1 - clamp(since / 0.28)) ** 2) + "deg");
		}
	}
}

function mount(stage, plan, latest) {
	stage.style.setProperty("--dy-word-gap", WORD_GAP + "em");
	const widths = new Map();
	const context = document.createElement("canvas").getContext("2d");
	const family = getComputedStyle(stage).fontFamily;
	const measure = (text, back, upper) => {
		const key = (back ? "back|" : upper ? "cap|" : "main|") + text;
		if (!widths.has(key)) {
			if (context) context.font = back ? "italic 700 100px Georgia" : "900 100px " + family;
			const width = context ? context.measureText(upper ? text.toUpperCase() : text).width / 100 : text.length * 0.62;
			widths.set(key, width);
		}
		return widths.get(key);
	};
	const main = laneAt(stage, "main", measure),
		partner = laneAt(stage, "partner", measure);
	const top = laneAt(stage, "back-top", measure),
		bottom = laneAt(stage, "back-bottom", measure);
	const bands = new Float32Array(12);
	const pulse = node(stage, "dy-interlude");
	pulse.hidden = true;
	pulse.setAttribute("aria-hidden", "true");
	const mediaQuery = matchMedia("(prefers-reduced-motion: reduce)");
	const containers = [];
	for (let el = stage.parentElement; el; el = el.parentElement) {
		if (el.matches(".page, .sheet, [inert], [aria-hidden=true]")) containers.push(el);
	}
	const preview = Boolean(stage.closest(".lib-peek"));
	const track = stage.closest(".track");
	const sliding = () => Boolean(track?.classList.contains("moving"));
	let width = stage.clientWidth,
		height = stage.clientHeight;
	let intersecting = false,
		releaseAudio,
		frame = 0,
		lastRAF = 0,
		lastPaint = 0,
		lastPos = null,
		audioSince = 0;
	let pressure = 16.7,
		work = 0,
		quality = 2;

	function draw(stamp) {
		const { position, key, playing, withAudio, now } = latest.current;
		const pos = position();
		const time = now();
		if (lastPos !== null && Math.abs(pos - lastPos) > 0.5) audioSince = time;
		lastPos = pos;
		const cues = compositionAt(plan, pos);
		let lead = null,
			other = null,
			backTop = null,
			backBottom = null;
		for (const cue of cues) {
			if (cue.role === "back") {
				if (backTop || (cue.slot && !backBottom)) backBottom = cue;
				else backTop = cue;
			} else if (lead) other = cue;
			else lead = cue;
		}
		setLane(main, lead, width, height, pos, !lead?.hasPartner, Boolean(lead?.hasBacking));
		setLane(partner, other, width, height, pos);
		setLane(top, backTop, width, height, pos);
		setLane(bottom, backBottom, width, height, pos);
		const heard = playing && withAudio && audio.at(key, time, audioSince, bands);
		const energy = heard ? bands[1] / 100 : lead ? clamp((lead.pace - 0.7) / 4) * 0.65 : 0;
		const beat = heard ? Math.max(bands[5], bands[6] * 0.7) / 100 : 0;
		const air = heard ? bands[4] / 100 : 0.2;
		const voiced = heard && lead && bands[9] >= 68 && lead.words.some((word) => word.start <= pos && word.end >= pos);
		const rise = voiced ? clamp(bands[10] / 24, -0.8, 1) : 0;
		const emphasis = voiced ? energy * 0.7 + bands[11] * 0.003 : energy;
		const swell = heard ? bands[7] / 100 : 0.5;
		const bass = heard ? bands[2] / 100 : 0.35;
		const presence = heard ? bands[3] / 100 : 0.55;
		const mood =
			energy + beat * 0.38 + swell * 0.17 > 0.97
				? "burst"
				: energy < 0.38 && beat < 0.26
					? "hush"
					: bass + (lead?.pace ?? 0) * 0.12 > 0.98
						? "pulse"
						: air > 0.55
							? "bright"
							: presence < 0.38
								? "deep"
								: "lift";
		const heardCharacter = heard ? (AUDIO_CHARACTERS[mood] ?? "balanced") : null;
		if (stage.dataset.mood !== mood) stage.dataset.mood = mood;
		const reduced = mediaQuery.matches;
		pulse.hidden = Boolean(cues.length || !heard || bands[0] < -66 || reduced);
		if (!pulse.hidden) paintTransform(pulse, 0, 0, 0, 0.8 + energy * 0.3 + beat * 0.68, 1 + 0.6 * beat, 0.27 + 0.42 * energy);
		paintLane(top, pos, beat, energy, air, 0, mood, quality, reduced);
		paintLane(bottom, pos, beat, energy, air, 0, mood, quality, reduced);
		paintLane(main, pos, beat, emphasis, air, rise, mood, quality, reduced, heardCharacter);
		paintLane(partner, pos, beat, energy, air, 0, mood, quality, reduced);
		lastPaint = stamp;
	}

	function visible() {
		return (
			intersecting &&
			!document.hidden &&
			width > 0 &&
			height > 0 &&
			(preview || containers.every((el) => !el.hasAttribute("inert") && el.getAttribute("aria-hidden") !== "true"))
		);
	}

	function loop(stamp) {
		frame = 0;
		if (!visible() || !latest.current.playing) return;
		// A page that slides needs the frames more than the words do, and its slow frames say nothing of what the device can draw.
		const slides = sliding();
		if (!slides) {
			if (lastRAF) pressure += (Math.min(70, stamp - lastRAF) - pressure) * 0.045;
			if (quality === 2 && (pressure > 23 || work > 6)) quality = 1;
			else if (quality === 1 && (pressure > 36 || work > 11)) quality = 0;
			else if (quality < 2 && pressure < 18.5 && work < 3.5) quality++;
		}
		lastRAF = stamp;
		const interval = mediaQuery.matches ? 50 : slides ? 100 : quality === 2 ? 15 : 28;
		if (stamp - lastPaint >= interval) {
			const before = performance.now();
			draw(stamp);
			work += (performance.now() - before - work) * 0.075;
		}
		frame = requestAnimationFrame(loop);
	}

	function refresh() {
		const on = visible();
		const running = on && latest.current.playing;
		const needsAudio = running && !preview && latest.current.withAudio && !mediaQuery.matches;
		if (needsAudio && !releaseAudio) {
			audioSince = latest.current.now();
			releaseAudio = audio.subscribe();
		} else if (!needsAudio && releaseAudio) {
			releaseAudio();
			releaseAudio = null;
		}
		if (!running && frame) {
			cancelAnimationFrame(frame);
			frame = lastRAF = 0;
		}
		if (on && (!running || !frame)) draw(performance.now());
		if (running && !frame) frame = requestAnimationFrame(loop);
	}

	const resize = new ResizeObserver(([entry]) => {
		width = entry.contentRect.width;
		height = entry.contentRect.height;
		refresh();
	});
	const intersection = new IntersectionObserver(([entry]) => {
		intersecting = entry.isIntersecting;
		// A page dragged into view is still inert: its phrase is laid out now, not on the frame of the release.
		if (intersecting && sliding() && !visible() && width > 0 && height > 0) draw(performance.now());
		refresh();
	});
	const activity = new MutationObserver(refresh);
	for (const el of containers) activity.observe(el, { attributes: true, attributeFilter: ["inert", "aria-hidden"] });
	resize.observe(stage);
	intersection.observe(stage);
	document.addEventListener("visibilitychange", refresh);
	mediaQuery.addEventListener("change", refresh);
	return {
		refresh,
		dispose() {
			cancelAnimationFrame(frame);
			releaseAudio?.();
			resize.disconnect();
			intersection.disconnect();
			activity.disconnect();
			document.removeEventListener("visibilitychange", refresh);
			mediaQuery.removeEventListener("change", refresh);
			stage.replaceChildren();
		},
	};
}

if (typeof window !== "undefined" && window.DashHub) {
	const { html, hooks, now } = window.DashHub;
	const plans = new WeakMap();
	window.DashHub.dynamicLyrics = function DynamicLyrics({ data, position, playing, withAudio, track, credit, whole }) {
		const stage = hooks.useRef(null);
		const runtime = hooks.useRef(null);
		const latest = hooks.useRef(null);
		latest.current = { position, playing, withAudio, key: track, now };
		const plan = hooks.useMemo(() => {
			const key = data.voices?.length ? data.voices : data.lines;
			const made = plans.get(key) ?? [];
			plans.set(key, made);
			return (made[Number(Boolean(whole))] ??= planLyrics(data, Boolean(whole)));
		}, [data, whole]);
		hooks.useLayoutEffect(() => {
			runtime.current = mount(stage.current, plan, latest);
			return () => {
				runtime.current.dispose();
				runtime.current = null;
			};
		}, [plan, track]);
		hooks.useLayoutEffect(() => runtime.current?.refresh());
		return html`<div class="ly s-dynamic">
				<div class="dy-stage" ref=${stage} />
			</div>
			${credit}`;
	};
}
