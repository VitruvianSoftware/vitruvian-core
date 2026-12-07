import asyncio
from contextlib import aclosing, asynccontextmanager, suppress
import math
import time

RATE = 16000
FRAME_TIME = 0.125
FRAMES = round(RATE * FRAME_TIME)

def _unit(value):
    return min(1.0, max(0.0, value))

def _pitch(samples):
    rate = RATE // 4
    size = 136
    first = len(samples) - size
    energy = sum(x * x for x in samples[first:])
    scores = [0.0] * 8
    for lag in range(8, 59):
        offset = first - lag
        power = sum(samples[offset + i] ** 2 for i in range(size))
        product = sum(samples[first + i] * samples[offset + i] for i in range(size))
        scores.append(product / math.sqrt(max(1e-12, energy * power)))
    peak = max(scores)
    if peak < .82:
        return 0.0, 0.0, 0.0
    lag = next((i for i in range(9, 58) if scores[i] >= max(.82, peak * .91, scores[i - 1], scores[i + 1])), 0)
    if not lag:
        return 0.0, 0.0, 0.0
    a, b, c = scores[lag - 1:lag + 2]
    hz = rate / (lag + .5 * (a - c) / min(-1e-8, a - 2 * b + c))
    window = samples[-size:]

    def harmonic(n):
        w = 2 * math.pi * n * hz / rate
        return sum(x * math.sin(i * w) for i, x in enumerate(window)) ** 2 + sum(x * math.cos(i * w) for i, x in enumerate(window)) ** 2

    fundamental, second, third = harmonic(1), harmonic(2), harmonic(3)
    if fundamental < energy * size * .065 or min(second, third) < fundamental * .022:
        return 0.0, 0.0, 0.0
    return hz, b, math.sqrt(fundamental + second + third) / size

class Analyzer:
    def __init__(self):
        self.bass = self.treble = self.side_bass = self.side_treble = 0
        self.short = self.song = None
        self.previous = (0, 0, 0)
        self.last_hit = None
        self.period = self.regularity = 0
        self.pitch = 0
        self.voice_level = None

    def measure(self, frames, stamp):
        bass, treble = self.bass, self.treble
        side_bass, side_treble = self.side_bass, self.side_treble
        low = mid = high = power = voice_mid = side = 0
        contour, block = [], 0
        for i, (left, right) in enumerate(frames):
            x = (left + right) * .5
            difference = (left - right) * .5
            side += difference * difference
            power += (left * left + right * right) * .5
            bass += .072 * (x - bass)
            treble += .61 * (x - treble)
            side_bass += .072 * (difference - side_bass)
            side_treble += .61 * (difference - side_treble)
            voice_band = treble - bass
            voice_mid += voice_band * voice_band
            low += bass * bass + side_bass * side_bass
            mid += voice_band * voice_band + (side_treble - side_bass) ** 2
            high += (x - treble) ** 2 + (difference - side_treble) ** 2
            block += voice_band
            if i % 4 == 3:
                contour.append(block * .25)
                block = 0
        self.bass, self.treble = bass, treble
        self.side_bass, self.side_treble = side_bass, side_treble
        db = max(-90, 10 * math.log10(max(1e-9, power / len(frames))))
        bands = [math.sqrt(v / max(1e-9, low + mid + high)) for v in (low, mid, high)]
        if self.short is None:
            self.short = self.song = max(-58, db)
        reference = .65 * self.short + .35 * self.song
        energy = _unit(.5 + (db - reference) / 29) if db > -69 else 0
        swell = _unit(.5 + (self.short - self.song) / 19)
        rms = [math.sqrt(v / len(frames)) for v in (low, mid, high)]
        flux = sum(max(0, v - before) for v, before in zip(rms, self.previous))
        attack = _unit(flux / max(.035, sum(self.previous) * .85))
        self.previous = rms
        if db > -65:
            self.short += (db - self.short) * .07
            self.song += (db - self.song) * .005
        if attack > .44 and (self.last_hit is None or stamp - self.last_hit > .19):
            interval = stamp - self.last_hit if self.last_hit is not None else 0
            if .24 <= interval <= 1.2:
                close = self.period and abs(self.period - interval) < .15
                self.regularity = _unit(self.regularity + (.24 if close else -.25))
                self.period = .75 * self.period + .25 * interval if close else interval
            else:
                self.regularity = 0
            self.last_hit = stamp
        since_hit = stamp - self.last_hit if self.last_hit is not None else 0
        beat = self.regularity * (1 - (since_hit / self.period) % 1) if self.period and since_hit < self.period * 2.5 else 0
        hz, strength, harmonic = _pitch(contour) if db > -48 and voice_mid > side * 1.6 and bands[1] > .40 and len(contour) >= 194 else (0, 0, 0)
        delta = 12 * math.log2(hz / self.pitch) if hz and self.pitch else 0
        confidence = strength * .86 if hz and self.pitch and abs(delta) < 3.5 else 0
        self.pitch = hz
        expression = 0
        if confidence:
            level = 20 * math.log10(max(1e-6, harmonic))
            if self.voice_level is None:
                self.voice_level = level
            expression = _unit(.5 + (level - self.voice_level) / 24)
            self.voice_level += (level - self.voice_level) * .08
        return [round(db), *(round(v * 100) for v in (energy, *bands, attack, beat, swell)),
                round(hz) if confidence else 0, round(confidence * 100), round(delta * 10) if confidence else 0, round(expression * 100)]

class AudioFeatures:
    def __init__(self, track, capture=None):
        self.track = track
        self.capture = capture
        self.listeners = set()
        self.lock = asyncio.Lock()
        self.task = None
        self.closed = False

    @asynccontextmanager
    async def listen(self):
        queue = asyncio.Queue(maxsize=1)
        async with self.lock:
            if self.closed:
                queue.put_nowait(None)
            else:
                self.listeners.add(queue)
                if self.task is None:
                    self.task = asyncio.create_task(self._run())
        try:
            yield queue
        finally:
            async with self.lock:
                self.listeners.discard(queue)
                if not self.listeners:
                    await self._stop()

    def _send(self, sample):
        for queue in self.listeners:
            if queue.full():
                queue.get_nowait()
            queue.put_nowait(sample)

    async def _stop(self):
        if self.task:
            self.task.cancel()
            with suppress(asyncio.CancelledError):
                await self.task
            self.task = None

    async def close(self):
        async with self.lock:
            self.closed = True
            self._send(None)
            await self._stop()

    async def _run(self):
        from .audio_capture import frames

        key, meter, last_sent = "", None, 0
        while True:
            if not self.track()[1]:
                await asyncio.sleep(.25)
                continue
            try:
                async with aclosing((self.capture or frames)()) as source:
                    async for block in source:
                        playing_key, playing = self.track()
                        if not playing:
                            break
                        if key != playing_key or meter is None:
                            key, meter = playing_key, Analyzer()
                        stamp = time.time()
                        values = await asyncio.to_thread(meter.measure, block, stamp)
                        tick = time.monotonic()
                        if tick - last_sent >= .10 and self.track() == (key, True):
                            self._send([key, round(stamp, 3), *values])
                            last_sent = tick
            except Exception:
                await asyncio.sleep(4)
            else:
                await asyncio.sleep(.25)
