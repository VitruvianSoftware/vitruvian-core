import {
  $ as e,
  A as t,
  B as n,
  C as r,
  F as i,
  G as a,
  J as o,
  K as s,
  L as c,
  M as l,
  N as u,
  O as d,
  P as f,
  R as p,
  S as m,
  T as h,
  V as g,
  W as _,
  Y as v,
  Z as y,
  at as b,
  b as x,
  d as S,
  et as C,
  ft as w,
  g as T,
  gt as E,
  h as ee,
  ht as D,
  j as O,
  k,
  lt as A,
  m as j,
  nt as M,
  ot as N,
  p as P,
  pt as F,
  q as te,
  rt as ne,
  st as re,
  t as ie,
  tt as ae,
  ut as I,
  v as L,
  vt as R,
  w as z,
  xt as B,
  yt as V,
  z as H,
} from "./logo-B2I3bpik.js";
function U(e) {
  let [t, n] = V(() => new Date());
  return (
    D(() => {
      if (!e) return;
      n(new Date());
      let t = setInterval(() => n(new Date()), 1e3);
      return () => clearInterval(t);
    }, [e]),
    t
  );
}
function W() {
  let e = i.value,
    t = U(e !== `up`);
  if (e === `up`) return null;
  let n = e === `sleep`,
    a = o.value.weather,
    s = t.toLocaleTimeString(w(), { hour: `2-digit`, minute: `2-digit` });
  return n
    ? I(`div`, {
        class: `link sleep`,
        "data-noswipe": !0,
        onPointerDown: () => void z(!0),
        children: [
          I(`time`, { class: `link-time`, children: s }),
          I(`span`, {
            class: `link-date`,
            children: t.toLocaleDateString(w(), {
              weekday: `long`,
              day: `numeric`,
              month: `long`,
            }),
          }),
          a?.temp !== void 0 &&
            I(`span`, {
              class: `link-wx`,
              children: [
                I(A, { name: a.icon, size: 28 }),
                a.temp,
                `° `,
                a.condition,
              ],
            }),
        ],
      })
    : I(`div`, {
        class: `link down`,
        role: `alertdialog`,
        "aria-modal": `true`,
        "aria-label": F(`hub.pc_not_reachable`),
        "data-noswipe": !0,
        children: [
          I(`div`, { class: `link-bar`, style: { "--every": `30s` } }, d.value),
          I(`time`, { class: `link-time`, children: s }),
          I(`p`, { class: `link-msg`, children: F(`hub.pc_not_reachable`) }),
          I(`div`, {
            class: `link-actions`,
            children: [
              I(`button`, {
                type: `button`,
                class: `link-btn primary`,
                onClick: r,
                children: F(`hub.continue`),
              }),
              I(`button`, {
                type: `button`,
                class: `link-btn`,
                onClick: f,
                children: F(`hub.sleep`),
              }),
            ],
          }),
        ],
      });
}
var G = 1500;
function K(e) {
  return {
    gridColumn: `${e.x + 1} / span ${e.w}`,
    gridRow: `${e.y + 1} / span ${e.h}`,
  };
}
function q(e, t) {
  let n = new Map(e.map((e) => [e.id, { x: e.x, y: e.y, w: e.w, h: e.h }])),
    r = e.filter(t),
    i = e.filter((e) => !t(e)).sort((e, t) => e.y - t.y || e.x - t.x);
  for (let e of i) {
    let t = n.get(e.id),
      i = (e) =>
        [
          e.y === t.y && e.h === t.h && e.x + e.w === t.x,
          e.y === t.y && e.h === t.h && t.x + t.w === e.x,
          e.x === t.x && e.w === t.w && e.y + e.h === t.y,
          e.x === t.x && e.w === t.w && t.y + t.h === e.y,
        ].indexOf(!0),
      a = null,
      o = 4;
    for (let e of r) {
      let t = i(n.get(e.id));
      t >= 0 && t < o && ([a, o] = [e, t]);
    }
    if (a) {
      let e = n.get(a.id),
        r = Math.min(e.x, t.x),
        i = Math.min(e.y, t.y);
      n.set(a.id, {
        x: r,
        y: i,
        w: Math.max(e.x + e.w, t.x + t.w) - r,
        h: Math.max(e.y + e.h, t.y + t.h) - i,
      });
    }
  }
  return n;
}
function J(e) {
  if (!t.value && e.requires && !l.value.has(e.requires)) return !1;
  let n = e.showWhen;
  return !n?.path || N(o.value, n.path, n.op ?? `true`, n.value);
}
function Y(e) {
  let t = S[e.textSize] ?? 1;
  return {
    ...(e.bg ? { background: e.bg } : {}),
    ...(t === 1 ? {} : { "--ts": t }),
  };
}
function oe({ w: e, box: t }) {
  let n = j(e.type),
    r = J(e);
  return I(`div`, {
    class: `tile${r ? `` : ` gone`}`,
    "data-type": e.type,
    "data-id": e.id,
    inert: !r,
    style: { ...K(t ?? e), ...Y(e) },
    children: n
      ? I(n, { w: e })
      : I(`div`, {
          class: `missing`,
          children: [
            I(A, { name: `alert`, size: 22 }),
            I(`span`, { children: F(`editor.extension_turned_off`) }),
          ],
        }),
  });
}
function se({ page: e }) {
  let t = q(e.widgets, J),
    n = e.widgets
      .map((e) => {
        let n = t.get(e.id);
        return `${e.id}:${n.x},${n.y},${n.w},${n.h}`;
      })
      .join(`|`),
    r = R(null),
    i = R(new Map());
  return (
    E(() => {
      let e = matchMedia(`(prefers-reduced-motion: reduce)`).matches,
        t = new Map();
      for (let n of Array.from(r.current?.children ?? [])) {
        let r = [n.offsetLeft, n.offsetTop, n.offsetWidth, n.offsetHeight],
          a = i.current.get(n.dataset.id ?? ``);
        if (
          (t.set(n.dataset.id ?? ``, r),
          !a || e || n.classList.contains(`gone`) || r[2] * r[3] <= a[2] * a[3])
        )
          continue;
        let [o, s, c, l] = r,
          u = `inset(${a[1] - s}px ${o + c - a[0] - a[2]}px ${s + l - a[1] - a[3]}px ${a[0] - o}px round 14px)`;
        n.animate(
          [{ clipPath: u }, { clipPath: `inset(0px 0px 0px 0px round 14px)` }],
          { duration: 420, easing: `cubic-bezier(0.16, 1, 0.3, 1)` },
        );
      }
      i.current = t;
    }, [n]),
    I(`div`, {
      class: `grid`,
      ref: r,
      style: { "--cols": e.cols * 2, "--rows": e.rows * 2 },
      children: e.widgets.map((e) => I(oe, { w: e, box: t.get(e.id) }, e.id)),
    })
  );
}
function X(e) {
  let n = t.value ? null : x.value;
  D(() => {
    e &&
      document.documentElement.style.setProperty(
        `--accent-raw`,
        n ?? e.theme.accent,
      );
  }, [e?.theme.accent, n]);
}
function ce(e, t, n) {
  let [r, i] = V(!1),
    a = R(!1);
  return (
    (a.current = r),
    D(() => {
      if (!t || !e) return i(!1);
      let r = window.setTimeout(() => i(!0), e * 1e3),
        o = (t) => {
          (clearTimeout(r),
            (r = window.setTimeout(() => i(!0), e * 1e3)),
            a.current && n && (t.stopPropagation(), t.preventDefault()),
            i(!1));
        };
      return (
        window.addEventListener(`pointerdown`, o, !0),
        () => {
          (clearTimeout(r), window.removeEventListener(`pointerdown`, o, !0));
        }
      );
    }, [e, t, n]),
    r
  );
}
function Z() {
  let e = m.value,
    t = e?.approval_id,
    n = t && o.value.agents_approvals?.[t],
    r = R(e);
  e && (r.current = e);
  let i = e?.sticky ? 45 : Number(o.value.notifications?.seconds) || 6,
    a = !!(e?.until && b(o.value, e.until)),
    s = R(null);
  (D(() => {
    a ? (s.current = e) : e && s.current === e && (m.value = null);
  }, [e, a]),
    D(() => {
      if (!e) return;
      let t = setTimeout(() => (m.value = null), i * 1e3);
      return () => clearTimeout(t);
    }, [e]));
  let c = r.current,
    l = R(null),
    u = (e, t, n) => {
      ((e.style.transition = t || n ? `none` : ``),
        (e.style.transform =
          t || n ? `translate(${t}px, ${Math.min(0, n)}px)` : ``),
        (e.style.opacity =
          t || n
            ? String(Math.max(0.2, 1 - Math.hypot(t, Math.min(0, n)) / 220))
            : ``));
    },
    d = () => {
      ((m.value = null), e && P(e));
    };
  return t && e
    ? n
      ? I(`section`, {
          class: `banner banner-approval show`,
          "data-noswipe": !0,
          "aria-label": F(`hub.permission_request`),
          children: [
            I(`span`, {
              class: `banner-app`,
              children: [e.app, ` · `, n.project],
            }),
            I(`strong`, {
              class: `banner-title`,
              children: F(`hub.permission_needed`),
            }),
            I(`button`, {
              type: `button`,
              class: `banner-close`,
              "aria-label": F(`hub.hide_banner`),
              onClick: () => (m.value = null),
              children: I(A, { name: `x`, size: 18 }),
            }),
            I(T, { id: t }, t),
          ],
        })
      : null
    : I(`button`, {
        class: `banner${e ? ` show` : ``}${c?.sticky ? ` sticky` : ``}`,
        "aria-live": `polite`,
        tabIndex: e ? 0 : -1,
        "aria-hidden": !e,
        "data-noswipe": !0,
        onPointerDown: (e) => {
          ((l.current = { x: e.clientX, y: e.clientY }),
            e.currentTarget.setPointerCapture(e.pointerId));
        },
        onPointerMove: (e) =>
          l.current &&
          u(e.currentTarget, e.clientX - l.current.x, e.clientY - l.current.y),
        onPointerUp: (e) => {
          let t = l.current;
          ((l.current = null),
            u(e.currentTarget, 0, 0),
            t && Math.hypot(e.clientX - t.x, e.clientY - t.y) < 8
              ? d()
              : t &&
                (Math.abs(e.clientX - t.x) > 60 || t.y - e.clientY > 30) &&
                (m.value = null));
        },
        onPointerCancel: (e) => {
          ((l.current = null), u(e.currentTarget, 0, 0));
        },
        onClick: (e) => e.detail === 0 && d(),
        children:
          c &&
          I(B, {
            children: [
              I(`span`, { class: `banner-app`, children: c.app }),
              I(`span`, { class: `banner-title`, children: c.title }),
              c.body && I(`span`, { class: `banner-body`, children: c.body }),
            ],
          }),
      });
}
var Q = () => ({
  app: String(o.value.system?.focus ?? ``),
  fullscreen: o.value.system?.fullscreen,
});
function le() {
  let e = k.value,
    t = _.value,
    n = O.value,
    r = (e) => {
      ((_.value = M(t, e, Q())), p(), h());
    };
  return I(`div`, {
    class: `sheet-body`,
    children: [
      I(`h2`, { class: `sheet-title`, children: F(`hub.profiles`) }),
      I(`p`, { class: `sheet-sub`, children: F(`hub.this_screen_shows`) }),
      I(`div`, {
        class: `pf-keys`,
        role: `group`,
        "aria-label": F(`hub.profiles`),
        children: [
          I(`button`, {
            type: `button`,
            class: `pf-key${n ? `` : ` on`}`,
            "aria-pressed": !n,
            onClick: () => r(null),
            children: [
              I(A, { name: `grid`, size: 26 }),
              I(`span`, { children: F(`hub.all_pages`) }),
            ],
          }),
          (e.profiles ?? []).map((e) =>
            I(
              `button`,
              {
                type: `button`,
                class: `pf-key${n === e.id ? ` on` : ``}`,
                "aria-pressed": n === e.id,
                onClick: () => r(e.id),
                children: [
                  I(A, { name: e.icon, size: 26 }),
                  I(`span`, { children: e.name }),
                ],
              },
              e.id,
            ),
          ),
        ],
      }),
      I(`div`, {
        class: `pf-keys pf-options`,
        children: [
          I(`button`, {
            type: `button`,
            class: `pf-key${t.locked ? ` on` : ``}`,
            "aria-pressed": t.locked,
            onClick: () =>
              (_.value = t.locked
                ? { ...t, locked: !1, dismissed: void 0 }
                : { ...M(t, n), locked: !0 }),
            children: [
              I(A, { name: `lock`, size: 22 }),
              I(`span`, { children: F(`hub.keep_this_profile`) }),
            ],
          }),
          I(`button`, {
            type: `button`,
            class: `pf-key${t.follow ? ` on` : ``}`,
            "aria-pressed": t.follow,
            disabled: t.locked,
            onClick: () => {
              ((_.value = {
                ...t,
                follow: !t.follow,
                automatic: void 0,
                dismissed: void 0,
              }),
                n !== O.value && p());
            },
            children: [
              I(A, { name: `app`, size: 22 }),
              I(`span`, { children: F(`hub.follow_the_app_in_front`) }),
            ],
          }),
        ],
      }),
      I(`p`, {
        class: `sheet-sub`,
        children: t.locked
          ? F(`hub.locked_this_screen_stays_on`)
          : t.follow
            ? F(`hub.following_switches_when_you_bring`)
            : F(`hub.each_screen_keeps_its_own`),
      }),
    ],
  });
}
function ue() {
  let n = R(0),
    r =
      { light: 3e3, balanced: 1500, fast: 750 }[
        k.value?.checks ?? `balanced`
      ] ?? 1500;
  D(() => {
    let i = ``,
      a,
      l = new Set(),
      u = () => (n.current = Date.now());
    window.addEventListener(`pointerdown`, u, !0);
    let d = setInterval(() => {
      let r = k.value,
        u = _.value;
      if (!r?.profiles?.length || t.value || !c.value) return;
      let d =
          Date.now() - n.current < 5e3 ||
          !!s.value ||
          !!m.value?.approval_id ||
          (o.value.agents?.attention ?? 0) > 0,
        f = o.value.system?.profile_launches;
      if (f) {
        if (a)
          for (let [e, t] of Object.entries(f)) t && a[e] !== t && l.add(e);
        a = f;
      }
      (!u.follow || u.locked) && l.clear();
      let h = Q(),
        g = JSON.stringify(h),
        v = g === i;
      if (((i = g), !v)) return;
      let b = C(
        e(r.profiles, (e) => re(o.value, e.conds, e.join)),
        { ...h, started: [...l] },
        u,
        d,
      );
      if ((d || l.clear(), b !== u)) {
        let e = y(r.profiles, b, r.defaultProfile) !== O.value;
        ((_.value = b), e && p());
      }
    }, r);
    return () => {
      (clearInterval(d), window.removeEventListener(`pointerdown`, u, !0));
    };
  }, [r]);
}
function de() {
  let e = s.value,
    t = R(e);
  (e && (t.current = e),
    D(() => {
      if (!e) return;
      let t = (e) => e.key === `Escape` && h();
      return (
        window.addEventListener(`keydown`, t),
        () => window.removeEventListener(`keydown`, t)
      );
    }, [e]));
  let n = t.current,
    r = n?.component;
  return I(`div`, {
    class: `sheet${e ? ` show` : ``}`,
    role: `dialog`,
    "aria-modal": `true`,
    "aria-hidden": !e,
    inert: !e,
    "data-noswipe": !0,
    children: [
      r && I(r, { ...n.props, close: h }),
      I(`button`, {
        class: `sheet-close`,
        "aria-label": F(`editor.close`),
        onClick: h,
        children: I(A, { name: `x`, size: 24 }),
      }),
    ],
  });
}
var $ = !1;
function fe() {
  let e = o.value.extension_updates;
  D(() => {
    if ($ || !e?.length || m.value) return;
    $ = !0;
    let t = e.map((e) => `${e.title} ${e.to.version}`).join(`, `);
    m.value = {
      id: `extension-updates`,
      app: `DashHub`,
      title: F(`hub.ext_updates_title`),
      body: F(`hub.ext_updates_body`, { names: t }),
      time: Date.now() / 1e3,
    };
  }, [e, m.value]);
}
function pe() {
  let e = k.value,
    r = R(null),
    i = R(null);
  X(e);
  let o = ce(e?.idle.seconds ?? 0, !t.value, !!e?.idle.wake_only);
  (ue(), fe());
  let [l, d] = V(!0),
    [f, p] = V(null),
    m = O.value;
  if (
    (D(() => {
      let e = setTimeout(() => d(!1), G);
      return () => clearTimeout(e);
    }, []),
    D(() => p((e) => (e === m ? e : null)), [m]),
    !e || l)
  )
    return I(ie, { text: F(`hub.connecting_to_pc`) });
  let h = te.value,
    y = h.length,
    b = e.profiles?.find((e) => e.id === m),
    x = !t.value && ae(b, f),
    S = Math.min(n.value, y - 1),
    C = (e, t) => {
      let n = r.current;
      n &&
        ((n.style.transition = t ? `` : `none`),
        (n.style.transform = `translateX(calc(${-S * 100}% + ${e}px))`));
    };
  return I(`div`, {
    class: `deck deck-enter${x ? ` immersive` : ``}`,
    children: [
      x &&
        I(`button`, {
          type: `button`,
          class: `nav-show`,
          "data-noswipe": !0,
          "aria-label": F(`hub.show_navigation`),
          title: F(`hub.show_navigation`),
          onClick: () => p(b.id),
          children: [
            I(A, { name: `menu`, size: 20 }),
            !c.value && I(`span`, { class: `nav-show-off` }),
          ],
        }),
      I(`nav`, {
        class: `rail`,
        "aria-label": F(`editor.pages`),
        hidden: x,
        children: [
          (e.profiles?.length ?? 0) > 0 &&
            !g.length &&
            I(`button`, {
              type: `button`,
              class: `rail-btn rail-profile${_.value.locked ? ` locked` : ``}`,
              "aria-label": F(`hub.profile_name`, {
                name: b?.name ?? F(`hub.all_pages`),
              }),
              title: b?.name ?? F(`hub.all_pages`),
              onClick: () => H(le),
              children: I(A, { name: b?.icon ?? `layers`, size: 22 }),
            }),
          h.map((e, t) =>
            I(
              `button`,
              {
                class: `rail-btn${t === S ? ` on` : ``}`,
                "aria-label": e.name,
                "aria-current": t === S ? `page` : void 0,
                onClick: () => u(t),
                children: I(A, { name: e.icon, size: 24 }),
              },
              e.id,
            ),
          ),
          L.value === `admin` &&
            I(`a`, {
              class: `rail-btn rail-editor`,
              href: `/edit`,
              "aria-label": F(`setup.open_the_editor`),
              title: F(`setup.open_the_editor`),
              children: I(A, { name: `settings`, size: 22 }),
            }),
          L.value === `view` &&
            I(`button`, {
              type: `button`,
              class: `rail-btn rail-view`,
              "aria-label": F(`hub.view_only_screen`),
              title: F(`hub.view_only_screen`),
              onClick: () => a(F(`hub.this_screen_can_only_view`)),
              children: I(A, { name: `lock`, size: 20 }),
            }),
          !c.value &&
            I(`span`, {
              class: `rail-off`,
              title: F(`hub.lost_connection_to_pc`),
              children: I(A, { name: `alert`, size: 20 }),
            }),
          !t.value &&
            b?.immersive &&
            f === b.id &&
            I(`button`, {
              type: `button`,
              class: `rail-btn rail-immersive`,
              "aria-label": F(`hub.hide_navigation`),
              title: F(`hub.hide_navigation`),
              onClick: () => p(null),
              children: I(A, { name: `fullscreen`, size: 22 }),
            }),
        ],
      }),
      I(`main`, {
        class: `pages`,
        onPointerDown: (e) => {
          e.target.closest(`[data-noswipe]`) ||
            (i.current = { x: e.clientX, y: e.clientY, on: !1 });
        },
        onPointerMove: (e) => {
          let t = i.current;
          if (!t) return;
          let n = e.clientX - t.x,
            r = e.clientY - t.y;
          (!t.on &&
            Math.abs(n) > 14 &&
            Math.abs(n) > Math.abs(r) * 1.5 &&
            (t.on = !0),
            t.on &&
              C((S === 0 && n > 0) || (S === y - 1 && n < 0) ? n / 4 : n, !1));
        },
        onPointerUp: (e) => {
          let t = i.current;
          if (((i.current = null), !t?.on)) return;
          let n = e.clientX - t.x;
          (C(0, !0),
            Math.abs(n) > 70 &&
              u(Math.min(y - 1, Math.max(0, S + (n < 0 ? 1 : -1)))));
        },
        onPointerCancel: () => {
          ((i.current = null), C(0, !0));
        },
        children: I(`div`, {
          class: `track`,
          ref: r,
          style: { transform: `translateX(${-S * 100}%)` },
          children: h.map((e, t) =>
            I(
              `section`,
              {
                class: `page`,
                "aria-label": e.name,
                "aria-hidden": t !== S,
                inert: t !== S || !!s.value,
                children: I(se, { page: e }),
              },
              e.id,
            ),
          ),
        }),
      }),
      I(de, {}),
      I(ne, {}),
      I(ee, {}),
      I(Z, {}),
      I(`div`, {
        class: `toast${v.value ? ` show` : ``}`,
        role: `status`,
        children: v.value,
      }),
      I(`div`, {
        class: `dim${o && e.idle.wake_only ? ` on` : ``}`,
        style: { opacity: o ? 1 - (e.idle.level ?? 0.2) : 0 },
      }),
      I(W, {}),
    ],
  });
}
export { X as a, Y as i, J as n, K as r, pe as t };
