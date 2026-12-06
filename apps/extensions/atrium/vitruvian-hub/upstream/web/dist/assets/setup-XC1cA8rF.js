import {
  A as e,
  E as t,
  I as n,
  St as r,
  U as i,
  dt as a,
  f as o,
  ht as s,
  k as c,
  lt as l,
  n as u,
  pt as d,
  r as f,
  t as p,
  ut as m,
  vt as h,
  x as g,
  xt as _,
  yt as v,
} from "./logo-B2I3bpik.js";
import {
  a as y,
  b,
  c as x,
  d as S,
  f as C,
  i as w,
  l as T,
  m as E,
  o as ee,
  p as te,
  r as D,
  s as O,
  t as k,
  u as A,
  w as j,
  x as M,
  y as N,
} from "./AgentHooks-C-CQ3WFL.js";
var P = [`welcome`, `linux`, `pc`, `hub`, `apps`, `configure`, `done`],
  ne = {
    welcome: `setup.welcome`,
    linux: `setup.linux`,
    pc: `setup.this_pc`,
    hub: `setup.screen`,
    apps: `setup.apps`,
    configure: `setup.configure_apps`,
    done: `setup.your_deck`,
  };
function F(e) {
  let [t, n] = v(!1);
  return m(`button`, {
    type: `button`,
    class: `su-key${e.on ? ` on` : ``}`,
    "aria-pressed": e.on,
    disabled: e.disabled,
    onPointerDown: (e) => f(e.currentTarget, e),
    onClick: e.onClick,
    children: [
      m(`span`, { class: `ember` }),
      e.mark
        ? m(`span`, { class: `su-mark`, children: e.mark })
        : e.image && !t
          ? m(`img`, {
              class: `su-app-icon`,
              src: e.image,
              width: 28,
              height: 28,
              alt: ``,
              onError: () => n(!0),
            })
          : m(l, { name: e.icon ?? `grid`, size: 28 }),
      m(`span`, { class: `su-key-title`, children: e.title }),
      e.hint && m(`span`, { class: `su-key-hint`, children: e.hint }),
    ],
  });
}
function I({ text: e }) {
  return m(`p`, {
    class: `su-note`,
    children: [m(l, { name: `wifi`, size: 16 }), m(`span`, { children: e })],
  });
}
function L({ href: e, children: t }) {
  return m(`a`, {
    class: `su-link`,
    href: e,
    target: `_blank`,
    rel: `noreferrer`,
    children: [t, m(l, { name: `chevron-right`, size: 14 })],
  });
}
async function R(e, t) {
  let n = await E(e);
  return (t.setView({ ...n, restart: n.restart || t.view.restart }), n);
}
function re({ ctx: e }) {
  let t = e.view.settings,
    r = async (t) => {
      (await R({ language: t }, e), await n());
    };
  return m(_, {
    children: [
      m(`h1`, { children: d(`setup.welcome_to_dashhub`) }),
      m(`p`, {
        class: `su-lead`,
        children: d(`setup.a_screen_near_you_becomes`),
      }),
      m(`h2`, { children: d(`setup.language`) }),
      m(`div`, {
        class: `su-keys`,
        children: [
          m(F, {
            on: t.language === `auto`,
            icon: `globe`,
            title: d(`setup.system`),
            hint: e.view.languages[e.view.system_language],
            onClick: () => void r(`auto`),
          }),
          Object.entries(e.view.languages).map(([e, n]) =>
            m(
              F,
              {
                on: t.language === e,
                mark: e.toUpperCase(),
                title: n,
                onClick: () => void r(e),
              },
              e,
            ),
          ),
        ],
      }),
    ],
  });
}
var z = {
  audio: [`volume`, `setup.linux_audio`, `setup.linux_audio_hint`],
  clipboard: [`copy`, `setup.linux_clipboard`, `setup.linux_clipboard_hint`],
  focus: [`monitor`, `setup.linux_focus`, `setup.linux_focus_hint`],
  screen: [`mouse`, `setup.linux_screen`, `setup.linux_screen_hint`],
  links: [`external`, `setup.linux_links`, `setup.linux_links_hint`],
  dialog: [`folder`, `setup.linux_dialog`, `setup.linux_dialog_hint`],
  ping: [`wifi`, `setup.linux_ping`, `setup.linux_ping_hint`],
  uinput: [`keyboard`, `setup.linux_uinput`, `setup.linux_uinput_hint`],
};
function ie({ deps: e, setDeps: t }) {
  let [n, r] = v(!1),
    [i, a] = v(!1),
    o = async () => {
      r(!0);
      try {
        t(await g(`POST`, `/api/admin/linux/install`));
      } catch (n) {
        t({ ...e, ok: !1, error: n.message });
      } finally {
        r(!1);
      }
    },
    s = async () => {
      (await navigator.clipboard.writeText(e.command ?? ``),
        a(!0),
        setTimeout(() => a(!1), 1600));
    },
    c = e.missing
      .filter((e) => !e.package && e.id !== `uinput`)
      .map((e) => e.tool);
  return m(_, {
    children: [
      m(`h1`, { children: d(`setup.linux_title`) }),
      e.missing.length
        ? m(_, {
            children: [
              m(`p`, {
                class: `su-lead`,
                children: d(`setup.linux_lead`, {
                  distro: e.distro ?? `Linux`,
                }),
              }),
              m(`ul`, {
                class: `su-deps`,
                children: e.missing.map((e) => {
                  let [t, n, r] = z[e.id] ?? [`settings`, e.tool, ``];
                  return m(
                    `li`,
                    {
                      children: [
                        m(l, { name: t, size: 20 }),
                        m(`span`, {
                          children: [
                            m(`strong`, { children: d(n) }),
                            r && d(r),
                          ],
                        }),
                        m(`code`, {
                          dir: `ltr`,
                          children: e.package ?? e.tool,
                        }),
                      ],
                    },
                    e.id,
                  );
                }),
              }),
              e.can_install &&
                m(`div`, {
                  class: `su-row`,
                  children: m(`button`, {
                    type: `button`,
                    class: `btn primary`,
                    disabled: n,
                    onClick: () => void o(),
                    children: [
                      m(l, { name: `download`, size: 16 }),
                      d(n ? `setup.linux_installing` : `setup.linux_install`),
                    ],
                  }),
                }),
              n &&
                m(`p`, {
                  class: `su-hint`,
                  role: `status`,
                  children: d(`setup.linux_password`),
                }),
              e.ok === !1 &&
                m(`p`, {
                  class: `su-hint warn`,
                  role: `alert`,
                  children:
                    e.error === `cancelled`
                      ? d(`setup.linux_cancelled`)
                      : d(`setup.linux_failed`),
                }),
              e.ok &&
                m(`p`, {
                  class: `su-hint`,
                  role: `status`,
                  children: d(`setup.linux_partial`),
                }),
              e.ok === !1 &&
                e.error &&
                e.error !== `cancelled` &&
                m(`pre`, {
                  class: `su-cmd su-cmd-log`,
                  dir: `ltr`,
                  children: e.error,
                }),
              e.command &&
                m(_, {
                  children: [
                    m(`h2`, { children: d(`setup.linux_or_run`) }),
                    m(`div`, {
                      class: `su-cmd-box`,
                      children: [
                        m(`pre`, {
                          class: `su-cmd`,
                          dir: `ltr`,
                          children: e.command,
                        }),
                        m(`button`, {
                          type: `button`,
                          class: `btn ghost`,
                          onClick: () => void s(),
                          children: [
                            m(l, { name: i ? `check` : `copy`, size: 16 }),
                            d(i ? `setup.linux_copied` : `setup.linux_copy`),
                          ],
                        }),
                      ],
                    }),
                  ],
                }),
              c.length > 0 &&
                !e.family &&
                m(`p`, {
                  class: `su-hint`,
                  children: d(`setup.linux_unknown`, { tools: c.join(`, `) }),
                }),
              m(`p`, {
                class: `su-note`,
                children: [
                  m(l, { name: `alert`, size: 16 }),
                  m(`span`, { children: d(`setup.linux_skip_note`) }),
                ],
              }),
            ],
          })
        : m(`p`, {
            class: `su-ok`,
            children: [
              m(l, { name: `check`, size: 16 }),
              d(`setup.linux_all_set`),
            ],
          }),
    ],
  });
}
function ae({ ctx: e, onReady: t }) {
  let n = e.view.settings,
    [r, i] = v(null),
    [a, o] = v(n.pc_ip),
    [c, l] = v(String(n.port)),
    [u, f] = v(null);
  (s(() => void S().then(i), []),
    s(() => {
      let e = setTimeout(
        () => void T(Number(c) || 0).then((e) => f(e.free)),
        250,
      );
      return () => clearTimeout(e);
    }, [c]),
    t(async () => {
      let t = Number(c);
      if (!Number.isInteger(t) || t < 1024 || t > 65535 || u === !1)
        throw Error(d(`setup.this_port_cant_be_used_pick`));
      (a !== n.pc_ip || t !== n.port) && (await R({ pc_ip: a, port: t }, e));
    }));
  let p = (r?.interfaces ?? []).filter((e) => e.ip !== r?.detected);
  return m(_, {
    children: [
      m(`h1`, { children: d(`setup.this_pc`) }),
      m(`p`, {
        class: `su-lead`,
        children: d(`setup.the_screen_loads_its_pages_from`),
      }),
      m(`h2`, { children: d(`setup.this_pcs_address`) }),
      m(`div`, {
        class: `su-keys`,
        children: [
          m(F, {
            on: a === `auto`,
            icon: `monitor`,
            title: r?.detected ?? `…`,
            hint: d(`setup.automatic`),
            onClick: () => o(`auto`),
          }),
          p.map((e) =>
            m(
              F,
              {
                on: a === e.ip,
                icon: `plug`,
                title: e.ip,
                hint: e.name,
                onClick: () => o(e.ip),
              },
              e.ip,
            ),
          ),
        ],
      }),
      m(I, { text: d(`setup.if_you_can_give_this_pc`) }),
      m(`h2`, { children: d(`setup.port`) }),
      m(`div`, {
        class: `su-row`,
        children: [
          m(`input`, {
            class: `su-port`,
            inputMode: `numeric`,
            "aria-label": d(`setup.port`),
            value: c,
            onInput: (e) => l(e.currentTarget.value.replace(/\D/g, ``)),
          }),
          m(`button`, {
            type: `button`,
            class: `btn`,
            onClick: () => void T(`random`).then((e) => l(String(e.port))),
            children: d(`setup.random`),
          }),
        ],
      }),
      m(`p`, {
        class: `su-hint${u === !1 ? ` warn` : ``}`,
        children: d(
          u === !1
            ? `setup.another_app_already_uses_this_port`
            : `setup.only_change_the_port_if_it`,
        ),
      }),
    ],
  });
}
function B(e, t, n) {
  let r = t.view.settings.casts,
    i = e.map(
      (e) => r.find((t) => t.ip === e) ?? { ip: e, name: n[e] ?? ``, show: `` },
    );
  return i.length === r.length && i.every((e, t) => e.ip === r[t].ip)
    ? Promise.resolve()
    : R({ casts: i }, t);
}
function V(e) {
  let [t, n] = v(null),
    [r, i] = v(!1),
    a = async () => {
      i(!0);
      try {
        let t = (await A()).devices;
        (n(t), e?.(t));
      } finally {
        i(!1);
      }
    };
  return (s(() => void a(), []), { devices: t, scanning: r, scan: a });
}
function H() {
  return m(`div`, {
    class: `su-key su-scan`,
    role: `status`,
    children: [
      m(`span`, {
        class: `su-radar`,
        "aria-hidden": `true`,
        children: [
          m(`i`, {}),
          m(`i`, {}),
          m(`i`, {}),
          m(l, { name: `monitor`, size: 24 }),
        ],
      }),
      m(`span`, { class: `su-key-title`, children: d(`setup.searching`) }),
      m(`span`, {
        class: `su-key-hint`,
        children: d(`setup.this_takes_a_few_seconds`),
      }),
    ],
  });
}
function U({ ctx: e, ip: t, setIp: n, names: r }) {
  let [i, a] = v(!1),
    [o, s] = v(`idle`),
    {
      devices: c,
      scanning: u,
      scan: f,
    } = V((e) => {
      for (let t of e) r[t.ip] = t.name;
      let i = e.filter((e) => e.touch);
      !t && i.length === 1 && n(i[0].ip);
    }),
    p = async () => {
      s(`busy`);
      try {
        await B([t], e, r);
        let n = await x(t);
        (s(n.ok ? `ok` : `fail`), n.ok && e.setHubLit(!0));
      } catch {
        s(`fail`);
      }
    },
    h = c?.some((e) => e.ip === t),
    g = i || (!!t && c !== null && !h);
  return m(_, {
    children: [
      m(`p`, {
        class: `su-hint`,
        children: d(`setup.dashhub_looks_for_cast_devices`),
      }),
      m(`h2`, {
        children: d(u ? `setup.searching_the_network` : `setup.devices_found`),
      }),
      m(`div`, {
        class: `su-keys`,
        "aria-busy": u,
        children: [
          u && m(H, {}),
          (c ?? []).map((e) =>
            m(
              F,
              {
                on: t === e.ip,
                icon: e.screen ? `monitor` : `volume`,
                title: e.name,
                disabled: !e.screen,
                hint: e.screen
                  ? e.touch
                    ? e.ip
                    : d(`setup.display_only_ip`, { ip: e.ip })
                  : d(`setup.no_screen`),
                onClick: () => {
                  (n(e.ip), a(!1), s(`idle`));
                },
              },
              e.ip,
            ),
          ),
          m(F, {
            on: g,
            icon: `plus`,
            title: d(`setup.enter_an_address`),
            hint: d(`setup.if_yours_isnt_listed`),
            onClick: () => a(!0),
          }),
        ],
      }),
      c?.length === 0 &&
        !u &&
        m(`p`, {
          class: `su-hint`,
          children: d(`setup.no_device_found_check_that_the`),
        }),
      g &&
        m(`div`, {
          class: `su-row`,
          children: m(`input`, {
            class: `su-port`,
            inputMode: `decimal`,
            placeholder: `192.168.1.20`,
            "aria-label": d(`setup.cast_device_address`),
            value: t,
            onInput: (e) => {
              (n(e.currentTarget.value.trim()), s(`idle`));
            },
          }),
        }),
      m(`div`, {
        class: `su-row`,
        children: [
          m(`button`, {
            type: `button`,
            class: `btn${e.hubLit ? `` : ` primary`}`,
            disabled: !t || o === `busy`,
            onClick: () => void p(),
            children: [
              m(l, { name: `play`, size: 16 }),
              d(o === `busy` ? `setup.showing` : `setup.show_it_on_the_device`),
            ],
          }),
          m(`button`, {
            type: `button`,
            class: `btn ghost`,
            disabled: u,
            onClick: () => void f(),
            children: d(u ? `setup.searching` : `setup.search_again`),
          }),
        ],
      }),
      o === `ok` &&
        m(`p`, {
          class: `su-ok`,
          children: [
            m(l, { name: `check`, size: 16 }),
            d(`setup.the_page_is_showing_on_your`),
          ],
        }),
      o === `fail` && m(G, { ip: t }),
      m(I, { text: d(`setup.do_the_same_for_the_cast`) }),
    ],
  });
}
function W({ ctx: e, ips: t, setIps: n, names: r }) {
  let [i, a] = v(!1),
    [o, s] = v(``),
    [c, u] = v({}),
    {
      devices: f,
      scanning: p,
      scan: h,
    } = V((e) => e.forEach((e) => (r[e.ip] = e.name))),
    g = (e) => {
      (n(t.includes(e) ? t.filter((t) => t !== e) : [...t, e]),
        u(({ [e]: t, ...n }) => n));
    },
    y = () => {
      let e = o.trim();
      /^\d{1,3}(\.\d{1,3}){3}$/.test(e) &&
        (t.includes(e) || n([...t, e]), s(``));
    },
    b = async () => {
      u(Object.fromEntries(t.map((e) => [e, `busy`])));
      try {
        await B(t, e, r);
      } catch {
        return u(Object.fromEntries(t.map((e) => [e, `fail`])));
      }
      await Promise.all(
        t.map(async (t) => {
          let n = await x(t).catch(() => ({ ok: !1 }));
          (u((e) => ({ ...e, [t]: n.ok ? `ok` : `fail` })),
            n.ok && e.setHubLit(!0));
        }),
      );
    },
    S = (e) =>
      c[e] === `ok`
        ? d(`setup.cast_phase_showing`)
        : c[e] === `fail`
          ? d(`setup.no_answer`)
          : c[e] === `busy`
            ? d(`setup.showing`)
            : void 0,
    C = t.filter((e) => !f?.some((t) => t.ip === e)),
    w = t.find((e) => c[e] === `fail`),
    T = Object.values(c).includes(`busy`);
  return m(_, {
    children: [
      m(`p`, { class: `su-hint`, children: d(`setup.tick_every_screen`) }),
      m(`h2`, {
        children: d(p ? `setup.searching_the_network` : `setup.devices_found`),
      }),
      m(`div`, {
        class: `su-keys`,
        "aria-busy": p,
        children: [
          p && m(H, {}),
          (f ?? []).map((e) =>
            m(
              F,
              {
                on: t.includes(e.ip),
                icon: e.screen ? `monitor` : `volume`,
                title: e.name,
                disabled: !e.screen,
                hint: e.screen ? (S(e.ip) ?? e.ip) : d(`setup.no_screen`),
                onClick: () => g(e.ip),
              },
              e.ip,
            ),
          ),
          C.map((e) =>
            m(
              F,
              {
                on: !0,
                icon: `monitor`,
                title: e,
                hint: S(e) ?? d(`setup.typed_address`),
                onClick: () => g(e),
              },
              e,
            ),
          ),
          m(F, {
            on: i,
            icon: `plus`,
            title: d(`setup.enter_an_address`),
            hint: d(`setup.if_yours_isnt_listed`),
            onClick: () => a(!0),
          }),
        ],
      }),
      f?.length === 0 &&
        !p &&
        m(`p`, {
          class: `su-hint`,
          children: d(`setup.no_device_found_check_that_the`),
        }),
      i &&
        m(`div`, {
          class: `su-row`,
          children: [
            m(`input`, {
              class: `su-port`,
              inputMode: `decimal`,
              placeholder: `192.168.1.20`,
              "aria-label": d(`setup.cast_device_address`),
              value: o,
              onInput: (e) => s(e.currentTarget.value),
              onKeyDown: (e) => e.key === `Enter` && y(),
            }),
            m(`button`, {
              type: `button`,
              class: `btn`,
              onClick: y,
              children: [
                m(l, { name: `plus`, size: 16 }),
                d(`setup.add_screen`),
              ],
            }),
          ],
        }),
      m(`div`, {
        class: `su-row`,
        children: [
          m(`button`, {
            type: `button`,
            class: `btn${e.hubLit ? `` : ` primary`}`,
            disabled: !t.length || T,
            onClick: () => void b(),
            children: [
              m(l, { name: `play`, size: 16 }),
              T
                ? d(`setup.showing`)
                : d(`setup.show_it_on_n_screens`, { n: t.length }),
            ],
          }),
          m(`button`, {
            type: `button`,
            class: `btn ghost`,
            disabled: p,
            onClick: () => void h(),
            children: d(p ? `setup.searching` : `setup.search_again`),
          }),
        ],
      }),
      w && m(G, { ip: w }),
      m(`p`, {
        class: `su-note`,
        children: [
          m(l, { name: `layers`, size: 16 }),
          m(`span`, {
            children: d(`setup.each_screen_follows_the_pc_for_now`),
          }),
        ],
      }),
      m(I, { text: d(`setup.do_the_same_for_the_cast`) }),
    ],
  });
}
function G({ ip: e }) {
  let { cast: t } = w(5e3),
    n = t?.casts.find((t) => t.ip === e),
    r =
      n?.reachable === !1
        ? d(`setup.the_device_doesnt_answer_at_ip`, { ip: e })
        : n?.reachable
          ? d(`setup.the_device_answers_but_refused_the_cast`)
          : d(`setup.the_device_didnt_answer_check_that`);
  return m(_, {
    children: [
      m(`p`, { class: `su-hint warn`, role: `alert`, children: r }),
      t && m(D, { url: t.url }),
    ],
  });
}
function K({ ctx: e }) {
  let t = e.view.settings,
    n = O(),
    [r, i] = v(null);
  s(() => void S().then(i), []);
  let a =
    n.connected.find((e) => t.clients.some((t) => t.ip === e)) ??
    (t.others === `none` ? void 0 : n.connected[0]);
  return (
    s(() => e.setSeen(a ?? null), [a]),
    m(_, {
      children: [
        m(`h2`, { children: d(`access.address_to_open`) }),
        m(ee, { view: e.view, detected: r?.detected, bare: !0 }),
        m(`p`, { class: `su-hint`, children: d(`setup.echo_show_hint`) }),
        m(`h2`, { children: d(`access.who_can_use_it`) }),
        m(`p`, {
          class: `su-hint su-hint-top`,
          children: d(`access.only_devices_you_allow`),
        }),
        m(y, { settings: t, live: n, onSave: (t) => R(t, e) }),
        m(I, { text: d(`access.dashhub_recognizes_devices_by_their_ip`) }),
      ],
    })
  );
}
function oe({ ctx: e, onReady: t }) {
  let n = e.view.settings,
    [r, i] = v(n.hub_ip),
    [a, o] = v(n.casts.length > 1),
    [s, c] = v(n.casts.map((e) => e.ip)),
    l = h({});
  return (
    t(async () => {
      e.mode === `cast` &&
        (a ? await B(s, e, l.current) : r && (await B([r], e, l.current)));
    }),
    m(_, {
      children: [
        m(`h1`, { children: d(`setup.your_screen`) }),
        m(`p`, {
          class: `su-lead`,
          children: d(`setup.dashhub_shows_up_on_a_cast`),
        }),
        m(`div`, {
          class: `su-keys`,
          children: [
            m(F, {
              on: e.mode === `cast`,
              icon: `broadcast`,
              title: d(`setup.cast_device`),
              hint: d(`setup.nest_hub_chromecast_tv`),
              onClick: () => e.setMode(`cast`),
            }),
            m(F, {
              on: e.mode === `web`,
              icon: `globe`,
              title: d(`setup.web_browser`),
              hint: d(`setup.tablet_phone_other_pc`),
              onClick: () => e.setMode(`web`),
            }),
          ],
        }),
        e.mode === `cast`
          ? m(_, {
              children: [
                m(`h2`, { children: d(`setup.how_many_screens`) }),
                m(`div`, {
                  class: `su-keys`,
                  children: [
                    m(F, {
                      on: !a,
                      icon: `monitor`,
                      title: d(`setup.one_screen`),
                      hint: d(`setup.one_screen_hint`),
                      onClick: () => o(!1),
                    }),
                    m(F, {
                      on: a,
                      icon: `layers`,
                      title: d(`setup.several_screens`),
                      hint: d(`setup.several_screens_hint`),
                      onClick: () => o(!0),
                    }),
                  ],
                }),
                a
                  ? m(W, { ctx: e, ips: s, setIps: c, names: l.current })
                  : m(U, { ctx: e, ip: r, setIp: i, names: l.current }),
              ],
            })
          : m(K, { ctx: e }),
      ],
    })
  );
}
var q = [`general`, `dev`, `stream`, `record`],
  J = [
    `setup.profile_general`,
    `setup.profile_dev`,
    `setup.profile_stream`,
    `setup.profile_record`,
  ],
  Y = {
    discord: `discord`,
    agents: `bot`,
    obs: `record`,
    streamlabs: `video`,
    twitch: `twitch`,
    youtube: `youtube`,
    spotify: `spotify`,
    sonar: `headphones`,
    homeassistant: `home`,
    elgato: `sun`,
    hue: `lightbulb`,
    weather: `cloud-sun`,
  };
function X(e) {
  return Y[e.id] ?? e.icon;
}
function se(e) {
  return e.filter(
    (e) => e === `agents` || i.value.find((t) => t.id === e)?.settings?.length,
  );
}
function ce({
  ctx: e,
  onReady: t,
  onApply: r,
  selections: a,
  setSelection: o,
}) {
  let [c, l] = v(null);
  s(() => {
    let e = !0;
    return (
      g(`GET`, `/api/admin/setup/apps`).then(
        (t) => {
          e && l(t);
        },
        () => {
          e && l({});
        },
      ),
      () => {
        e = !1;
      }
    );
  }, []);
  let u = Object.keys(Y).flatMap((e) => i.value.filter((t) => t.id === e)),
    f = (t) =>
      a[t.id] ??
      (e.view.settings.onboarded
        ? t.enabled
        : c?.[t.id]?.configured ||
          (!e.view.settings.disabled.includes(t.id) && !!c?.[t.id]?.detected));
  return (
    t(async () => {
      let t = u.filter(f).map((e) => e.id);
      for (let n of u) {
        if ((e.view.settings.onboarded || !c) && a[n.id] === void 0) continue;
        let r = t.includes(n.id);
        n.enabled !== r &&
          (await g(`PUT`, `/api/admin/plugin/${n.id}`, { enabled: r }));
      }
      (await n(), r(t));
    }),
    m(_, {
      children: [
        m(`h1`, { children: d(`setup.which_apps`) }),
        m(`p`, { class: `su-lead`, children: d(`setup.apps_intro`) }),
        m(`div`, {
          class: `su-choices`,
          children: u.map((e) => {
            let t = c?.[e.id],
              n = t?.app && `/api/admin/app-icon?${new URLSearchParams(t.app)}`;
            return m(
              F,
              {
                on: !!f(e),
                icon: X(e),
                image: n,
                title: e.name,
                hint: t?.detected
                  ? d(`setup.detected`)
                  : t?.configured
                    ? d(`setup.already_enabled`)
                    : void 0,
                onClick: () => o(e.id, !f(e)),
              },
              e.id,
            );
          }),
        }),
        !c &&
          m(`p`, {
            class: `su-hint`,
            role: `status`,
            children: d(`setup.detecting_apps`),
          }),
      ],
    })
  );
}
function Z() {
  return m(_, {
    children: [
      m(`p`, { class: `su-hint`, children: d(`setup.discord_intro`) }),
      m(`ol`, {
        class: `su-steps`,
        children: [
          m(`li`, {
            children: [
              d(`setup.open_the_discord_developer_portal_and`),
              ` `,
              m(L, {
                href: `https://discord.com/developers/applications`,
                children: d(`setup.open_the_portal`),
              }),
            ],
          }),
          m(`li`, { children: d(`setup.discord_new_application`) }),
          m(`li`, { children: d(`setup.discord_open_oauth2`) }),
          m(`li`, {
            children: d(`setup.in_oauth2_add_the_redirect_url`, {
              url: `http://localhost`,
            }),
          }),
          m(`li`, { children: d(`setup.still_in_oauth2_copy_the_client`) }),
          m(`li`, { children: d(`setup.discord_reset_secret`) }),
          m(`li`, { children: d(`setup.discord_then_opens_a_window_on`) }),
        ],
      }),
      m(`p`, {
        class: `su-hint`,
        children: [
          d(`setup.discord_full_guide`),
          ` `,
          m(L, {
            href: `https://dashhub.alexistb.com/docs/discord`,
            children: d(`setup.open_the_guide`),
          }),
        ],
      }),
    ],
  });
}
function le({ apps: e, onReady: t }) {
  let [r, a] = v({}),
    [o, c] = v(e[0]),
    [u, f] = v(!1),
    [p, h] = v(``);
  s(() => {
    let e = window.setInterval(() => {
      n().catch(() => {});
    }, 3e3);
    return () => window.clearInterval(e);
  }, []);
  let y = i.value.filter((t) => e.includes(t.id)),
    b = y.find((e) => e.id === o) ?? y[0],
    x = async (e) => {
      r[e] &&
        (await g(`PUT`, `/api/admin/plugin/${e}`, { config: r[e] }),
        await n(),
        a((t) =>
          Object.fromEntries(Object.entries(t).filter(([t]) => t !== e)),
        ));
    };
  return (
    t(async () => {
      for (let t of e) await x(t);
    }),
    m(_, {
      children: [
        m(`h1`, { children: d(`setup.configure_apps`) }),
        m(`p`, { class: `su-lead`, children: d(`setup.configure_intro`) }),
        m(`div`, {
          class: `su-app-tabs`,
          role: `group`,
          "aria-label": d(`setup.apps`),
          children: y.map((e) =>
            m(
              `button`,
              {
                type: `button`,
                class: `btn${e.id === b?.id ? ` primary` : ``}`,
                "aria-pressed": e.id === b?.id,
                onClick: () => {
                  (c(e.id), h(``));
                },
                children: [m(l, { name: X(e), size: 18 }), e.name],
              },
              e.id,
            ),
          ),
        }),
        b &&
          m(
            `section`,
            {
              class: `su-app-config`,
              children: [
                m(`header`, {
                  children: [
                    m(l, { name: X(b), size: 23 }),
                    m(`h2`, { children: b.name }),
                  ],
                }),
                b.id === `discord` && m(Z, {}),
                b.settings?.length
                  ? m(N, {
                      fields: b.settings,
                      values: { ...b.config, ...r[b.id] },
                      onChange: (e) =>
                        a((t) => ({ ...t, [b.id]: { ...t[b.id], ...e } })),
                    })
                  : null,
                b.secrets_set?.length
                  ? m(`p`, {
                      class: `su-hint`,
                      children: d(`editor.a_secret_is_already_saved_its`),
                    })
                  : null,
                b.settings?.length
                  ? m(`div`, {
                      class: `su-row`,
                      children: [
                        m(`button`, {
                          type: `button`,
                          class: `btn`,
                          disabled: !r[b.id] || u,
                          onClick: async () => {
                            (f(!0), h(``));
                            try {
                              await x(b.id);
                            } catch (e) {
                              h(e.message);
                            } finally {
                              f(!1);
                            }
                          },
                          children: [
                            m(l, { name: `check`, size: 16 }),
                            d(`editor.save`),
                          ],
                        }),
                        b.id === `spotify` &&
                          b.config?.client_id &&
                          m(L, {
                            href: `/p/spotify/login`,
                            children: d(`setup.sign_in_spotify`),
                          }),
                      ],
                    })
                  : null,
                b.status &&
                  m(`p`, {
                    class: `su-hint`,
                    role: `status`,
                    children: b.status,
                  }),
                p && m(`p`, { class: `su-error`, role: `alert`, children: p }),
                b.id === `agents` && m(k, {}),
              ],
            },
            b.id,
          ),
      ],
    })
  );
}
var Q = {
  "media.player": `music`,
  "media.lyrics": `note`,
  clock: `clock`,
  timer: `clock`,
  pomodoro: `timer`,
  slider: `sliders`,
  rings: `cpu`,
  graph: `pulse`,
  "agents.sessions": `bot`,
  "agents.usage": `battery`,
  "notifications.list": `bell`,
};
function ue({ page: e }) {
  let t = o();
  return m(`figure`, {
    class: `su-plan`,
    children: [
      m(`div`, {
        class: `su-plan-screen`,
        style: { "--cols": e.cols * 2, "--rows": e.rows * 2 },
        "aria-hidden": `true`,
        children: e.widgets.map((e) =>
          m(
            `span`,
            {
              class: `su-plan-tile${e.type === `button` ? `` : ` wide`}`,
              style: {
                gridColumn: `${e.x + 1} / span ${e.w}`,
                gridRow: `${e.y + 1} / span ${e.h}`,
              },
              children: m(l, {
                name:
                  e.icon ||
                  Q[e.type] ||
                  t.find((t) => t.type === e.type)?.icon ||
                  `grid`,
                size: 14,
              }),
            },
            e.id,
          ),
        ),
      }),
      m(`figcaption`, { children: e.name }),
    ],
  });
}
function de({
  ctx: e,
  pick: t,
  setPick: n,
  landing: r,
  setLanding: i,
  accent: a,
  setAccent: o,
}) {
  let [c, l] = v(null);
  s(() => {
    g(`GET`, `/api/admin/starters`)
      .then(l)
      .catch(() => {});
  }, []);
  let u = c?.profiles ?? [],
    f = u[q.indexOf(r)];
  return m(_, {
    children: [
      m(`h1`, { children: d(`setup.your_deck`) }),
      m(`p`, { class: `su-lead`, children: d(`setup.deck_intro`) }),
      m(`div`, {
        class: `su-choices su-deck-modes`,
        children: [
          m(F, {
            on: t === "default",
            icon: `layers`,
            title: d(`setup.ready_profiles`),
            hint: d(`setup.ready_profiles_hint`),
            onClick: () => n(`default`),
          }),
          m(F, {
            on: t === `blank`,
            icon: `plus`,
            title: d(`setup.blank_page`),
            hint: d(`setup.blank_hint`),
            onClick: () => n(`blank`),
          }),
          e.view.settings.onboarded &&
            m(F, {
              on: t === `keep`,
              icon: `grid`,
              title: d(`setup.keep_my_pages`),
              onClick: () => n(`keep`),
            }),
        ],
      }),
      t === "default" &&
        m(_, {
          children: [
            m(`h2`, { children: d(`setup.opening_profile`) }),
            m(`div`, {
              class: `su-choices su-profiles`,
              children: u.map((e, t) =>
                m(
                  F,
                  {
                    on: r === q[t],
                    icon: e.icon,
                    title: e.name,
                    hint: d(J[t]),
                    onClick: () => i(q[t]),
                  },
                  e.id,
                ),
              ),
            }),
            f &&
              m(_, {
                children: [
                  m(`h2`, { children: d(`setup.preview`) }),
                  m(`div`, {
                    class: `su-plans`,
                    children: c?.pages
                      .filter((e) => f.pages.includes(e.id))
                      .map((e) => m(ue, { page: e }, e.id)),
                  }),
                ],
              }),
          ],
        }),
      m(`h2`, { children: d(`editor.accent_color`) }),
      m(M, { value: a, onChange: o }),
      e.view.settings.onboarded &&
        t !== `keep` &&
        m(`p`, {
          class: `su-hint`,
          children: d(`setup.your_current_pages_are_kept_in`),
        }),
      e.view.managed &&
        m(`label`, {
          class: `su-switch`,
          children: [
            m(j, {
              checked: e.view.settings.autostart,
              label: d(`setup.start_dashhub_when_you_sign_in`),
              onChange: (t) => void R({ autostart: t }, e),
            }),
            m(`span`, {
              children: d(`setup.start_dashhub_when_you_sign_in_2`),
            }),
          ],
        }),
    ],
  });
}
function fe({ ctx: e, step: t }) {
  let n = e.view.settings,
    r = e.hubLit || !!e.seen,
    i = {
      pc: d(`setup.only_the_devices_you_allow_can`),
      hub:
        e.mode === `cast`
          ? d(`setup.once_the_page_shows_on_a`)
          : d(`setup.a_device_allowed_to_view`),
      done: d(`setup.the_deck_you_pick_shows_here`),
    };
  return m(`aside`, {
    class: `su-hub`,
    "aria-label": d(`setup.screen_preview`),
    children: [
      m(`div`, {
        class: `su-device${r ? ` lit` : ``}`,
        children: m(`div`, {
          class: `su-screen`,
          children: r
            ? m(`iframe`, {
                src: `/`,
                title: d(`setup.screen_preview`),
                tabIndex: -1,
                "aria-hidden": `true`,
              })
            : m(`span`, {
                class: `su-screen-empty`,
                children: d(`setup.your_pages_will_show_up_here`),
              }),
        }),
      }),
      m(`p`, {
        class: `su-device-state`,
        children: [
          m(`span`, { class: `su-dot${r ? ` on` : ``}` }),
          e.hubLit
            ? n.casts.length > 1
              ? d(`setup.showing_on_n_screens`, { n: n.casts.length })
              : d(`setup.showing_on_ip`, { ip: n.hub_ip })
            : e.seen
              ? d(`setup.open_on_ip`, { ip: e.seen })
              : n.hub_ip
                ? d(`setup.device_selected_ip`, { ip: n.hub_ip })
                : d(`setup.no_screen_yet`),
        ],
      }),
      i[t] && m(`p`, { class: `su-tip`, children: i[t] }),
    ],
  });
}
function $() {
  let [e, t] = v(null),
    [n, r] = v(0),
    [i, o] = v(0),
    [f, y] = v(!1),
    [x, S] = v(null),
    [w, T] = v(`cast`),
    [ee, D] = v({}),
    O = h([]),
    [k, A] = v(`default`),
    [j, M] = v(`general`),
    [N, F] = v(null),
    I = N ?? c.value?.theme.accent ?? b[0];
  s(() => document.documentElement.style.setProperty(`--accent-raw`, I), [I]);
  let [L, R] = v(!1),
    [z, B] = v(null),
    [V, H] = v(null),
    U = h(null),
    W = h(``),
    G = h(null),
    K = (e) => (U.current = e);
  if (
    (s(() => {
      (g(`GET`, `/api/admin/linux`).then(H, () => {}),
        C().then((e) => {
          (t(e),
            e.settings.onboarded &&
              (A(`keep`),
              new URLSearchParams(location.search).get(`step`) === `apps` &&
                (r(P.indexOf(`apps`)), o(P.indexOf(`apps`)))),
            y(!!e.settings.hub_ip && e.settings.onboarded),
            !e.settings.hub_ip &&
              (e.settings.clients.length || e.settings.others !== `none`) &&
              T(`web`));
        }));
    }, []),
    s(() => {
      G.current
        ?.querySelector(`[aria-current="step"]`)
        ?.scrollIntoView({ block: `nearest`, inline: `nearest` });
    }, [n, e !== null]),
    a.value,
    (document.title = d(`setup.welcome_to_dashhub`)),
    !e)
  )
    return m(p, { text: d(`editor.loading`) });
  let q = P[n],
    J = se(O.current),
    Y = !!V?.linux && (V.missing.length > 0 || V.ok !== void 0),
    X = P.filter(
      (e) => (e !== `configure` || J.length > 0) && (e !== `linux` || Y),
    ),
    Z = (e) => {
      (B(null), (U.current = null), r(P.indexOf(e)));
    },
    Q = {
      view: e,
      setView: t,
      hubLit: f,
      setHubLit: y,
      seen: x,
      setSeen: S,
      mode: w,
      setMode: T,
    },
    ue = async () => {
      (R(!0), B(null));
      try {
        let t = `${k}:${j}`;
        k !== `keep` &&
          W.current !== t &&
          ((c.value = (
            await g(`POST`, `/api/admin/starter`, { kind: k, landing: j })
          ).deck),
          (W.current = t));
        let n = c.value;
        (N &&
          n &&
          n.theme.accent !== N &&
          (await g(`PUT`, `/api/admin/deck`, {
            ...n,
            theme: { ...n.theme, accent: N },
          }),
          (c.value = { ...n, theme: { ...n.theme, accent: N } })),
          (await E({ onboarded: !0 })).restart || e.restart
            ? await te(`/edit`)
            : (location.href = `/edit`));
      } catch (e) {
        (B(e.message), R(!1));
      }
    },
    $ = async (e) => {
      (R(!0), B(null));
      try {
        (e && U.current && (await U.current()),
          !e && q === `apps` && (O.current = []),
          (U.current = null));
        let t =
          q === `apps` && se(O.current).length === 0
            ? P.indexOf(`done`)
            : n + 1;
        (P[t] === `linux` && !Y && t++, r(t), o(Math.max(i, t)));
      } catch (e) {
        B(e.message);
      } finally {
        R(!1);
      }
    };
  return m(`div`, {
    class: `ed su`,
    children: [
      m(`nav`, {
        class: `su-rail`,
        "aria-label": d(`setup.steps`),
        children: [
          m(`div`, {
            class: `su-brand`,
            children: [m(u, { size: 30, intro: !0 }), `DashHub`],
          }),
          m(`ol`, {
            ref: G,
            children: X.map((e, t) => {
              let r = P.indexOf(e);
              return m(
                `li`,
                {
                  children: m(`button`, {
                    type: `button`,
                    class: `su-stepbtn${r === n ? ` on` : ``}`,
                    "aria-current": r === n ? `step` : void 0,
                    disabled: L || r > i,
                    onClick: () => Z(e),
                    children: [
                      m(`span`, {
                        class: `su-num`,
                        children:
                          r < n ? m(l, { name: `check`, size: 14 }) : t + 1,
                      }),
                      d(ne[e]),
                    ],
                  }),
                },
                e,
              );
            }),
          }),
          m(`a`, {
            class: `btn ghost su-help`,
            href: `https://discord.gg/M5Wr5Np6JK`,
            target: `_blank`,
            rel: `noreferrer`,
            title: d(`setup.help_on_discord`),
            children: [
              m(l, { name: `discord`, size: 16 }),
              m(`span`, { children: d(`setup.help_on_discord`) }),
            ],
          }),
          q !== `done` &&
            m(`button`, {
              type: `button`,
              class: `btn ghost su-skipall`,
              disabled: L,
              onClick: () => Z(`done`),
              children: d(`setup.skip_setup`),
            }),
        ],
      }),
      m(`main`, {
        class: `su-main`,
        children: [
          m(
            `div`,
            {
              class: `su-step`,
              inert: L,
              children: [
                q === `welcome` && m(re, { ctx: Q }),
                q === `linux` && V && m(ie, { deps: V, setDeps: H }),
                q === `pc` && m(ae, { ctx: Q, onReady: K }),
                q === `hub` && m(oe, { ctx: Q, onReady: K }),
                q === `apps` &&
                  m(ce, {
                    ctx: Q,
                    onReady: K,
                    selections: ee,
                    setSelection: (e, t) => D((n) => ({ ...n, [e]: t })),
                    onApply: (e) => {
                      O.current = e;
                    },
                  }),
                q === `configure` && m(le, { apps: J, onReady: K }),
                q === `done` &&
                  m(de, {
                    ctx: Q,
                    pick: k,
                    setPick: A,
                    landing: j,
                    setLanding: M,
                    accent: I,
                    setAccent: F,
                  }),
              ],
            },
            `${q}-${a.value}`,
          ),
          m(`footer`, {
            class: `su-foot`,
            children: [
              m(`span`, {
                class: `su-count`,
                children: d(`setup.step_n_of_total`, {
                  n: X.indexOf(q) + 1,
                  total: X.length,
                }),
              }),
              z && m(`span`, { class: `su-error`, role: `alert`, children: z }),
              q === `done`
                ? m(`button`, {
                    type: `button`,
                    class: `btn primary`,
                    disabled: L,
                    onClick: () => void ue(),
                    children: [
                      d(L ? `setup.opening` : `setup.open_the_editor`),
                      m(l, { name: `chevron-right`, size: 16 }),
                    ],
                  })
                : m(_, {
                    children: [
                      q !== `welcome` &&
                        m(`button`, {
                          type: `button`,
                          class: `btn su-next`,
                          disabled: L,
                          onClick: () => void $(!1),
                          children: d(`setup.skip`),
                        }),
                      m(`button`, {
                        type: `button`,
                        class: `btn su-next${q === `hub` && !f && !x ? `` : ` primary`}`,
                        disabled: L,
                        onClick: () => void $(!0),
                        children: [
                          d(
                            q === `welcome`
                              ? `setup.get_started`
                              : `hub.continue`,
                          ),
                          m(l, { name: `chevron-right`, size: 16 }),
                        ],
                      }),
                    ],
                  }),
            ],
          }),
        ],
      }),
      m(fe, { ctx: Q, step: q }),
    ],
  });
}
((e.value = !0),
  await n().catch(console.error),
  t(),
  r(m($, {}), document.getElementById(`app`)));
