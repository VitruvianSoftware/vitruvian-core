import {
  B as e,
  D as t,
  G as n,
  H as r,
  J as i,
  U as a,
  Y as o,
  _t as s,
  a as c,
  at as l,
  bt as u,
  ct as d,
  f,
  ft as p,
  gt as m,
  ht as h,
  i as g,
  it as _,
  k as v,
  lt as y,
  mt as b,
  o as x,
  pt as S,
  ut as C,
  vt as w,
  x as T,
  xt as E,
  y as D,
  yt as O,
} from "./logo-B2I3bpik.js";
var k = b(null),
  ee = b(null),
  A = b(`saved`),
  j = () => Math.random().toString(16).slice(2, 10),
  M = () => matchMedia(`(max-width: 1179px)`).matches,
  te = `dashhub.editor.panels`;
function ne() {
  try {
    return JSON.parse(localStorage.getItem(te) ?? `{}`);
  } catch {
    return {};
  }
}
var re = ne(),
  N = b({ left: !M() && re.left !== !1, right: !M() && re.right !== !1 });
function ie(e, t) {
  let n = e === `left` ? `right` : `left`;
  ((N.value = { ...N.peek(), [e]: t, ...(t && M() ? { [n]: !1 } : {}) }),
    M() || localStorage.setItem(te, JSON.stringify(N.value)));
}
var ae = b(null),
  oe = { find: null },
  se = 0;
function ce() {
  ((A.value = `saving`),
    clearTimeout(se),
    (se = window.setTimeout(async () => {
      try {
        (await T(`PUT`, `/api/admin/deck`, v.value), (A.value = `saved`));
      } catch (e) {
        ((A.value = `error`),
          n(S(`editor.couldnt_save_error`, { error: e.message })));
      }
    }, 350)));
}
function P(e) {
  if (!v.value) return;
  let t = structuredClone(v.value);
  (e(t), (v.value = t), ce());
}
var le = () =>
  v.value?.pages[Math.min(e.value, (v.value?.pages.length ?? 1) - 1)];
function ue(e, t) {
  for (let n of e.pages) for (let e of n.widgets) if (e.id === t) return e;
}
function de(e, t) {
  P((n) => {
    let r = ue(n, e);
    r && Object.assign(r, t);
  });
}
function fe(e, t, n) {
  return e.widgets.some(
    (e) =>
      e.id !== n &&
      t.x < e.x + e.w &&
      e.x < t.x + t.w &&
      t.y < e.y + e.h &&
      e.y < t.y + t.h,
  );
}
function pe(e, t, n) {
  return (
    t.x >= 0 &&
    t.y >= 0 &&
    t.w >= 1 &&
    t.h >= 1 &&
    t.x + t.w <= e.cols * 2 &&
    t.y + t.h <= e.rows * 2 &&
    !fe(e, t, n)
  );
}
function me(e, t, n) {
  for (let r = 0; r + n <= e.rows * 2; r++)
    for (let i = 0; i + t <= e.cols * 2; i++)
      if (!fe(e, { x: i, y: r, w: t, h: n })) return { x: i, y: r };
  return null;
}
function he(t, r) {
  let i = le();
  if (!i) return;
  if (r) {
    if (!pe(i, { ...r, w: t.w, h: t.h }))
      return n(S(`editor.that_spot_is_taken_or_goes`));
    let a = { ...structuredClone(t), id: j(), ...r };
    (P((t) => t.pages[e.value].widgets.push(a)), (k.value = a.id));
    return;
  }
  let a = [
    [t.w, t.h],
    [2, 2],
    [1, 1],
  ].find(([e, t]) => me(i, e, t));
  if (!a) return n(S(`editor.this_page_is_full_free_up`));
  let o = {
    ...structuredClone(t),
    id: j(),
    ...me(i, a[0], a[1]),
    w: a[0],
    h: a[1],
  };
  (P((t) => t.pages[e.value].widgets.push(o)), (k.value = o.id));
}
function ge(e) {
  let t = f().find((t) => t.type === e);
  if (!t) return null;
  let n = Object.fromEntries(
      t.fields
        .filter((e) => e.default !== void 0)
        .map((e) => [e.key, e.default]),
    ),
    r =
      e === `button`
        ? { label: S(`editor.button`), icon: `star`, actions: [] }
        : e === `slider`
          ? { label: S(`editor.volume`), icon: `volume` }
          : {};
  return { type: e, w: t.w, h: t.h, ...n, ...r };
}
function _e(e, t) {
  he(e, t);
}
function ve(e) {
  (P((t) =>
    t.pages.forEach((t) => (t.widgets = t.widgets.filter((t) => t.id !== e))),
  ),
    (k.value = null));
}
function ye(t) {
  let r = le(),
    i = r?.widgets.find((e) => e.id === t);
  if (!r || !i) return;
  let a = me(r, i.w, i.h);
  if (!a) return n(S(`editor.not_enough_room_for_a_copy`));
  let o = { ...structuredClone(i), id: j(), ...a };
  (P((t) => t.pages[e.value].widgets.push(o)), (k.value = o.id));
}
function be() {
  (P((e) =>
    e.pages.push({
      id: j(),
      name: S(`editor.page_n`, { n: e.pages.length + 1 }),
      icon: `grid`,
      cols: 8,
      rows: 5,
      widgets: [],
    }),
  ),
    (e.value = (v.value?.pages.length ?? 1) - 1),
    (k.value = null));
}
function xe(t) {
  if ((v.value?.pages.length ?? 0) < 2)
    return n(S(`editor.you_need_to_keep_at_least`));
  (P((e) => e.pages.splice(t, 1)),
    (e.value = Math.max(0, t - 1)),
    (k.value = null));
}
function Se(t, n) {
  let r = t + n;
  r < 0 ||
    r >= (v.value?.pages.length ?? 0) ||
    (P((e) => e.pages.splice(r, 0, e.pages.splice(t, 1)[0])), (e.value = r));
}
var Ce = () => v.value?.sequences ?? [],
  we = (e) => P((t) => (t.sequences = e));
function* Te() {
  let e = function* (t) {
      for (let n of t ?? []) {
        (yield n, yield* e(n.then), yield* e(n.else), yield* e(n.actions));
        for (let t of n.branches ?? []) yield* e(t.then);
      }
    },
    t = v.value;
  for (let n of t.pages)
    for (let t of n.widgets)
      for (let n of [`actions`, `holdActions`, `doubleActions`]) yield* e(t[n]);
  for (let n of t.automations ?? []) yield* e(n.actions);
  for (let n of t.sequences ?? []) yield* e(n.actions);
}
var Ee = (e) =>
  [...Te()].filter((t) => t.do === `flow.call` && t.sequence === e).length;
function De(e, t) {
  let n = {
    id: j(),
    name: e.trim() || S(`sequences.new_sequence`),
    actions: structuredClone(t),
  };
  return (
    P((e) => (e.sequences = [...(e.sequences ?? []), n])),
    [{ do: `flow.call`, sequence: n.id }]
  );
}
function Oe({ pick: e, setPick: t, onTemplates: n }) {
  let r = Ce(),
    [i, a] = O(!1),
    o = r.find((t) => t.id === e) ?? r[0],
    s = (e) => we(r.map((t) => (t.id === e.id ? e : t))),
    c = () => {
      let e = { id: j(), name: S(`sequences.new_sequence`), actions: [] };
      (we([...r, e]), t(e.id));
    };
  if (!o)
    return C(jt, {
      icon: `play`,
      title: S(`sequences.no_sequence_yet`),
      text: S(`sequences.a_sequence_is_a_list`),
      children: [
        C(`button`, {
          type: `button`,
          class: `btn primary`,
          onClick: c,
          children: [
            C(y, { name: `plus`, size: 14 }),
            S(`sequences.create_a_sequence`),
          ],
        }),
        C(`button`, {
          type: `button`,
          class: `btn`,
          onClick: n,
          children: [
            C(y, { name: `sparkle`, size: 14 }),
            S(`automate.start_from_a_template`),
          ],
        }),
      ],
    });
  let l = Ee(o.id);
  return C(`div`, {
    class: `studio-split`,
    children: [
      C(`div`, {
        class: `studio-list`,
        children: [
          C(`ul`, {
            role: `list`,
            children: r.map((e) =>
              C(
                `li`,
                {
                  children: C(`button`, {
                    type: `button`,
                    "aria-current": e.id === o.id,
                    class: `ext-row auto-row${e.id === o.id ? ` on` : ``}`,
                    onClick: () => {
                      (t(e.id), a(!1));
                    },
                    children: [
                      C(y, { name: `play`, size: 18 }),
                      C(`span`, {
                        class: `auto-row-text`,
                        children: [
                          C(`span`, {
                            class: `ext-name`,
                            children: e.name || S(`logic.untitled`),
                          }),
                          C(`span`, {
                            class: `auto-row-when`,
                            children: S(
                              e.actions.length === 1
                                ? `sequences.n_action`
                                : `sequences.n_actions`,
                              { n: e.actions.length },
                            ),
                          }),
                        ],
                      }),
                    ],
                  }),
                },
                e.id,
              ),
            ),
          }),
          C(`button`, {
            type: `button`,
            class: `btn dashed`,
            onClick: c,
            children: [
              C(y, { name: `plus`, size: 14 }),
              S(`sequences.new_sequence`),
            ],
          }),
          C(`button`, {
            type: `button`,
            class: `btn ghost`,
            onClick: n,
            children: [
              C(y, { name: `sparkle`, size: 14 }),
              S(`automate.start_from_a_template`),
            ],
          }),
        ],
      }),
      C(
        `div`,
        {
          class: `flow`,
          children: [
            C(`header`, {
              class: `flow-head`,
              children: C(`input`, {
                class: `auto-name`,
                value: o.name,
                "aria-label": S(`sequences.sequence_name`),
                onInput: (e) => s({ ...o, name: e.currentTarget.value }),
              }),
            }),
            C(`div`, {
              class: `flow-bar`,
              children: [
                C(`p`, {
                  class: `flow-status`,
                  children: l
                    ? S(
                        l === 1
                          ? `sequences.used_once`
                          : `sequences.used_n_times`,
                        { n: l },
                      )
                    : S(`sequences.not_used_yet`),
                }),
                C(`button`, {
                  type: `button`,
                  class: `btn${i ? ` danger` : ` ghost`}`,
                  "aria-label": S(`editor.delete`),
                  title: S(`editor.delete`),
                  onClick: () => {
                    if (!i) return a(!0);
                    (we(r.filter((e) => e.id !== o.id)), t(void 0), a(!1));
                  },
                  children: [
                    C(y, { name: `trash`, size: 14 }),
                    i && S(`editor.confirm`),
                  ],
                }),
              ],
            }),
            i &&
              l > 0 &&
              C(`span`, {
                class: `hint warn`,
                children: S(`sequences.keys_that_call_it_will_show`),
              }),
            C(`div`, {
              class: `flow-steps`,
              children: C(X, {
                icon: `play`,
                title: S(`logic.actions`),
                hint: S(`automate.sequence_hint`),
                children: C(U, {
                  actions: o.actions,
                  onChange: (e) => s({ ...o, actions: e }),
                  inSequence: o.id,
                }),
              }),
            }),
          ],
        },
        o.id,
      ),
    ],
  });
}
function ke(e) {
  e.style.setProperty(`--shift`, `0px`);
  let t = e.getBoundingClientRect(),
    n =
      t.right > innerWidth - 12
        ? innerWidth - 12 - t.right
        : t.left < 12
          ? 12 - t.left
          : 0;
  n && e.style.setProperty(`--shift`, `${Math.round(n)}px`);
}
function F(e) {
  let { value: t, options: n, onChange: r } = e,
    i = s().replace(/[^a-z0-9]/gi, ``),
    a = w(null),
    o = w(null),
    c = w(null),
    [l, d] = O(!1),
    [f, p] = O(``),
    [g, _] = O(0),
    v = e.search ?? (e.custom || n.length > 8),
    b = n.find((e) => e.value === t),
    x = u(() => {
      let e = f.trim().toLowerCase();
      return e
        ? n.filter((t) =>
            `${t.label} ${t.group ?? ``} ${t.value}`.toLowerCase().includes(e),
          )
        : n;
    }, [n, f]),
    T =
      e.custom && f.trim() && !n.some((e) => e.value === f.trim())
        ? f.trim()
        : null,
    D = (e) => {
      (r(e), a.current?.hidePopover());
    };
  (h(() => {
    (_(
      Math.max(
        0,
        x.findIndex((e) => e.value === t),
      ),
    ),
      l && o.current?.focus());
  }, [l]),
    h(() => _(0), [f]),
    m(() => {
      l && a.current && ke(a.current);
    }, [l, x]),
    h(() => {
      c.current?.querySelector(`.active`)?.scrollIntoView({ block: `nearest` });
    }, [g, l]));
  let k;
  return C(`div`, {
    class: `select`,
    onKeyDown: (e) => {
      l &&
        (e.key === `ArrowDown`
          ? (e.preventDefault(), _(Math.min(g + 1, x.length - 1)))
          : e.key === `ArrowUp`
            ? (e.preventDefault(), _(Math.max(g - 1, 0)))
            : e.key === `Enter` &&
              (e.preventDefault(), x[g] ? D(x[g].value) : T && D(T)));
    },
    children: [
      C(`button`, {
        type: `button`,
        id: e.id,
        class: `select-btn${e.adder ? ` adder` : ``}`,
        "aria-haspopup": `listbox`,
        "aria-expanded": l,
        "aria-label": e.label,
        popovertarget: `pop-${i}`,
        style: { anchorName: `--sel-${i}` },
        children: [
          e.adder
            ? C(y, { name: `plus`, size: 16 })
            : b?.icon && C(y, { name: b.icon, size: 16 }),
          C(`span`, {
            class: `select-text${b || e.adder ? `` : ` none`}`,
            children: e.adder
              ? e.placeholder
              : (b?.full ??
                b?.label ??
                (t || e.placeholder || S(`editor.choose`))),
          }),
          !e.adder && C(y, { name: `chevron-down`, size: 14 }),
        ],
      }),
      C(`div`, {
        ref: a,
        id: `pop-${i}`,
        popover: `auto`,
        class: `select-pop fit`,
        style: { positionAnchor: `--sel-${i}` },
        onToggle: (e) => {
          let t = e.newState === `open`;
          (d(t), t || p(``));
        },
        children: [
          l &&
            v &&
            C(`input`, {
              ref: o,
              class: `select-search`,
              placeholder: e.custom
                ? S(`editor.search_or_type`)
                : S(`editor.search`),
              value: f,
              "aria-label": S(`editor.search_the_list`),
              onInput: (e) => p(e.currentTarget.value),
            }),
          l &&
            C(`div`, {
              class: `select-list`,
              role: `listbox`,
              ref: c,
              children: [
                e.loading &&
                  C(`p`, {
                    class: `select-empty`,
                    children: S(`editor.loading`),
                  }),
                x.map((e, n) => {
                  let r = e.group === k ? void 0 : e.group;
                  return (
                    (k = e.group),
                    C(E, {
                      children: [
                        r &&
                          C(
                            `p`,
                            { class: `select-group`, children: r },
                            `g-${r}`,
                          ),
                        C(
                          `button`,
                          {
                            type: `button`,
                            role: `option`,
                            "aria-selected": e.value === t,
                            tabIndex: -1,
                            class: `select-opt${n === g ? ` active` : ``}${e.value === t ? ` on` : ``}`,
                            onPointerMove: () => n !== g && _(n),
                            onClick: () => D(e.value),
                            children: [
                              e.icon && C(y, { name: e.icon, size: 16 }),
                              C(`span`, {
                                class: `select-text`,
                                children: e.label,
                              }),
                              e.hint &&
                                C(`span`, {
                                  class: `select-hint`,
                                  children: e.hint,
                                }),
                            ],
                          },
                          e.value,
                        ),
                      ],
                    })
                  );
                }),
                T &&
                  C(`button`, {
                    type: `button`,
                    class: `select-opt`,
                    tabIndex: -1,
                    onClick: () => D(T),
                    children: [
                      C(y, { name: `plus`, size: 16 }),
                      C(`span`, {
                        class: `select-text`,
                        children: S(`editor.use_value`, { value: T }),
                      }),
                    ],
                  }),
                !e.loading &&
                  !x.length &&
                  !T &&
                  C(`p`, {
                    class: `select-empty`,
                    children: S(`editor.nothing_matches`),
                  }),
              ],
            }),
        ],
      }),
    ],
  });
}
function I(e) {
  let t = w(null);
  return (
    m(() => {
      let e = t.current;
      if (e && !e.open)
        try {
          e.showModal();
        } catch {
          e.setAttribute(`open`, ``);
        }
    }, []),
    C(`dialog`, {
      ref: t,
      class: `modal${e.wide ? ` wide` : ``}`,
      "aria-label": e.title,
      onClose: e.onClose,
      onClick: (e) => e.target === t.current && t.current?.close(),
      children: [
        C(`header`, {
          class: `modal-head`,
          children: [
            C(`h2`, { children: e.title }),
            C(`button`, {
              type: `button`,
              class: `mini`,
              "aria-label": S(`editor.close`),
              onClick: () => t.current?.close(),
              children: C(y, { name: `x`, size: 16 }),
            }),
          ],
        }),
        C(`div`, { class: `modal-body`, children: e.children }),
        e.footer && C(`footer`, { class: `modal-foot`, children: e.footer }),
      ],
    })
  );
}
function L({ checked: e, onChange: t, label: n, disabled: r }) {
  return C(`label`, {
    class: `switch`,
    children: [
      C(`input`, {
        type: `checkbox`,
        checked: e,
        "aria-label": n,
        disabled: r,
        onChange: (e) => t(e.currentTarget.checked),
      }),
      C(`span`, {}),
    ],
  });
}
function Ae({
  value: e,
  min: t,
  max: n,
  step: r = (n - t) / 20,
  onChange: i,
  label: a,
  background: o,
}) {
  let s = (e) => {
      let r = e.currentTarget.getBoundingClientRect();
      return (
        t + Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)) * (n - t)
      );
    },
    c = `${((Math.min(n, Math.max(t, e)) - t) / (n - t)) * 100}%`;
  return C(`div`, {
    class: `ed-track${o ? ` strip` : ``}`,
    role: `slider`,
    tabIndex: 0,
    "aria-label": a,
    "aria-valuemin": t,
    "aria-valuemax": n,
    "aria-valuenow": Math.round(e * 100) / 100,
    style: o ? { background: o } : void 0,
    onPointerDown: (e) => {
      (e.currentTarget.setPointerCapture(e.pointerId), i(s(e)));
    },
    onPointerMove: (e) => e.buttons === 1 && i(s(e)),
    onKeyDown: (a) => {
      let o = { ArrowRight: 1, ArrowUp: 1, ArrowLeft: -1, ArrowDown: -1 }[
        a.key
      ];
      o && (a.preventDefault(), i(Math.min(n, Math.max(t, e + o * r))));
    },
    children: [
      !o && C(`span`, { class: `track-fill`, style: { width: c } }),
      C(`span`, { class: `track-thumb`, style: { left: c } }),
    ],
  });
}
var R = [
  `#6b1a22`,
  `#6b3413`,
  `#5c4a12`,
  `#1c5133`,
  `#145055`,
  `#1c3f6e`,
  `#2f2f7a`,
  `#4c2470`,
  `#6b1d4d`,
];
function je({ value: e, onChange: t }) {
  return C(`span`, {
    class: `swatches`,
    children: [
      R.map((n) =>
        C(
          `button`,
          {
            type: `button`,
            class: `swatch${e === n ? ` on` : ``}`,
            style: { background: n },
            "aria-label": S(`editor.color_c`, { c: n }),
            "aria-pressed": e === n,
            onClick: () => t(n),
          },
          n,
        ),
      ),
      C(Me, {
        value: R.includes(e) ? `` : e,
        active: !R.includes(e),
        label: S(`editor.other_accent_color`),
        lightness: [0.3, 0.42],
        chroma: 0.12,
        onChange: (e) => e && t(e),
      }),
    ],
  });
}
function Me({
  value: e,
  onChange: t,
  lightness: n,
  chroma: r,
  active: i,
  label: a,
}) {
  let o = s().replace(/[^a-z0-9]/gi, ``),
    c = /oklch\(([\d.]+) [\d.]+ ([\d.]+)\)/.exec(e),
    [l, u] = O(c ? Number(c[1]) : (n[0] + n[1]) / 2),
    [d, f] = O(c ? Number(c[2]) : 20),
    [p, m] = O(e),
    h = (e, n) => {
      (u(e), f(n));
      let i = `oklch(${e.toFixed(3)} ${r} ${Math.round(n)})`;
      (m(i), t(i));
    };
  return C(E, {
    children: [
      C(`button`, {
        type: `button`,
        class: `swatch pick${i ? ` on` : ``}`,
        title: a,
        "aria-label": a,
        popovertarget: `col-${o}`,
        style: { anchorName: `--col-${o}`, ...(i ? { background: e } : {}) },
        children: !i && C(y, { name: `plus`, size: 14 }),
      }),
      C(`div`, {
        id: `col-${o}`,
        popover: `auto`,
        class: `select-pop color-pop`,
        style: { positionAnchor: `--col-${o}` },
        children: [
          C(`span`, { class: `label`, children: S(`editor.hue`) }),
          C(Ae, {
            label: S(`editor.hue`),
            value: d,
            min: 0,
            max: 360,
            step: 6,
            onChange: (e) => h(l, e),
            background: `linear-gradient(to right in oklch longer hue, oklch(${l} ${r} 0), oklch(${l} ${r} 360))`,
          }),
          C(`span`, { class: `label`, children: S(`editor.brightness`) }),
          C(Ae, {
            label: S(`editor.brightness`),
            value: l,
            min: n[0],
            max: n[1],
            step: 0.01,
            onChange: (e) => h(e, d),
            background: `linear-gradient(to right, oklch(${n[0]} ${r} ${d}), oklch(${n[1]} ${r} ${d}))`,
          }),
          C(`span`, { class: `label`, children: S(`editor.or_a_color_code`) }),
          C(`input`, {
            value: p,
            placeholder: `#2a1618`,
            "aria-label": S(`editor.color_code`),
            onInput: (e) => {
              let n = e.currentTarget.value.trim();
              (m(n), CSS.supports(`color`, n) && t(n));
            },
          }),
        ],
      }),
    ],
  });
}
function z() {
  return _(i.value).map((e) => {
    let [t, ...n] = e.split(`.`),
      r = a.value.find((e) => e.id === t),
      o = r?.name ?? t,
      s = n.join(`.`) || e,
      c = l(i.value, e),
      u = c == null || c === `` || typeof c == `object` ? void 0 : String(c);
    return {
      value: e,
      label: s === e ? e : `${s} (${e})`,
      group: o,
      icon: r?.icon,
      hint: u && u.length > 24 ? `${u.slice(0, 23)}…` : u,
      full: `${o} · ${s}${s === e ? `` : ` (${e})`}`,
    };
  });
}
var B = b(null),
  Ne = (e = ``, t = ``, n = ``) =>
    `/api/admin/app-icon?${new URLSearchParams({ path: e, process: t, ...(n ? { name: n } : {}) })}`,
  Pe = (e) =>
    e
      .split(/(https:\/\/\S*[^\s.,;:)])/)
      .map((e, t) =>
        t % 2
          ? C(
              `a`,
              {
                href: e,
                target: `_blank`,
                rel: `noopener noreferrer`,
                children: e,
              },
              t,
            )
          : e,
      ),
  Fe = () => [
    [`true`, S(`editor.is_true`)],
    [`false`, S(`editor.is_false`)],
    [`==`, S(`editor.equals`)],
    [`!=`, S(`editor.is_not`)],
    [`>`, S(`editor.is_greater_than`)],
    [`<`, S(`editor.is_less_than`)],
    [`>=`, S(`editor.is_at_least`)],
    [`<=`, S(`editor.is_at_most`)],
    [`contains`, S(`editor.contains`)],
  ],
  Ie = [
    [``, `editor.default`],
    [`#2a1618`, `editor.red`],
    [`#2b1c12`, `editor.orange`],
    [`#2a2212`, `editor.amber`],
    [`#14241a`, `editor.green`],
    [`#112526`, `editor.teal`],
    [`#141f2e`, `editor.blue`],
    [`#1b1b33`, `editor.indigo`],
    [`#251a30`, `editor.purple`],
    [`#2c1826`, `editor.pink`],
    [`#2a2a2d`, `editor.gray`],
  ],
  Le = [
    [``, `editor.accent`],
    [`#6b1a22`, `editor.red`],
    [`#6b3413`, `editor.orange`],
    [`#5c4a12`, `editor.amber`],
    [`#1c5133`, `editor.green`],
    [`#145055`, `editor.teal`],
    [`#1c3f6e`, `editor.blue`],
    [`#2f2f7a`, `editor.indigo`],
    [`#4c2470`, `editor.purple`],
    [`#6b1d4d`, `editor.pink`],
    [`#4a4a50`, `editor.gray`],
  ],
  Re = (e) =>
    Object.fromEntries(
      e.filter((e) => e.default !== void 0).map((e) => [e.key, e.default]),
    ),
  ze = (e = []) => e.map(([e, t]) => ({ value: String(e), label: t }));
function V({ fields: e, values: t, onChange: n }) {
  let r = e.filter((e) => e.advanced);
  return C(`div`, {
    class: `fields`,
    children: [
      e
        .filter((e) => !e.advanced)
        .map((e) => C(Ve, { field: e, values: t, onChange: n }, e.key)),
      r.length > 0 &&
        C(`details`, {
          class: `advanced`,
          children: [
            C(`summary`, {
              children: [
                S(`editor.advanced_options`),
                C(y, { name: `chevron-down`, size: 14 }),
              ],
            }),
            C(`div`, {
              class: `fields`,
              children: r.map((e) =>
                C(Ve, { field: e, values: t, onChange: n }, e.key),
              ),
            }),
          ],
        }),
    ],
  });
}
function Be({ exe: e, name: t, process: n }) {
  let [r, i] = O(!1);
  return (
    h(() => i(!1), [e, n]),
    C(`span`, {
      class: `app-badge`,
      children:
        ((e && /\.(exe|desktop)$/i.test(e)) || n) && !r
          ? C(`img`, {
              src: Ne(e, n),
              width: 24,
              height: 24,
              alt: ``,
              loading: `lazy`,
              onError: () => i(!0),
            })
          : t
            ? t.slice(0, 1).toUpperCase()
            : C(y, { name: `app`, size: 16 }),
    })
  );
}
function Ve({ field: e, values: t, onChange: n }) {
  let a = t[e.key] ?? e.default,
    o = (t) => n({ [e.key]: t }),
    c = `f-${s().replace(/[^a-z0-9]/gi, ``)}`;
  if (e.kind === `bool`)
    return C(E, {
      children: [
        C(`div`, {
          class: `field inline`,
          children: [
            C(`span`, { class: `label`, children: e.label }),
            C(L, { checked: !!a, onChange: o, label: e.label }),
          ],
        }),
        e.help && C(`span`, { class: `hint`, children: Pe(e.help) }),
      ],
    });
  if (e.kind === `actions`)
    return C(`div`, {
      class: `field`,
      children: [
        C(`span`, { class: `label`, children: e.label }),
        C(U, { actions: a ?? [], onChange: o }),
      ],
    });
  if (e.kind === `rules`)
    return C(`div`, {
      class: `field`,
      children: [
        C(`span`, { class: `label`, children: e.label }),
        C(gt, { w: t, onChange: n }),
      ],
    });
  if (e.kind === `labels`) return C(He, { field: e, values: t, onChange: n });
  if (e.kind === `control`)
    return C(nt, { value: a ?? ``, values: t, onChange: n });
  let u;
  switch (e.kind) {
    case `textarea`:
      u = C(`textarea`, {
        id: c,
        rows: 3,
        value: a ?? ``,
        onInput: (e) => o(e.currentTarget.value),
      });
      break;
    case `number`:
      u = C(`input`, {
        id: c,
        type: `number`,
        value: a ?? ``,
        onInput: (e) =>
          o(
            e.currentTarget.value === `` ? null : Number(e.currentTarget.value),
          ),
      });
      break;
    case `secret`:
      u = C(`input`, {
        id: c,
        type: `password`,
        autocomplete: `off`,
        placeholder: S(`editor.leave_empty_to_keep_the_current`),
        value: a ?? ``,
        onInput: (e) => o(e.currentTarget.value),
      });
      break;
    case `select`:
      u = C(F, {
        id: c,
        value: String(a ?? ``),
        options: ze(e.choices),
        onChange: o,
      });
      break;
    case `variant`:
      u = C(Ue, {
        label: e.label,
        value: String(a ?? ``),
        choices: e.choices ?? [],
        set: o,
      });
      break;
    case `bgcolor`:
      u = C(We, {
        value: a ?? ``,
        set: o,
        colors: e.source === `on` ? Le : Ie,
        label: e.label,
      });
      break;
    case `page`:
      u = C(F, {
        id: c,
        value: a ?? ``,
        onChange: o,
        placeholder: S(`editor.choose_a_page`),
        options: [
          {
            value: `next`,
            label: S(`editor.next_page`),
            icon: `chevron-right`,
          },
          {
            value: `prev`,
            label: S(`editor.previous_page`),
            icon: `chevron-left`,
          },
          ...(v.value?.pages ?? []).map((e) => ({
            value: e.id,
            label: e.name,
            icon: e.icon,
            group: S(`editor.your_pages`),
          })),
        ],
      });
      break;
    case `path`:
      u = C(E, {
        children: [
          C(F, {
            id: c,
            value: a ?? ``,
            onChange: o,
            custom: !0,
            placeholder: S(`editor.choose_a_variable`),
            options: z(),
          }),
          a &&
            C(`span`, {
              class: `hint`,
              children: S(`editor.current_value_value`, {
                value: String(l(i.value, a) ?? S(`editor.none`)),
              }),
            }),
        ],
      });
      break;
    case `remote`:
      u = e.multi
        ? C(qe, { field: e, value: a ?? [], values: t, set: o })
        : C(Ge, { id: c, field: e, value: a ?? ``, values: t, set: o });
      break;
    case `condition`:
      u = C(Je, { value: a, set: o });
      break;
    case `range`: {
      let t = e,
        n = Number(a) || 0,
        r =
          n === 0 && t.zero
            ? t.zero
            : `${Math.abs(n).toLocaleString(p(), { minimumFractionDigits: 1, maximumFractionDigits: 1 })} ${n < 0 ? (t.minus ?? ``) : (t.plus ?? ``)}`;
      u = C(E, {
        children: [
          C(`span`, { class: `range-value`, children: r }),
          C(Ae, {
            label: e.label,
            value: n,
            min: t.min ?? 0,
            max: t.max ?? 1,
            step: t.step ?? 0.1,
            onChange: (e) =>
              o(
                Math.round(e / (t.step ?? 0.1)) * (t.step ?? 0.1) === 0
                  ? 0
                  : Number(
                      (
                        Math.round(e / (t.step ?? 0.1)) * (t.step ?? 0.1)
                      ).toFixed(2),
                    ),
              ),
          }),
        ],
      });
      break;
    }
    case `multi`:
      u = C(`span`, {
        class: `chips`,
        children: (e.choicesFrom
          ? e.choicesFrom(i.value, a ?? [])
          : (e.choices ?? [])
        ).map(([e, t]) => {
          let n = (a ?? []).includes(e);
          return C(
            `button`,
            {
              type: `button`,
              class: `chip${n ? ` on` : ``}`,
              "aria-pressed": n,
              onClick: () =>
                o(n ? a.filter((t) => t !== e) : [...(a ?? []), e]),
              children: t,
            },
            e,
          );
        }),
      });
      break;
    case `list`:
      u = C(Ye, {
        value: a ?? [],
        suggestions: e.source ? (l(i.value, e.source) ?? []) : [],
        set: o,
      });
      break;
    case `keys`:
      u = C(Ze, { id: c, value: a ?? ``, set: o });
      break;
    case `app`:
      u = C($e, { value: a ?? ``, process: t.process ?? ``, onChange: n });
      break;
    case `process`:
      u = C(et, { value: a ?? ``, set: o });
      break;
    case `icon`:
      u = C(tt, { value: a ?? ``, set: o });
      break;
    case `sound`:
      u = C(`div`, {
        class: `row`,
        children: [
          C(F, {
            id: c,
            value: a ?? ``,
            onChange: o,
            options: [
              { value: ``, label: S(`editor.no_sound`) },
              ...(
                D.value.get(`sound.play`)?.fields.find((e) => e.key === `sound`)
                  ?.choices ?? []
              )
                .filter(([e]) => e !== `url`)
                .map(([e, t]) => ({ value: e, label: t })),
            ],
          }),
          C(`button`, {
            type: `button`,
            class: `mini`,
            title: S(`editor.listen`),
            "aria-label": S(`editor.listen`),
            disabled: !a,
            onClick: () => r(a),
            children: C(y, { name: `play`, size: 16 }),
          }),
        ],
      });
      break;
    default:
      u = C(`input`, {
        id: c,
        type: `text`,
        value: a ?? ``,
        onInput: (e) => o(e.currentTarget.value),
      });
  }
  return C(`div`, {
    class: `field`,
    children: [
      e.kind === `variant`
        ? C(`span`, { class: `label`, children: e.label })
        : C(`label`, { class: `label`, for: c, children: e.label }),
      u,
      e.help && C(`span`, { class: `hint`, children: Pe(e.help) }),
    ],
  });
}
function He({ field: e, values: t, onChange: n }) {
  let r = c(t),
    i = (e) => n(x(e)),
    a = (e, t) => i(r.map((n, r) => (r === e ? { ...n, ...t } : n))),
    o = {
      auto: S(`hub.spot_auto`),
      top: S(`hub.spot_top`),
      middle: S(`hub.spot_middle`),
      bottom: S(`hub.spot_bottom`),
      "top-left": S(`hub.spot_top_left`),
      "top-right": S(`hub.spot_top_right`),
      "bottom-left": S(`hub.spot_bottom_left`),
      "bottom-right": S(`hub.spot_bottom_right`),
    },
    s = g.map((e) => ({ value: e, label: o[e] })),
    l = [
      [`s`, `hub.small_2`],
      [`m`, `hub.normal`],
      [`l`, `hub.large_2`],
      [`xl`, `hub.extra_large`],
    ].map(([e, t]) => ({ value: e, label: S(t) }));
  return C(`div`, {
    class: `field`,
    children: [
      C(`span`, { class: `label`, children: e.label }),
      r.map((e, t) =>
        C(
          `div`,
          {
            class: `key-text`,
            children: [
              C(`span`, {
                class: `act-inline`,
                children: [
                  C(`input`, {
                    type: `text`,
                    value: e.text,
                    placeholder: S(`hub.text_n`, { n: t + 1 }),
                    "aria-label": S(`hub.text_n`, { n: t + 1 }),
                    onInput: (e) => a(t, { text: e.currentTarget.value }),
                  }),
                  t > 0 &&
                    C(`button`, {
                      type: `button`,
                      class: `mini danger`,
                      "aria-label": S(`hub.remove_text_n`, { n: t + 1 }),
                      onClick: () => i(r.filter((e, n) => n !== t)),
                      children: C(y, { name: `trash`, size: 14 }),
                    }),
                ],
              }),
              C(`span`, {
                class: `act-inline`,
                children: [
                  C(F, {
                    value: e.pos ?? `auto`,
                    options: s,
                    label: S(`hub.position`),
                    onChange: (e) => a(t, { pos: e === `auto` ? void 0 : e }),
                  }),
                  C(F, {
                    value: e.size ?? `m`,
                    options: l,
                    label: S(`hub.size`),
                    onChange: (e) => a(t, { size: e === `m` ? void 0 : e }),
                  }),
                  C(Me, {
                    value: e.color ?? ``,
                    active: !!e.color,
                    label: S(`hub.text_color`),
                    lightness: [0.7, 0.95],
                    chroma: 0.13,
                    onChange: (e) => a(t, { color: e }),
                  }),
                  e.color &&
                    C(`button`, {
                      type: `button`,
                      class: `mini`,
                      "aria-label": S(`hub.default_text_color`),
                      title: S(`hub.default_text_color`),
                      onClick: () => a(t, { color: void 0 }),
                      children: C(y, { name: `x`, size: 14 }),
                    }),
                ],
              }),
            ],
          },
          t,
        ),
      ),
      r.length < 4 &&
        C(`button`, {
          type: `button`,
          class: `btn dashed`,
          onClick: () => i([...r, { text: ``, pos: `bottom` }]),
          children: [C(y, { name: `plus`, size: 14 }), S(`hub.add_a_text`)],
        }),
      e.help && C(`span`, { class: `hint`, children: Pe(e.help) }),
    ],
  });
}
function Ue({ label: e, value: t, choices: n, set: r }) {
  return C(`div`, {
    class: `variants`,
    role: `group`,
    "aria-label": e,
    children: n.map(([e, n]) => {
      let [i, ...a] = n.split(`: `),
        o = String(e) === t;
      return C(
        `button`,
        {
          type: `button`,
          class: `variant${o ? ` on` : ``}`,
          "aria-pressed": o,
          onClick: () => r(String(e)),
          children: [
            C(`span`, { class: `variant-name`, children: i }),
            a.length > 0 &&
              C(`span`, { class: `variant-sub`, children: a.join(`: `) }),
          ],
        },
        e,
      );
    }),
  });
}
function We({ value: e, set: t, colors: n, label: r }) {
  let i = e && !n.some(([t]) => t === e);
  return C(`span`, {
    class: `swatches`,
    role: `group`,
    "aria-label": r,
    children: [
      n.map(([n, r]) =>
        C(
          `button`,
          {
            type: `button`,
            class: `swatch${e === n ? ` on` : ``}${n ? `` : ` base`}`,
            style: n ? { background: n } : void 0,
            title: S(r),
            "aria-label": S(r),
            "aria-pressed": e === n,
            onClick: () => t(n),
          },
          r,
        ),
      ),
      C(Me, {
        value: i ? e : ``,
        onChange: t,
        active: !!i,
        label: S(`editor.other_color`),
        lightness: n === Le ? [0.3, 0.46] : [0.2, 0.36],
        chroma: n === Le ? 0.11 : 0.045,
      }),
    ],
  });
}
function Ge({ id: e, field: t, value: n, values: r, set: i }) {
  let a = (t.url ?? ``).replace(/\{(\w+)\}/g, (e, t) =>
      encodeURIComponent(r[t] ?? ``),
    ),
    [o, s] = O(null),
    [c, l] = O(``);
  return (
    h(() => {
      let e = !0;
      return (
        s(null),
        l(``),
        T(`GET`, a)
          .then((t) => e && s(t))
          .catch((t) => e && (s([]), l(t.message))),
        () => {
          e = !1;
        }
      );
    }, [a]),
    C(E, {
      children: [
        C(F, {
          id: e,
          value: n,
          onChange: i,
          options: o ?? [],
          loading: o === null,
          search: !0,
          placeholder:
            o && !o.length
              ? S(`editor.nothing_to_choose_yet`)
              : S(`editor.choose`),
        }),
        c && C(`span`, { class: `hint`, children: c }),
      ],
    })
  );
}
function Ke(e, t) {
  let n = (e.url ?? ``).replace(/\{(\w+)\}/g, (e, n) =>
      encodeURIComponent(t[n] ?? ``),
    ),
    [r, i] = O(null);
  return (
    h(() => {
      let e = !0;
      return (
        i(null),
        T(`GET`, n)
          .then((t) => e && i(t))
          .catch(() => e && i([])),
        () => {
          e = !1;
        }
      );
    }, [n]),
    r
  );
}
function qe({ field: e, value: t, values: n, set: r }) {
  let i = Ke(e, n),
    a = (i ?? []).filter((e) => !t.some((t) => t.value === e.value));
  return C(E, {
    children: [
      t.length > 0 &&
        C(`span`, {
          class: `chips`,
          children: t.map((e) =>
            C(
              `button`,
              {
                type: `button`,
                class: `chip on`,
                "aria-label": S(`editor.remove_name`, { name: e.label }),
                onClick: () => r(t.filter((t) => t.value !== e.value)),
                children: [
                  e.label,
                  e.group &&
                    C(`span`, { class: `chip-sub`, children: e.group }),
                  ` `,
                  C(y, { name: `x`, size: 12 }),
                ],
              },
              e.value,
            ),
          ),
        }),
      C(F, {
        value: ``,
        adder: !0,
        search: !0,
        options: a,
        loading: i === null,
        placeholder:
          i && !i.length ? S(`editor.choose_above_first`) : S(`editor.add`),
        onChange: (e) => {
          let n = a.find((t) => t.value === e);
          n &&
            r([
              ...t,
              {
                value: n.value,
                label: n.label,
                ...(n.group ? { group: n.group } : {}),
              },
            ]);
        },
      }),
    ],
  });
}
function Je({ value: e, set: t }) {
  let n = e ?? {},
    r = (e) => t({ op: `true`, ...n, ...e });
  return C(E, {
    children: [
      C(F, {
        value: n.path ?? ``,
        custom: !0,
        placeholder: S(`editor.always_shown`),
        onChange: (e) => (e ? r({ path: e }) : t(void 0)),
        options: [{ value: ``, label: S(`editor.always_shown`) }, ...z()],
      }),
      n.path &&
        C(`span`, {
          class: `row`,
          children: [
            C(F, {
              value: n.op ?? `true`,
              options: ze(Fe()),
              onChange: (e) => r({ op: e }),
            }),
            ![`true`, `false`].includes(n.op ?? `true`) &&
              C(`input`, {
                value: n.value ?? ``,
                placeholder: S(`editor.value`),
                "aria-label": S(`editor.value_to_compare`),
                onInput: (e) => r({ value: e.currentTarget.value }),
              }),
          ],
        }),
      n.path &&
        C(`span`, {
          class: `hint`,
          children: S(`editor.right_now_value_the_item_fades`, {
            value: String(l(i.value, n.path) ?? S(`editor.no_value`)),
          }),
        }),
    ],
  });
}
function Ye({ value: e, suggestions: t, set: n }) {
  return C(E, {
    children: [
      e.length > 0 &&
        C(`span`, {
          class: `chips`,
          children: e.map((t) =>
            C(
              `button`,
              {
                type: `button`,
                class: `chip on`,
                "aria-label": S(`editor.remove_name`, { name: t }),
                onClick: () => n(e.filter((e) => e !== t)),
                children: [t, ` `, C(y, { name: `x`, size: 12 })],
              },
              t,
            ),
          ),
        }),
      C(F, {
        value: ``,
        adder: !0,
        custom: !0,
        placeholder: S(`editor.add`),
        onChange: (t) => t && !e.includes(t) && n([...e, t]),
        options: t
          .filter((t) => !e.includes(t))
          .map((e) => ({ value: e, label: e })),
      }),
    ],
  });
}
var Xe = {
  " ": `space`,
  Escape: `esc`,
  ArrowUp: `up`,
  ArrowDown: `down`,
  ArrowLeft: `left`,
  ArrowRight: `right`,
  PageUp: `pageup`,
  PageDown: `pagedown`,
  PrintScreen: `printscreen`,
  CapsLock: `capslock`,
  AudioVolumeUp: `volumeup`,
  AudioVolumeDown: `volumedown`,
  AudioVolumeMute: `volumemute`,
  MediaTrackNext: `medianext`,
  MediaTrackPrevious: `mediaprev`,
  MediaPlayPause: `mediaplay`,
  MediaStop: `mediastop`,
};
function Ze({ id: e, value: t, set: n }) {
  let [r, i] = O(!1);
  h(() => {
    if (!r) return;
    let e = (e) => {
      if (
        (e.preventDefault(),
        e.stopPropagation(),
        [`Control`, `Shift`, `Alt`, `Meta`].includes(e.key))
      )
        return;
      let t = [
          e.ctrlKey && `ctrl`,
          e.shiftKey && `shift`,
          e.altKey && `alt`,
          e.metaKey && `win`,
        ].filter(Boolean),
        r =
          e.code.startsWith(`Numpad`) && /\d$/.test(e.code)
            ? `numpad${e.code.slice(-1)}`
            : ``;
      (n([...t, r || Xe[e.key] || e.key.toLowerCase()].join(`+`)), i(!1));
    };
    return (
      window.addEventListener(`keydown`, e, !0),
      () => window.removeEventListener(`keydown`, e, !0)
    );
  }, [r]);
  let a = t.split(`+`).filter(Boolean);
  return C(E, {
    children: [
      C(`button`, {
        type: `button`,
        class: `keys${r ? ` listening` : ``}`,
        onClick: () => i(!r),
        children: r
          ? C(`span`, {
              class: `keys-wait`,
              children: S(`editor.press_the_shortcut`),
            })
          : a.length
            ? a.map((e) => C(`kbd`, { children: e }, e))
            : C(`span`, {
                class: `keys-wait`,
                children: S(`editor.click_to_record_a_shortcut`),
              }),
      }),
      C(`input`, {
        id: e,
        class: `quiet`,
        value: t,
        placeholder: S(`editor.or_type_it_for_example_ctrl`),
        "aria-label": S(`editor.keyboard_shortcut`),
        onInput: (e) => n(e.currentTarget.value),
      }),
    ],
  });
}
function Qe({
  value: e,
  open: t = !0,
  initialTab: n = `running`,
  onPick: r,
  onClose: i,
  footer: a,
  busy: o,
  error: s,
}) {
  let [c, l] = O(null),
    [u, d] = O(n),
    [f, p] = O(``),
    [m, g] = O(``);
  if (
    (h(() => {
      t &&
        T(`GET`, `/api/admin/apps`)
          .then((e) => {
            (l(e), g(``));
          })
          .catch((e) => g(e.message));
    }, [t]),
    !t)
  )
    return null;
  let _ = f.trim().toLowerCase(),
    v = (c?.[u] ?? []).filter(
      (e) =>
        !_ ||
        `${e.name} ${e.title ?? ``} ${e.process}`.toLowerCase().includes(_),
    );
  return C(I, {
    title: S(`editor.choose_an_app`),
    onClose: i,
    footer: a,
    children: [
      C(`div`, {
        class: `segmented`,
        role: `tablist`,
        children: [
          [`running`, S(`editor.open`)],
          [`installed`, S(`editor.installed`)],
        ].map(([e, t]) =>
          C(
            `button`,
            {
              type: `button`,
              role: `tab`,
              "aria-selected": u === e,
              class: u === e ? `on` : ``,
              onClick: () => d(e),
              children: [
                t,
                c && C(`span`, { class: `count`, children: c[e].length }),
              ],
            },
            e,
          ),
        ),
      }),
      C(`input`, {
        class: `search`,
        autofocus: !0,
        placeholder: S(`editor.search_apps`),
        "aria-label": S(`editor.search_apps`),
        value: f,
        onInput: (e) => p(e.currentTarget.value),
        onKeyDown: (e) =>
          !o && !e.isComposing && e.key === `Enter` && v[0] && r(v[0]),
      }),
      (s || m) &&
        C(`p`, { class: `hint warn`, role: `alert`, children: s || m }),
      o &&
        C(`p`, {
          class: `hint`,
          role: `status`,
          children: S(`editor.loading`),
        }),
      C(`ul`, {
        class: `picklist`,
        children: [
          !c &&
            !m &&
            C(`li`, {
              class: `pick-empty`,
              children: S(`editor.looking_for_apps`),
            }),
          v.map((t) =>
            C(
              `li`,
              {
                children: C(`button`, {
                  type: `button`,
                  class: `pickrow${t.path === e ? ` on` : ``}`,
                  disabled: o,
                  onClick: () => r(t),
                  children: [
                    C(Be, {
                      exe: t.exe || t.path,
                      name: t.name,
                      process: t.process,
                    }),
                    C(`span`, {
                      class: `picker-text`,
                      children: [
                        C(`span`, { children: t.name }),
                        C(`span`, {
                          class: `picker-sub`,
                          children: t.title || t.process,
                        }),
                      ],
                    }),
                  ],
                }),
              },
              t.path,
            ),
          ),
          c &&
            !v.length &&
            C(`li`, {
              class: `pick-empty`,
              children: S(
                _ || u === `installed`
                  ? `editor.no_app_matches`
                  : `editor.no_apps_are_open_right_now`,
              ),
            }),
        ],
      }),
    ],
  });
}
function $e({ value: e, process: t, onChange: r }) {
  let [i, a] = O(!1),
    o = (e) => {
      (r({ path: e.path, process: e.process, args: `` }), a(!1));
    },
    s = async () => {
      let e = await T(`POST`, `/api/admin/browse`).catch(
        (e) => (n(e.message), null),
      );
      e?.path && o(e);
    },
    c = (t || e.split(/[\\/]/).pop() || ``).replace(/\.(exe|lnk)$/i, ``);
  return C(E, {
    children: [
      C(`button`, {
        type: `button`,
        class: `picker`,
        title: e || void 0,
        onClick: () => a(!0),
        children: [
          C(Be, { exe: e, name: c, process: t }),
          C(`span`, {
            class: `picker-text`,
            children: C(`span`, { children: c || S(`editor.choose_an_app`) }),
          }),
          C(y, { name: `chevron-right`, size: 14 }),
        ],
      }),
      C(Qe, {
        open: i,
        value: e,
        onPick: o,
        onClose: () => a(!1),
        footer: C(E, {
          children: [
            C(`span`, {
              class: `hint`,
              children: S(`editor.cant_find_your_app`),
            }),
            C(`button`, {
              type: `button`,
              class: `btn`,
              onClick: s,
              children: [
                C(y, { name: `folder`, size: 16 }),
                S(`editor.browse_this_pc`),
              ],
            }),
          ],
        }),
      }),
    ],
  });
}
function et({ value: e, set: t }) {
  let [r, i] = O(!1),
    [a, o] = O(null),
    [s, c] = O(``);
  h(() => {
    r &&
      T(`GET`, `/api/admin/processes`)
        .then(o)
        .catch((e) => n(e.message));
  }, [r]);
  let l = (e) => {
      (t(e), i(!1));
    },
    u = s.trim(),
    d = (a ?? []).filter(
      (e) => !u || e.name.toLowerCase().includes(u.toLowerCase()),
    );
  return C(E, {
    children: [
      C(`button`, {
        type: `button`,
        class: `picker`,
        onClick: () => i(!0),
        children: [
          C(`span`, {
            class: `app-badge`,
            children: C(y, { name: `cpu`, size: 16 }),
          }),
          C(`span`, {
            class: `picker-text`,
            children: C(`span`, {
              children: e || S(`editor.choose_a_process`),
            }),
          }),
          C(y, { name: `chevron-right`, size: 14 }),
        ],
      }),
      r &&
        C(I, {
          title: S(`editor.choose_a_process`),
          onClose: () => i(!1),
          children: [
            C(`input`, {
              class: `search`,
              autofocus: !0,
              placeholder: S(`editor.search_or_type_a_name_like`),
              "aria-label": S(`editor.search_processes`),
              value: s,
              onInput: (e) => c(e.currentTarget.value),
              onKeyDown: (e) => e.key === `Enter` && u && l(u),
            }),
            C(`ul`, {
              class: `picklist`,
              children: [
                u &&
                  !d.some((e) => e.name.toLowerCase() === u.toLowerCase()) &&
                  C(`li`, {
                    children: C(`button`, {
                      type: `button`,
                      class: `pickrow`,
                      onClick: () => l(u),
                      children: [
                        C(`span`, {
                          class: `app-badge`,
                          children: C(y, { name: `plus`, size: 16 }),
                        }),
                        C(`span`, {
                          class: `picker-text`,
                          children: [
                            C(`span`, {
                              children: S(`editor.use_value`, { value: u }),
                            }),
                            C(`span`, {
                              class: `picker-sub`,
                              children: S(
                                `editor.this_process_isnt_running_right_now`,
                              ),
                            }),
                          ],
                        }),
                      ],
                    }),
                  }),
                !a &&
                  C(`li`, {
                    class: `pick-empty`,
                    children: S(`editor.reading_processes`),
                  }),
                d.map((t) =>
                  C(
                    `li`,
                    {
                      children: C(`button`, {
                        type: `button`,
                        class: `pickrow${t.name === e ? ` on` : ``}`,
                        onClick: () => l(t.name),
                        children: [
                          C(Be, { exe: t.exe, name: t.name }),
                          C(`span`, {
                            class: `picker-text`,
                            children: C(`span`, { children: t.name }),
                          }),
                          t.count > 1 &&
                            C(`span`, { class: `count`, children: t.count }),
                        ],
                      }),
                    },
                    t.name,
                  ),
                ),
              ],
            }),
          ],
        }),
    ],
  });
}
function tt({ value: e, set: t }) {
  let [r, i] = O(null),
    [a, o] = O(``),
    [s, c] = O(!1),
    [l, u] = O(``),
    f = w(null),
    p = w(null);
  (h(() => () => p.current?.abort(), []),
    h(() => {
      r === `icons` &&
        !B.value &&
        T(`GET`, `/api/admin/icons`)
          .then((e) => (B.value = e))
          .catch(() => (B.value = []));
    }, [r]));
  let m = (e) => {
      (t(e), i(null));
    },
    g = (e) => {
      ((B.value = [...new Set([...(B.value ?? []), e])]), m(`img:${e}`));
    },
    _ = async (e) => {
      try {
        let t = await fetch(
          `/api/admin/icon?name=${encodeURIComponent(e.name)}`,
          { method: `POST`, body: e },
        );
        if (!t.ok) throw Error(await t.text());
        let { name: n } = await t.json();
        g(n);
      } catch (e) {
        n(e.message);
      }
    },
    v = () => {
      (p.current?.abort(), (p.current = null), c(!1), u(``), i(`icons`));
    },
    b = async (e) => {
      if (p.current) return;
      let t = new AbortController();
      ((p.current = t), c(!0), u(``));
      try {
        let n = await fetch(Ne(e.exe || e.path, e.process, e.name), {
          method: `POST`,
          signal: t.signal,
        });
        if (!n.ok)
          throw Error(
            n.status === 404
              ? S(`editor.app_icon_unavailable`)
              : await n.text(),
          );
        let { name: r } = await n.json();
        t.signal.aborted || g(r);
      } catch (e) {
        t.signal.aborted || u(e.message);
      } finally {
        p.current === t && ((p.current = null), c(!1));
      }
    },
    x = Object.keys(d).filter((e) => e.includes(a.trim().toLowerCase()));
  return C(E, {
    children: [
      C(`button`, {
        type: `button`,
        class: `picker`,
        onClick: () => i(`icons`),
        children: [
          C(`span`, {
            class: `app-badge`,
            children: e ? C(y, { name: e, size: 18 }) : null,
          }),
          C(`span`, {
            class: `picker-text`,
            children: C(`span`, {
              children: e
                ? e.startsWith(`img:`)
                  ? e.slice(4)
                  : e
                : S(`editor.no_icon`),
            }),
          }),
          C(y, { name: `chevron-right`, size: 14 }),
        ],
      }),
      r === `apps` &&
        C(Qe, {
          initialTab: `installed`,
          onPick: b,
          onClose: v,
          busy: s,
          error: l,
          footer: C(`button`, {
            type: `button`,
            class: `btn`,
            onClick: v,
            children: S(`hub.back`),
          }),
        }),
      r === `icons` &&
        C(I, {
          title: S(`editor.choose_an_icon`),
          onClose: () => i(null),
          footer: C(`div`, {
            class: `row wrap end`,
            children: [
              C(`button`, {
                type: `button`,
                class: `btn ghost`,
                onClick: () => m(``),
                children: S(`editor.no_icon`),
              }),
              C(`div`, {
                class: `row wrap end`,
                children: [
                  C(`button`, {
                    type: `button`,
                    class: `btn`,
                    onClick: () => f.current?.click(),
                    children: [
                      C(y, { name: `image`, size: 16 }),
                      S(`editor.import_an_image`),
                    ],
                  }),
                  C(`button`, {
                    type: `button`,
                    class: `btn`,
                    style: { whiteSpace: `normal`, maxWidth: `100%` },
                    onClick: () => i(`apps`),
                    children: [
                      C(y, { name: `app`, size: 16 }),
                      S(`editor.use_a_program_icon`),
                    ],
                  }),
                ],
              }),
              C(`input`, {
                ref: f,
                type: `file`,
                accept: `.png,.jpg,.jpeg,.webp,.gif,.svg`,
                hidden: !0,
                onChange: (e) =>
                  e.currentTarget.files?.[0] && _(e.currentTarget.files[0]),
              }),
            ],
          }),
          children: [
            C(`input`, {
              class: `search`,
              autofocus: !0,
              placeholder: S(`editor.search_icons_for_example_mic_play`),
              "aria-label": S(`editor.search_icons`),
              value: a,
              onInput: (e) => o(e.currentTarget.value),
            }),
            (B.value?.length ?? 0) > 0 &&
              !a &&
              C(E, {
                children: [
                  C(`h3`, {
                    class: `modal-sub`,
                    children: S(`editor.your_images`),
                  }),
                  C(`div`, {
                    class: `icongrid`,
                    children: B.value.map((t) =>
                      C(
                        `button`,
                        {
                          type: `button`,
                          class: `icon-opt${e === `img:${t}` ? ` on` : ``}`,
                          title: t,
                          "aria-label": t,
                          onClick: () => m(`img:${t}`),
                          children: C(y, { name: `img:${t}`, size: 26 }),
                        },
                        t,
                      ),
                    ),
                  }),
                  C(`h3`, {
                    class: `modal-sub`,
                    children: S(`editor.dashhub_icons`),
                  }),
                ],
              }),
            C(`div`, {
              class: `icongrid`,
              children: x.map((t) =>
                C(
                  `button`,
                  {
                    type: `button`,
                    class: `icon-opt${e === t ? ` on` : ``}`,
                    title: t,
                    "aria-label": t,
                    onClick: () => m(t),
                    children: C(y, { name: t, size: 22 }),
                  },
                  t,
                ),
              ),
            }),
            !x.length &&
              C(`p`, {
                class: `pick-empty`,
                children: S(`editor.no_icon_has_that_name`),
              }),
          ],
        }),
    ],
  });
}
function nt({ value: e, values: n, onChange: r }) {
  let i = t.value.get(e),
    o = a.value.flatMap((e) =>
      e.controls.map((t) => ({
        value: t.id,
        label: t.label,
        group: e.name,
        icon: t.icon ?? e.icon,
      })),
    );
  return C(E, {
    children: [
      C(`div`, {
        class: `field`,
        children: [
          C(`span`, {
            class: `label`,
            children: S(`editor.what_the_slider_controls`),
          }),
          C(F, {
            value: e,
            options: o,
            placeholder: S(`editor.choose_a_setting`),
            onChange: (e) => {
              let n = t.value.get(e);
              r({ control: e, ...(n ? Re(n.fields) : {}) });
            },
          }),
        ],
      }),
      i &&
        i.fields.length > 0 &&
        C(V, { fields: i.fields, values: n, onChange: r }),
    ],
  });
}
var rt = () => [
    [`true`, S(`editor.is_true`)],
    [`false`, S(`editor.is_false`)],
    [`==`, S(`editor.equals`)],
    [`!=`, S(`editor.is_not`)],
    [`>`, S(`editor.is_greater_than`)],
    [`<`, S(`editor.is_less_than`)],
    [`>=`, S(`editor.is_at_least`)],
    [`<=`, S(`editor.is_at_most`)],
    [`contains`, S(`editor.contains`)],
  ],
  it = (e) => e !== `true` && e !== `false`,
  at = (e) =>
    Object.fromEntries(
      e.filter((e) => e.default !== void 0).map((e) => [e.key, e.default]),
    );
function ot(e) {
  return Array.isArray(e)
    ? e
        .map((e) =>
          typeof e == `object` && e ? (e.label ?? e.value ?? ``) : String(e),
        )
        .filter(Boolean)
        .join(`, `)
    : String(e);
}
function st(e) {
  let t = rt().find(([t]) => t === e.op)?.[1] ?? e.op;
  return e.path
    ? `${e.path} ${t}${it(e.op) ? ` ${e.value ?? ``}` : ``}`
    : S(`logic.condition_to_pick`);
}
function ct(e) {
  if (e.do === `flow.if`) {
    let t = ut(e).branches[0];
    return t
      ? `${S(`logic.if`)} ${t.conds.map(st).join(t.join === `or` ? ` ${S(`logic.or`)} ` : ` ${S(`logic.and`)} `)}`
      : ``;
  }
  if (e.do === `flow.call`)
    return (
      v.value?.sequences?.find((t) => t.id === e.sequence)?.name ??
      S(`sequences.sequence_missing`)
    );
  if (e.do === `flow.repeat`) {
    let t = (e.actions ?? []).length;
    return S(t === 1 ? `logic.n_times_1_action` : `logic.n_times_k_actions`, {
      n: e.times ?? 2,
      k: t,
    });
  }
  let t = D.value.get(e.do);
  return t
    ? t.fields
        .filter((e) => ![`actions`, `branches`].includes(e.kind))
        .map((t) => {
          let n = e[t.key];
          return n == null || n === `` || (Array.isArray(n) && !n.length)
            ? ``
            : t.kind === `bool`
              ? n
                ? t.label
                : ``
              : t.kind === `select` || t.kind === `variant`
                ? (t.choices?.find(([e]) => String(e) === String(n))?.[1] ??
                  ot(n))
                : t.kind === `keys`
                  ? String(n).split(`+`).join(` + `)
                  : t.kind === `app` || t.kind === `path`
                    ? (String(n).split(/[\\/]/).pop() ?? ``)
                    : ot(n);
        })
        .filter(Boolean)
        .join(` · `)
    : ``;
}
var H = null;
function U({ actions: e, onChange: t, nested: r, inSequence: i }) {
  let [o, s] = O(null),
    c = w({}).current,
    [l, u] = O(null),
    [d, f] = O(null),
    [p, m] = O(0),
    h = a.value.flatMap((e) =>
      e.actions
        .filter((e) => !e.hidden)
        .map((t) => ({
          value: t.id,
          label: t.label,
          group: e.name,
          icon: t.icon ?? e.icon,
        })),
    ),
    g = (n, r) => t(e.map((e, t) => (t === n ? r : e))),
    _ = (n) => {
      if (!H || H.list !== c || H.index === n) return;
      let r = [...e],
        [i] = r.splice(H.index, 1);
      (r.splice(n > H.index ? n - 1 : n, 0, i), t(r), m(p + 1));
    };
  return C(`div`, {
    class: `acts${r ? ` nested` : ``}`,
    children: [
      e.map((n, r) =>
        C(
          lt,
          {
            a: n,
            startOpen: d === r,
            over: l === r,
            onChange: (e) => g(r, e),
            onRemove: () => t(e.filter((e, t) => t !== r)),
            onDragStart: () => (H = { list: c, index: r }),
            onDragEnd: () => {
              ((H = null), u(null));
            },
            onDragOver: (e) => {
              H?.list === c && (e.preventDefault(), u(r));
            },
            onDrop: () => {
              (_(r), u(null));
            },
          },
          `${p}-${r}`,
        ),
      ),
      e.length > 1 &&
        C(`div`, {
          class: `acts-end${l === e.length ? ` drop` : ``}`,
          onDragOver: (t) => {
            H?.list === c && (t.preventDefault(), u(e.length));
          },
          onDrop: () => {
            (_(e.length), u(null));
          },
        }),
      C(`div`, {
        class: `acts-foot`,
        children: [
          C(F, {
            value: ``,
            adder: !0,
            search: !0,
            options: h,
            placeholder: S(`editor.add_an_action`),
            onChange: (n) => {
              let r = D.value.get(n);
              r && (t([...e, { do: r.id, ...at(r.fields) }]), f(e.length));
            },
          }),
          !r &&
            e.length > 0 &&
            C(`button`, {
              type: `button`,
              class: `btn`,
              onClick: async () => {
                let t = await T(`POST`, `/api/admin/run`, { actions: e }).catch(
                  (e) => ({ errors: [e.message] }),
                );
                n(
                  t.errors?.length
                    ? t.errors[0]
                    : S(`editor.actions_ran_on_the_pc`),
                );
              },
              children: [C(y, { name: `play`, size: 14 }), S(`editor.try_it`)],
            }),
          !r &&
            !i &&
            e.length > 0 &&
            (e.length !== 1 || e[0].do !== `flow.call`) &&
            o === null &&
            C(`button`, {
              type: `button`,
              class: `btn ghost`,
              onClick: () => s(``),
              children: [
                C(y, { name: `copy`, size: 14 }),
                S(`sequences.save_as_sequence`),
              ],
            }),
        ],
      }),
      o !== null &&
        C(`form`, {
          class: `row seq-name`,
          onSubmit: (r) => {
            (r.preventDefault(),
              t(De(o, e)),
              s(null),
              n(S(`sequences.saved_reuse_it`)));
          },
          children: [
            C(`input`, {
              autofocus: !0,
              value: o,
              placeholder: S(`sequences.sequence_name`),
              "aria-label": S(`sequences.sequence_name`),
              onInput: (e) => s(e.currentTarget.value),
            }),
            C(`button`, {
              type: `submit`,
              class: `btn`,
              disabled: !o.trim(),
              children: S(`sequences.save`),
            }),
            C(`button`, {
              type: `button`,
              class: `btn ghost`,
              onClick: () => s(null),
              children: S(`profiles.cancel`),
            }),
          ],
        }),
    ],
  });
}
function lt({
  a: e,
  startOpen: t,
  over: n,
  onChange: r,
  onRemove: i,
  onDragStart: a,
  onDragEnd: o,
  onDragOver: s,
  onDrop: c,
}) {
  let l = D.value.get(e.do),
    u = e.do === `flow.if` || e.do === `flow.repeat`,
    [d, f] = O(t || u),
    [p, m] = O(!!e.note),
    h = ct(e),
    g = null;
  return (
    e.do === `flow.if`
      ? (g = C(dt, { a: e, onChange: r }))
      : e.do === `flow.repeat`
        ? (g = C(E, {
            children: [
              C(`label`, {
                class: `act-inline`,
                children: [
                  C(`span`, { children: S(`logic.repeat`) }),
                  C(`input`, {
                    type: `number`,
                    min: 1,
                    max: 50,
                    value: e.times ?? 2,
                    "aria-label": S(`logic.number_of_repeats`),
                    onInput: (t) =>
                      r({
                        ...e,
                        times: Math.min(
                          50,
                          Math.max(1, Number(t.currentTarget.value) || 1),
                        ),
                      }),
                  }),
                  C(`span`, { children: S(`logic.times`) }),
                ],
              }),
              C(U, {
                nested: !0,
                actions: e.actions ?? [],
                onChange: (t) => r({ ...e, actions: t }),
              }),
            ],
          }))
        : l?.fields.length &&
          (g = C(V, {
            fields: l.fields,
            values: e,
            onChange: (t) => r({ ...e, ...t }),
          })),
    C(`div`, {
      class: `act${e.off ? ` off` : ``}${u ? ` block` : ``}${n ? ` drop` : ``}`,
      onDragOver: s,
      onDrop: c,
      children: [
        C(`div`, {
          class: `act-row`,
          children: [
            C(`span`, {
              class: `act-grip`,
              draggable: !0,
              title: S(`logic.drag_to_move`),
              onDragStart: (t) => {
                (t.dataTransfer?.setData(`text/plain`, e.do), a());
              },
              onDragEnd: o,
              children: C(y, { name: `grip`, size: 16 }),
            }),
            C(L, {
              checked: !e.off,
              label: S(`logic.action_on`),
              onChange: (t) =>
                r({ ...e, off: !t || void 0, review: t ? void 0 : e.review }),
            }),
            C(`button`, {
              type: `button`,
              class: `act-main`,
              "aria-expanded": d,
              disabled: !g,
              onClick: () => f(!d),
              children: [
                C(y, { name: l?.icon ?? `alert`, size: 16 }),
                C(`span`, {
                  class: `act-name`,
                  title: l?.label,
                  children:
                    l?.label ?? S(`editor.action_unavailable_id`, { id: e.do }),
                }),
                e.review
                  ? C(`span`, {
                      class: `act-review`,
                      title: S(`sequences.imported_review_hint`),
                      children: S(`sequences.imported_check_it`),
                    })
                  : C(`span`, { class: `act-sum`, title: h, children: h }),
                g &&
                  C(`span`, {
                    class: `act-chev${d ? ` open` : ``}`,
                    children: C(y, { name: `chevron-right`, size: 14 }),
                  }),
              ],
            }),
            C(`button`, {
              type: `button`,
              class: `mini act-notebtn${p ? ` on` : ``}`,
              "aria-label": S(`logic.note`),
              title: S(`logic.note`),
              "aria-pressed": p,
              onClick: () => {
                (p && e.note && r({ ...e, note: void 0 }), m(!p));
              },
              children: C(y, { name: `note`, size: 14 }),
            }),
            C(`button`, {
              type: `button`,
              class: `mini danger`,
              "aria-label": S(`editor.remove_action`),
              title: S(`editor.remove_action`),
              onClick: i,
              children: C(y, { name: `trash`, size: 14 }),
            }),
          ],
        }),
        p &&
          C(`input`, {
            class: `act-note`,
            placeholder: S(`logic.a_note_for_yourself_never_run`),
            "aria-label": S(`logic.note`),
            value: e.note ?? ``,
            onInput: (t) => r({ ...e, note: t.currentTarget.value || void 0 }),
          }),
        d && g && C(`div`, { class: `act-body`, children: g }),
      ],
    })
  );
}
function W({ conds: e, join: t, onChange: n }) {
  let r = t === `or` ? `or` : `and`,
    a = (t, i) =>
      n(
        e.map((e, n) => (n === t ? { ...e, ...i } : e)),
        r,
      ),
    o = z();
  return C(`div`, {
    class: `conds`,
    children: [
      e.length > 1 &&
        C(`div`, {
          class: `segmented small`,
          role: `radiogroup`,
          "aria-label": S(`logic.how_conditions_combine`),
          children: [
            C(`button`, {
              type: `button`,
              role: `radio`,
              "aria-checked": r === `and`,
              class: r === `and` ? `on` : ``,
              onClick: () => n(e, `and`),
              children: S(`logic.all_true`),
            }),
            C(`button`, {
              type: `button`,
              role: `radio`,
              "aria-checked": r === `or`,
              class: r === `or` ? `on` : ``,
              onClick: () => n(e, `or`),
              children: S(`logic.at_least_one`),
            }),
          ],
        }),
      e.map((t, s) => {
        let c = t.path ? l(i.value, t.path) : void 0,
          u =
            t.path && !o.some((e) => e.value === t.path)
              ? [
                  { value: t.path, label: t.path, group: t.path.split(`.`)[0] },
                  ...o,
                ]
              : o;
        return C(
          `div`,
          {
            class: `cond`,
            children: [
              s > 0 &&
                C(`span`, {
                  class: `cond-join`,
                  children: S(r === `or` ? `logic.or` : `logic.and`),
                }),
              C(`div`, {
                class: `cond-path`,
                children: [
                  C(F, {
                    value: t.path ?? ``,
                    custom: !0,
                    search: !0,
                    options: u,
                    placeholder: S(`editor.choose_a_variable`),
                    onChange: (e) => a(s, { path: e }),
                  }),
                  e.length > 1 &&
                    C(`button`, {
                      type: `button`,
                      class: `mini`,
                      "aria-label": S(`logic.remove_the_condition`),
                      onClick: () =>
                        n(
                          e.filter((e, t) => t !== s),
                          r,
                        ),
                      children: C(y, { name: `x`, size: 14 }),
                    }),
                ],
              }),
              C(`div`, {
                class: `cond-test`,
                children: [
                  C(F, {
                    value: t.op ?? `true`,
                    options: rt().map(([e, t]) => ({ value: e, label: t })),
                    onChange: (e) => a(s, { op: e }),
                  }),
                  it(t.op ?? `true`) &&
                    C(`input`, {
                      value: t.value ?? ``,
                      placeholder: S(`editor.value_2`),
                      "aria-label": S(`editor.value_2`),
                      onInput: (e) => a(s, { value: e.currentTarget.value }),
                    }),
                ],
              }),
              t.path &&
                C(`span`, {
                  class: `cond-now`,
                  children: S(`logic.now_value`, {
                    value: c === void 0 ? S(`editor.no_value`) : ot(c),
                  }),
                }),
            ],
          },
          s,
        );
      }),
      C(`button`, {
        type: `button`,
        class: `btn dashed small`,
        onClick: () => n([...e, { path: ``, op: `true` }], r),
        children: [C(y, { name: `plus`, size: 14 }), S(`editor.condition`)],
      }),
    ],
  });
}
function ut(e) {
  return {
    branches:
      Array.isArray(e.branches) && e.branches.length
        ? e.branches.map((e) => ({
            join: e.join,
            conds: e.conds?.length ? e.conds : [{ path: ``, op: `true` }],
            then: e.then ?? [],
          }))
        : [
            {
              join: `and`,
              conds: [
                { path: e.path ?? ``, op: e.op ?? `true`, value: e.value },
              ],
              then: e.then ?? [],
            },
          ],
    otherwise: Array.isArray(e.else) ? e.else : void 0,
  };
}
function dt({ a: e, onChange: t }) {
  let { branches: n, otherwise: r } = ut(e),
    i = (n, r) => {
      let { path: i, op: a, value: o, then: s, ...c } = e;
      t({ ...c, branches: n, else: r });
    },
    a = (e, t) =>
      i(
        n.map((n, r) => (r === e ? { ...n, ...t } : n)),
        r,
      );
  return C(`div`, {
    class: `if`,
    children: [
      n.map((e, t) =>
        C(
          `section`,
          {
            class: `if-branch`,
            children: [
              C(`header`, {
                class: `if-head`,
                children: [
                  C(`span`, {
                    class: `if-kw`,
                    children: S(t === 0 ? `logic.if` : `logic.else_if`),
                  }),
                  t > 0 &&
                    C(`button`, {
                      type: `button`,
                      class: `mini`,
                      "aria-label": S(`logic.remove_this_else_if`),
                      onClick: () =>
                        i(
                          n.filter((e, n) => n !== t),
                          r,
                        ),
                      children: C(y, { name: `x`, size: 14 }),
                    }),
                ],
              }),
              C(W, {
                conds: e.conds,
                join: e.join,
                onChange: (e, n) => a(t, { conds: e, join: n }),
              }),
              C(`span`, { class: `if-kw then`, children: S(`logic.then`) }),
              C(U, {
                nested: !0,
                actions: e.then,
                onChange: (e) => a(t, { then: e }),
              }),
            ],
          },
          t,
        ),
      ),
      r !== void 0 &&
        C(`section`, {
          class: `if-branch`,
          children: [
            C(`header`, {
              class: `if-head`,
              children: [
                C(`span`, { class: `if-kw`, children: S(`logic.else`) }),
                C(`button`, {
                  type: `button`,
                  class: `mini`,
                  "aria-label": S(`logic.remove_the_else`),
                  onClick: () => i(n, void 0),
                  children: C(y, { name: `x`, size: 14 }),
                }),
              ],
            }),
            C(U, { nested: !0, actions: r, onChange: (e) => i(n, e) }),
          ],
        }),
      C(`div`, {
        class: `if-add`,
        children: [
          C(`button`, {
            type: `button`,
            class: `btn dashed small`,
            onClick: () =>
              i(
                [
                  ...n,
                  { join: `and`, conds: [{ path: ``, op: `true` }], then: [] },
                ],
                r,
              ),
            children: [C(y, { name: `plus`, size: 14 }), S(`logic.else_if`)],
          }),
          r === void 0 &&
            C(`button`, {
              type: `button`,
              class: `btn dashed small`,
              onClick: () => i(n, []),
              children: [C(y, { name: `plus`, size: 14 }), S(`logic.else`)],
            }),
        ],
      }),
    ],
  });
}
var ft = [
  [`actions`, `logic.tap`, ``],
  [`holdActions`, `logic.long_press`, `logic.keep_your_finger_down_for_the`],
  [`doubleActions`, `logic.double_tap`, `logic.two_quick_taps_when_this_list`],
];
function pt({ w: e, onChange: t }) {
  let [n, r] = O(0),
    [i, , a] = ft[n];
  return C(`div`, {
    class: `gestures`,
    children: [
      C(`div`, {
        class: `segmented`,
        role: `tablist`,
        "aria-label": S(`logic.gesture`),
        children: ft.map(([t, i], a) =>
          C(
            `button`,
            {
              type: `button`,
              role: `tab`,
              "aria-selected": a === n,
              class: a === n ? `on` : ``,
              onClick: () => r(a),
              children: [
                S(i),
                (e[t]?.length ?? 0) > 0 &&
                  C(`span`, { class: `badge`, children: e[t].length }),
              ],
            },
            t,
          ),
        ),
      }),
      a && C(`span`, { class: `hint`, children: S(a) }),
      C(U, { actions: e[i] ?? [], onChange: (e) => t({ [i]: e }) }, i),
    ],
  });
}
var mt = (e) => [
  { key: `label`, label: S(`editor.text_shown`), kind: `text` },
  ...(e.labels ?? [])
    .slice(1, 4)
    .map((e, t) => ({
      key: `label${t + 2}`,
      label: S(`hub.text_n`, { n: t + 2 }),
      kind: `text`,
    })),
  { key: `icon`, label: S(`editor.icon`), kind: `icon` },
  {
    key: `color`,
    label: S(`editor.background_color`),
    kind: `bgcolor`,
    source: `on`,
  },
  {
    key: `active`,
    label: S(`editor.on_or_off`),
    kind: `select`,
    choices: [
      [``, S(`editor.dont_change`)],
      [`on`, S(`editor.on`)],
      [`off`, S(`editor.off`)],
    ],
  },
];
function ht({ bg: e, icon: t, label: n, on: r }) {
  return C(`span`, {
    class: `state-key${r ? ` on` : ``}`,
    style: e ? { background: e } : void 0,
    "aria-hidden": `true`,
    children: [
      t && C(y, { name: t, size: 18 }),
      n && C(`span`, { children: n }),
    ],
  });
}
function gt({ w: e, onChange: t }) {
  let n = e.rules ?? [],
    r = !!e.cycle,
    i = (e, r) => t({ rules: n.map((t, n) => (n === e ? { ...t, ...r } : t)) });
  return C(`div`, {
    class: `states`,
    children: [
      C(`div`, {
        class: `field inline`,
        children: [
          C(`span`, {
            class: `label`,
            children: S(`hub.next_state_on_each_tap`),
          }),
          C(L, {
            checked: r,
            label: S(`hub.next_state_on_each_tap`),
            onChange: (e) => t({ cycle: e || void 0 }),
          }),
        ],
      }),
      C(`span`, {
        class: `hint`,
        children: S(
          r
            ? `logic.each_tap_moves_to_the_next`
            : `logic.the_first_state_whose_condition_is`,
        ),
      }),
      C(`div`, {
        class: `state`,
        children: [
          C(`div`, {
            class: `state-head`,
            children: [
              C(ht, {
                bg: e.bg,
                icon: e.icon,
                label: e.showLabel === !1 ? `` : e.label,
              }),
              C(`span`, { class: `state-name`, children: S(`editor.default`) }),
            ],
          }),
          C(`span`, {
            class: `hint`,
            children: S(`logic.the_buttons_base_look_set_in`),
          }),
        ],
      }),
      n.map((a, o) => {
        let s =
            a.conds ??
            (a.path === void 0
              ? [{ path: ``, op: `true` }]
              : [{ path: a.path, op: a.op ?? `true`, value: a.value }]),
          c = {
            ...a,
            active: a.active === !0 ? `on` : a.active === !1 ? `off` : ``,
          };
        return C(
          `div`,
          {
            class: `state`,
            children: [
              C(`div`, {
                class: `state-head`,
                children: [
                  C(ht, {
                    bg: a.color,
                    icon: a.icon || e.icon,
                    label: a.label || e.label,
                    on: a.active === !0 && !a.color,
                  }),
                  C(`input`, {
                    class: `state-name`,
                    value: a.name ?? ``,
                    placeholder: S(`logic.state_n`, { n: o + 2 }),
                    "aria-label": S(`logic.state_name`),
                    onInput: (e) =>
                      i(o, { name: e.currentTarget.value || void 0 }),
                  }),
                  C(`button`, {
                    type: `button`,
                    class: `mini danger`,
                    "aria-label": S(`logic.remove_the_state`),
                    onClick: () => t({ rules: n.filter((e, t) => t !== o) }),
                    children: C(y, { name: `trash`, size: 14 }),
                  }),
                ],
              }),
              !r &&
                C(E, {
                  children: [
                    C(`span`, { class: `if-kw`, children: S(`logic.when`) }),
                    C(W, {
                      conds: s,
                      join: a.join,
                      onChange: (e, r) => {
                        let { path: i, op: s, value: c, ...l } = a;
                        t({
                          rules: n.map((t, n) =>
                            n === o ? { ...l, conds: e, join: r } : t,
                          ),
                        });
                      },
                    }),
                  ],
                }),
              C(V, {
                fields: mt(e),
                values: c,
                onChange: (e) =>
                  i(
                    o,
                    `active` in e
                      ? {
                          active:
                            e.active === `on` || (e.active !== `off` && void 0),
                        }
                      : e,
                  ),
              }),
            ],
          },
          o,
        );
      }),
      C(`button`, {
        type: `button`,
        class: `btn dashed`,
        onClick: () =>
          t({ rules: [...n, { conds: [{ path: ``, op: `true` }] }] }),
        children: [C(y, { name: `plus`, size: 14 }), S(`logic.add_a_state`)],
      }),
    ],
  });
}
var G = (e, t = ``) => ({ do: `flow.notify`, title: e, body: t }),
  _t = (e, t, n, r) => ({
    do: `flow.if`,
    branches: [{ join: `and`, conds: [{ path: e, op: t, value: r }], then: n }],
    else: [],
  }),
  vt = _t(`media.playing`, `true`, [{ do: `media.toggle` }]),
  yt = [
    {
      id: `night`,
      name: `automate.tpl_night`,
      desc: `automate.tpl_night_desc`,
      kind: `automation`,
      icon: `moon`,
      make: () => ({
        trigger: { kind: `time`, at: `23:30`, days: [] },
        actions: [
          _t(`windows.muted`, `false`, [{ do: `windows.mute` }]),
          G(S(`automate.tpl_night_note`)),
          { do: `flow.delay`, ms: 5e3 },
          { do: `windows.screen_off` },
        ],
      }),
    },
    {
      id: `break`,
      name: `automate.tpl_break`,
      desc: `automate.tpl_break_desc`,
      kind: `automation`,
      icon: `timer`,
      make: () => ({
        trigger: { kind: `interval`, every: 60 },
        actions: [
          G(S(`automate.tpl_break_note`), S(`automate.tpl_break_body`)),
        ],
      }),
    },
    {
      id: `cpu`,
      name: `automate.tpl_cpu`,
      desc: `automate.tpl_cpu_desc`,
      kind: `automation`,
      icon: `thermometer`,
      make: () => ({
        trigger: {
          kind: `when`,
          conds: [{ path: `system.cpu`, op: `>`, value: `90` }],
          join: `and`,
          hold: 30,
        },
        cooldown: 600,
        actions: [G(S(`automate.tpl_cpu_note`), S(`automate.tpl_cpu_body`))],
      }),
    },
    {
      id: `morning`,
      name: `automate.tpl_morning`,
      desc: `automate.tpl_morning_desc`,
      kind: `automation`,
      icon: `sun`,
      make: () => ({
        trigger: { kind: `time`, at: `09:00`, days: [1, 2, 3, 4, 5] },
        actions: [
          G(S(`automate.tpl_morning_note`)),
          { do: `windows.open`, target: `https://calendar.google.com` },
        ],
      }),
    },
    {
      id: `song`,
      name: `automate.tpl_song`,
      desc: `automate.tpl_song_desc`,
      kind: `automation`,
      icon: `music`,
      needs: [`media`],
      make: () => ({
        trigger: { kind: `change`, path: `media.title` },
        only: { conds: [{ path: `media.playing`, op: `true` }], join: `and` },
        actions: [G(`{media.title}`, `{media.artist}`)],
      }),
    },
    {
      id: `live`,
      name: `automate.tpl_live`,
      desc: `automate.tpl_live_desc`,
      kind: `automation`,
      icon: `broadcast`,
      needs: [`obs`],
      make: () => ({
        trigger: {
          kind: `when`,
          conds: [{ path: `obs.streaming`, op: `true` }],
          join: `and`,
          hold: 0,
        },
        actions: [vt, G(S(`automate.tpl_live_note`))],
      }),
    },
    {
      id: `afk`,
      name: `automate.tpl_afk`,
      desc: `automate.tpl_afk_desc`,
      kind: `sequence`,
      icon: `walk`,
      make: () => ({
        actions: [
          vt,
          _t(`windows.mic_muted`, `false`, [{ do: `windows.mic_mute` }]),
          { do: `windows.lock` },
        ],
      }),
    },
    {
      id: `golive`,
      name: `automate.tpl_golive`,
      desc: `automate.tpl_golive_desc`,
      kind: `sequence`,
      icon: `rocket`,
      make: () => ({
        actions: [
          { do: `obs.stream`, mode: `start` },
          { do: `obs.record`, mode: `start` },
          G(S(`automate.tpl_golive_note`)),
        ],
      }),
    },
    {
      id: `endlive`,
      name: `automate.tpl_endlive`,
      desc: `automate.tpl_endlive_desc`,
      kind: `sequence`,
      icon: `stop`,
      make: () => ({
        actions: [
          { do: `obs.stream`, mode: `stop` },
          { do: `obs.record`, mode: `stop` },
          G(S(`automate.tpl_endlive_note`)),
        ],
      }),
    },
    {
      id: `meeting`,
      name: `automate.tpl_meeting`,
      desc: `automate.tpl_meeting_desc`,
      kind: `sequence`,
      icon: `group`,
      make: () => ({
        actions: [
          vt,
          { do: `windows.volume_step`, step: -20 },
          G(S(`automate.tpl_meeting_note`)),
        ],
      }),
    },
    {
      id: `counter`,
      name: `automate.tpl_counter`,
      desc: `automate.tpl_counter_desc`,
      kind: `sequence`,
      icon: `plus`,
      make: () => ({
        actions: [
          { do: `flow.set`, name: `count`, op: `add`, value: `1` },
          G(S(`automate.tpl_counter_note`), `{vars.count}`),
        ],
      }),
    },
  ];
function* K(e) {
  for (let t of e ?? []) {
    (yield t, yield* K(t.then), yield* K(t.else), yield* K(t.actions));
    for (let e of t.branches ?? []) yield* K(e.then);
  }
}
function bt(e) {
  let t = new Set(a.value.filter((e) => e.enabled).map((e) => e.id));
  return [
    ...new Set(
      [
        ...(e.needs ?? []),
        ...[...K(e.make().actions)].map((e) => e.do.split(`.`)[0]),
      ].filter((e) => !t.has(e)),
    ),
  ].map((e) => a.value.find((t) => t.id === e)?.name ?? e);
}
var xt = [
    {
      kind: `time`,
      icon: `clock`,
      name: `automate.kind_time`,
      hint: `automate.kind_time_hint`,
    },
    {
      kind: `interval`,
      icon: `timer`,
      name: `automate.kind_interval`,
      hint: `automate.kind_interval_hint`,
    },
    {
      kind: `when`,
      icon: `branch`,
      name: `automate.kind_when`,
      hint: `automate.kind_when_hint`,
    },
    {
      kind: `change`,
      icon: `pulse`,
      name: `automate.kind_change`,
      hint: `automate.kind_change_hint`,
    },
    {
      kind: `timer`,
      icon: `bell`,
      name: `automate.kind_timer`,
      hint: `automate.kind_timer_hint`,
    },
    {
      kind: `start`,
      icon: `power`,
      name: `automate.kind_start`,
      hint: `automate.kind_start_hint`,
    },
  ],
  St = (e) => xt.find((t) => t.kind === e)?.icon ?? `bolt`,
  q = (e, t) =>
    new Date(2026, 0, 4 + e).toLocaleDateString(p(), { weekday: t }),
  Ct = () =>
    (v.value?.pages ?? []).flatMap((e) =>
      e.widgets
        .filter((e) => e.type === `timer` && e.mode !== `up`)
        .map((t) => ({
          value: t.id,
          label: `${t.label || S(`hub.timer`)} · ${e.name}`,
        })),
    ),
  J = () => v.value?.automations ?? [],
  Y = (e) => P((t) => (t.automations = e));
function wt(e) {
  let t = Math.round(e - Date.now() / 1e3),
    n = new Intl.RelativeTimeFormat(p(), { numeric: `auto` }),
    r = Math.abs(t);
  return r < 45
    ? n.format(0, `second`)
    : r < 3600
      ? n.format(Math.round(t / 60), `minute`)
      : r < 86400
        ? n.format(Math.round(t / 3600), `hour`)
        : n.format(Math.round(t / 86400), `day`);
}
function Tt(e) {
  let t = /^(\d{1,2}):(\d{2})$/.exec(e.at ?? ``);
  if (!t) return null;
  let n = new Date();
  for (let r = 0; r < 8; r++) {
    let i = new Date(
      n.getFullYear(),
      n.getMonth(),
      n.getDate() + r,
      +t[1],
      +t[2],
    );
    if (i > n && (!e.days?.length || e.days.includes(i.getDay() || 7)))
      return i;
  }
  return null;
}
function Et(e) {
  let t = e.trigger;
  if (t.kind === `start`) return S(`logic.when_dashhub_starts`);
  if (t.kind === `interval`)
    return S(`automate.every_n_minutes`, { n: t.every ?? 15 });
  if (t.kind === `timer`)
    return t.timer
      ? S(`automate.when_name_ends`, {
          name: Ct().find((e) => e.value === t.timer)?.label ?? t.timer,
        })
      : S(`automate.when_any_timer_ends`);
  if (t.kind === `change`)
    return t.path
      ? S(`automate.when_path_changes`, { path: t.path })
      : S(`automate.pick_a_value`);
  if (t.kind === `when`) {
    let e = (t.conds ?? []).filter((e) => e.path);
    return e.length
      ? e
          .map(st)
          .join(t.join === `or` ? ` ${S(`logic.or`)} ` : ` ${S(`logic.and`)} `)
      : S(`logic.condition_to_pick_2`);
  }
  let n =
    t.days?.length && t.days.length < 7
      ? t.days.map((e) => q(e, `long`)).join(`, `)
      : S(`logic.every_day`);
  return S(`logic.at_time_days`, { time: t.at || `--:--`, days: n });
}
function Dt() {
  let [e, t] = O({ runs: [], running: [] }),
    n = () =>
      T(`GET`, `/api/admin/automations/activity`)
        .then(t)
        .catch(() => {});
  return (
    h(() => {
      n();
      let e = setInterval(() => {
        document.hidden || n();
      }, 3e3);
      return () => clearInterval(e);
    }, []),
    { activity: e, reload: n }
  );
}
function X({ icon: e, title: t, hint: n, children: r, aside: i }) {
  return C(`section`, {
    class: `flow-step`,
    children: [
      C(`span`, {
        class: `flow-dot`,
        "aria-hidden": `true`,
        children: C(y, { name: e, size: 16 }),
      }),
      C(`div`, {
        class: `flow-card`,
        children: [
          C(`header`, {
            class: `flow-card-head`,
            children: [C(`h3`, { children: t }), i],
          }),
          n && C(`p`, { class: `flow-hint`, children: n }),
          r,
        ],
      }),
    ],
  });
}
function Ot({ tr: e, onChange: t }) {
  let n = z();
  return C(X, {
    icon: St(e.kind),
    title: S(`automate.step_when`),
    children: [
      C(`div`, {
        class: `kinds`,
        role: `radiogroup`,
        "aria-label": S(`logic.trigger`),
        children: xt.map(({ kind: n, icon: r, name: i, hint: a }) =>
          C(
            `button`,
            {
              type: `button`,
              role: `radio`,
              "aria-checked": e.kind === n,
              class: `kind${e.kind === n ? ` on` : ``}`,
              onClick: () =>
                t({
                  kind: n,
                  ...(n === `interval` && !e.every ? { every: 30 } : {}),
                }),
              children: [
                C(y, { name: r, size: 18 }),
                C(`span`, { class: `kind-name`, children: S(i) }),
                C(`span`, { class: `kind-hint`, children: S(a) }),
              ],
            },
            n,
          ),
        ),
      }),
      e.kind === `time` &&
        C(`div`, {
          class: `auto-time`,
          children: [
            C(`label`, {
              class: `field`,
              children: [
                C(`span`, { class: `label`, children: S(`logic.time`) }),
                C(`input`, {
                  type: `time`,
                  value: e.at ?? ``,
                  onInput: (e) => t({ at: e.currentTarget.value }),
                }),
              ],
            }),
            C(`div`, {
              class: `field`,
              children: [
                C(`span`, { class: `label`, children: S(`logic.days`) }),
                C(`span`, {
                  class: `chips`,
                  children: [1, 2, 3, 4, 5, 6, 7].map((n) => {
                    let r = !e.days?.length || e.days.includes(n);
                    return C(
                      `button`,
                      {
                        type: `button`,
                        class: `chip day${r ? ` on` : ``}`,
                        "aria-pressed": r,
                        "aria-label": q(n, `long`),
                        title: q(n, `long`),
                        onClick: () => {
                          let i = e.days?.length
                              ? e.days
                              : [1, 2, 3, 4, 5, 6, 7],
                            a = r ? i.filter((e) => e !== n) : [...i, n].sort();
                          t({ days: a.length === 7 || !a.length ? [] : a });
                        },
                        children: q(n, `narrow`),
                      },
                      n,
                    );
                  }),
                }),
                C(`span`, {
                  class: `hint`,
                  children: S(`logic.the_pcs_time_24_hour_clock`),
                }),
              ],
            }),
          ],
        }),
      e.kind === `interval` &&
        C(`label`, {
          class: `act-inline`,
          children: [
            C(`span`, { children: S(`automate.every`) }),
            C(`input`, {
              type: `number`,
              min: 1,
              max: 1440,
              value: e.every ?? 30,
              "aria-label": S(`automate.minutes`),
              onInput: (e) =>
                t({
                  every: Math.min(
                    1440,
                    Math.max(1, Number(e.currentTarget.value) || 1),
                  ),
                }),
            }),
            C(`span`, { children: S(`automate.minutes`) }),
          ],
        }),
      e.kind === `when` &&
        C(E, {
          children: [
            C(W, {
              conds: e.conds?.length ? e.conds : [{ path: ``, op: `true` }],
              join: e.join,
              onChange: (e, n) => t({ conds: e, join: n }),
            }),
            C(`label`, {
              class: `act-inline`,
              children: [
                C(`span`, { children: S(`automate.and_it_stays_true_for`) }),
                C(`input`, {
                  type: `number`,
                  min: 0,
                  max: 3600,
                  value: e.hold ?? 0,
                  "aria-label": S(`automate.seconds`),
                  onInput: (e) =>
                    t({
                      hold: Math.min(
                        3600,
                        Math.max(0, Number(e.currentTarget.value) || 0),
                      ),
                    }),
                }),
                C(`span`, { children: S(`automate.seconds`) }),
              ],
            }),
            C(`span`, {
              class: `hint`,
              children: S(`logic.it_runs_the_moment_the_condition`),
            }),
          ],
        }),
      e.kind === `change` &&
        C(E, {
          children: [
            C(F, {
              value: e.path ?? ``,
              custom: !0,
              search: !0,
              options:
                e.path && !n.some((t) => t.value === e.path)
                  ? [{ value: e.path, label: e.path }, ...n]
                  : n,
              placeholder: S(`editor.choose_a_variable`),
              onChange: (e) => t({ path: e }),
            }),
            C(`span`, { class: `hint`, children: S(`automate.change_hint`) }),
          ],
        }),
      e.kind === `timer` &&
        C(E, {
          children: [
            C(F, {
              value: e.timer ?? ``,
              options: [{ value: ``, label: S(`automate.any_timer`) }, ...Ct()],
              onChange: (e) => t({ timer: e }),
            }),
            C(`span`, { class: `hint`, children: S(`automate.timer_hint`) }),
          ],
        }),
      e.kind === `start` &&
        C(`span`, {
          class: `hint`,
          children: S(`logic.once_the_extensions_are_ready_a`),
        }),
    ],
  });
}
function kt({
  a: e,
  run: t,
  last: r,
  onChange: i,
  onRemove: a,
  onDuplicate: o,
  onRan: s,
}) {
  let [c, l] = O(!1),
    u = e.trigger,
    d = e.enabled && u.kind === `time` ? Tt(u) : null,
    f = async () => {
      let t = await T(`POST`, `/api/admin/automation/${e.id}/run`).catch(
        (e) => ({ errors: [e.message] }),
      );
      (n(t.errors?.length ? t.errors[0] : S(`automate.ran_on_the_pc`)), s());
    };
  return C(
    `div`,
    {
      class: `flow`,
      children: [
        C(`header`, {
          class: `flow-head`,
          children: [
            C(`input`, {
              class: `auto-name`,
              value: e.name,
              "aria-label": S(`logic.automation_name`),
              onInput: (t) => i({ ...e, name: t.currentTarget.value }),
            }),
            C(L, {
              checked: e.enabled,
              label: S(`logic.automation_on`),
              onChange: (t) =>
                i({ ...e, enabled: t, review: t ? void 0 : e.review }),
            }),
          ],
        }),
        C(`div`, {
          class: `flow-bar`,
          children: [
            C(`p`, {
              class: `flow-status`,
              children: [
                t
                  ? C(E, {
                      children: [
                        C(`span`, { class: `dot live` }),
                        S(`automate.running_now`),
                      ],
                    })
                  : e.enabled
                    ? C(E, {
                        children: [
                          C(`span`, { class: `dot on` }),
                          d
                            ? S(`automate.next_run`, {
                                when: d.toLocaleString(p(), {
                                  weekday: `long`,
                                  hour: `2-digit`,
                                  minute: `2-digit`,
                                }),
                              })
                            : S(`automate.listening`),
                        ],
                      })
                    : C(E, {
                        children: [
                          C(`span`, { class: `dot` }),
                          e.review
                            ? S(`automate.check_then_turn_on`)
                            : S(`logic.paused_it_wont_run_on_its`),
                        ],
                      }),
                r &&
                  C(`span`, {
                    class: `flow-last${r.errors.length ? ` bad` : ``}`,
                    children: S(
                      r.errors.length
                        ? `automate.last_run_failed`
                        : `automate.last_run_ok`,
                      { when: wt(r.at) },
                    ),
                  }),
              ],
            }),
            C(`button`, {
              type: `button`,
              class: `btn`,
              onClick: () => void f(),
              children: [
                C(y, { name: `play`, size: 14 }),
                S(`automate.run_now`),
              ],
            }),
            C(`button`, {
              type: `button`,
              class: `mini`,
              "aria-label": S(`editor.duplicate`),
              title: S(`editor.duplicate`),
              onClick: o,
              children: C(y, { name: `copy`, size: 16 }),
            }),
            C(`button`, {
              type: `button`,
              class: `btn${c ? ` danger` : ` ghost`}`,
              "aria-label": S(`editor.delete`),
              title: S(`editor.delete`),
              onClick: () => (c ? a() : l(!0)),
              onBlur: () => l(!1),
              children: [
                C(y, { name: `trash`, size: 14 }),
                c && S(`editor.confirm`),
              ],
            }),
          ],
        }),
        r?.errors.length
          ? C(`p`, { class: `flow-error`, children: r.errors[0] })
          : null,
        C(`div`, {
          class: `flow-steps`,
          children: [
            C(Ot, {
              tr: u,
              onChange: (t) => i({ ...e, trigger: { ...u, ...t } }),
            }),
            C(X, {
              icon: `eye`,
              title: S(`automate.step_only_if`),
              hint: e.only?.conds.length ? void 0 : S(`automate.only_if_hint`),
              aside: e.only?.conds.length
                ? C(`button`, {
                    type: `button`,
                    class: `mini`,
                    "aria-label": S(`automate.remove_the_filter`),
                    title: S(`automate.remove_the_filter`),
                    onClick: () => i({ ...e, only: void 0 }),
                    children: C(y, { name: `x`, size: 14 }),
                  })
                : void 0,
              children: e.only?.conds.length
                ? C(W, {
                    conds: e.only.conds,
                    join: e.only.join,
                    onChange: (t, n) =>
                      i({
                        ...e,
                        only: t.length ? { conds: t, join: n } : void 0,
                      }),
                  })
                : C(`button`, {
                    type: `button`,
                    class: `btn dashed small`,
                    onClick: () =>
                      i({
                        ...e,
                        only: {
                          conds: [{ path: ``, op: `true` }],
                          join: `and`,
                        },
                      }),
                    children: [
                      C(y, { name: `plus`, size: 14 }),
                      S(`editor.condition`),
                    ],
                  }),
            }),
            C(X, {
              icon: `bolt`,
              title: S(`automate.step_then`),
              children: C(U, {
                actions: e.actions,
                onChange: (t) => i({ ...e, actions: t }),
              }),
            }),
            C(X, {
              icon: `settings`,
              title: S(`automate.step_options`),
              children: [
                C(`label`, {
                  class: `act-inline`,
                  children: [
                    C(`span`, { children: S(`automate.at_most_once_every`) }),
                    C(`input`, {
                      type: `number`,
                      min: 0,
                      max: 86400,
                      value: e.cooldown ?? 0,
                      "aria-label": S(`automate.seconds`),
                      onInput: (t) =>
                        i({
                          ...e,
                          cooldown:
                            Math.min(
                              86400,
                              Math.max(0, Number(t.currentTarget.value) || 0),
                            ) || void 0,
                        }),
                    }),
                    C(`span`, { children: S(`automate.seconds`) }),
                  ],
                }),
                C(`span`, {
                  class: `hint`,
                  children: S(`automate.options_hint`),
                }),
              ],
            }),
          ],
        }),
      ],
    },
    e.id,
  );
}
function At({ activity: e, reload: t, pick: n, setPick: r, onTemplates: i }) {
  let a = J(),
    o = a.find((e) => e.id === n) ?? a[0],
    s = (t) => e.runs.find((e) => e.id === t),
    c = (e) => Y(a.map((t) => (t.id === e.id ? e : t))),
    l = (e) => {
      let t = e
        ? {
            ...structuredClone(e),
            id: j(),
            name: S(`logic.name_copy`, { name: e.name }),
          }
        : {
            id: j(),
            name: S(`logic.new_automation`),
            enabled: !0,
            trigger: { kind: `time`, at: `18:00`, days: [] },
            actions: [],
          };
      (Y([...a, t]), r(t.id));
    };
  return o
    ? C(`div`, {
        class: `studio-split`,
        children: [
          C(`div`, {
            class: `studio-list`,
            children: [
              C(`ul`, {
                role: `list`,
                children: a.map((t) => {
                  let n = s(t.id),
                    i = e.running.includes(t.id)
                      ? `live`
                      : t.enabled
                        ? n?.errors.length
                          ? `bad`
                          : `on`
                        : ``;
                  return C(
                    `li`,
                    {
                      children: C(`button`, {
                        type: `button`,
                        "aria-current": t.id === o.id,
                        class: `ext-row auto-row${t.id === o.id ? ` on` : ``}${t.enabled ? `` : ` off`}`,
                        onClick: () => r(t.id),
                        children: [
                          C(y, { name: St(t.trigger.kind), size: 18 }),
                          C(`span`, {
                            class: `auto-row-text`,
                            children: [
                              C(`span`, {
                                class: `ext-name`,
                                children: t.name || S(`logic.untitled`),
                              }),
                              C(`span`, {
                                class: `auto-row-when`,
                                children: t.enabled ? Et(t) : S(`logic.paused`),
                              }),
                            ],
                          }),
                          C(`span`, {
                            class: `dot ${i}`,
                            title: n ? wt(n.at) : void 0,
                          }),
                        ],
                      }),
                    },
                    t.id,
                  );
                }),
              }),
              C(`button`, {
                type: `button`,
                class: `btn dashed`,
                onClick: () => l(),
                children: [
                  C(y, { name: `plus`, size: 14 }),
                  S(`logic.new_automation`),
                ],
              }),
              C(`button`, {
                type: `button`,
                class: `btn ghost`,
                onClick: i,
                children: [
                  C(y, { name: `sparkle`, size: 14 }),
                  S(`automate.start_from_a_template`),
                ],
              }),
            ],
          }),
          C(
            kt,
            {
              a: o,
              run: e.running.includes(o.id),
              last: s(o.id),
              onChange: c,
              onRan: t,
              onDuplicate: () => l(o),
              onRemove: () => {
                (Y(a.filter((e) => e.id !== o.id)), r(void 0));
              },
            },
            o.id,
          ),
        ],
      })
    : C(jt, {
        icon: `bolt`,
        title: S(`logic.no_automations`),
        text: S(`automate.automations_intro`),
        children: [
          C(`button`, {
            type: `button`,
            class: `btn primary`,
            onClick: () => l(),
            children: [
              C(y, { name: `plus`, size: 14 }),
              S(`logic.create_an_automation`),
            ],
          }),
          C(`button`, {
            type: `button`,
            class: `btn`,
            onClick: i,
            children: [
              C(y, { name: `sparkle`, size: 14 }),
              S(`automate.start_from_a_template`),
            ],
          }),
        ],
      });
}
function jt({ icon: e, title: t, text: n, children: r }) {
  return C(`div`, {
    class: `studio-empty`,
    children: [
      C(`span`, { class: `es-icon`, children: C(y, { name: e, size: 26 }) }),
      C(`h3`, { children: t }),
      C(`p`, { children: n }),
      C(`div`, { class: `row`, children: r }),
    ],
  });
}
function Mt({ onUse: e }) {
  let [t, n] = O(`all`),
    r = yt.filter((e) => t === `all` || e.kind === t);
  return C(`div`, {
    class: `studio-page`,
    children: [
      C(`header`, {
        class: `studio-page-head`,
        children: [
          C(`div`, {
            children: [
              C(`h2`, { children: S(`automate.templates`) }),
              C(`p`, { children: S(`automate.templates_intro`) }),
            ],
          }),
          C(`div`, {
            class: `segmented small`,
            role: `radiogroup`,
            "aria-label": S(`automate.templates`),
            children: [
              [`all`, `automate.show_all`],
              [`automation`, `automate.show_automation`],
              [`sequence`, `automate.show_sequence`],
            ].map(([e, r]) =>
              C(
                `button`,
                {
                  type: `button`,
                  role: `radio`,
                  "aria-checked": t === e,
                  class: t === e ? `on` : ``,
                  onClick: () => n(e),
                  children: S(r),
                },
                e,
              ),
            ),
          }),
        ],
      }),
      C(`ul`, {
        class: `tpl-grid`,
        role: `list`,
        children: r.map((t) => {
          let n = bt(t);
          return C(
            `li`,
            {
              class: `tpl`,
              children: [
                C(`span`, {
                  class: `tpl-icon`,
                  children: C(y, { name: t.icon, size: 20 }),
                }),
                C(`span`, {
                  class: `tpl-kind`,
                  children: S(
                    t.kind === `automation`
                      ? `automate.kind_label_automation`
                      : `automate.kind_label_sequence`,
                  ),
                }),
                C(`h3`, { children: S(t.name) }),
                C(`p`, { children: S(t.desc) }),
                n.length > 0 &&
                  C(`span`, {
                    class: `tpl-needs`,
                    children: [
                      C(y, { name: `puzzle`, size: 13 }),
                      S(`automate.needs`, { names: n.join(`, `) }),
                    ],
                  }),
                n.length
                  ? C(`button`, {
                      type: `button`,
                      class: `btn`,
                      onClick: () => (ee.value = `plugins`),
                      children: S(`automate.get_the_extension`),
                    })
                  : C(`button`, {
                      type: `button`,
                      class: `btn primary`,
                      onClick: () => e(t),
                      children: [
                        C(y, { name: `plus`, size: 14 }),
                        S(`automate.use_this_template`),
                      ],
                    }),
              ],
            },
            t.id,
          );
        }),
      }),
    ],
  });
}
function Nt({ activity: e, onOpen: t }) {
  return e.runs.length
    ? C(`div`, {
        class: `studio-page`,
        children: [
          C(`header`, {
            class: `studio-page-head`,
            children: C(`div`, {
              children: [
                C(`h2`, { children: S(`automate.activity`) }),
                C(`p`, { children: S(`automate.activity_intro`) }),
              ],
            }),
          }),
          C(`ol`, {
            class: `runs`,
            children: e.runs.map((e, n) =>
              C(
                `li`,
                {
                  class: `run${e.errors.length ? ` bad` : ``}`,
                  children: [
                    C(`span`, {
                      class: `dot ${e.errors.length ? `bad` : `on`}`,
                    }),
                    C(`button`, {
                      type: `button`,
                      class: `run-name`,
                      onClick: () => t(e.id),
                      children: J().find((t) => t.id === e.id)?.name ?? e.name,
                    }),
                    C(`span`, {
                      class: `run-meta`,
                      children: [
                        S(
                          e.source === `manual`
                            ? `automate.run_by_hand`
                            : `automate.run_by_trigger`,
                        ),
                        ` · `,
                        e.ms < 1e3
                          ? `${e.ms} ms`
                          : `${(e.ms / 1e3).toFixed(1)} s`,
                      ],
                    }),
                    C(`time`, {
                      class: `run-time`,
                      dateTime: new Date(e.at * 1e3).toISOString(),
                      title: new Date(e.at * 1e3).toLocaleString(p()),
                      children: wt(e.at),
                    }),
                    e.errors.length > 0 &&
                      C(`p`, {
                        class: `run-error`,
                        children: e.errors.join(` · `),
                      }),
                  ],
                },
                `${e.at}-${n}`,
              ),
            ),
          }),
        ],
      })
    : C(jt, {
        icon: `pulse`,
        title: S(`automate.nothing_ran_yet`),
        text: S(`automate.activity_intro`),
      });
}
function Pt({ onClose: e }) {
  let [t, r] = O(`automations`),
    [i, a] = O(),
    { activity: s, reload: c } = Dt();
  h(
    () => (
      history.replaceState(null, ``, `#automations`),
      () => history.replaceState(null, ``, location.pathname + location.search)
    ),
    [],
  );
  let l = (e, t) => {
      (r(e), a(t));
    },
    u = (e) => {
      let { actions: t, ...r } = e.make(),
        i = S(e.name);
      if (e.kind === `sequence`) {
        let e = { id: j(), name: i, actions: t };
        (P((t) => (t.sequences = [...(t.sequences ?? []), e])),
          l(`sequences`, e.id),
          n(S(`automate.sequence_added`)));
      } else {
        let e = {
          id: j(),
          name: i,
          enabled: !1,
          review: !0,
          trigger: { kind: `time` },
          ...r,
          actions: t,
        };
        (Y([...J(), e]),
          l(`automations`, e.id),
          n(S(`automate.automation_added_paused`)));
      }
    },
    d = s.runs.filter(
      (e) => e.errors.length && Date.now() / 1e3 - e.at < 86400,
    ).length,
    f = [
      {
        id: `automations`,
        icon: `bolt`,
        label: `automate.tab_automations`,
        count: J().length,
      },
      {
        id: `sequences`,
        icon: `play`,
        label: `automate.tab_sequences`,
        count: v.value?.sequences?.length ?? 0,
      },
      { id: `templates`, icon: `sparkle`, label: `automate.tab_templates` },
      {
        id: `activity`,
        icon: `pulse`,
        label: `automate.tab_activity`,
        alert: d > 0,
      },
    ],
    p = {
      saved: S(`editor.saved`),
      saving: S(`editor.saving`),
      error: S(`editor.not_saved`),
    }[A.value];
  return C(`div`, {
    class: `studio`,
    children: [
      C(`header`, {
        class: `studio-top`,
        children: [
          C(`button`, {
            type: `button`,
            class: `btn ghost`,
            onClick: e,
            children: [
              C(y, { name: `chevron-left`, size: 16 }),
              S(`automate.back_to_the_editor`),
            ],
          }),
          C(`h1`, {
            class: `studio-title`,
            children: [
              C(y, { name: `bolt`, size: 18 }),
              S(`logic.automations`),
            ],
          }),
          C(`span`, {
            class: `save ${A.value}`,
            children: [C(`span`, { class: `save-dot` }), p],
          }),
        ],
      }),
      C(`nav`, {
        class: `studio-nav`,
        "aria-label": S(`logic.automations`),
        children: [
          f.map((e) =>
            C(
              `button`,
              {
                type: `button`,
                class: `studio-tab${t === e.id ? ` on` : ``}`,
                "aria-current": t === e.id ? `page` : void 0,
                onClick: () => l(e.id),
                children: [
                  C(y, { name: e.icon, size: 18 }),
                  C(`span`, { children: S(e.label) }),
                  e.count
                    ? C(`span`, { class: `studio-count`, children: e.count })
                    : null,
                  e.alert &&
                    C(`span`, {
                      class: `dot bad`,
                      title: S(`automate.n_failed_today`, { n: d }),
                    }),
                ],
              },
              e.id,
            ),
          ),
          C(`p`, {
            class: `studio-note`,
            children: [
              C(y, { name: `cpu`, size: 14 }),
              S(`automate.runs_in_the_background`),
            ],
          }),
        ],
      }),
      C(`main`, {
        class: `studio-main`,
        children: [
          t === `automations` &&
            C(At, {
              activity: s,
              reload: c,
              pick: i,
              setPick: a,
              onTemplates: () => l(`templates`),
            }),
          t === `sequences` &&
            C(Oe, { pick: i, setPick: a, onTemplates: () => l(`templates`) }),
          t === `templates` && C(Mt, { onUse: u }),
          t === `activity` &&
            C(Nt, { activity: s, onOpen: (e) => l(`automations`, e) }),
        ],
      }),
      C(`div`, {
        class: `toast${o.value ? ` show` : ``}`,
        role: `status`,
        children: o.value,
      }),
    ],
  });
}
var Ft = () => T(`GET`, `/api/admin/settings`),
  It = () => T(`GET`, `/api/admin/access`),
  Lt = () => T(`GET`, `/api/admin/network`),
  Rt = () => T(`GET`, `/api/admin/discover`),
  zt = (e) => T(`GET`, `/api/admin/port?port=${e}`),
  Bt = (e) => T(`POST`, `/api/admin/cast`, e ? { hub_ip: e } : {});
async function Vt(e) {
  let t = await fetch(`/api/admin/settings`, {
      method: `PUT`,
      headers: { "Content-Type": `application/json` },
      body: JSON.stringify(e),
    }),
    n = await t.json().catch(() => ({}));
  if (!t.ok)
    throw Error(
      (n.errors ?? []).join(` `) || S(`hub.error_status`, { status: t.status }),
    );
  return n;
}
async function Ht(e) {
  let { port: t } = await T(`POST`, `/api/admin/restart`),
    n = `http://127.0.0.1:${t}`;
  for (let t = 0; t < 60; t++) {
    await new Promise((e) => setTimeout(e, 500));
    try {
      (await fetch(`${n}/api/manifest`, { mode: `no-cors`, cache: `no-store` }),
        (location.href = n + e));
      return;
    } catch {}
  }
  throw Error(S(`hub.the_server_isnt_responding_on_port`, { port: t }));
}
var Ut = [
    {
      value: `none`,
      label: `access.no_one`,
      hint: `access.other_devices_get_an_error_page`,
    },
    {
      value: `view`,
      label: `access.view`,
      hint: `access.any_device_on_your_network_can_see`,
    },
    {
      value: `control`,
      label: `access.control`,
      hint: `access.any_device_on_your_network_can_press`,
    },
  ],
  Wt = [
    { value: `view`, label: `access.view` },
    { value: `control`, label: `access.control` },
  ],
  Gt = /^(25[0-5]|2[0-4]\d|1?\d?\d)(\.(25[0-5]|2[0-4]\d|1?\d?\d)){3}$/;
function Kt(e = 2e3) {
  let [t, n] = O({ refused: [], connected: [] });
  return (
    h(() => {
      let t = !0,
        r = () =>
          It()
            .then((e) => t && n(e))
            .catch(() => {});
      r();
      let i = setInterval(r, e);
      return () => {
        ((t = !1), clearInterval(i));
      };
    }, [e]),
    t
  );
}
function qt(e, t) {
  let n = e.settings;
  return `http://${n.pc_ip === `auto` ? (t ?? e.running.pc_ip) : n.pc_ip}:${n.port}/`;
}
function Jt({ view: e, detected: t, bare: n }) {
  let r = qt(e, t),
    [i, a] = O(!1),
    o = async () => {
      (await navigator.clipboard.writeText(r),
        a(!0),
        setTimeout(() => a(!1), 1600));
    },
    s = e.restart || e.settings.port !== e.running.port;
  return C(`div`, {
    class: `field access-address`,
    children: [
      !n &&
        C(`span`, { class: `label`, children: S(`access.address_to_open`) }),
      C(`div`, {
        class: `row access-url`,
        children: [
          C(`input`, {
            readOnly: !0,
            value: r,
            "aria-label": S(`access.address_to_open`),
            onFocus: (e) => e.currentTarget.select(),
          }),
          C(`button`, {
            type: `button`,
            class: `btn`,
            onClick: () => void o(),
            children: [
              C(y, { name: i ? `check` : `copy`, size: 16 }),
              S(i ? `access.copied` : `access.copy`),
            ],
          }),
        ],
      }),
      C(`span`, {
        class: `hint`,
        children: S(
          s
            ? `access.it_will_work_after_dashhub_restarts`
            : `access.open_it_in_the_browser_of`,
        ),
      }),
    ],
  });
}
function Yt({ settings: e, live: t, onSave: n }) {
  let [r, i] = O(``),
    [a, o] = O(!1),
    [s, c] = O(!1),
    l = e.clients,
    u = async (e) => {
      o(!0);
      try {
        await n({ clients: e });
      } finally {
        o(!1);
      }
    },
    d = (e, t = `view`) =>
      u([...l.filter((t) => t.ip !== e), { ip: e, can: t }]),
    f = async () => {
      let e = r.trim();
      Gt.test(e) && (await d(e), i(``));
    },
    p = t.refused.filter(
      (t) => !e.casts.some((e) => e.ip === t) && !l.some((e) => e.ip === t),
    ),
    m = Ut.find((t) => t.value === e.others) ?? Ut[0];
  return C(`div`, {
    class: `access`,
    children: [
      C(`div`, {
        class: `access-list`,
        role: `list`,
        children: [
          e.casts.map((e) =>
            C(
              `div`,
              {
                class: `access-row`,
                role: `listitem`,
                children: [
                  C(`span`, {
                    class: `access-dot${t.connected.includes(e.ip) ? ` on` : ``}`,
                  }),
                  C(`span`, {
                    class: `access-ip`,
                    title: e.name || void 0,
                    children: e.ip,
                  }),
                  C(`span`, {
                    class: `access-note`,
                    children: S(`access.cast_device_can_control`),
                  }),
                ],
              },
              e.ip,
            ),
          ),
          l.map((e) => {
            let n = t.connected.includes(e.ip);
            return C(
              `div`,
              {
                class: `access-row`,
                role: `listitem`,
                children: [
                  C(`span`, {
                    class: `access-dot${n ? ` on` : ``}`,
                    title: S(n ? `access.connected` : `access.not_connected`),
                  }),
                  C(`span`, { class: `access-ip`, children: e.ip }),
                  C(`div`, {
                    class: `segmented small`,
                    role: `radiogroup`,
                    "aria-label": S(`access.what_ip_can_do`, { ip: e.ip }),
                    children: Wt.map((t) =>
                      C(
                        `button`,
                        {
                          type: `button`,
                          role: `radio`,
                          "aria-checked": e.can === t.value,
                          class: e.can === t.value ? `on` : ``,
                          disabled: a,
                          onClick: () =>
                            void u(
                              l.map((n) =>
                                n.ip === e.ip ? { ...n, can: t.value } : n,
                              ),
                            ),
                          children: S(t.label),
                        },
                        t.value,
                      ),
                    ),
                  }),
                  C(`button`, {
                    type: `button`,
                    class: `mini danger`,
                    disabled: a,
                    "aria-label": S(`access.remove_ip`, { ip: e.ip }),
                    title: S(`access.remove_ip`, { ip: e.ip }),
                    onClick: () => void u(l.filter((t) => t.ip !== e.ip)),
                    children: C(y, { name: `x`, size: 14 }),
                  }),
                ],
              },
              e.ip,
            );
          }),
          !l.length &&
            !e.casts.length &&
            C(`p`, {
              class: `hint access-empty`,
              children: S(`access.no_device_allowed_yet`),
            }),
        ],
      }),
      p.length > 0 &&
        C(`div`, {
          class: `field access-asks`,
          "aria-live": `polite`,
          children: [
            C(`span`, {
              class: `label`,
              children: S(`access.tried_to_connect`),
            }),
            C(`span`, {
              class: `chips`,
              children: p.map((e) =>
                C(
                  `button`,
                  {
                    type: `button`,
                    class: `chip`,
                    disabled: a,
                    onClick: () => void d(e),
                    children: [
                      C(y, { name: `plus`, size: 14 }),
                      S(`access.allow_ip`, { ip: e }),
                    ],
                  },
                  e,
                ),
              ),
            }),
          ],
        }),
      C(`form`, {
        class: `row`,
        onSubmit: (e) => {
          (e.preventDefault(), f());
        },
        children: [
          C(`input`, {
            inputMode: `decimal`,
            placeholder: `192.168.1.30`,
            "aria-label": S(`access.device_address`),
            value: r,
            onInput: (e) => i(e.currentTarget.value),
          }),
          C(`button`, {
            type: `submit`,
            class: `btn`,
            disabled: a || !Gt.test(r.trim()),
            children: [C(y, { name: `plus`, size: 16 }), S(`access.add`)],
          }),
        ],
      }),
      C(`span`, {
        class: `hint`,
        children: S(`access.view_the_device_sees_the_pages`),
      }),
      C(`div`, {
        class: `field`,
        children: [
          C(`span`, {
            class: `label`,
            children: S(`access.every_other_device_on_the_network`),
          }),
          C(`div`, {
            class: `segmented`,
            role: `radiogroup`,
            "aria-label": S(`access.every_other_device_on_the_network`),
            children: Ut.map((t) =>
              C(
                `button`,
                {
                  type: `button`,
                  role: `radio`,
                  "aria-checked": e.others === t.value,
                  class: e.others === t.value ? `on` : ``,
                  disabled: a,
                  onClick: () => {
                    (c(t.value === `control` && e.others !== `control`),
                      t.value !== `control` && n({ others: t.value }));
                  },
                  children: S(t.label),
                },
                t.value,
              ),
            ),
          }),
          s
            ? C(`div`, {
                class: `access-risk`,
                role: `alert`,
                children: [
                  C(`span`, {
                    class: `hint warn`,
                    children: S(`access.any_device_on_your_network_can_press`),
                  }),
                  C(`div`, {
                    class: `row`,
                    children: [
                      C(`button`, {
                        type: `button`,
                        class: `btn danger`,
                        disabled: a,
                        onClick: () =>
                          void n({ others: `control` }).then(() => c(!1)),
                        children: S(`access.let_every_device_control_this_pc`),
                      }),
                      C(`button`, {
                        type: `button`,
                        class: `btn ghost`,
                        onClick: () => c(!1),
                        children: S(`access.cancel`),
                      }),
                    ],
                  }),
                ],
              })
            : C(`span`, {
                class: `hint${e.others === `control` ? ` warn` : ``}`,
                children: S(m.hint),
              }),
        ],
      }),
    ],
  });
}
var Xt = /^(25[0-5]|2[0-4]\d|1?\d?\d)(\.(25[0-5]|2[0-4]\d|1?\d?\d)){3}$/,
  Zt = {
    off: `setup.cast_phase_idle`,
    idle: `setup.cast_phase_idle`,
    connecting: `setup.cast_phase_connecting`,
    showing: `setup.cast_phase_showing`,
    waiting: `setup.cast_phase_waiting`,
    failed: `setup.cast_phase_failed`,
  },
  Qt = (e = !1) => T(`GET`, `/api/admin/cast${e ? `?check=1` : ``}`);
function $t(e = 3e3) {
  let [t, n] = O(null),
    [r, i] = O({}),
    a = async () => {
      let e = await Qt(!0).catch(() => null);
      e &&
        (n(e), i(Object.fromEntries(e.casts.map((e) => [e.ip, e.reachable]))));
    };
  return (
    h(() => {
      let t = !0;
      a();
      let r = setInterval(
        () =>
          void Qt()
            .then((e) => t && n(e))
            .catch(() => {}),
        e,
      );
      return () => {
        ((t = !1), clearInterval(r));
      };
    }, [e]),
    {
      cast: t && {
        ...t,
        casts: t.casts.map((e) => ({ ...e, reachable: r[e.ip] })),
      },
      check: a,
    }
  );
}
function en({ url: e }) {
  return C(`div`, {
    class: `cast-qr`,
    children: [
      C(`img`, {
        src: `/api/admin/qr`,
        width: 148,
        height: 148,
        alt: S(`setup.qr_code_of_the_page_address`),
      }),
      C(`div`, {
        class: `cast-qr-text`,
        children: [
          C(`strong`, { children: S(`setup.open_it_in_a_browser`) }),
          C(`code`, { dir: `ltr`, children: e }),
          C(`span`, {
            class: `hint`,
            children: S(`setup.scan_it_or_type_the_address`),
          }),
        ],
      }),
    ],
  });
}
function Z({ on: e, label: t, pending: n }) {
  return C(`li`, {
    class: `cast-check${e ? ` on` : ``}${n ? ` pending` : ``}`,
    children: [
      C(`span`, { class: `cast-dot`, "aria-hidden": `true` }),
      C(`span`, { children: t }),
      C(`span`, {
        class: `sr`,
        children: S(e ? `setup.done` : `setup.not_yet`),
      }),
    ],
  });
}
function tn(e) {
  return e.reachable === !1 || e.reason === `unreachable`
    ? S(`setup.the_device_doesnt_answer_at_ip`, { ip: e.ip })
    : e.phase === `failed`
      ? S(`setup.the_device_answers_but_refused_the_cast`)
      : e.phase === `waiting`
        ? S(`setup.cast_waits_for`, { app: e.busy ?? `` })
        : e.phase !== `showing` || e.confirmed
          ? null
          : e.reason === `loading`
            ? S(`setup.cast_loading`)
            : e.page
              ? S(`setup.cast_wrong_pages`)
              : e.reason === `missing`
                ? S(`setup.cast_reloaded`)
                : S(`setup.the_page_shows_but_hasnt_connected`);
}
function nn({ screen: e, url: t, check: r }) {
  let [i, a] = O(!1),
    o = tn(e),
    s = async () => {
      a(!0);
      try {
        let t = await T(`POST`, `/api/admin/cast`, { ip: e.ip });
        (t.ok ||
          n(
            t.error
              ? S(`setup.cast_failed_because`, { error: t.error })
              : S(`setup.the_device_didnt_answer_check_that`),
          ),
          await r());
      } finally {
        a(!1);
      }
    };
  return C(`div`, {
    class: `cast-status`,
    children: [
      C(`ul`, {
        class: `cast-checks`,
        "aria-label": S(`setup.cast_diagnosis`),
        children: [
          C(Z, {
            on: e.reachable !== !1 && e.phase !== `off`,
            pending: e.reachable === void 0,
            label: S(`setup.device_answers_on_the_network`, { ip: e.ip }),
          }),
          C(Z, {
            on: e.phase === `showing`,
            pending: e.phase === `connecting` && e.reachable !== !1,
            label: S(`setup.dashhub_page_showing`),
          }),
          C(Z, { on: e.page, label: S(`setup.page_connected_to_this_pc`) }),
          C(Z, {
            on: e.confirmed,
            pending: e.page && !e.confirmed,
            label: S(`setup.right_pages_loaded`),
          }),
          C(Z, {
            on: e.can === `control`,
            label:
              e.can === `control`
                ? S(`setup.this_screen_can_act`)
                : S(`setup.this_screen_can_only_view`),
          }),
        ],
      }),
      o && C(`p`, { class: `hint warn`, role: `status`, children: o }),
      C(`div`, {
        class: `row`,
        children: [
          C(`button`, {
            type: `button`,
            class: `btn`,
            disabled: i,
            onClick: () => void s(),
            children: [
              C(y, { name: `broadcast`, size: 16 }),
              S(i ? `setup.showing` : `setup.cast_again`),
            ],
          }),
          C(`button`, {
            type: `button`,
            class: `btn ghost`,
            onClick: () => void r(),
            children: S(`setup.check_again`),
          }),
        ],
      }),
      o && C(en, { url: t }),
    ],
  });
}
var rn = [
    [`pc`, `setup.shows_follows_the_pc`],
    [`profile`, `setup.a_profile`],
    [`pages`, `setup.some_pages`],
  ],
  an = (e) =>
    e.startsWith(`profile:`)
      ? `profile`
      : e.startsWith(`pages:`)
        ? `pages`
        : `pc`,
  Q = (e) => e.slice(e.indexOf(`:`) + 1).split(`,`);
function on(e) {
  let t = v.value;
  if (an(e) === `profile`) {
    let n = t?.profiles?.find((t) => t.id === Q(e)[0]);
    if (n) return S(`setup.shows_profile`, { name: n.name });
  }
  if (an(e) === `pages`) {
    let n = (t?.pages ?? []).filter((t) => Q(e).includes(t.id));
    if (n.length === 1) return S(`setup.shows_page`, { name: n[0].name });
    if (n.length) return S(`setup.shows_n_pages`, { n: n.length });
  }
  return S(`setup.shows_follows_the_pc`);
}
function sn({
  cast: e,
  screen: t,
  url: n,
  check: r,
  onSave: i,
  onRemove: a,
  onClose: o,
}) {
  let s = v.value?.profiles ?? [],
    c = v.value?.pages ?? [],
    [l, u] = O(an(e.show)),
    [d, f] = O(l === `profile` ? Q(e.show)[0] : (s[0]?.id ?? ``)),
    [p, m] = O(l === `pages` ? Q(e.show) : []),
    [h, g] = O(!!e.patient),
    _ = c.filter((e) => p.includes(e.id)),
    b =
      l === `profile` && s.some((e) => e.id === d)
        ? `profile:${d}`
        : l === `pages` && _.length
          ? `pages:${_.map((e) => e.id).join(`,`)}`
          : ``,
    x = l === `pc` || b !== ``,
    w = (e) => (e.pages.length ? c.filter((t) => e.pages.includes(t.id)) : c),
    T = (e) => m(p.includes(e) ? p.filter((t) => t !== e) : [...p, e]),
    D = e.name || e.ip;
  return C(I, {
    title: D,
    onClose: o,
    footer: C(E, {
      children: [
        C(`button`, {
          type: `button`,
          class: `btn ghost danger cast-remove`,
          onClick: a,
          children: [
            C(y, { name: `x`, size: 16 }),
            S(`setup.remove_this_screen`),
          ],
        }),
        C(`button`, {
          type: `button`,
          class: `btn`,
          onClick: o,
          children: S(`setup.cancel`),
        }),
        C(`button`, {
          type: `button`,
          class: `btn primary`,
          disabled: !x,
          onClick: () => i({ show: b, patient: h }),
          children: S(`editor.save`),
        }),
      ],
    }),
    children: [
      C(`p`, {
        class: `hint`,
        children: [e.name ? `${e.ip} · ` : ``, t ? S(Zt[t.phase]) : ``],
      }),
      C(`span`, {
        class: `label`,
        children: S(`setup.what_this_screen_shows`),
      }),
      C(`div`, {
        class: `segmented`,
        role: `radiogroup`,
        "aria-label": S(`setup.what_this_screen_shows`),
        children: rn.map(([e, t]) =>
          C(
            `button`,
            {
              type: `button`,
              role: `radio`,
              "aria-checked": l === e,
              class: l === e ? `on` : ``,
              onClick: () => u(e),
              children: S(t),
            },
            e,
          ),
        ),
      }),
      l === `pc` &&
        C(`p`, { class: `hint`, children: S(`setup.follows_the_pc_hint`) }),
      l === `profile` &&
        (s.length
          ? C(E, {
              children: [
                C(`div`, {
                  class: `cast-choices`,
                  role: `radiogroup`,
                  "aria-label": S(`setup.a_profile`),
                  children: s.map((e) =>
                    C(
                      `button`,
                      {
                        type: `button`,
                        role: `radio`,
                        "aria-checked": d === e.id,
                        class: `cast-choice${d === e.id ? ` on` : ``}`,
                        onClick: () => f(e.id),
                        children: [
                          C(y, { name: e.icon, size: 18 }),
                          C(`span`, {
                            class: `cast-choice-text`,
                            children: [
                              C(`strong`, { children: e.name }),
                              C(`span`, {
                                children: S(`setup.pages_list`, {
                                  pages: w(e)
                                    .map((e) => e.name)
                                    .join(`, `),
                                }),
                              }),
                            ],
                          }),
                          d === e.id && C(y, { name: `check`, size: 16 }),
                        ],
                      },
                      e.id,
                    ),
                  ),
                }),
                C(`p`, {
                  class: `hint`,
                  children: S(`setup.profile_pages_hint`),
                }),
              ],
            })
          : C(`p`, { class: `hint`, children: S(`setup.no_profile_yet`) })),
      l === `pages` &&
        C(E, {
          children: [
            C(`span`, {
              class: `chips`,
              role: `group`,
              "aria-label": S(`setup.some_pages`),
              children: c.map((e) =>
                C(
                  `button`,
                  {
                    type: `button`,
                    class: `chip${p.includes(e.id) ? ` on` : ``}`,
                    "aria-pressed": p.includes(e.id),
                    onClick: () => T(e.id),
                    children: e.name,
                  },
                  e.id,
                ),
              ),
            }),
            C(`p`, {
              class: `hint${_.length ? `` : ` warn`}`,
              children: _.length
                ? S(`setup.this_screen_shows_n_pages`, { n: _.length })
                : S(`setup.pick_at_least_one_page`),
            }),
          ],
        }),
      C(`div`, {
        class: `field inline`,
        children: [
          C(`span`, { class: `label`, children: S(`setup.dont_interrupt`) }),
          C(L, { checked: h, label: S(`setup.dont_interrupt`), onChange: g }),
        ],
      }),
      C(`p`, { class: `hint`, children: S(`setup.dont_interrupt_hint`) }),
      t &&
        n &&
        C(`details`, {
          class: `cast-details`,
          open: !!tn(t),
          children: [
            C(`summary`, { children: S(`setup.cast_diagnosis`) }),
            C(nn, { screen: t, url: n, check: r }),
          ],
        }),
    ],
  });
}
function cn({ settings: e, onSave: t }) {
  let { cast: r, check: i } = $t(),
    [a, o] = O(null),
    [s, c] = O(!1),
    [l, u] = O(``),
    [d, f] = O(null),
    p = e.casts,
    m = new Map((r?.casts ?? []).map((e) => [e.ip, e])),
    h = async (e) => {
      let n = await t({ casts: e });
      return (n && i(), n);
    },
    g = async () => {
      c(!0);
      try {
        o((await Rt()).devices);
      } finally {
        c(!1);
      }
    },
    _ = async (e, t = ``) => {
      if (!Xt.test(e)) return n(S(`setup.enter_an_address_like`));
      (await h([
        ...p.filter((t) => t.ip !== e),
        { ip: e, name: t, show: `` },
      ])) && f(e);
    },
    v = (a ?? []).filter((e) => e.screen && !p.some((t) => t.ip === e.ip)),
    b = p.find((e) => e.ip === d);
  return C(`div`, {
    class: `access`,
    children: [
      C(`div`, {
        class: `access-list`,
        role: `list`,
        children: [
          p.map((e) => {
            let t = m.get(e.ip);
            return C(
              `div`,
              {
                role: `listitem`,
                children: C(`button`, {
                  type: `button`,
                  class: `access-row cast-row`,
                  "aria-haspopup": `dialog`,
                  title: e.ip,
                  onClick: () => f(e.ip),
                  children: [
                    C(`span`, {
                      class: `access-dot${t?.phase === `showing` ? ` on` : ``}`,
                    }),
                    C(`span`, { class: `access-ip`, children: e.name || e.ip }),
                    t &&
                      C(`span`, {
                        class: `access-note`,
                        children:
                          t.phase === `showing` && t.page && !t.confirmed
                            ? S(`setup.cast_wrong_pages_short`)
                            : S(Zt[t.phase]),
                      }),
                    C(`span`, { class: `cast-row-show`, children: on(e.show) }),
                    C(y, { name: `chevron-right`, size: 16 }),
                  ],
                }),
              },
              e.ip,
            );
          }),
          !p.length &&
            C(`p`, {
              class: `hint access-empty`,
              children: S(`setup.no_cast_device_chosen`),
            }),
        ],
      }),
      v.length > 0 &&
        C(`div`, {
          class: `field`,
          children: [
            C(`span`, {
              class: `label`,
              children: S(`setup.found_on_the_network`),
            }),
            C(`span`, {
              class: `chips`,
              children: v.map((e) =>
                C(
                  `button`,
                  {
                    type: `button`,
                    class: `chip`,
                    onClick: () => void _(e.ip, e.name),
                    children: [
                      C(y, { name: `plus`, size: 14 }),
                      e.name,
                      ` · `,
                      e.ip,
                    ],
                  },
                  e.ip,
                ),
              ),
            }),
          ],
        }),
      a?.length === 0 &&
        C(`span`, {
          class: `hint`,
          children: S(`setup.no_cast_device_found_check_that`),
        }),
      C(`div`, {
        class: `row`,
        children: [
          C(`input`, {
            inputMode: `decimal`,
            placeholder: `192.168.1.20`,
            "aria-label": S(`setup.cast_device_address`),
            value: l,
            onInput: (e) => u(e.currentTarget.value),
            onKeyDown: (e) =>
              e.key === `Enter` && void _(l.trim()).then(() => u(``)),
          }),
          C(`button`, {
            type: `button`,
            class: `btn`,
            onClick: () => void _(l.trim()).then(() => u(``)),
            children: [C(y, { name: `plus`, size: 16 }), S(`setup.add_screen`)],
          }),
          C(`button`, {
            type: `button`,
            class: `btn ghost`,
            disabled: s,
            onClick: () => void g(),
            children: [
              C(y, { name: `broadcast`, size: 16 }),
              S(s ? `setup.searching` : `setup.search`),
            ],
          }),
        ],
      }),
      b &&
        C(
          sn,
          {
            cast: b,
            screen: m.get(b.ip),
            url: r?.url,
            check: i,
            onClose: () => f(null),
            onRemove: () =>
              void h(p.filter((e) => e.ip !== b.ip)).then(() => f(null)),
            onSave: (e) =>
              void h(p.map((t) => (t.ip === b.ip ? { ...t, ...e } : t))).then(
                (e) => e && f(null),
              ),
          },
          b.ip,
        ),
    ],
  });
}
var $ = `hooks.restart_name_to_load_the_hooks`,
  ln = [
    {
      id: `claude`,
      name: `Claude Code`,
      icon: `bot`,
      approve: !0,
      next: `hooks.start_a_new_claude_code_session`,
    },
    {
      id: `codex`,
      name: `Codex`,
      icon: `terminal`,
      approve: !0,
      next: `hooks.trust_the_hooks_in_codex_settings`,
    },
    {
      id: `copilot`,
      name: `GitHub Copilot CLI`,
      icon: `terminal`,
      approve: !0,
      next: $,
    },
    {
      id: `gemini`,
      name: `Gemini CLI`,
      icon: `terminal`,
      approve: !1,
      next: $,
    },
    { id: `cursor`, name: `Cursor`, icon: `bot`, approve: !1, next: $ },
    { id: `muse`, name: `Muse Code`, icon: `terminal`, approve: !0, next: $ },
    {
      id: `antigravity`,
      name: `Antigravity`,
      icon: `bot`,
      approve: !1,
      next: $,
    },
    {
      id: `opencode`,
      name: `OpenCode`,
      icon: `terminal`,
      approve: !0,
      next: $,
    },
    { id: `amp`, name: `Amp`, icon: `terminal`, approve: !1, next: $ },
    {
      id: `hermes`,
      name: `Hermes Agent`,
      icon: `bot`,
      approve: !1,
      next: `hooks.turn_on_the_plugin_with_hermes`,
    },
  ],
  un = {
    absent: `hooks.hooks_not_installed`,
    installed: `hooks.hooks_installed`,
    outdated: `hooks.hook_update_available`,
    error: `hooks.settings_cannot_be_read`,
  };
function dn({ onInstalled: e }) {
  let [t, n] = O(null),
    [r, i] = O(!0),
    [a, o] = O(!1),
    [s, c] = O(null),
    [l, u] = O(``),
    [d, f] = O(null),
    p = (t, r = !0) => {
      (n(t),
        r &&
          o(
            t.claude.statusline === `dashhub` ||
              (t.claude.statusline === `none` && t.claude.state === `absent`),
          ),
        e?.(ln.some(({ id: e }) => t[e].state === `installed`)));
    },
    m = async () => {
      (i(!0), u(``));
      try {
        p(await T(`GET`, `/api/admin/agents/hooks`));
      } catch (e) {
        u(e.message);
      } finally {
        i(!1);
      }
    };
  h(() => {
    m();
  }, []);
  async function g(e, t = !1) {
    (c(e), f(null));
    try {
      let { hooks: n, errors: r } = await T(
        `POST`,
        `/api/admin/agents/install`,
        { agents: [e], remove: t, statusline: e === `claude` ? a : void 0 },
      );
      (p(n, e === `claude` && !r.claude),
        f({
          agent: e,
          error: r[e],
          text: S(t ? `hooks.hooks_removed` : `hooks.hook_settings_saved`),
        }));
    } catch (t) {
      f({ agent: e, error: t.message });
    } finally {
      c(null);
    }
  }
  return r
    ? C(`p`, {
        class: `hint`,
        role: `status`,
        children: S(`hooks.checking_hooks`),
      })
    : l || !t
      ? C(`div`, {
          class: `agent-hook-list`,
          children: [
            C(`p`, {
              class: `hint`,
              role: `alert`,
              children: [S(`hooks.could_not_read_hook_status`), ` `, l],
            }),
            C(`button`, {
              type: `button`,
              class: `btn`,
              onClick: () => void m(),
              children: S(`hooks.try_again`),
            }),
          ],
        })
      : C(`div`, {
          class: `agent-hook-list`,
          children: ln.map(
            ({ id: e, name: n, icon: r, approve: i, next: c }) => {
              let l = t[e],
                u = l.state === `installed` || l.state === `outdated`,
                f = e === `claude`,
                p = f && a !== (l.statusline === `dashhub`);
              return C(
                `div`,
                {
                  class: `agent-hook-card`,
                  children: [
                    C(`header`, {
                      class: `agent-hook-head`,
                      children: [
                        C(`span`, {
                          class: `lib-key`,
                          children: C(y, { name: r, size: 19 }),
                        }),
                        C(`div`, {
                          children: [
                            C(`strong`, { children: n }),
                            C(`p`, { class: `hint`, children: S(un[l.state]) }),
                            !i &&
                              C(`p`, {
                                class: `hint`,
                                children: S(
                                  `hooks.dashhub_only_tracks_sessions_for_this`,
                                ),
                              }),
                          ],
                        }),
                      ],
                    }),
                    C(`code`, { class: `agent-hook-path`, children: l.path }),
                    l.error
                      ? C(E, {
                          children: [
                            C(`p`, {
                              class: `hint`,
                              role: `alert`,
                              children: l.error,
                            }),
                            C(`div`, {
                              class: `row`,
                              children: C(`button`, {
                                type: `button`,
                                class: `btn`,
                                disabled: s !== null,
                                onClick: () => void m(),
                                children: S(`hooks.try_again`),
                              }),
                            }),
                          ],
                        })
                      : C(E, {
                          children: [
                            f &&
                              C(`div`, {
                                class: `agent-hook-option`,
                                children: [
                                  C(L, {
                                    checked: a,
                                    label: S(`hooks.show_claude_usage_limits`),
                                    onChange: o,
                                    disabled: s !== null,
                                  }),
                                  C(`span`, {
                                    children: S(
                                      `hooks.show_claude_usage_limits`,
                                    ),
                                  }),
                                ],
                              }),
                            f &&
                              a &&
                              l.statusline === `external` &&
                              C(`p`, {
                                class: `hint`,
                                children: S(
                                  `hooks.dashhub_reads_the_usage_then_runs`,
                                ),
                              }),
                            C(`div`, {
                              class: `row agent-hook-actions`,
                              children: [
                                (l.state !== `installed` || p) &&
                                  C(`button`, {
                                    type: `button`,
                                    class: `btn primary`,
                                    disabled: s !== null,
                                    onClick: () => void g(e),
                                    children: S(
                                      u
                                        ? `hooks.update_hooks`
                                        : `hooks.install_hooks`,
                                    ),
                                  }),
                                (u || l.statusline === `dashhub`) &&
                                  C(`button`, {
                                    type: `button`,
                                    class: `btn`,
                                    disabled: s !== null,
                                    onClick: () => void g(e, !0),
                                    children: S(`hooks.remove_dashhub_hooks`),
                                  }),
                              ],
                            }),
                            l.state === `installed` &&
                              C(`p`, {
                                class: `hint`,
                                children: S(c, { name: n }),
                              }),
                          ],
                        }),
                    s === e &&
                      C(`p`, {
                        class: `hint`,
                        role: `status`,
                        children: S(`hooks.updating_hooks`),
                      }),
                    d?.agent === e &&
                      (d.error
                        ? C(`p`, {
                            class: `hint`,
                            role: `alert`,
                            children: d.error,
                          })
                        : C(`p`, {
                            class: `hint`,
                            role: `status`,
                            children: d.text,
                          })),
                  ],
                },
                e,
              );
            },
          ),
        });
}
export {
  ee as A,
  ve as B,
  F as C,
  _e as D,
  be as E,
  P as F,
  j as G,
  k as H,
  ge as I,
  N as L,
  ue as M,
  pe as N,
  ae as O,
  Se as P,
  de as R,
  I as S,
  Ae as T,
  ie as U,
  A as V,
  oe as W,
  pt as _,
  Yt as a,
  R as b,
  Bt as c,
  Lt as d,
  Ft as f,
  W as g,
  Pt as h,
  $t as i,
  ye as j,
  le as k,
  zt as l,
  Vt as m,
  cn as n,
  Jt as o,
  Ht as p,
  en as r,
  Kt as s,
  dn as t,
  Rt as u,
  gt as v,
  L as w,
  je as x,
  V as y,
  xe as z,
};
