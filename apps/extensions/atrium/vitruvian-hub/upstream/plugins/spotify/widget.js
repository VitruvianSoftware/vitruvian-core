const { state, player, t } = window.DashHub;

const source = {
  read: () => {
    const s = state.value.spotify ?? {};
    return {
      has: !!s.track,
      title: s.track,
      artist: s.artist,
      playing: !!s.playing,
      pos: s.pos,
      dur: s.dur,
      at: s.at,
      app: "spotify",
    };
  },
  art: () => state.value.spotify?.art ?? "",
  actions: {
    toggle: "spotify.toggle",
    next: "spotify.next",
    prev: "spotify.prev",
    seek: "spotify.seek",
  },
  lyrics: (m) =>
    `/p/media/lyrics?${new URLSearchParams({ title: m.title, artist: m.artist ?? "", dur: m.dur ?? 0 })}`,
  hint: () => t("spotify.play_something_on_spotify"),
};

player.register("spotify.player", source);

player.extend((m) => {
  const s = state.value.spotify;
  if (!s?.connected || !String(m.app ?? "").includes("spotify")) return null;
  return [
    {
      icon: "shuffle",
      label: t("spotify.shuffle"),
      active: s.shuffle,
      action: "spotify.shuffle",
    },
    {
      icon: "repeat",
      label: t("spotify.repeat"),
      active: !!s.repeat && s.repeat !== "off",
      badge: s.repeat === "track" ? "1" : undefined,
      action: "spotify.repeat",
    },
    {
      icon: "heart",
      label: t("spotify.like"),
      active: s.track === m.title && s.liked,
      action: "spotify.like",
    },
  ];
});
