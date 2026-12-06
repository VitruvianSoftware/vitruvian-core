import {
  A as e,
  B as t,
  E as n,
  G as r,
  I as i,
  J as a,
  Q as o,
  St as s,
  U as c,
  Y as l,
  _ as u,
  _t as d,
  bt as f,
  c as p,
  dt as m,
  f as h,
  ft as g,
  gt as _,
  ht as v,
  k as y,
  l as ee,
  lt as b,
  m as x,
  n as S,
  pt as C,
  s as w,
  t as te,
  u as ne,
  ut as T,
  vt as E,
  x as D,
  xt as O,
  y as k,
  yt as A,
} from "./logo-B2I3bpik.js";
import {
  A as j,
  B as M,
  C as N,
  D as re,
  E as ie,
  F as P,
  G as ae,
  H as F,
  I,
  L as oe,
  M as L,
  N as R,
  O as z,
  P as se,
  R as B,
  S as V,
  T as H,
  U,
  V as W,
  W as G,
  _ as ce,
  a as le,
  d as ue,
  f as de,
  g as fe,
  h as pe,
  j as me,
  k as he,
  l as ge,
  m as _e,
  n as ve,
  o as ye,
  p as be,
  s as xe,
  t as Se,
  v as Ce,
  w as K,
  x as we,
  y as q,
  z as Te,
} from "./AgentHooks-C-CQ3WFL.js";
import { a as Ee, i as De, n as Oe, r as ke } from "./Deck-JaL4zWtS.js";
var Ae = [
  [`light`, `setup.check_light`, `setup.check_light_hint`],
  [`balanced`, `setup.check_balanced`, `setup.check_balanced_hint`],
  [`fast`, `setup.check_fast`, `setup.check_fast_hint`],
];
function je() {
  let e = y.value?.checks ?? `balanced`;
  return T(`div`, {
    class: `field`,
    children: [
      T(`span`, { class: `label`, children: C(`setup.check_speed`) }),
      T(`div`, {
        class: `segmented`,
        role: `radiogroup`,
        "aria-label": C(`setup.check_speed`),
        children: Ae.map(([t, n]) =>
          T(
            `button`,
            {
              type: `button`,
              role: `radio`,
              "aria-checked": e === t,
              class: e === t ? `on` : ``,
              onClick: () =>
                P((e) => {
                  t === `balanced` ? delete e.checks : (e.checks = t);
                }),
              children: C(n),
            },
            t,
          ),
        ),
      }),
      T(`span`, { class: `hint`, children: C(Ae.find(([t]) => t === e)[2]) }),
    ],
  });
}
function Me({ part: e }) {
  let [t, n] = A(null),
    [i, a] = A(null),
    [o, s] = A(``),
    [c, l] = A(null),
    [u, d] = A(!1),
    f = xe(3e3);
  if (
    (v(() => {
      (de().then((e) => {
        (n(e), s(String(e.settings.port)));
      }),
        ue().then(a));
    }, []),
    v(() => {
      if (!t || o === String(t.running.port)) return l(null);
      let e = setTimeout(
        () => void ge(Number(o) || 0).then((e) => l(e.free)),
        300,
      );
      return () => clearTimeout(e);
    }, [o, t]),
    !t)
  )
    return null;
  let p = t.settings,
    m = async (e) => {
      try {
        return (n(await _e(e)), !0);
      } catch (e) {
        return (r(e.message), !1);
      }
    },
    h = async () => {
      d(!0);
      try {
        (await m({ port: Number(o) })) && (await be(`/edit`));
      } catch (e) {
        r(e.message);
      } finally {
        d(!1);
      }
    },
    g = Number(o) !== p.port || t.restart,
    _ = C(`setup.automatic_ip`, { ip: i?.detected ?? t.running.pc_ip });
  return e === `general`
    ? T(`div`, {
        class: `fields conn`,
        children: [
          T(`div`, {
            class: `field`,
            children: [
              T(`span`, { class: `label`, children: C(`setup.language`) }),
              T(N, {
                label: C(`setup.language`),
                value: p.language,
                options: [
                  {
                    value: `auto`,
                    label: C(`setup.same_as_the_system_lang`, {
                      lang: t.languages[t.system_language] ?? t.system_language,
                    }),
                  },
                  ...Object.entries(t.languages).map(([e, t]) => ({
                    value: e,
                    label: t,
                  })),
                ],
                onChange: (e) => void m({ language: e }),
              }),
            ],
          }),
          T(`div`, {
            class: `field`,
            children: [
              T(`span`, {
                class: `label`,
                children: C(`setup.screen_keyboard`),
              }),
              T(N, {
                label: C(`setup.screen_keyboard`),
                value: p.keyboard,
                options: [
                  { value: `auto`, label: C(`setup.keyboard_auto`) },
                  {
                    value: `azerty`,
                    label: `AZERTY`,
                    hint: C(`setup.keyboard_french`),
                  },
                  {
                    value: `qwerty`,
                    label: `QWERTY`,
                    hint: C(`setup.keyboard_english`),
                  },
                  {
                    value: `qwertz`,
                    label: `QWERTZ`,
                    hint: C(`setup.keyboard_german`),
                  },
                ],
                onChange: (e) => void m({ keyboard: e }),
              }),
              T(`span`, {
                class: `hint`,
                children: C(`setup.screen_keyboard_hint`),
              }),
            ],
          }),
          T(je, {}),
          t.managed &&
            T(`div`, {
              class: `field inline`,
              children: [
                T(`span`, {
                  class: `label`,
                  children: C(`setup.start_dashhub_when_you_sign_in`),
                }),
                T(K, {
                  checked: p.autostart,
                  label: C(`setup.start_dashhub_when_you_sign_in`),
                  onChange: (e) => void m({ autostart: e }),
                }),
              ],
            }),
          T(`div`, {
            class: `row end`,
            children: T(`a`, {
              class: `btn ghost`,
              href: `/setup?step=apps`,
              children: C(`setup.run_setup_again`),
            }),
          }),
        ],
      })
    : e === `access`
      ? T(`div`, {
          class: `fields conn`,
          children: [
            T(`span`, {
              class: `hint`,
              children: C(`access.only_devices_you_allow`),
            }),
            T(ye, { view: t, detected: i?.detected }),
            T(le, { settings: p, live: f, onSave: m }),
          ],
        })
      : T(`div`, {
          class: `fields conn`,
          children: [
            T(`div`, {
              class: `field`,
              children: [
                T(`span`, {
                  class: `label`,
                  children: C(`setup.cast_screens`),
                }),
                T(`span`, {
                  class: `hint`,
                  children: C(`setup.each_screen_can_follow_the_pc`),
                }),
                T(ve, { settings: p, onSave: m }),
              ],
            }),
            T(`div`, {
              class: `field`,
              children: [
                T(`span`, {
                  class: `label`,
                  children: C(`setup.this_pcs_address`),
                }),
                T(N, {
                  label: C(`setup.this_pcs_address`),
                  value: p.pc_ip,
                  options: [
                    { value: `auto`, label: _ },
                    ...(i?.interfaces ?? []).map((e) => ({
                      value: e.ip,
                      label: e.ip,
                      hint: e.name,
                    })),
                  ],
                  onChange: (e) => void m({ pc_ip: e }),
                }),
              ],
            }),
            T(`div`, {
              class: `field`,
              children: [
                T(`label`, {
                  class: `label`,
                  for: `conn-port`,
                  children: C(`setup.port`),
                }),
                T(`div`, {
                  class: `row`,
                  children: [
                    T(`input`, {
                      id: `conn-port`,
                      inputMode: `numeric`,
                      value: o,
                      onInput: (e) =>
                        s(e.currentTarget.value.replace(/\D/g, ``)),
                    }),
                    T(`button`, {
                      type: `button`,
                      class: `btn`,
                      onClick: () =>
                        void ge(`random`).then((e) => s(String(e.port))),
                      children: [
                        T(b, { name: `star`, size: 16 }),
                        C(`setup.random`),
                      ],
                    }),
                  ],
                }),
                c === !1 &&
                  T(`span`, {
                    class: `hint warn`,
                    children: C(`setup.another_app_already_uses_this_port_2`),
                  }),
              ],
            }),
            T(`div`, {
              class: `row end`,
              children: T(`button`, {
                type: `button`,
                class: `btn primary`,
                disabled: u || c === !1,
                onClick: () => void h(),
                children: C(
                  u
                    ? `setup.restarting`
                    : g
                      ? `setup.save_and_restart`
                      : `setup.restart_the_server`,
                ),
              }),
            }),
          ],
        });
}
var Ne = {
  bad_name: `editor.market_error_bad_name`,
  builtin: `editor.market_error_builtin`,
  bad_archive: `editor.market_error_bad_archive`,
  not_an_extension: `editor.market_error_not_an_extension`,
  wrong_id: `editor.market_error_wrong_id`,
  too_big: `editor.market_error_too_big`,
  bad_source: `editor.market_error_bad_source`,
  bad_release: `editor.market_error_bad_release`,
  blocked: `editor.market_error_blocked`,
};
function Pe(e) {
  let t = e.trim(),
    n = t.match(/\/extensions\/([a-z][a-z0-9_]{1,39})(?:[/?#]|$)/);
  return n ? n[1] : t.toLowerCase();
}
var Fe = (e = 0) =>
  e.toLocaleString(void 0, { notation: e >= 1e4 ? `compact` : `standard` });
function Ie({ src: e, name: t, icon: n }) {
  let [r, i] = A(!1);
  return T(`span`, {
    class: `mk-logo`,
    "aria-hidden": `true`,
    children:
      e?.startsWith(`https://`) && !r
        ? T(`img`, {
            src: e,
            alt: ``,
            loading: `lazy`,
            referrerPolicy: `no-referrer`,
            onError: () => i(!0),
          })
        : n
          ? T(b, { name: n, size: 22 })
          : T(`span`, { children: t.trim()[0]?.toUpperCase() }),
  });
}
function Le({ icon: e, title: t, hint: n, children: r }) {
  return T(`div`, {
    class: `mk-empty`,
    role: `status`,
    children: [
      T(`span`, {
        class: `mk-empty-disc`,
        children: T(b, { name: e, size: 26 }),
      }),
      T(`p`, { class: `mk-empty-title`, children: t }),
      n && T(`p`, { class: `mk-empty-hint`, children: n }),
      r,
    ],
  });
}
function Re({ url: e }) {
  return T(`a`, {
    class: `btn ghost small mk-site`,
    href: e,
    target: `_blank`,
    rel: `noopener noreferrer`,
    children: [
      T(b, { name: `external`, size: 15 }),
      C(`editor.market_see_site`),
    ],
  });
}
function ze({ initial: e }) {
  let [t, n] = A(``),
    [i, a] = A(null),
    [o, s] = A(`idle`),
    [c, l] = A(``),
    [u, d] = A(``),
    [f, p] = A(null),
    [m, h] = A(!1),
    [g, _] = A(``),
    [y, ee] = A(``),
    [x, S] = A(null),
    [w, te] = A(``),
    [ne, D] = A(!1),
    k = E(null),
    j = () => {
      (h(!1),
        p(null),
        fetch(`/api/admin/market`)
          .then((e) => (e.ok ? e.json() : Promise.reject()))
          .then((e) => p(e.extensions))
          .catch(() => h(!0)));
    },
    M = async (e) => {
      let t = Pe(e);
      if (!t) return;
      (s(`loading`), _(t), l(``), a(null));
      let n = await fetch(`/api/admin/market/${encodeURIComponent(t)}`).catch(
        () => null,
      );
      if ((s(`idle`), _(``), !n?.ok))
        return l(
          C(
            n?.status === 404
              ? `editor.market_not_found`
              : `editor.market_offline`,
          ),
        );
      let r = await n.json();
      (a({ ...r, logo: r.logo ?? f?.find((e) => e.slug === r.slug)?.logo }),
        d((r.compatible ? r.latest : (r.recommended ?? r.latest))?.tag ?? ``));
    };
  v(() => {
    (e && M(e), j());
  }, []);
  let N = () => {
      (a(null), S(null), l(``), s(`idle`));
    },
    re = async (e, t, n = Ne) => {
      (s(`installing`), l(``));
      let r = await fetch(e, { method: `POST`, ...t }).catch(() => null),
        i = (await r?.json().catch(() => ({}))) ?? {};
      if (r?.ok) return (te(i.name ?? ``), s(`done`));
      (s(`idle`), l(C(n[i.error] ?? `editor.market_error_download_failed`)));
    },
    ie = () =>
      re(`/api/admin/market/install`, {
        headers: { "Content-Type": `application/json` },
        body: JSON.stringify({ slug: i.slug, tag: u }),
      }),
    P = () =>
      re(
        `/api/admin/market/manual`,
        x.body instanceof File
          ? { headers: { "Content-Type": `application/zip` }, body: x.body }
          : {
              headers: { "Content-Type": `application/json` },
              body: JSON.stringify({ url: x.body }),
            },
        { ...Ne, bad_source: `editor.market_error_https` },
      ),
    ae = (e) => {
      e && S({ label: e.name, body: e });
    },
    F = t.trim().toLowerCase(),
    I = (f ?? [])
      .filter((e) => !e.builtin)
      .filter(
        (e) =>
          !F ||
          `${e.title} ${e.slug} ${e.summary} ${e.author ?? ``} ${e.tags ?? ``}`
            .toLowerCase()
            .includes(F),
      ),
    oe = o === `loading` || o === `installing`,
    L = i?.releases.find((e) => e.tag === u),
    R = i?.installed_tag,
    z = i?.releases.findIndex((e) => e.tag === R) ?? -1,
    se = i?.releases.findIndex((e) => e.tag === u) ?? -1,
    B = i?.releases[z]?.version ?? R?.replace(/^v/, ``),
    H =
      !i?.installed && !R
        ? ``
        : R
          ? R === u
            ? `editor.market_installed_same`
            : z !== -1 && z < se
              ? `editor.market_installed_newer`
              : `editor.market_installed_older`
          : `editor.market_installed_already`,
    U =
      i && !i.compatible && i.latest
        ? [i.recommended, i.latest].filter(
            (e, t, n) => !!e && n.findIndex((t) => t?.tag === e.tag) === t,
          )
        : [],
    W = !!i && !i.builtin && !!i.latest && !i.blocked,
    G = T(`button`, {
      type: `button`,
      class: `btn primary`,
      onClick: () => be(`/edit`).catch((e) => r(e.message)),
      children: C(`editor.market_restart`),
    }),
    ce = T(`button`, {
      type: `button`,
      class: `btn ghost`,
      onClick: N,
      children: C(`editor.market_later`),
    });
  return T(`div`, {
    class: `ext-detail mk`,
    children: [
      T(`header`, {
        class: `ext-head`,
        children: [
          T(`span`, {
            class: `lib-key`,
            children: T(b, { name: `store`, size: 24 }),
          }),
          T(`div`, {
            class: `ext-title`,
            children: [
              T(`h3`, { children: C(`editor.market_get`) }),
              T(`p`, { children: C(`editor.market_trust`) }),
            ],
          }),
        ],
      }),
      T(`form`, {
        class: `mk-search`,
        role: `search`,
        onSubmit: (e) => {
          (e.preventDefault(), F && !I.length && M(t));
        },
        children: [
          T(b, { name: `search`, size: 18 }),
          T(`input`, {
            type: `search`,
            value: t,
            spellcheck: !1,
            autoComplete: `off`,
            "aria-label": C(`editor.market_find_label`),
            placeholder: C(`editor.market_find_label`),
            onInput: (e) => n(e.currentTarget.value),
          }),
        ],
      }),
      c &&
        !i &&
        !x &&
        T(`p`, { class: `hint warn`, role: `alert`, children: c }),
      T(`section`, {
        class: `mk-section`,
        "aria-busy": !f && !m,
        children: [
          T(`div`, {
            class: `mk-section-head`,
            children: [
              T(`h4`, {
                children: C(
                  F ? `editor.market_results` : `editor.market_popular`,
                ),
              }),
              !!I.length && T(`span`, { class: `count`, children: I.length }),
            ],
          }),
          m
            ? T(Le, {
                icon: `wifi-off`,
                title: C(`editor.market_offline_title`),
                hint: C(`editor.market_offline_hint`),
                children: T(`button`, {
                  type: `button`,
                  class: `btn`,
                  onClick: j,
                  children: [
                    T(b, { name: `refresh`, size: 16 }),
                    C(`editor.market_retry`),
                  ],
                }),
              })
            : f
              ? I.length
                ? T(`ul`, {
                    class: `mk-list`,
                    children: I.map((e) =>
                      T(
                        `li`,
                        {
                          class: `mk-row`,
                          children: [
                            T(Ie, { src: e.logo, name: e.title }),
                            T(`div`, {
                              class: `mk-main`,
                              children: [
                                T(`p`, {
                                  class: `mk-name`,
                                  children: [
                                    T(`strong`, { children: e.title }),
                                    e.author &&
                                      T(`span`, {
                                        class: `mk-by`,
                                        children: C(`editor.market_by`, {
                                          name: e.author,
                                        }),
                                      }),
                                  ],
                                }),
                                e.summary &&
                                  T(`p`, {
                                    class: `mk-sum`,
                                    children: e.summary,
                                  }),
                                T(`p`, {
                                  class: `mk-meta`,
                                  children: [
                                    T(`span`, {
                                      title: C(
                                        e.downloads === 1
                                          ? `editor.market_download_one`
                                          : `editor.market_downloads`,
                                        { n: Fe(e.downloads) },
                                      ),
                                      children: [
                                        T(b, { name: `download`, size: 14 }),
                                        Fe(e.downloads),
                                      ],
                                    }),
                                    !!e.likes &&
                                      T(`span`, {
                                        children: [
                                          T(b, { name: `heart`, size: 14 }),
                                          Fe(e.likes),
                                        ],
                                      }),
                                    e.installed &&
                                      T(`span`, {
                                        class: `mk-have`,
                                        children: [
                                          T(b, { name: `check`, size: 14 }),
                                          C(`editor.market_needs_installed`),
                                        ],
                                      }),
                                  ],
                                }),
                              ],
                            }),
                            T(`div`, {
                              class: `mk-acts`,
                              children: [
                                T(Re, { url: e.url }),
                                T(`button`, {
                                  type: `button`,
                                  class: `btn small`,
                                  disabled: oe,
                                  onClick: () => M(e.slug),
                                  "aria-label": `${C(`editor.market_install`)} ${e.title}`,
                                  children:
                                    g === e.slug
                                      ? C(`editor.market_loading`)
                                      : C(
                                          e.installed
                                            ? `editor.market_reinstall`
                                            : `editor.market_install`,
                                        ),
                                }),
                              ],
                            }),
                          ],
                        },
                        e.slug,
                      ),
                    ),
                  })
                : F
                  ? T(Le, {
                      icon: `search`,
                      title: C(`editor.market_no_match_title`, { q: t.trim() }),
                      hint: C(`editor.market_no_match_hint`),
                      children: T(`button`, {
                        type: `button`,
                        class: `btn`,
                        disabled: oe,
                        onClick: () => M(t),
                        children:
                          o === `loading`
                            ? C(`editor.market_loading`)
                            : C(`editor.market_look_up`, { q: Pe(t) }),
                      }),
                    })
                  : T(Le, {
                      icon: `puzzle`,
                      title: C(`editor.market_empty_title`),
                      hint: C(`editor.market_empty_hint`),
                    })
              : T(`ul`, {
                  class: `mk-list`,
                  "aria-hidden": `true`,
                  children: [0, 1, 2].map((e) =>
                    T(
                      `li`,
                      {
                        class: `mk-row mk-ghost`,
                        children: [
                          T(`span`, { class: `mk-logo` }),
                          T(`div`, {
                            class: `mk-main`,
                            children: [
                              T(`span`, { class: `mk-bar` }),
                              T(`span`, { class: `mk-bar short` }),
                            ],
                          }),
                        ],
                      },
                      e,
                    ),
                  ),
                }),
        ],
      }),
      T(`section`, {
        class: `mk-section mk-manual`,
        children: [
          T(`div`, {
            class: `mk-section-head`,
            children: T(`h4`, { children: C(`editor.market_manual`) }),
          }),
          T(`button`, {
            type: `button`,
            class: `mk-drop${ne ? ` on` : ``}`,
            onClick: () => k.current?.click(),
            onDragOver: (e) => {
              (e.preventDefault(), D(!0));
            },
            onDragLeave: () => D(!1),
            onDrop: (e) => {
              (e.preventDefault(), D(!1), ae(e.dataTransfer?.files[0]));
            },
            children: [
              T(b, { name: `file-zip`, size: 22 }),
              T(`span`, {
                class: `mk-drop-text`,
                children: [
                  T(`strong`, {
                    children: C(
                      ne ? `editor.market_drop_release` : `editor.market_drop`,
                    ),
                  }),
                  T(`span`, { children: C(`editor.market_manual_hint`) }),
                ],
              }),
            ],
          }),
          T(`input`, {
            ref: k,
            type: `file`,
            accept: `.zip,application/zip`,
            hidden: !0,
            onChange: (e) => {
              let t = e.currentTarget.files?.[0];
              ((e.currentTarget.value = ``), ae(t));
            },
          }),
          T(`form`, {
            class: `mk-link`,
            onSubmit: (e) => {
              (e.preventDefault(),
                y.trim() && S({ label: y.trim(), body: y.trim() }));
            },
            children: [
              T(`label`, {
                class: `field`,
                children: [
                  T(`span`, {
                    class: `label`,
                    children: C(`editor.market_manual_link`),
                  }),
                  T(`input`, {
                    type: `url`,
                    value: y,
                    spellcheck: !1,
                    autoComplete: `off`,
                    placeholder: `https://example.com/extension.zip`,
                    onInput: (e) => ee(e.currentTarget.value),
                  }),
                ],
              }),
              T(`button`, {
                type: `submit`,
                class: `btn`,
                disabled: !y.trim(),
                children: C(`editor.market_install`),
              }),
            ],
          }),
        ],
      }),
      x &&
        T(V, {
          title: C(`editor.market_manual_confirm`),
          onClose: N,
          footer:
            o === `done`
              ? T(O, { children: [ce, G] })
              : T(O, {
                  children: [
                    T(`button`, {
                      type: `button`,
                      class: `btn ghost`,
                      onClick: N,
                      children: C(`editor.market_cancel`),
                    }),
                    T(`button`, {
                      type: `button`,
                      class: `btn primary`,
                      disabled: o === `installing`,
                      onClick: P,
                      children: C(
                        o === `installing`
                          ? `editor.market_installing`
                          : `editor.market_install`,
                      ),
                    }),
                  ],
                }),
          children: T(`div`, {
            class: `mk-confirm`,
            children: [
              T(`div`, {
                class: `mk-confirm-head`,
                children: [
                  T(Ie, {
                    name: x.label,
                    icon: x.body instanceof File ? `file-zip` : `globe`,
                  }),
                  T(`div`, {
                    class: `mk-confirm-title`,
                    children: [
                      T(`strong`, { children: x.label }),
                      T(`span`, {
                        children:
                          x.body instanceof File
                            ? C(`editor.market_size`, {
                                n: (x.body.size / 1024).toLocaleString(void 0, {
                                  maximumFractionDigits: 0,
                                }),
                              })
                            : C(`editor.market_from_link`),
                      }),
                    ],
                  }),
                ],
              }),
              o === `done`
                ? T(`p`, {
                    class: `mk-done`,
                    role: `status`,
                    children: [
                      T(b, { name: `check`, size: 18 }),
                      C(`editor.market_done`, { name: w }),
                    ],
                  })
                : T(`p`, {
                    class: `mk-warn`,
                    children: [
                      T(b, { name: `alert`, size: 16 }),
                      C(`editor.market_manual_trust`),
                    ],
                  }),
              c && T(`p`, { class: `hint warn`, role: `alert`, children: c }),
            ],
          }),
        }),
      i &&
        T(V, {
          title: C(`editor.market_confirm`, { name: i.title }),
          onClose: N,
          footer:
            o === `done`
              ? T(O, { children: [ce, G] })
              : T(O, {
                  children: [
                    T(Re, { url: i.url }),
                    T(`span`, { class: `mk-foot-gap` }),
                    T(`button`, {
                      type: `button`,
                      class: `btn ghost`,
                      onClick: N,
                      children: C(W ? `editor.market_cancel` : `editor.close`),
                    }),
                    W &&
                      T(`button`, {
                        type: `button`,
                        class: `btn primary`,
                        disabled: !u || o === `installing`,
                        onClick: ie,
                        children: C(
                          o === `installing`
                            ? `editor.market_installing`
                            : H === `editor.market_installed_older`
                              ? `editor.market_update`
                              : H === `editor.market_installed_same`
                                ? `editor.market_reinstall`
                                : `editor.market_install`,
                        ),
                      }),
                  ],
                }),
          children: T(`div`, {
            class: `mk-confirm`,
            children: [
              T(`div`, {
                class: `mk-confirm-head`,
                children: [
                  T(Ie, { src: i.logo, name: i.title }),
                  T(`div`, {
                    class: `mk-confirm-title`,
                    children: [
                      T(`strong`, { children: i.title }),
                      T(`span`, {
                        children: C(`editor.market_by`, {
                          name: i.author.name,
                        }),
                      }),
                    ],
                  }),
                ],
              }),
              i.summary &&
                T(`p`, { class: `mk-confirm-sum`, children: i.summary }),
              i.notice &&
                T(`p`, {
                  class: i.notice.level === `info` ? `mk-note` : `mk-warn`,
                  role: `note`,
                  children: [
                    T(b, { name: `alert`, size: 16 }),
                    C(`editor.market_notice`, { text: i.notice.text }),
                  ],
                }),
              o === `done`
                ? T(`p`, {
                    class: `mk-done`,
                    role: `status`,
                    children: [
                      T(b, { name: `check`, size: 18 }),
                      C(`editor.market_done`, { name: i.title }),
                    ],
                  })
                : i.builtin
                  ? T(`p`, {
                      class: `mk-note`,
                      children: [
                        T(b, { name: `check`, size: 16 }),
                        C(`editor.market_builtin`),
                      ],
                    })
                  : i.latest
                    ? i.blocked
                      ? T(`p`, {
                          class: `mk-warn`,
                          role: `alert`,
                          children: [
                            T(b, { name: `alert`, size: 16 }),
                            C(`editor.market_blocked`),
                            i.blocked.reason ? ` ${i.blocked.reason}` : ``,
                          ],
                        })
                      : T(O, {
                          children: [
                            !i.compatible &&
                              T(`p`, {
                                class: `mk-warn`,
                                children: [
                                  T(b, { name: `alert`, size: 16 }),
                                  i.needs_update
                                    ? C(
                                        i.recommended
                                          ? `editor.market_needs_update`
                                          : `editor.market_needs_update_only`,
                                        {
                                          version: i.latest.version,
                                          dashhub: i.latest.dashhub,
                                        },
                                      )
                                    : i.recommended
                                      ? C(`editor.market_warning`, {
                                          version: i.latest.version,
                                          dashhub: i.latest.dashhub,
                                          app: i.app_version,
                                        })
                                      : C(`editor.market_none_fits`, {
                                          app: i.app_version,
                                        }),
                                ],
                              }),
                            U.length > 1 &&
                              T(`div`, {
                                class: `segmented`,
                                role: `radiogroup`,
                                "aria-label": C(`editor.market_which_version`),
                                children: U.map((e) =>
                                  T(
                                    `button`,
                                    {
                                      type: `button`,
                                      role: `radio`,
                                      "aria-checked": u === e.tag,
                                      class: u === e.tag ? `on` : ``,
                                      onClick: () => d(e.tag),
                                      children: C(
                                        e.tag === i.recommended?.tag
                                          ? `editor.market_pick_fits`
                                          : `editor.market_pick_latest`,
                                        { version: e.version },
                                      ),
                                    },
                                    e.tag,
                                  ),
                                ),
                              }),
                            T(`dl`, {
                              class: `mk-facts`,
                              children: [
                                L &&
                                  T(`div`, {
                                    children: [
                                      T(`dt`, {
                                        children: C(`editor.market_version`),
                                      }),
                                      T(`dd`, { children: L.version }),
                                    ],
                                  }),
                                L &&
                                  T(`div`, {
                                    children: [
                                      T(`dt`, {
                                        children: C(`editor.market_built_for`),
                                      }),
                                      T(`dd`, {
                                        children: [`DashHub `, L.dashhub],
                                      }),
                                    ],
                                  }),
                                i.app_version &&
                                  T(`div`, {
                                    children: [
                                      T(`dt`, {
                                        children: C(`editor.market_yours`),
                                      }),
                                      T(`dd`, {
                                        children: [`DashHub `, i.app_version],
                                      }),
                                    ],
                                  }),
                              ],
                            }),
                            H &&
                              T(`p`, {
                                class: `hint`,
                                children: C(H, { version: B ?? `` }),
                              }),
                          ],
                        })
                    : T(`p`, {
                        class: `mk-note`,
                        children: C(`editor.market_no_release`),
                      }),
              !!i.dependencies?.length &&
                o !== `done` &&
                T(`div`, {
                  class: `mk-needs`,
                  children: [
                    T(`h4`, { children: C(`editor.market_needs`) }),
                    T(`ul`, {
                      children: i.dependencies.map((e) =>
                        e.kind === `extension`
                          ? T(
                              `li`,
                              {
                                children: [
                                  T(`span`, { children: e.title }),
                                  e.installed
                                    ? T(`span`, {
                                        class: `mk-have`,
                                        children: [
                                          T(b, { name: `check`, size: 14 }),
                                          C(`editor.market_needs_installed`),
                                        ],
                                      })
                                    : e.available
                                      ? T(`button`, {
                                          type: `button`,
                                          class: `btn small`,
                                          onClick: () => M(e.slug),
                                          children: C(
                                            `editor.market_needs_get`,
                                          ),
                                        })
                                      : T(`span`, {
                                          class: `hint warn`,
                                          children: C(
                                            `editor.market_needs_gone`,
                                          ),
                                        }),
                                ],
                              },
                              e.slug,
                            )
                          : T(
                              `li`,
                              {
                                children: [
                                  T(`span`, { children: e.name }),
                                  T(`a`, {
                                    class: `btn ghost small mk-site`,
                                    href: e.url,
                                    target: `_blank`,
                                    rel: `noopener noreferrer`,
                                    children: [
                                      T(b, { name: `external`, size: 15 }),
                                      C(`editor.market_needs_app`),
                                    ],
                                  }),
                                ],
                              },
                              e.url,
                            ),
                      ),
                    }),
                  ],
                }),
              c && T(`p`, { class: `hint warn`, role: `alert`, children: c }),
            ],
          }),
        }),
    ],
  });
}
var Be = (e, t) =>
  D(`PUT`, `/api/admin/plugin/${e}`, t).catch((e) => r(e.message));
function Ve({ p: e }) {
  let [t, n] = A(!1),
    [i, o] = A(!1),
    [s, c] = A(!1),
    l = (a.value.extension_updates ?? []).find((t) => t.slug === e.id),
    u = async (e, t) => {
      n(!0);
      try {
        await e();
      } catch {
        r(C(t));
      } finally {
        n(!1);
      }
    };
  return s
    ? T(`div`, {
        class: `ext-update`,
        children: [
          T(`p`, { role: `status`, children: C(`editor.ext_updates_done`) }),
          T(`button`, {
            type: `button`,
            class: `btn primary`,
            onClick: () => be(`/edit`).catch((e) => r(e.message)),
            children: C(`editor.market_restart`),
          }),
        ],
      })
    : l
      ? T(`div`, {
          class: `ext-update`,
          children: [
            T(`p`, {
              children: C(`editor.ext_update_available`, {
                version: l.to.version,
              }),
            }),
            T(`button`, {
              type: `button`,
              class: `btn primary`,
              disabled: t,
              onClick: () =>
                u(async () => {
                  (await D(`POST`, `/api/admin/market/install`, {
                    slug: e.id,
                    tag: l.to.tag,
                  }),
                    c(!0));
                }, `editor.ext_updates_failed_one`),
              children: C(
                t ? `editor.ext_updates_updating` : `editor.ext_update_install`,
              ),
            }),
            T(`p`, {
              class: `hint warn`,
              role: `note`,
              children: C(`editor.ext_updates_disclaimer`),
            }),
          ],
        })
      : T(`div`, {
          class: `ext-update`,
          children: [
            i &&
              T(`p`, {
                class: `hint`,
                role: `status`,
                children: C(`editor.ext_up_to_date`),
              }),
            T(`button`, {
              type: `button`,
              class: `btn`,
              disabled: t,
              onClick: () =>
                u(async () => {
                  (await D(`POST`, `/api/admin/market/updates`, { slug: e.id }),
                    o(!0));
                }, `editor.ext_check_failed`),
              children: C(
                t ? `editor.ext_checking` : `editor.ext_check_updates`,
              ),
            }),
          ],
        });
}
function He({ p: e }) {
  let [t, n] = A(e.config ?? {}),
    [i, a] = A(!1),
    { widgets: o, presets: s, actions: c, controls: l } = e.adds,
    u = [
      o && C(o > 1 ? `editor.n_widgets` : `editor.n_widget`, { n: o }),
      s &&
        C(s > 1 ? `editor.n_ready_made_items` : `editor.n_ready_made_item`, {
          n: s,
        }),
      c && C(c > 1 ? `editor.n_actions` : `editor.n_action`, { n: c }),
      l &&
        C(l > 1 ? `editor.n_slider_settings` : `editor.n_slider_setting`, {
          n: l,
        }),
    ].filter(Boolean);
  return T(`div`, {
    class: `ext-detail`,
    children: [
      T(`header`, {
        class: `ext-head`,
        children: [
          T(`span`, {
            class: `lib-key`,
            children: T(b, { name: e.icon, size: 24 }),
          }),
          T(`div`, {
            class: `ext-title`,
            children: [
              T(`h3`, {
                children: [
                  e.name,
                  e.version &&
                    T(`span`, {
                      class: `ext-version`,
                      children: [`v`, e.version.replace(/^v/, ``)],
                    }),
                ],
              }),
              T(`p`, { children: e.description }),
            ],
          }),
          e.builtin
            ? T(`span`, { class: `tag`, children: C(`editor.always_on`) })
            : T(K, {
                checked: e.enabled,
                label: C(`editor.turn_on_name`, { name: e.name }),
                onChange: (t) => Be(e.id, { enabled: t }),
              }),
        ],
      }),
      e.version && T(Ve, { p: e }, e.id),
      e.enabled
        ? e.status && T(`p`, { class: `plugin-status`, children: e.status })
        : T(`div`, {
            class: `plugin-off`,
            children: [
              T(`p`, {
                children: u.length
                  ? C(`editor.off_its_items_stay_hidden`)
                  : C(`editor.off_it_does_nothing`),
              }),
              T(`button`, {
                type: `button`,
                class: `btn primary`,
                onClick: () => Be(e.id, { enabled: !0 }),
                children: C(`editor.turn_on`),
              }),
            ],
          }),
      T(`section`, {
        class: e.enabled ? void 0 : `ext-off`,
        children: [
          T(`h4`, { children: C(`editor.what_it_adds`) }),
          u.length
            ? T(`span`, {
                class: `chips`,
                children: u.map((e) =>
                  T(`span`, { class: `chip static`, children: e }, e),
                ),
              })
            : T(`p`, {
                class: `hint`,
                children: C(`editor.nothing_to_add_to_a_page`),
              }),
        ],
      }),
      T(`section`, {
        children: [
          T(`h4`, { children: C(`editor.settings`) }),
          e.settings?.length
            ? T(O, {
                children: [
                  T(q, {
                    fields: e.settings,
                    values: t,
                    onChange: (e) => {
                      (n({ ...t, ...e }), a(!0));
                    },
                  }),
                  e.secrets_set?.length
                    ? T(`span`, {
                        class: `hint`,
                        children: C(`editor.a_secret_is_already_saved_its`),
                      })
                    : null,
                  T(`div`, {
                    class: `row end`,
                    children: T(`button`, {
                      type: `button`,
                      class: `btn primary`,
                      disabled: !i,
                      onClick: async () => {
                        (await Be(e.id, { config: t }),
                          a(!1),
                          r(C(`editor.settings_saved`)));
                      },
                      children: C(`editor.save`),
                    }),
                  }),
                ],
              })
            : T(`p`, {
                class: `hint`,
                children: C(`editor.this_extension_has_no_settings`),
              }),
        ],
      }),
      e.credits?.length
        ? T(`section`, {
            children: [
              T(`h4`, { children: C(`editor.credits`) }),
              T(`p`, {
                class: `hint`,
                children: C(`editor.this_extension_uses_data_from`),
              }),
              T(`span`, {
                class: `chips`,
                children: e.credits.map((e) =>
                  T(
                    `a`,
                    {
                      class: `chip`,
                      href: e.url,
                      target: `_blank`,
                      rel: `noopener noreferrer`,
                      children: e.name,
                    },
                    e.url,
                  ),
                ),
              }),
            ],
          })
        : null,
      e.id === `agents` &&
        T(`section`, {
          children: [T(`h4`, { children: C(`hooks.agent_hooks`) }), T(Se, {})],
        }),
    ],
  });
}
var J = `@market`;
function Ue({ onClose: e, install: t }) {
  let [n, r] = A(
      t ? J : (c.value.find((e) => !e.builtin)?.id ?? c.value[0]?.id),
    ),
    i = n === J ? null : (c.value.find((e) => e.id === n) ?? c.value[0]);
  return T(V, {
    title: C(`editor.extensions`),
    wide: !0,
    onClose: e,
    children: T(`div`, {
      class: `ext`,
      children: [
        T(`ul`, {
          class: `ext-list`,
          role: `tablist`,
          "aria-label": C(`editor.extensions`),
          children: [
            c.value.map((e) =>
              T(
                `li`,
                {
                  children: T(`button`, {
                    type: `button`,
                    role: `tab`,
                    "aria-selected": e.id === i?.id,
                    class: `ext-row${e.id === i?.id ? ` on` : ``}${e.enabled ? `` : ` off`}`,
                    onClick: () => r(e.id),
                    children: [
                      T(b, { name: e.icon, size: 18 }),
                      T(`span`, { class: `ext-name`, children: e.name }),
                      !e.enabled &&
                        T(`span`, {
                          class: `tag`,
                          children: C(`editor.off_2`),
                        }),
                    ],
                  }),
                },
                e.id,
              ),
            ),
            T(`li`, {
              children: T(`button`, {
                type: `button`,
                role: `tab`,
                "aria-selected": n === J,
                class: `ext-row${n === J ? ` on` : ``}`,
                onClick: () => r(J),
                children: [
                  T(b, { name: `download`, size: 18 }),
                  T(`span`, {
                    class: `ext-name`,
                    children: C(`editor.market_get`),
                  }),
                ],
              }),
            }),
          ],
        }),
        n === J
          ? T(ze, { initial: t })
          : i && T(He, { p: i }, `${i.id}-${JSON.stringify(i.config)}`),
      ],
    }),
  });
}
function We({ p: e }) {
  let t = (e.settings ?? []).filter((e) => e.quick),
    [n, r] = A(e.config ?? {}),
    i = E(0);
  v(() => () => clearTimeout(i.current), []);
  let a = JSON.stringify(e.config ?? {});
  return (
    v(() => r(JSON.parse(a)), [a]),
    t.length
      ? T(q, {
          fields: t,
          values: n,
          onChange: (t) => {
            let a = { ...n, ...t };
            (r(a),
              clearTimeout(i.current),
              (i.current = window.setTimeout(
                () => Be(e.id, { config: a }),
                400,
              )));
          },
        })
      : null
  );
}
var Ge = (e) => (e / 2).toLocaleString(g());
function Ke(e, t) {
  return [
    ...e.widgets.map((e) => ({
      key: e.type,
      label: e.label,
      icon: e.icon,
      hint: C(`editor.widget_w_h`, { w: Ge(e.w), h: Ge(e.h) }),
      base: I(e.type),
      from: t,
    })),
    ...(e.presets ?? []).map((n) => ({
      key: `${e.id}:${n.kind}:${n.label}`,
      label: n.label,
      icon: n.icon,
      hint:
        n.kind === `slider`
          ? C(`editor.slider`)
          : n.kind === `widget`
            ? C(`editor.widget`)
            : C(`editor.button`),
      base: n.widget,
      from: t,
    })),
  ];
}
function qe() {
  return f(() => {
    let e = C(`editor.essentials`),
      t = {
        id: `core`,
        name: e,
        icon: `grid`,
        items: p.flatMap((t) => {
          let n = {
            key: t.type,
            label: C(t.label),
            icon: t.icon,
            hint: `${Ge(t.w)} × ${Ge(t.h)}`,
            base: I(t.type),
            from: e,
          };
          return [
            n,
            ...(t.type === `clock`
              ? t.fields.find((e) => e.key === `design`).choices.slice(1)
              : []
            ).map(([e, t]) => ({
              ...n,
              key: `clock:${e}`,
              label: `${n.label} (${C(t).split(`:`)[0].toLowerCase()})`,
              base: { ...n.base, design: e },
            })),
          ];
        }),
      },
      n = new Map();
    for (let e of c.value)
      e.enabled && n.set(e.category, [...(n.get(e.category) ?? []), e]);
    return [
      t,
      ...[...n]
        .map(([e, t]) => {
          let n = t.find((t) => t.id === e) ?? t[0],
            [r, i] =
              e === `windows`
                ? [C(`editor.computer`), `monitor`]
                : [n.name, n.icon];
          return { id: e, name: r, icon: i, items: t.flatMap((e) => Ke(e, r)) };
        })
        .filter((e) => e.items.length),
    ];
  }, [c.value, m.value]);
}
function Je(e) {
  try {
    let t = JSON.parse(localStorage.getItem(e) ?? `[]`);
    return Array.isArray(t) ? t : [];
  } catch {
    return [];
  }
}
function Ye(e) {
  let [t, n] = A(() => Je(e));
  return [
    t,
    (t) => {
      (localStorage.setItem(e, JSON.stringify(t)), n(t));
    },
  ];
}
function Xe(e, t, n, r) {
  if (e.button !== 0) return;
  let i = { x: e.clientX, y: e.clientY },
    { w: a, h: o } = t.base;
  r.current = !1;
  let s = (e) => {
      (!r.current && Math.hypot(e.clientX - i.x, e.clientY - i.y) < 6) ||
        ((r.current = !0),
        (z.value = {
          label: t.label,
          icon: t.icon,
          w: a,
          h: o,
          add: n,
          x: e.clientX,
          y: e.clientY,
        }));
    },
    c = (e) => {
      if (
        (window.removeEventListener(`pointermove`, s),
        window.removeEventListener(`pointerup`, c),
        window.removeEventListener(`pointercancel`, c),
        !z.value)
      )
        return;
      z.value = null;
      let t =
        e.type === `pointerup` ? G.find?.(e.clientX, e.clientY, a, o) : null;
      t && n({ x: t.x, y: t.y });
    };
  (window.addEventListener(`pointermove`, s),
    window.addEventListener(`pointerup`, c),
    window.addEventListener(`pointercancel`, c));
}
function Ze({ w: e, h: t, icon: n }) {
  let r = 30 / Math.max(e, t),
    i = Math.max(8, e * r),
    a = Math.max(8, t * r),
    o = Math.min(16, Math.min(i, a) - 4);
  return T(`span`, {
    class: `lib-thumb`,
    "aria-hidden": `true`,
    children: T(`span`, {
      style: { width: `${i}px`, height: `${a}px` },
      children: o >= 9 && T(b, { name: n, size: o }),
    }),
  });
}
var Qe = { w: 940, h: 576, gap: 8 },
  $e = (e, t, n) => ((e - (t - 1) * Qe.gap) / t) * n + (n - 1) * Qe.gap,
  et = { w: 280, h: 220 },
  tt = new Set([`web`]);
function nt({ item: e, top: t, left: n }) {
  let r = he(),
    i = { id: `peek-${e.key}`, x: 0, y: 0, ...e.base },
    a = $e(Qe.w, (r?.cols ?? 8) * 2, i.w),
    o = $e(Qe.h, (r?.rows ?? 5) * 2, i.h),
    s = Math.min(1, et.w / a, et.h / o),
    c = tt.has(i.type) ? null : x(i.type),
    l = Math.max(12, Math.min(t, innerHeight - o * s - 92)),
    u = Math.max(12, Math.min(n, innerWidth - a * s - 36));
  return T(`div`, {
    class: `lib-peek`,
    style: { top: `${l}px`, left: `${u}px` },
    "aria-hidden": `true`,
    inert: !0,
    children: [
      T(`div`, {
        class: `lib-peek-frame${c ? `` : ` blank`}`,
        style: { width: `${a * s}px`, height: `${o * s}px` },
        children: [
          T(`div`, {
            class: `tile lib-peek-tile`,
            style: {
              width: `${a}px`,
              height: `${o}px`,
              transform: `scale(${s})`,
              ...De(i),
            },
            children: c && T(c, { w: i }),
          }),
          T(`span`, {
            class: `lib-peek-ph`,
            children: [
              T(b, { name: e.icon, size: Math.min(36, o * s * 0.4) }),
              T(`i`, {}),
              T(`i`, {}),
            ],
          }),
        ],
      }),
      T(`span`, { class: `lib-peek-name`, children: e.label }),
      T(`span`, { class: `lib-hint`, children: [e.from, ` · `, e.hint] }),
    ],
  });
}
function rt() {
  let e = qe(),
    [t, n] = A(``),
    [r, i] = A(`core`),
    [a, o] = Ye(`dashhub.library.favorites`),
    [s, c] = Ye(`dashhub.library.recent`),
    [l, u] = A(null),
    d = E(null),
    f = E(0),
    p = E(!1),
    m = t.trim().toLowerCase(),
    h = new Map(e.flatMap((e) => e.items.map((e) => [e.key, e]))),
    g = (e) => e.map((e) => h.get(e)).filter((e) => !!e),
    _ = [
      {
        id: `favorites`,
        name: C(`editor.favorites`),
        icon: `star`,
        items: g(a),
        mixed: !0,
      },
      {
        id: `recent`,
        name: C(`editor.recent`),
        icon: `clock`,
        items: g(s),
        mixed: !0,
      },
    ].filter((e) => e.items.length),
    v = [..._, ...e],
    y = v.find((e) => e.id === r) ?? e[0],
    ee = m
      ? e
          .map((e) => ({
            ...e,
            items: e.items.filter((t) =>
              `${t.label} ${e.name} ${t.hint}`.toLowerCase().includes(m),
            ),
          }))
          .filter((e) => e.items.length)
      : [],
    x = (e, t) => {
      (re(e.base, t), c([e.key, ...s.filter((t) => t !== e.key)].slice(0, 8)));
    },
    S = (e) => o(a.includes(e) ? a.filter((t) => t !== e) : [...a, e]),
    w = (e, t) => {
      clearTimeout(f.current);
      let n = t?.getBoundingClientRect().top ?? 0,
        r = (d.current?.getBoundingClientRect().right ?? 0) + 10;
      f.current = window.setTimeout(
        () => u(e && { item: e, top: n, left: r }),
        e ? (l ? 0 : 220) : 120,
      );
    },
    te = (e) =>
      T(`ul`, {
        class: `lib-rows`,
        children: e.items.map((t) => {
          let n = a.includes(t.key),
            r = C(
              n
                ? `editor.remove_name_from_favorites`
                : `editor.add_name_to_favorites`,
              { name: t.label },
            );
          return T(
            `li`,
            {
              class: `lib-row`,
              children: [
                T(`button`, {
                  type: `button`,
                  class: `lib-add`,
                  title: C(`editor.add_name_to_the_page`, { name: t.label }),
                  onPointerDown: (e) => Xe(e, t, (e) => x(t, e), p),
                  onClick: () => (p.current ? (p.current = !1) : x(t)),
                  onPointerEnter: (e) =>
                    e.pointerType === `mouse` && w(t, e.currentTarget),
                  onPointerLeave: () => w(null),
                  onFocus: (e) =>
                    e.currentTarget.matches(`:focus-visible`) &&
                    w(t, e.currentTarget),
                  onBlur: () => w(null),
                  children: [
                    T(Ze, { w: t.base.w, h: t.base.h, icon: t.icon }),
                    T(`span`, {
                      class: `lib-text`,
                      children: [
                        T(`span`, { children: t.label }),
                        T(`span`, {
                          class: `lib-hint`,
                          children: e.mixed ? `${t.from} · ${t.hint}` : t.hint,
                        }),
                      ],
                    }),
                  ],
                }),
                T(`button`, {
                  type: `button`,
                  class: `lib-star${n ? ` on` : ``}`,
                  "aria-pressed": n,
                  "aria-label": r,
                  title: r,
                  onClick: () => S(t.key),
                  children: T(b, { name: `star`, size: 16 }),
                }),
              ],
            },
            t.key,
          );
        }),
      });
  return T(`aside`, {
    class: `ed-left`,
    ref: d,
    "aria-label": C(`editor.library`),
    children: [
      T(`div`, {
        class: `lib-head`,
        children: [
          T(`h2`, { children: C(`editor.library`) }),
          T(`input`, {
            class: `search`,
            type: `search`,
            placeholder: C(`editor.search_buttons_and_widgets`),
            "aria-label": C(`editor.search_the_library`),
            value: t,
            onInput: (e) => n(e.currentTarget.value),
          }),
        ],
      }),
      z.value &&
        T(`div`, {
          class: `lib-carry`,
          style: { left: `${z.value.x}px`, top: `${z.value.y}px` },
          "aria-hidden": `true`,
          children: [T(b, { name: z.value.icon, size: 18 }), z.value.label],
        }),
      T(`div`, {
        class: `lib-body`,
        children: [
          T(`nav`, {
            class: `lib-cats${m ? ` searching` : ``}`,
            "aria-label": C(`editor.extensions`),
            children: v.map((e, t) => {
              let r = !m && e.id === y.id;
              return T(
                `button`,
                {
                  type: `button`,
                  class: `lib-cat${r ? ` on` : ``}${_.length && t === _.length ? ` split` : ``}`,
                  "aria-current": r ? `true` : void 0,
                  title: e.name,
                  onClick: () => {
                    (n(``), i(e.id));
                  },
                  children: [
                    T(b, { name: e.icon, size: 18 }),
                    T(`span`, { children: e.name }),
                  ],
                },
                e.id,
              );
            }),
          }),
          T(`div`, {
            class: `lib-items`,
            onScroll: () => w(null),
            children: m
              ? ee.length
                ? ee.map((e) =>
                    T(
                      `section`,
                      {
                        children: [
                          T(`h3`, {
                            children: [
                              e.name,
                              T(`span`, {
                                class: `count`,
                                children: e.items.length,
                              }),
                            ],
                          }),
                          te(e),
                        ],
                      },
                      e.id,
                    ),
                  )
                : T(`p`, {
                    class: `empty`,
                    children: C(`editor.nothing_matches_query`, { query: t }),
                  })
              : T(
                  `section`,
                  {
                    children: [
                      T(`h3`, {
                        children: [
                          y.name,
                          T(`span`, {
                            class: `count`,
                            children: y.items.length,
                          }),
                        ],
                      }),
                      te(y),
                    ],
                  },
                  y.id,
                ),
          }),
        ],
      }),
      l && !z.value && T(nt, { ...l }),
    ],
  });
}
var it = () => y.value?.profiles ?? [],
  at = (e) => P((t) => (t.profiles = e));
async function ot(e) {
  let t = await D(`GET`, `/api/admin/export${e ? `?profile=${e}` : ``}`),
    n = JSON.stringify(t, null, 1),
    i = `dashhub-${
      String(t.profile.name)
        .toLowerCase()
        .replace(/[^\p{L}\p{N}]+/gu, `-`)
        .replace(/^-|-$/g, ``) || `profile`
    }.json`,
    a = Object.assign(document.createElement(`a`), {
      href: URL.createObjectURL(new Blob([n], { type: `application/json` })),
      download: i,
    });
  (a.click(),
    setTimeout(() => URL.revokeObjectURL(a.href), 1e3),
    await navigator.clipboard?.writeText(n).catch(() => {}),
    r(C(`profiles.exported_name`, { name: i })));
}
function* Y(e) {
  for (let t of e ?? [])
    if (t && typeof t == `object`) {
      yield t;
      for (let e of [`then`, `else`, `actions`]) yield* Y(t[e]);
      for (let e of t.branches ?? []) yield* Y(e?.then);
    }
}
function st(e, t) {
  let n = e.pages
      .filter((e) => t.pages.includes(e.id))
      .flatMap((e) => e.widgets),
    r = n.flatMap((e) => [
      ...Y(e.actions),
      ...Y(e.holdActions),
      ...Y(e.doubleActions),
    ]),
    i = new Set();
  for (let t = 0; t < r.length; t++) {
    let n = r[t],
      a =
        n.do === `flow.call` &&
        !i.has(n.sequence) &&
        e.sequences?.find((e) => e.id === n.sequence);
    a && (i.add(a.id), r.push(...Y(a.actions)));
  }
  return {
    widgets: n.filter((e) => e.review),
    actions: r.filter((e) => e.review),
  };
}
function ct({ p: e }) {
  let { widgets: t, actions: n } = st(y.value, e),
    r = [
      ...new Set([
        ...t.map(
          (e) => e.label || h().find((t) => t.type === e.type)?.label || e.type,
        ),
        ...n.map((e) => k.value.get(e.do)?.label ?? e.do),
      ]),
    ];
  return r.length
    ? T(`section`, {
        class: `prof-card prof-review`,
        role: `region`,
        "aria-label": C(`profiles.to_approve`),
        children: [
          T(`div`, {
            class: `prof-card-head`,
            children: [
              T(`h3`, {
                children: [
                  T(b, { name: `shield`, size: 16 }),
                  C(`profiles.to_approve`),
                ],
              }),
              T(`span`, {
                class: `hint`,
                children: C(`profiles.to_approve_hint`),
              }),
            ],
          }),
          T(`span`, {
            class: `chips`,
            children: r.map((e) =>
              T(`span`, { class: `chip`, children: e }, e),
            ),
          }),
          T(`div`, {
            class: `row`,
            children: T(`button`, {
              type: `button`,
              class: `btn primary small`,
              onClick: () =>
                P((t) => {
                  let n = t.profiles?.find((t) => t.id === e.id);
                  if (!n) return;
                  let r = st(t, n);
                  for (let e of r.widgets) delete e.review;
                  for (let e of r.actions) (delete e.off, delete e.review);
                  delete n.review;
                }),
              children: [
                T(b, { name: `check`, size: 14 }),
                C(`profiles.turn_them_on`),
              ],
            }),
          }),
        ],
      })
    : null;
}
var lt = (e) => c.value.find((t) => t.id === e)?.name ?? e,
  ut = [
    [`manual`, `profiles.trigger_manual`, `user`],
    [`foreground`, `profiles.trigger_foreground`, `window`],
    [`launch`, `profiles.trigger_launch`, `rocket`],
    [`fullscreen`, `profiles.trigger_fullscreen`, `monitor`],
    [`any`, `profiles.trigger_any`, `gamepad`],
  ],
  dt = {
    foreground: `profiles.trigger_foreground_hint`,
    fullscreen: `profiles.trigger_fullscreen_hint`,
    launch: `profiles.trigger_launch_hint`,
    manual: `profiles.trigger_manual_hint`,
    any: `profiles.trigger_any_hint`,
  },
  ft = (e) =>
    e.trigger !== `manual` && e.anyFullscreen
      ? `any`
      : (e.trigger ?? `foreground`);
function pt({ apps: e, onChange: t }) {
  return T(O, {
    children: [
      e.length > 0 &&
        T(`span`, {
          class: `chips`,
          children: e.map((n) =>
            T(
              `span`,
              {
                class: `chip on`,
                children: [
                  n,
                  T(`button`, {
                    type: `button`,
                    class: `chip-x`,
                    "aria-label": C(`profiles.remove_app`, { app: n }),
                    onClick: () => t(e.filter((e) => e !== n)),
                    children: T(b, { name: `x`, size: 12 }),
                  }),
                ],
              },
              n,
            ),
          ),
        }),
      T(q, {
        fields: [
          { key: `add`, label: C(`profiles.add_an_app`), kind: `process` },
        ],
        values: { add: `` },
        onChange: ({ add: n }) =>
          n && !e.some((e) => o(e) === o(n)) && t([...e, n]),
      }),
    ],
  });
}
function mt({ p: e, onChange: t, onRemove: n }) {
  let i = y.value.pages,
    [a, o] = A(!1),
    s = ft(e),
    c = d(),
    l = i.filter((t) => e.pages.includes(t.id)),
    u = (n) =>
      t({
        ...e,
        pages: e.pages.includes(n)
          ? e.pages.filter((e) => e !== n)
          : i
              .filter((t) => t.id === n || e.pages.includes(t.id))
              .map((e) => e.id),
      });
  return T(`div`, {
    class: `ext-detail prof-detail`,
    children: [
      T(`header`, {
        class: `prof-head`,
        children: [
          T(`input`, {
            class: `auto-name`,
            value: e.name,
            "aria-label": C(`profiles.profile_name`),
            onInput: (n) => t({ ...e, name: n.currentTarget.value }),
          }),
          T(`button`, {
            type: `button`,
            class: `btn small`,
            onClick: () => void ot(e.id).catch((e) => r(e.message)),
            children: [
              T(b, { name: `download`, size: 14 }),
              C(`profiles.export`),
            ],
          }),
          T(`button`, {
            type: `button`,
            class: `btn small danger`,
            onClick: () => (a ? n() : o(!0)),
            children: [
              T(b, { name: `trash`, size: 14 }),
              C(a ? `editor.confirm` : `profiles.delete_profile`),
            ],
          }),
        ],
      }),
      a &&
        T(`span`, {
          class: `hint prof-confirm`,
          children: C(`profiles.its_pages_stay_in_the_deck`),
        }),
      T(ct, { p: e }),
      T(`section`, {
        class: `prof-card`,
        children: [
          T(`div`, {
            class: `prof-card-head`,
            children: [
              T(`h3`, { children: C(`editor.pages`) }),
              T(`span`, {
                class: `hint`,
                children: e.pages.length
                  ? C(`profiles.screens_on_this_profile_show_n`, {
                      n: e.pages.length,
                    })
                  : C(`profiles.no_page_yet_screens_show_all`),
              }),
            ],
          }),
          T(`span`, {
            class: `chips`,
            children: i.map((t) =>
              T(
                `button`,
                {
                  type: `button`,
                  class: `chip${e.pages.includes(t.id) ? ` on` : ``}`,
                  "aria-pressed": e.pages.includes(t.id),
                  onClick: () => u(t.id),
                  children: [T(b, { name: t.icon, size: 14 }), t.name],
                },
                t.id,
              ),
            ),
          }),
          l.length > 1 &&
            T(`div`, {
              class: `prof-sub`,
              children: [
                T(`div`, {
                  class: `field inline`,
                  children: [
                    T(`label`, {
                      class: `label`,
                      for: c,
                      children: C(`profiles.default_page`),
                    }),
                    T(`select`, {
                      id: c,
                      class: `select-btn`,
                      name: `defaultPage`,
                      value: l.some((t) => t.id === e.defaultPage)
                        ? e.defaultPage
                        : l[0].id,
                      "aria-describedby": `${c}-hint`,
                      onChange: (n) =>
                        t({ ...e, defaultPage: n.currentTarget.value }),
                      children: l.map((e) =>
                        T(`option`, { value: e.id, children: e.name }, e.id),
                      ),
                    }),
                  ],
                }),
                T(`span`, {
                  class: `hint`,
                  id: `${c}-hint`,
                  children: C(`profiles.default_page_hint`),
                }),
              ],
            }),
        ],
      }),
      T(`section`, {
        class: `prof-card`,
        children: [
          T(`div`, {
            class: `prof-card-head`,
            children: T(`h3`, { children: C(`profiles.switch_mode`) }),
          }),
          T(`div`, {
            class: `prof-triggers`,
            role: `radiogroup`,
            "aria-label": C(`profiles.switch_mode`),
            children: ut.map(([n, r, i]) =>
              T(
                `button`,
                {
                  type: `button`,
                  role: `radio`,
                  "aria-checked": s === n,
                  class: `prof-trigger${s === n ? ` on` : ``}`,
                  onClick: () =>
                    t({
                      ...e,
                      trigger: n === `any` ? `fullscreen` : n,
                      anyFullscreen: n === `any`,
                    }),
                  children: [
                    T(b, { name: i, size: 18 }),
                    T(`span`, {
                      children: [
                        T(`strong`, { children: C(r) }),
                        T(`span`, { class: `hint`, children: C(dt[n]) }),
                      ],
                    }),
                  ],
                },
                n,
              ),
            ),
          }),
          s !== `manual` &&
            T(O, {
              children: [
                s === `any`
                  ? T(`div`, {
                      class: `prof-sub`,
                      children: [
                        T(`h4`, { children: C(`profiles.apps_left_out`) }),
                        T(pt, {
                          apps: e.exclude ?? [],
                          onChange: (n) => t({ ...e, exclude: n }),
                        }),
                        T(`span`, {
                          class: `hint`,
                          children: C(`profiles.apps_left_out_hint`),
                        }),
                      ],
                    })
                  : T(`div`, {
                      class: `prof-sub`,
                      children: [
                        T(`h4`, {
                          children: C(`profiles.apps_that_switch_to_it`),
                        }),
                        T(pt, {
                          apps: e.apps,
                          onChange: (n) => t({ ...e, apps: n }),
                        }),
                        T(`span`, {
                          class: `hint`,
                          children: C(`profiles.apps_hint`),
                        }),
                      ],
                    }),
                T(`div`, {
                  class: `prof-sub`,
                  children: [
                    T(`h4`, { children: C(`profiles.only_if`) }),
                    T(`span`, {
                      class: `hint`,
                      children: C(`profiles.only_if_hint`),
                    }),
                    e.only?.conds.length
                      ? T(fe, {
                          conds: e.only.conds,
                          join: e.only.join,
                          onChange: (n, r) =>
                            t({
                              ...e,
                              only: n.length ? { conds: n, join: r } : void 0,
                            }),
                        })
                      : T(`button`, {
                          type: `button`,
                          class: `btn dashed small prof-add`,
                          onClick: () =>
                            t({
                              ...e,
                              only: {
                                conds: [{ path: ``, op: `true` }],
                                join: `and`,
                              },
                            }),
                          children: [
                            T(b, { name: `plus`, size: 14 }),
                            C(`editor.condition`),
                          ],
                        }),
                  ],
                }),
              ],
            }),
        ],
      }),
      T(`section`, {
        class: `prof-card`,
        children: [
          T(`div`, {
            class: `prof-card-head`,
            children: T(`h3`, { children: C(`profiles.display`) }),
          }),
          T(q, {
            fields: [
              {
                key: `icon`,
                label: C(`editor.icon_in_the_side_rail`),
                kind: `icon`,
              },
            ],
            values: e,
            onChange: (n) => t({ ...e, ...n }),
          }),
          T(`div`, {
            class: `prof-sub`,
            children: [
              T(`div`, {
                class: `field inline`,
                children: [
                  T(`span`, {
                    class: `label`,
                    children: C(`profiles.hide_navigation`),
                  }),
                  T(K, {
                    checked: !!e.immersive,
                    label: C(`profiles.hide_navigation`),
                    onChange: (n) => t({ ...e, immersive: n }),
                  }),
                ],
              }),
              T(`span`, {
                class: `hint`,
                children: C(`profiles.hide_navigation_hint`),
              }),
            ],
          }),
        ],
      }),
    ],
  });
}
function ht({ file: e, preview: t, onDone: n, onCancel: i }) {
  let [a, o] = A(!1),
    s = async () => {
      o(!0);
      try {
        let t = await D(`POST`, `/api/admin/import`, e);
        ((y.value = t.deck), n(t.profile));
      } catch (e) {
        (r(e.message), o(!1));
      }
    },
    c = t.pages.reduce((e, t) => e + t.widgets, 0);
  return T(`div`, {
    class: `ext-detail auto-detail`,
    children: [
      T(`h3`, {
        class: `settings-title`,
        children: C(`profiles.import_name`, { name: t.name }),
      }),
      T(`p`, {
        class: `auto-when`,
        children: [
          C(`profiles.n_pages_n_items`, { pages: t.pages.length, items: c }),
          t.legacy ? ` · ${C(`profiles.older_deck_file`)}` : ``,
        ],
      }),
      T(`section`, {
        children: [
          T(`h4`, { children: C(`editor.pages`) }),
          T(`span`, {
            class: `chips`,
            children: t.pages.map((e, t) =>
              T(
                `span`,
                {
                  class: `chip`,
                  children: [e.name || C(`editor.page`), ` · `, e.widgets],
                },
                t,
              ),
            ),
          }),
          (t.sequences.length > 0 || t.automations > 0) &&
            T(`span`, {
              class: `hint`,
              children: C(`profiles.also_n_sequences_n_automations`, {
                s: t.sequences.length,
                a: t.automations,
              }),
            }),
        ],
      }),
      t.missing.length > 0 &&
        T(`section`, {
          children: [
            T(`h4`, { children: C(`profiles.missing_extensions`) }),
            T(`span`, {
              class: `chips`,
              children: t.missing.map((e) =>
                T(`span`, { class: `chip`, children: lt(e) }, e),
              ),
            }),
            T(`span`, {
              class: `hint warn`,
              children: C(`profiles.missing_hint`),
            }),
          ],
        }),
      t.review.length > 0 &&
        T(`section`, {
          children: [
            T(`h4`, { children: C(`profiles.switched_off_until_you_check`) }),
            T(`ul`, {
              class: `import-review`,
              children: t.review.map((e, t) =>
                T(
                  `li`,
                  {
                    children: [
                      T(b, { name: `alert`, size: 14 }),
                      T(`span`, {
                        children: [e.page, e.item].filter(Boolean).join(` · `),
                      }),
                      T(`code`, { dir: `ltr`, children: e.action }),
                    ],
                  },
                  t,
                ),
              ),
            }),
            T(`span`, { class: `hint`, children: C(`profiles.review_hint`) }),
          ],
        }),
      T(`div`, {
        class: `row end import-foot`,
        children: [
          T(`span`, {
            class: `hint`,
            children: C(`profiles.nothing_runs_during_the_import`),
          }),
          T(`button`, {
            type: `button`,
            class: `btn ghost`,
            disabled: a,
            onClick: i,
            children: C(`profiles.cancel`),
          }),
          T(`button`, {
            type: `button`,
            class: `btn primary`,
            disabled: a,
            onClick: () => void s(),
            children: [
              T(b, { name: `upload`, size: 14 }),
              C(`profiles.import_as_a_new_profile`),
            ],
          }),
        ],
      }),
    ],
  });
}
function gt({ onClose: e }) {
  let t = it(),
    [n, i] = A(t[0]?.id),
    [a, o] = A(null),
    s = E(null),
    c = t.find((e) => e.id === n) ?? t[0],
    l = (e) => at(t.map((t) => (t.id === e.id ? e : t))),
    u = () => {
      let e = {
        id: ae(),
        name: C(`profiles.new_profile`),
        icon: `layers`,
        pages: [],
        apps: [],
      };
      (at([...t, e]), i(e.id), o(null));
    },
    d = async (e) => {
      if (e)
        try {
          let t = JSON.parse(await e.text());
          o({
            file: t,
            preview: await D(`POST`, `/api/admin/import/preview`, t),
          });
        } catch (e) {
          r(
            e instanceof SyntaxError
              ? C(`profiles.this_file_isnt_valid_json`)
              : e.message,
          );
        } finally {
          s.current && (s.current.value = ``);
        }
    };
  return T(V, {
    title: C(`profiles.profiles`),
    wide: !0,
    onClose: e,
    children: T(`div`, {
      class: `ext prof`,
      children: [
        T(`div`, {
          class: `auto-side`,
          children: [
            T(`ul`, {
              class: `ext-list`,
              role: `tablist`,
              "aria-label": C(`profiles.profiles`),
              children: t.map((e) =>
                T(
                  `li`,
                  {
                    children: T(`button`, {
                      type: `button`,
                      role: `tab`,
                      "aria-selected": !a && e.id === c?.id,
                      class: `ext-row auto-row${!a && e.id === c?.id ? ` on` : ``}`,
                      onClick: () => {
                        (i(e.id), o(null));
                      },
                      children: [
                        T(b, { name: e.icon, size: 18 }),
                        T(`span`, {
                          class: `auto-row-text`,
                          children: [
                            T(`span`, {
                              class: `ext-name`,
                              children: e.name || C(`logic.untitled`),
                            }),
                            T(`span`, {
                              class: `auto-row-when`,
                              children:
                                ft(e) === `any` || ft(e) === `manual`
                                  ? C(ut.find(([t]) => t === ft(e))[1])
                                  : e.apps.length
                                    ? e.apps.join(`, `)
                                    : C(`profiles.n_pages`, {
                                        n: e.pages.length,
                                      }),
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
            T(`button`, {
              type: `button`,
              class: `btn dashed`,
              onClick: u,
              children: [
                T(b, { name: `plus`, size: 14 }),
                C(`profiles.new_profile`),
              ],
            }),
            T(`button`, {
              type: `button`,
              class: `btn`,
              onClick: () => s.current?.click(),
              children: [
                T(b, { name: `upload`, size: 14 }),
                C(`profiles.import`),
              ],
            }),
            T(`button`, {
              type: `button`,
              class: `btn ghost`,
              onClick: () => void ot().catch((e) => r(e.message)),
              children: [
                T(b, { name: `download`, size: 14 }),
                C(`profiles.export_every_page`),
              ],
            }),
            T(`input`, {
              ref: s,
              type: `file`,
              accept: `.json,application/json`,
              hidden: !0,
              onChange: (e) => void d(e.currentTarget.files?.[0]),
            }),
          ],
        }),
        a
          ? T(ht, {
              file: a.file,
              preview: a.preview,
              onCancel: () => o(null),
              onDone: (e) => {
                (o(null),
                  i(e),
                  r(C(`profiles.imported_check_the_switched_off`)));
              },
            })
          : c
            ? T(
                mt,
                {
                  p: c,
                  onChange: l,
                  onRemove: () => {
                    (at(t.filter((e) => e.id !== c.id)), i(void 0));
                  },
                },
                c.id,
              )
            : T(`div`, {
                class: `ext-detail auto-empty`,
                children: [
                  T(`span`, {
                    class: `es-icon`,
                    children: T(b, { name: `layers`, size: 26 }),
                  }),
                  T(`h3`, { children: C(`profiles.no_profile_yet`) }),
                  T(`p`, { children: C(`profiles.a_profile_groups_pages`) }),
                  T(`button`, {
                    type: `button`,
                    class: `btn primary`,
                    onClick: u,
                    children: [
                      T(b, { name: `plus`, size: 14 }),
                      C(`profiles.create_a_profile`),
                    ],
                  }),
                ],
              }),
      ],
    }),
  });
}
var _t = `/api/admin/updates`,
  vt = {
    unsupported: `updates.status_unsupported`,
    idle: `updates.status_idle`,
    checking: `updates.status_checking`,
    up_to_date: `updates.status_up_to_date`,
    available: `updates.status_available`,
    downloading: `updates.status_downloading`,
    ready: `updates.status_ready`,
    installing: `updates.status_installing`,
    error: `updates.status_error`,
  },
  yt = {
    sources: `updates.reason_sources`,
    development: `updates.reason_development`,
    unmanaged: `updates.reason_unmanaged`,
    config: `updates.reason_config`,
    starting: `updates.reason_starting`,
  };
function bt(e) {
  let t = e / 1024 ** 2;
  return new Intl.NumberFormat(g(), {
    style: `unit`,
    unit: `megabyte`,
    unitDisplay: `short`,
    maximumFractionDigits: 1,
  }).format(t);
}
function xt() {
  let [e, t] = A(null),
    [n, i] = A(!1);
  v(() => {
    let e = !0,
      n = 0,
      r = async () => {
        try {
          let n = await D(`GET`, _t);
          e && t(n);
        } catch {
          e && t(null);
        }
        e && (n = window.setTimeout(r, 1e3));
      };
    return (
      r(),
      () => {
        ((e = !1), window.clearTimeout(n));
      }
    );
  }, []);
  let a = async (e) => {
    i(!0);
    try {
      t(await D(`POST`, _t, e));
    } catch (e) {
      r(e.message);
    } finally {
      i(!1);
    }
  };
  if (!e) return null;
  let o = e.latest ?? ``,
    s = n || [`checking`, `downloading`, `installing`].includes(e.status),
    c = e.total ?? 0,
    l = Math.min(e.downloaded ?? 0, c),
    d = e.checked
      ? new Date(e.checked * 1e3).toLocaleString(g(), {
          dateStyle: `medium`,
          timeStyle: `short`,
        })
      : null,
    f = e.bundle === `deb` || e.bundle === `rpm`,
    p = e.status === `available` || e.status === `ready`,
    m = e.supported
      ? C(vt[e.status] ?? vt.error, { version: o })
      : C(yt[e.reason] ?? vt.unsupported),
    h = p ? ` offer` : e.status === `error` ? ` fail` : ``;
  return T(`div`, {
    class: `upd`,
    children: [
      T(`header`, {
        class: `upd-head`,
        children: [
          T(S, { size: 48, busy: s && e.status !== `installing` }),
          T(`div`, {
            class: `upd-title`,
            children: [
              T(`h4`, {
                children: C(`updates.heading`, { version: e.current || `—` }),
              }),
              T(`p`, { class: `upd-status${h}`, role: `status`, children: m }),
              e.supported &&
                d &&
                e.status !== `checking` &&
                T(`p`, {
                  class: `hint`,
                  children: C(`updates.last_check`, { time: d }),
                }),
            ],
          }),
          e.supported &&
            T(`div`, {
              class: `upd-actions`,
              children: [
                e.status !== `ready` &&
                  T(`button`, {
                    type: `button`,
                    class: p ? `btn ghost` : `btn`,
                    disabled: s,
                    onClick: () => void a({ action: `check` }),
                    children: [
                      T(b, { name: `refresh`, size: 16 }),
                      C(`updates.check`),
                    ],
                  }),
                p &&
                  T(`button`, {
                    type: `button`,
                    class: `btn primary`,
                    disabled: s,
                    onClick: () => void a({ action: `install` }),
                    children: [
                      T(b, { name: `download`, size: 16 }),
                      e.status === `ready`
                        ? C(`updates.restart`)
                        : C(`updates.update_now`),
                    ],
                  }),
              ],
            }),
        ],
      }),
      e.status === `downloading` &&
        c > 0 &&
        T(`div`, {
          class: `upd-progress`,
          children: [
            T(`div`, {
              class: `upd-bar`,
              role: `progressbar`,
              "aria-valuemin": 0,
              "aria-valuemax": c,
              "aria-valuenow": l,
              "aria-label": C(`updates.status_downloading`, { version: o }),
              children: T(`span`, { style: { width: `${(l / c) * 100}%` } }),
            }),
            T(`span`, {
              class: `hint`,
              children: C(`updates.progress`, { done: bt(l), total: bt(c) }),
            }),
          ],
        }),
      e.error &&
        T(`p`, { class: `hint warn`, role: `alert`, children: e.error }),
      f &&
        p &&
        T(`p`, { class: `hint`, children: C(`updates.admin_password`) }),
      e.supported &&
        e.notes &&
        (p || e.status === `downloading`) &&
        T(`section`, {
          class: `upd-notes`,
          "aria-labelledby": `upd-notes-title`,
          children: [
            T(`h4`, {
              id: `upd-notes-title`,
              children: C(`updates.notes_for`, { version: o }),
            }),
            T(u, { text: e.notes, links: !0 }),
          ],
        }),
      e.supported &&
        T(`div`, {
          class: `field inline upd-auto`,
          children: [
            T(`span`, { class: `label`, children: C(`updates.automatic`) }),
            T(K, {
              checked: !!e.automatic,
              label: C(`updates.automatic`),
              disabled: n,
              onChange: (e) => void a({ action: `automatic`, value: e }),
            }),
          ],
        }),
    ],
  });
}
var St = `dashhub-extension-updates-later`;
function Ct() {
  let e = a.value.extension_updates ?? [],
    t = e.map((e) => `${e.slug}@${e.to.tag}`).join(`,`),
    [n, i] = A(() => sessionStorage.getItem(St)),
    [o, s] = A(!1),
    [c, l] = A(null);
  if (!c && (!t || n === t)) return null;
  let u = () => {
    (sessionStorage.setItem(St, t), i(t), l(null));
  };
  return T(V, {
    title: C(`editor.ext_updates_title`),
    onClose: u,
    footer: c?.any
      ? T(`button`, {
          type: `button`,
          class: `btn primary`,
          onClick: () => be(`/edit`).catch((e) => r(e.message)),
          children: C(`editor.market_restart`),
        })
      : T(O, {
          children: [
            T(`button`, {
              type: `button`,
              class: `btn`,
              onClick: u,
              children: C(`editor.ext_updates_later`),
            }),
            !c &&
              T(`button`, {
                type: `button`,
                class: `btn primary`,
                disabled: o,
                onClick: async () => {
                  s(!0);
                  let t = [];
                  for (let n of e)
                    await D(`POST`, `/api/admin/market/install`, {
                      slug: n.slug,
                      tag: n.to.tag,
                    }).catch(() => t.push(n.title));
                  (s(!1), l({ failed: t, any: t.length < e.length }));
                },
                children: C(
                  o
                    ? `editor.ext_updates_updating`
                    : `editor.ext_updates_update_all`,
                ),
              }),
          ],
        }),
    children: c
      ? T(O, {
          children: [
            c.any &&
              T(`p`, {
                role: `status`,
                children: C(`editor.ext_updates_done`),
              }),
            c.failed.length > 0 &&
              T(`p`, {
                class: `hint warn`,
                role: `alert`,
                children: C(`editor.ext_updates_failed`, {
                  names: c.failed.join(`, `),
                }),
              }),
          ],
        })
      : T(O, {
          children: [
            T(`p`, { children: C(`editor.ext_updates_intro`) }),
            T(`ul`, {
              class: `ext-updates`,
              children: e.map((e) =>
                T(
                  `li`,
                  {
                    children: [
                      T(`strong`, { children: e.title }),
                      T(`span`, {
                        class: `hint`,
                        children: [
                          C(`editor.market_by`, { name: e.author?.name ?? `` }),
                          ` · `,
                          C(`editor.ext_updates_versions`, {
                            from: e.from.replace(/^v/, ``),
                            to: e.to.version,
                          }),
                        ],
                      }),
                      T(`a`, {
                        class: `hint`,
                        href: e.url,
                        target: `_blank`,
                        rel: `noopener noreferrer`,
                        children: C(`editor.market_view`),
                      }),
                    ],
                  },
                  e.slug,
                ),
              ),
            }),
            T(`p`, {
              class: `hint warn`,
              role: `note`,
              children: C(`editor.ext_updates_disclaimer`),
            }),
          ],
        }),
  });
}
var X = { w: 1024, h: 600 },
  wt = [
    [1, 4],
    [2, 2],
    [4, 2],
    [2, 4],
    [4, 4],
    [8, 4],
    [2, 6],
  ],
  Z = (e) => (e / 2).toLocaleString(g());
function Tt(e) {
  ((j.value = null), queueMicrotask(() => (j.value = e)));
}
var Et = {
  n: [0, 1, 0, 0],
  s: [0, 0, 0, 1],
  w: [1, 0, 0, 0],
  e: [0, 0, 1, 0],
  nw: [1, 1, 0, 0],
  ne: [0, 1, 1, 0],
  sw: [1, 0, 0, 1],
  se: [0, 0, 1, 1],
};
function Dt({ page: e }) {
  let n = E(null),
    i = E(null),
    [a, o] = A(1),
    [s, c] = A(null),
    l = E(null);
  _(() => {
    let e = n.current,
      t = () =>
        o(
          Math.min(
            1.25,
            (e.clientWidth - 56) / X.w,
            (e.clientHeight - 96) / X.h,
          ),
        );
    t();
    let r = new ResizeObserver(t);
    return (r.observe(e), () => r.disconnect());
  }, []);
  let u = (t, n, r, o) => {
    let s = i.current?.getBoundingClientRect();
    if (!s || t < s.left || t > s.right || n < s.top || n > s.bottom)
      return null;
    let c = (s.width + 8 * a) / (e.cols * 2),
      l = (s.height + 8 * a) / (e.rows * 2),
      u = Math.max(
        0,
        Math.min(Math.round((t - s.left) / c - r / 2), e.cols * 2 - r),
      ),
      d = Math.max(
        0,
        Math.min(Math.round((n - s.top) / l - o / 2), e.rows * 2 - o),
      );
    return { x: u, y: d, ok: R(e, { x: u, y: d, w: r, h: o }) };
  };
  ((G.find = u), v(() => () => void (G.find = null), []));
  let d = z.value,
    f = d && u(d.x, d.y, d.w, d.h),
    p = (t, n, o) => {
      (t.stopPropagation(),
        t.preventDefault(),
        (F.value = n.id),
        U(`right`, !0));
      let s = i.current.getBoundingClientRect(),
        u = (s.width + 8 * a) / (e.cols * 2),
        d = (s.height + 8 * a) / (e.rows * 2),
        f = { x: t.clientX, y: t.clientY },
        [p, m, h, g] = o ? Et[o] : [0, 0, 0, 0],
        _ = (t) => {
          let r = Math.round((t.clientX - f.x) / u),
            i = Math.round((t.clientY - f.y) / d),
            a = { x: n.x + r, y: n.y + i, w: n.w, h: n.h };
          if (o) {
            let e = p ? Math.min(r, n.w - 1) : 0,
              t = m ? Math.min(i, n.h - 1) : 0;
            a = {
              x: n.x + e,
              y: n.y + t,
              w: Math.max(1, n.w - e + (h ? r : 0)),
              h: Math.max(1, n.h - t + (g ? i : 0)),
            };
          }
          ((l.current = { id: n.id, ...a, ok: R(e, a, n.id) }), c(l.current));
        },
        v = () => {
          (window.removeEventListener(`pointermove`, _),
            window.removeEventListener(`pointerup`, v));
          let e = l.current;
          ((l.current = null),
            c(null),
            e?.ok && (e.x !== n.x || e.y !== n.y || e.w !== n.w || e.h !== n.h)
              ? B(n.id, { x: e.x, y: e.y, w: e.w, h: e.h })
              : e && !e.ok && r(C(`editor.that_spot_is_taken_or_goes`)));
        };
      (window.addEventListener(`pointermove`, _),
        window.addEventListener(`pointerup`, v));
    };
  return T(`div`, {
    class: `stage`,
    ref: n,
    onPointerDown: () => (F.value = null),
    children: [
      T(`div`, {
        class: `hub-frame`,
        style: { width: `${X.w * a}px`, height: `${X.h * a}px` },
        children: T(`div`, {
          class: `hub`,
          style: {
            width: `${X.w}px`,
            height: `${X.h}px`,
            transform: `scale(${a})`,
            "--k": a,
          },
          children: [
            T(`div`, {
              class: `rail`,
              "aria-hidden": `true`,
              children: y.value.pages.map((e, n) =>
                T(
                  `span`,
                  {
                    class: `rail-btn${n === t.value ? ` on` : ``}`,
                    children: T(b, { name: e.icon, size: 24 }),
                  },
                  e.id,
                ),
              ),
            }),
            T(`div`, {
              class: `page`,
              children: T(`div`, {
                class: `grid ed-grid`,
                ref: i,
                style: { "--cols": e.cols * 2, "--rows": e.rows * 2 },
                children: [
                  e.widgets.map((e) => {
                    let t = s?.id === e.id ? s : null,
                      n = x(e.type);
                    return T(
                      `div`,
                      {
                        role: `button`,
                        tabIndex: 0,
                        "aria-label": C(`editor.name_w_by_h`, {
                          name: e.label || e.type,
                          w: Z(e.w),
                          h: Z(e.h),
                        }),
                        class: `tile ed-tile${F.value === e.id ? ` sel` : ``}${t && !t.ok ? ` bad` : ``}${t ? ` moving` : ``}${Oe(e) ? `` : ` cond-off`}`,
                        style: { ...ke({ ...e, ...(t ?? {}) }), ...De(e) },
                        onPointerDown: (t) => p(t, e),
                        onFocus: () => {
                          ((F.value = e.id), U(`right`, !0));
                        },
                        children: [
                          T(`div`, {
                            class: `ed-inner`,
                            children: n
                              ? T(n, { w: e })
                              : T(`div`, {
                                  class: `missing`,
                                  children: [
                                    T(b, { name: `alert`, size: 22 }),
                                    T(`span`, {
                                      children: C(
                                        `editor.extension_turned_off`,
                                      ),
                                    }),
                                  ],
                                }),
                          }),
                          Object.keys(Et).map((t) =>
                            T(
                              `span`,
                              {
                                class: `ed-edge ed-${t}`,
                                onPointerDown: (n) => p(n, e, t),
                              },
                              t,
                            ),
                          ),
                          t &&
                            T(`span`, {
                              class: `ed-size`,
                              children: [Z(t.w), ` × `, Z(t.h)],
                            }),
                        ],
                      },
                      e.id,
                    );
                  }),
                  d &&
                    f &&
                    T(`div`, {
                      class: `ed-drop${f.ok ? `` : ` bad`}`,
                      style: ke({ ...f, w: d.w, h: d.h }),
                      "aria-hidden": `true`,
                      children: T(b, { name: d.icon, size: 24 }),
                    }),
                  !e.widgets.length &&
                    !d &&
                    T(`p`, {
                      class: `ed-blank`,
                      children: C(`editor.this_page_is_empty_pick_an`),
                    }),
                ],
              }),
            }),
          ],
        }),
      }),
      T(`p`, {
        class: `stage-note`,
        children: C(`editor.drag_an_item_to_move_it`),
      }),
    ],
  });
}
var Ot = new Set([
    `icon`,
    `iconOn`,
    `iconSize`,
    `showLabel`,
    `bg`,
    `bgOn`,
    `size`,
    `align`,
    `direction`,
    `showValue`,
    `compact`,
    `seek`,
    `hours`,
    `design`,
    `textSize`,
  ]),
  kt = new Set([
    `actions`,
    `holdActions`,
    `holdTime`,
    `doubleActions`,
    `rules`,
    `cycle`,
    `expand`,
  ]),
  At = new Set([`actions`, `holdActions`, `doubleActions`, `rules`, `cycle`]);
function Q({ title: e, children: t, closed: n }) {
  return T(`details`, {
    class: `section`,
    open: !n,
    children: [
      T(`summary`, { children: [e, T(b, { name: `chevron-down`, size: 14 })] }),
      T(`div`, { class: `section-body`, children: t }),
    ],
  });
}
function $({ label: e, value: t, min: n, max: r, text: i, onChange: a }) {
  return T(`div`, {
    class: `stepper`,
    children: [
      T(`span`, { class: `label`, children: e }),
      T(`button`, {
        type: `button`,
        class: `mini`,
        "aria-label": C(`editor.decrease_label`, { label: e }),
        disabled: t <= n,
        onClick: () => a(t - 1),
        children: T(b, { name: `minus`, size: 14 }),
      }),
      T(`output`, { children: i ?? Z(t) }),
      T(`button`, {
        type: `button`,
        class: `mini`,
        "aria-label": C(`editor.increase_label`, { label: e }),
        disabled: t >= r,
        onClick: () => a(t + 1),
        children: T(b, { name: `plus`, size: 14 }),
      }),
    ],
  });
}
function jt({ page: e, w: t }) {
  let n = h().find((e) => e.type === t.type),
    i = [...(n?.fields ?? []), ...(t.type === `text` ? [] : [ne]), w],
    a = c.value.find(
      (e) => e.id === t.type.split(`.`)[0] && e.settings?.some((e) => e.quick),
    ),
    o = [
      [C(`editor.content`), i.filter((e) => !Ot.has(e.key) && !kt.has(e.key))],
      [
        C(`editor.behavior`),
        i.filter(
          (e) => kt.has(e.key) && !(t.type === `button` && At.has(e.key)),
        ),
      ],
      [C(`editor.appearance`), i.filter((e) => Ot.has(e.key))],
    ],
    s =
      t.type === `button`
        ? (k.value.get(t.actions?.[0]?.do)?.label ?? C(`editor.button`))
        : (n?.label ?? C(`editor.extension_turned_off`)),
    l = (n) => {
      let i = { x: t.x, y: t.y, w: t.w, h: t.h, ...n };
      R(e, i, t.id) ? B(t.id, n) : r(C(`editor.not_enough_room_there`));
    };
  return T(O, {
    children: [
      T(`header`, {
        class: `insp-head`,
        children: [
          T(`span`, {
            class: `lib-icon`,
            children: T(b, { name: t.icon || n?.icon || `alert`, size: 20 }),
          }),
          T(`span`, {
            class: `lib-text`,
            children: [
              T(`span`, { children: t.label || n?.label || t.type }),
              T(`span`, { class: `lib-hint`, children: s }),
            ],
          }),
          T(`button`, {
            type: `button`,
            class: `mini`,
            title: C(`editor.duplicate_ctrl_d`),
            "aria-label": C(`editor.duplicate`),
            onClick: () => me(t.id),
            children: T(b, { name: `copy`, size: 16 }),
          }),
          T(`button`, {
            type: `button`,
            class: `mini danger`,
            title: C(`editor.delete_del`),
            "aria-label": C(`editor.delete`),
            onClick: () => M(t.id),
            children: T(b, { name: `trash`, size: 16 }),
          }),
        ],
      }),
      o.map(([e, n], r) =>
        t.type === `button` && r === 1
          ? T(O, {
              children: [
                T(
                  Q,
                  {
                    title: e,
                    children: [
                      T(ce, { w: t, onChange: (e) => B(t.id, e) }),
                      n.length > 0 &&
                        T(q, {
                          fields: n,
                          values: t,
                          onChange: (e) => B(t.id, e),
                        }),
                    ],
                  },
                  e,
                ),
                T(
                  Q,
                  {
                    title: C(`hub.states`),
                    closed: !t.rules?.length,
                    children: T(Ce, { w: t, onChange: (e) => B(t.id, e) }),
                  },
                  `states`,
                ),
              ],
            })
          : n.length > 0 &&
            T(
              Q,
              {
                title: e,
                children: T(q, {
                  fields: n,
                  values: t,
                  onChange: (e) => B(t.id, e),
                }),
              },
              e,
            ),
      ),
      a &&
        T(Q, {
          title: C(`editor.name_settings`, { name: a.name }),
          children: [
            T(We, { p: a }),
            T(`span`, {
              class: `hint`,
              children: C(`editor.these_settings_apply_to_the_whole`),
            }),
          ],
        }),
      T(Q, {
        title: C(`editor.conditional_display`),
        closed: !t.showWhen?.path,
        children: [
          T(q, { fields: [ee], values: t, onChange: (e) => B(t.id, e) }),
          T(`span`, {
            class: `hint`,
            children: C(`logic.when_its_hidden_on_the_hub`),
          }),
        ],
      }),
      T(Q, {
        title: C(`editor.size_and_position`),
        children: [
          T(`span`, {
            class: `chips`,
            children: wt.map(([e, n]) =>
              T(
                `button`,
                {
                  type: `button`,
                  class: `chip${t.w === e && t.h === n ? ` on` : ``}`,
                  onClick: () => l({ w: e, h: n }),
                  children: [Z(e), ` × `, Z(n)],
                },
                `${e}-${n}`,
              ),
            ),
          }),
          T(`div`, {
            class: `steppers`,
            children: [
              T($, {
                label: C(`editor.width`),
                value: t.w,
                min: 1,
                max: e.cols * 2 - t.x,
                onChange: (e) => l({ w: e }),
              }),
              T($, {
                label: C(`editor.height`),
                value: t.h,
                min: 1,
                max: e.rows * 2 - t.y,
                onChange: (e) => l({ h: e }),
              }),
              T($, {
                label: C(`editor.column`),
                value: t.x,
                min: 0,
                max: e.cols * 2 - t.w,
                onChange: (e) => l({ x: e }),
              }),
              T($, {
                label: C(`editor.row`),
                value: t.y,
                min: 0,
                max: e.rows * 2 - t.h,
                onChange: (e) => l({ y: e }),
              }),
            ],
          }),
          T(`span`, {
            class: `hint`,
            children: C(`editor.the_unit_is_one_button_0`),
          }),
        ],
      }),
    ],
  });
}
function Mt({ page: e }) {
  let n = t.value,
    i = y.value.pages.length,
    [a, o] = A(!1);
  v(() => o(!1), [e.id]);
  let s = (e) => P((t) => Object.assign(t.pages[n], e)),
    c = (t) => {
      let n = { cols: e.cols, rows: e.rows, ...t };
      if (
        e.widgets.some((e) => e.x + e.w > n.cols * 2 || e.y + e.h > n.rows * 2)
      )
        return r(C(`editor.some_items_wouldnt_fit_move_them`));
      s(n);
    };
  return T(O, {
    children: [
      T(`header`, {
        class: `insp-head`,
        children: [
          T(`span`, {
            class: `lib-icon`,
            children: T(b, { name: e.icon, size: 20 }),
          }),
          T(`span`, {
            class: `lib-text`,
            children: [
              T(`span`, { children: e.name }),
              T(`span`, {
                class: `lib-hint`,
                children:
                  e.widgets.length > 1
                    ? C(`editor.page_n_items`, { n: e.widgets.length })
                    : C(`editor.page_n_item`, { n: e.widgets.length }),
              }),
            ],
          }),
        ],
      }),
      T(Q, {
        title: C(`editor.page`),
        children: T(q, {
          fields: [
            { key: `name`, label: C(`editor.name`), kind: `text` },
            {
              key: `icon`,
              label: C(`editor.icon_in_the_side_rail`),
              kind: `icon`,
            },
          ],
          values: e,
          onChange: s,
        }),
      }),
      T(Q, {
        title: C(`editor.grid`),
        children: [
          T(`div`, {
            class: `steppers`,
            children: [
              T($, {
                label: C(`editor.columns`),
                value: e.cols,
                min: 2,
                max: 12,
                text: String(e.cols),
                onChange: (e) => c({ cols: e }),
              }),
              T($, {
                label: C(`editor.rows`),
                value: e.rows,
                min: 2,
                max: 8,
                text: String(e.rows),
                onChange: (e) => c({ rows: e }),
              }),
            ],
          }),
          T(`span`, {
            class: `hint`,
            children: C(`editor.how_many_buttons_fit_across_and`),
          }),
        ],
      }),
      T(Q, {
        title: C(`editor.order_and_delete`),
        children: T(`div`, {
          class: `row wrap`,
          children: [
            T(`button`, {
              type: `button`,
              class: `btn`,
              disabled: n === 0,
              onClick: () => se(n, -1),
              children: [
                T(b, { name: `chevron-left`, size: 14 }),
                C(`editor.move_left`),
              ],
            }),
            T(`button`, {
              type: `button`,
              class: `btn`,
              disabled: n === i - 1,
              onClick: () => se(n, 1),
              children: [
                C(`editor.move_right`),
                T(b, { name: `chevron-right`, size: 14 }),
              ],
            }),
            T(`button`, {
              type: `button`,
              class: `btn danger`,
              disabled: i < 2,
              onClick: () => (a ? Te(n) : o(!0)),
              children: [
                T(b, { name: `trash`, size: 14 }),
                C(a ? `editor.confirm` : `editor.delete_page`),
              ],
            }),
          ],
        }),
      }),
      T(`p`, {
        class: `empty`,
        children: C(`editor.click_an_item_in_the_preview`),
      }),
    ],
  });
}
var Nt = [
  { id: `general`, icon: `settings`, label: `editor.general` },
  { id: `appearance`, icon: `monitor`, label: `editor.appearance` },
  { id: `sounds`, icon: `volume`, label: `editor.sounds` },
  { id: `connection`, icon: `wifi`, label: `setup.connection` },
  { id: `access`, icon: `lock`, label: `access.access` },
  { id: `updates`, icon: `download`, label: `updates.title` },
];
function Pt() {
  let e = y.value,
    [n, i] = A(!1),
    [a, o] = A(!1);
  async function s() {
    o(!0);
    try {
      let e = await D(`POST`, `/api/admin/deck/restore`);
      ((t.value = 0),
        (F.value = null),
        (y.value = e.deck),
        (W.value = `saved`),
        i(!1),
        r(C(`editor.default_layout_restored`)));
    } catch (e) {
      r(e.message);
    } finally {
      o(!1);
    }
  }
  return T(`div`, {
    class: `fields`,
    children: [
      T(`div`, {
        class: `field`,
        children: [
          T(`span`, { class: `label`, children: C(`editor.accent_color`) }),
          T(we, {
            value: e.theme.accent,
            onChange: (e) => P((t) => (t.theme.accent = e)),
          }),
        ],
      }),
      T(`div`, {
        class: `field`,
        children: [
          T(`label`, {
            class: `label`,
            for: `idle-s`,
            children: C(`editor.dim_after_this_many_seconds_0`),
          }),
          T(`input`, {
            id: `idle-s`,
            type: `number`,
            min: 0,
            value: e.idle.seconds,
            onInput: (e) =>
              P(
                (t) =>
                  (t.idle.seconds = Math.max(
                    0,
                    Number(e.currentTarget.value) || 0,
                  )),
              ),
          }),
        ],
      }),
      T(`div`, {
        class: `field`,
        children: [
          T(`span`, {
            class: `label`,
            children: C(`editor.brightness_when_dimmed_n`, {
              n: Math.round(e.idle.level * 100),
            }),
          }),
          T(H, {
            label: C(`editor.brightness_when_dimmed`),
            value: e.idle.level,
            min: 0,
            max: 0.8,
            step: 0.05,
            onChange: (e) => P((t) => (t.idle.level = Math.round(e * 20) / 20)),
          }),
        ],
      }),
      T(`div`, {
        class: `field inline`,
        children: [
          T(`span`, {
            class: `label`,
            children: C(`editor.first_tap_only_wakes`),
          }),
          T(K, {
            checked: !!e.idle.wake_only,
            label: C(`editor.first_tap_only_wakes`),
            onChange: (e) => P((t) => (t.idle.wake_only = e)),
          }),
        ],
      }),
      T(`section`, {
        class: `field`,
        "aria-label": C(`editor.restore_default_layout`),
        children: [
          T(`p`, {
            class: `hint`,
            children: C(`editor.restore_default_layout_hint`),
          }),
          T(`div`, {
            class: `row`,
            children: n
              ? T(O, {
                  children: [
                    T(`button`, {
                      type: `button`,
                      class: `btn`,
                      disabled: a,
                      onClick: () => i(!1),
                      children: C(`access.cancel`),
                    }),
                    T(`button`, {
                      type: `button`,
                      class: `btn danger`,
                      disabled: a || W.value === `saving`,
                      onClick: () => void s(),
                      children: C(
                        a
                          ? `editor.restoring_layout`
                          : `editor.confirm_restore_layout`,
                      ),
                    }),
                  ],
                })
              : T(`button`, {
                  type: `button`,
                  class: `btn`,
                  onClick: () => i(!0),
                  children: [
                    T(b, { name: `refresh`, size: 16 }),
                    C(`editor.restore_default_layout`),
                  ],
                }),
          }),
        ],
      }),
      T(`section`, {
        class: `field`,
        "aria-label": C(`setup.run_setup_again`),
        children: [
          T(`p`, { class: `hint`, children: C(`setup.run_setup_again_hint`) }),
          T(`div`, {
            class: `row`,
            children: T(`button`, {
              type: `button`,
              class: `btn`,
              disabled: a || W.value === `saving`,
              onClick: () => {
                location.href = `/setup?step=apps`;
              },
              children: [
                T(b, { name: `star`, size: 16 }),
                C(`setup.run_setup_again`),
              ],
            }),
          }),
        ],
      }),
    ],
  });
}
var Ft = [
  [`notify`, `editor.sound_for_notifications`],
  [`attention`, `editor.sound_when_an_agent_needs_you`],
  [`done`, `editor.sound_when_an_agent_is_done`],
  [`error`, `editor.sound_when_an_agent_hits_an_error`],
];
function It() {
  let e = y.value.sounds ?? {},
    t = (
      k.value.get(`sound.play`)?.fields.find((e) => e.key === `sound`)
        ?.choices ?? []
    )
      .filter(([e]) => e !== `url`)
      .map(([e, t]) => ({ value: e, label: t })),
    n = (e, t) => P((n) => (n.sounds = { ...n.sounds, [e]: t }));
  return T(`div`, {
    class: `fields`,
    children: [
      T(`p`, { class: `hint`, children: C(`editor.sounds_hint`) }),
      T(q, {
        fields: [
          {
            key: `where`,
            label: C(`editor.where_sounds_play`),
            kind: `remote`,
            url: `/api/admin/speakers`,
          },
        ],
        values: { where: e.where || `screens` },
        onChange: (e) => n(`where`, e.where),
      }),
      Ft.map(([r, i]) => {
        let a = e[r] || (r === `notify` ? `` : e.notify);
        return T(
          `div`,
          {
            class: `field`,
            children: [
              T(`label`, { class: `label`, for: `sound-${r}`, children: C(i) }),
              T(`div`, {
                class: `row`,
                children: [
                  T(N, {
                    id: `sound-${r}`,
                    value: e[r] ?? ``,
                    onChange: (e) => n(r, e),
                    options: [
                      ...(r === `notify`
                        ? []
                        : [
                            {
                              value: ``,
                              label: C(`editor.same_as_notifications`),
                            },
                          ]),
                      {
                        value: r === `notify` ? `` : `none`,
                        label: C(`editor.no_sound`),
                      },
                      ...t,
                    ],
                  }),
                  T(`button`, {
                    type: `button`,
                    class: `mini`,
                    title: C(`editor.listen`),
                    "aria-label": C(`editor.listen`),
                    disabled: !a || a === `none`,
                    onClick: () =>
                      void new Audio(`/sounds/${a}.wav`).play().catch(() => {}),
                    children: T(b, { name: `play`, size: 16 }),
                  }),
                ],
              }),
            ],
          },
          r,
        );
      }),
    ],
  });
}
function Lt() {
  let [e, t] = A(`general`);
  return T(`div`, {
    class: `ext`,
    children: [
      T(`div`, {
        class: `settings-side`,
        children: [
          T(`ul`, {
            class: `ext-list`,
            role: `tablist`,
            "aria-label": C(`editor.settings`),
            children: Nt.map((n) =>
              T(
                `li`,
                {
                  children: T(`button`, {
                    type: `button`,
                    role: `tab`,
                    "aria-selected": e === n.id,
                    class: `ext-row${e === n.id ? ` on` : ``}`,
                    onClick: () => t(n.id),
                    children: [
                      T(b, { name: n.icon, size: 18 }),
                      T(`span`, { class: `ext-name`, children: C(n.label) }),
                    ],
                  }),
                },
                n.id,
              ),
            ),
          }),
          T(`a`, {
            class: `ext-row settings-help`,
            href: `https://discord.gg/M5Wr5Np6JK`,
            target: `_blank`,
            rel: `noreferrer`,
            children: [
              T(b, { name: `discord`, size: 18 }),
              T(`span`, {
                class: `ext-name`,
                children: C(`setup.help_on_discord`),
              }),
              T(b, { name: `external`, size: 14 }),
            ],
          }),
        ],
      }),
      T(`div`, {
        class: `ext-detail`,
        role: `tabpanel`,
        children: [
          T(`h3`, {
            class: `settings-title`,
            children: C(Nt.find((t) => t.id === e).label),
          }),
          e === `appearance`
            ? T(Pt, {})
            : e === `sounds`
              ? T(It, {})
              : e === `updates`
                ? T(xt, {})
                : T(Me, { part: e }, e),
        ],
      }),
    ],
  });
}
function Rt() {
  let e = y.value;
  Ee(e);
  let [n, r] = A(
    () => new URLSearchParams(location.search).get(`install`) ?? void 0,
  );
  if (
    (v(() => {
      (location.hash === `#automations` && (j.value = `automations`),
        n &&
          (history.replaceState(null, ``, location.pathname), Tt(`plugins`)));
    }, []),
    v(() => {
      let e = (e) => {
        if (
          e.target.closest(`input, textarea, select, dialog, [popover]`) ||
          !F.value ||
          j.value === `automations`
        )
          return;
        let t = he(),
          n = t?.widgets.find((e) => e.id === F.value);
        if (!t || !n) return;
        let r = {
          ArrowLeft: [-1, 0],
          ArrowRight: [1, 0],
          ArrowUp: [0, -1],
          ArrowDown: [0, 1],
        }[e.key];
        if (r) {
          e.preventDefault();
          let i = { x: n.x + r[0], y: n.y + r[1], w: n.w, h: n.h };
          R(t, i, n.id) && B(n.id, { x: i.x, y: i.y });
        } else
          e.key === `Delete` || e.key === `Backspace`
            ? M(n.id)
            : e.key === `Escape`
              ? (F.value = null)
              : e.key.toLowerCase() === `d` &&
                (e.ctrlKey || e.metaKey) &&
                (e.preventDefault(), me(n.id));
      };
      return (
        window.addEventListener(`keydown`, e),
        () => window.removeEventListener(`keydown`, e)
      );
    }, []),
    (document.title = C(`editor.dashhub_editor`)),
    !e)
  )
    return T(te, { text: C(`editor.loading_your_setup`) });
  if (j.value === `automations`)
    return T(pe, { onClose: () => (j.value = null) });
  let i = he(),
    a = L(e, F.value),
    o = {
      saved: C(`editor.saved`),
      saving: C(`editor.saving`),
      error: C(`editor.not_saved`),
    }[W.value],
    { left: s, right: c } = oe.value,
    u = C(s ? `editor.hide_the_library` : `editor.show_the_library`),
    d = C(
      c ? `editor.hide_the_settings_panel` : `editor.show_the_settings_panel`,
    );
  return T(`div`, {
    class: `ed${s ? `` : ` no-left`}${c ? `` : ` no-right`}`,
    children: [
      T(`header`, {
        class: `ed-top`,
        children: [
          T(`button`, {
            type: `button`,
            class: `btn ed-toggle`,
            "aria-pressed": s,
            "aria-label": u,
            title: u,
            onClick: () => U(`left`, !s),
            children: T(b, { name: `panel-left`, size: 18 }),
          }),
          T(`span`, {
            class: `brand`,
            children: [T(S, { size: 24 }), T(`span`, { children: `DashHub` })],
          }),
          T(`nav`, {
            class: `pagetabs`,
            "aria-label": C(`editor.pages`),
            onWheel: (e) => {
              e.deltaX || (e.currentTarget.scrollLeft += e.deltaY);
            },
            children: [
              e.pages.map((e, n) =>
                T(
                  `button`,
                  {
                    type: `button`,
                    class: `pagetab${n === t.value ? ` on` : ``}`,
                    "aria-current": n === t.value ? `page` : void 0,
                    onClick: () => {
                      ((t.value = n), (F.value = null));
                    },
                    children: [
                      T(b, { name: e.icon, size: 16 }),
                      T(`span`, { children: e.name }),
                    ],
                  },
                  e.id,
                ),
              ),
              T(`button`, {
                type: `button`,
                class: `pagetab add`,
                "aria-label": C(`editor.new_page`),
                title: C(`editor.new_page`),
                onClick: ie,
                children: T(b, { name: `plus`, size: 16 }),
              }),
            ],
          }),
          T(`span`, {
            class: `save ${W.value}`,
            children: [T(`span`, { class: `save-dot` }), o],
          }),
          T(`button`, {
            type: `button`,
            class: `btn`,
            title: C(`profiles.profiles`),
            onClick: () => Tt(`profiles`),
            children: [
              T(b, { name: `layers`, size: 16 }),
              T(`span`, { children: C(`profiles.profiles`) }),
            ],
          }),
          T(`button`, {
            type: `button`,
            class: `btn`,
            title: C(`logic.automations`),
            onClick: () => Tt(`automations`),
            children: [
              T(b, { name: `bolt`, size: 16 }),
              T(`span`, { children: C(`logic.automations`) }),
            ],
          }),
          T(`button`, {
            type: `button`,
            class: `btn`,
            title: C(`editor.extensions`),
            onClick: () => Tt(`plugins`),
            children: [
              T(b, { name: `puzzle`, size: 16 }),
              T(`span`, { children: C(`editor.extensions`) }),
            ],
          }),
          T(`button`, {
            type: `button`,
            class: `btn`,
            title: C(`editor.settings`),
            onClick: () => Tt(`settings`),
            children: [
              T(b, { name: `settings`, size: 16 }),
              T(`span`, { children: C(`editor.settings`) }),
            ],
          }),
          T(`button`, {
            type: `button`,
            class: `btn`,
            disabled: W.value === `saving`,
            onClick: () => {
              location.href = `/`;
            },
            "aria-label": C(`setup.open_dashboard`),
            title: C(`setup.open_dashboard`),
            children: T(b, { name: `monitor`, size: 16 }),
          }),
          T(`button`, {
            type: `button`,
            class: `btn ed-toggle`,
            "aria-pressed": c,
            "aria-label": d,
            title: d,
            onClick: () => U(`right`, !c),
            children: T(b, { name: `panel-right`, size: 18 }),
          }),
        ],
      }),
      T(rt, {}),
      T(Dt, { page: i }),
      T(`aside`, {
        class: `ed-right`,
        "aria-label": C(`editor.selection_settings`),
        children: a ? T(jt, { page: i, w: a }, a.id) : T(Mt, { page: i }),
      }),
      j.value === `plugins` &&
        T(Ue, {
          install: n,
          onClose: () => {
            ((j.value = null), r(void 0));
          },
        }),
      j.value === `profiles` && T(gt, { onClose: () => (j.value = null) }),
      j.value === `settings` &&
        T(V, {
          title: C(`editor.settings`),
          wide: !0,
          onClose: () => (j.value = null),
          children: T(Lt, {}),
        }),
      !j.value && !n && T(Ct, {}),
      T(`div`, {
        class: `toast${l.value ? ` show` : ``}`,
        role: `status`,
        children: l.value,
      }),
    ],
  });
}
((e.value = !0),
  await i().catch(console.error),
  n(),
  s(T(Rt, {}), document.getElementById(`app`)));
