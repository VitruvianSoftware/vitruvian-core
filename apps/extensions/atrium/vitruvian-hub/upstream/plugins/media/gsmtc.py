import datetime as dt

from winsdk.windows.media.control import (
    GlobalSystemMediaTransportControlsSessionManager as MediaManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
)
from winsdk.windows.storage.streams import Buffer, InputStreamOptions


class Backend:
    def __init__(self):
        self.manager = None

    def reset(self):
        self.manager = None

    async def _session(self, prefer):
        if self.manager is None:
            self.manager = await MediaManager.request_async()
        prefer = (prefer or "").lower()
        sessions = list(self.manager.get_sessions())
        chosen = [
            s
            for s in sessions
            if prefer and prefer in s.source_app_user_model_id.lower()
        ]
        return chosen[0] if chosen else self.manager.get_current_session()

    async def read(self, prefer):
        s = await self._session(prefer)
        if s is None:
            return None
        p = await s.try_get_media_properties_async()
        t = s.get_timeline_properties()
        playing = s.get_playback_info().playback_status == Status.PLAYING
        pos = t.position.total_seconds()
        if playing:
            pos += (
                dt.datetime.now(dt.timezone.utc) - t.last_updated_time
            ).total_seconds()
        return {
            "title": p.title,
            "artist": p.artist,
            "playing": playing,
            "pos": pos,
            "dur": t.end_time.total_seconds(),
            "app": s.source_app_user_model_id.lower(),
        }

    async def art(self, prefer):
        s = await self._session(prefer)
        p = s and await s.try_get_media_properties_async()
        if not p or p.thumbnail is None:
            return None
        stream = await p.thumbnail.open_read_async()
        buf = Buffer(stream.size)
        await stream.read_async(buf, buf.capacity, InputStreamOptions.READ_AHEAD)
        return bytes(memoryview(buf)), "image/png"

    async def toggle(self, prefer):
        s = await self._session(prefer)
        if s:
            await s.try_toggle_play_pause_async()

    async def next(self, prefer):
        s = await self._session(prefer)
        if s:
            await s.try_skip_next_async()

    async def prev(self, prefer):
        s = await self._session(prefer)
        if s:
            await s.try_skip_previous_async()

    async def seek(self, prefer, pos):
        s = await self._session(prefer)
        if s:
            await s.try_change_playback_position_async(
                int(max(float(pos), 0) * 10_000_000)
            )
