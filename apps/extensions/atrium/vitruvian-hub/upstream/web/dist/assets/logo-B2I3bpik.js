var e = Object.defineProperty,
  t = (t, n) => {
    let r = Object.setPrototypeOf({}, null);
    for (var i in t) e(r, i, { get: t[i], enumerable: !0 });
    return (
      n & 1 || e(r, Symbol.toStringTag, { value: `Module` }),
      n & 2 ? r : Object.preventExtensions(r)
    );
  };
(function () {
  let e = document.createElement(`link`).relList;
  if (e && e.supports && e.supports(`modulepreload`)) return;
  for (let e of document.querySelectorAll(`link[rel="modulepreload"]`)) n(e);
  new MutationObserver((e) => {
    for (let t of e)
      if (t.type === `childList`)
        for (let e of t.addedNodes)
          e.tagName === `LINK` && e.rel === `modulepreload` && n(e);
  }).observe(document, { childList: !0, subtree: !0 });
  function t(e) {
    let t = {};
    return (
      e.integrity && (t.integrity = e.integrity),
      e.referrerPolicy && (t.referrerPolicy = e.referrerPolicy),
      (t.credentials =
        e.crossOrigin === `use-credentials`
          ? `include`
          : e.crossOrigin === `anonymous`
            ? `omit`
            : `same-origin`),
      t
    );
  }
  function n(e) {
    if (e.ep) return;
    e.ep = !0;
    let n = t(e);
    fetch(e.href, n);
  }
})();
var n,
  r,
  i,
  a,
  o,
  s,
  c,
  l,
  u,
  d,
  f,
  p = Symbol.for(`pv`),
  m = {},
  h = [],
  g = /^m(i|n|o|s|text|space)$/,
  _ = Array.isArray,
  v = h.slice,
  y = Object.assign;
function b(e) {
  e && e.parentNode && e.remove();
}
function x(e, t, n) {
  var r,
    i,
    a,
    o = {},
    s = arguments.length;
  for (a in t)
    a == `key`
      ? (r = t[a])
      : a == `ref` && typeof e != `function`
        ? (i = t[a])
        : (o[a] = t[a]);
  return (
    s > 2 && (o.children = s > 3 ? v.call(arguments, 2) : n),
    S(e, o, r, i, null)
  );
}
function S(e, t, i, a, o) {
  var s = {
    type: e,
    props: t,
    key: i,
    ref: a,
    __k: null,
    __: null,
    __b: 0,
    __e: null,
    __c: null,
    constructor: p,
    __v: o || ++r,
    __i: -1,
    __u: 0,
  };
  return (!o && n.vnode && n.vnode(s), s);
}
function C(e) {
  return e.children;
}
function w(e, t) {
  ((this.props = e), (this.context = t), (this.__g = 0));
}
function T(e, t) {
  if (t == null) return e.__ && T(e.__, e.__i + 1);
  for (var n; t < e.__k.length; t++) if ((n = e.__k[t]) && n.__e) return n.__e;
  return typeof e.type != `function` || e.props.__P ? null : T(e);
}
function E(e) {
  var t,
    r = e.__v,
    i = r.__e,
    a = [],
    o = [],
    s = e.__P;
  s &&
    (((t = y({ constructor: p }, r)).__v = r.__v + 1),
    n.vnode && n.vnode(t),
    j(
      s,
      t,
      r,
      e.__n,
      s.namespaceURI,
      32 & r.__u ? [i] : null,
      a,
      i || T(r),
      32 & r.__u,
      o,
    ),
    (t.__v = r.__v),
    (t.__.__k[t.__i] = t),
    M(a, t, o),
    (r.__ = r.__e = null),
    t.__e != i && D(t));
}
function D(e) {
  if ((e = e.__) && e.__c && !e.props.__P)
    return (
      (e.__e = null),
      e.__k.some(function (t) {
        return t && (e.__e = t.__e);
      }),
      D(e)
    );
}
function ee(e) {
  ((8 & e.__g || ((e.__g |= 8), a.push(e), s++)) && o == n.debounceRendering) ||
    ((o = n.debounceRendering) || queueMicrotask)(O);
}
function O() {
  try {
    for (var e, t = 1; a.length;)
      (a.length > t && a.sort(c),
        (e = a.shift()),
        (t = a.length),
        8 & e.__g && E(e));
  } finally {
    (s = a.length) && (o || queueMicrotask)(O);
  }
}
function te(e, t, n, r, i, a, o, s, c, l, u) {
  var d,
    f,
    p,
    g,
    _,
    v,
    y = r.__k || h,
    b = t.length;
  for (c = ne(n, t, y, c, b), d = 0; d < b; d++)
    (p = n.__k[d]) != null &&
      ((f = (~p.__i && y[p.__i]) || m),
      (p.__i = d),
      (v = j(e, p, f, i, a, o, s, c, l, u)),
      (g = p.__e),
      (f.ref != p.ref || 8 & f.__u) &&
        (f.ref && le(f.ref, null, p, f), p.ref && u.push(p.ref, p.__c || g, p)),
      (_ ||= g),
      4 & p.__u
        ? ((c = re(p, c, e, !f.__v)), f.__e && (f.__e = null))
        : typeof p.type == `function` && v !== void 0
          ? (c = v)
          : g && (c = g.nextSibling),
      (p.__u &= -21));
  return ((n.__e = _), c);
}
function ne(e, t, n, r, i) {
  var a,
    o,
    s,
    c,
    l,
    u,
    d,
    f,
    m,
    h = n.length,
    g = h,
    v = 0,
    y = 0,
    b = (e.__k = Array(i));
  for (a = 0; a < i; a++)
    (o = t[a]) != null && typeof o != `boolean` && typeof o != `function`
      ? (typeof o != `object` || o.constructor === String
          ? (o = b[a] = S(null, o))
          : _(o)
            ? (o = b[a] = S(C, { children: o }))
            : o.constructor === p && o.__b
              ? (o = b[a] = S(o.type, o.props, o.key, o.ref, o.__v))
              : (b[a] = o),
        (c = a + v),
        (o.__ = e),
        (o.__b = e.__b + 1),
        (s = null),
        ~(l = o.__i = ie(o, n, c, g)) && (g--, (s = n[l]) && (s.__u |= 2)),
        s && s.__v
          ? ((o.__u |= 16),
            l == c - 1
              ? v--
              : l == c + 1
                ? v++
                : l != c && (l > c ? v-- : v++, (y = 1)))
          : (~l || (i > h ? v-- : i < h && v++),
            typeof o.type != `function` && (o.__u |= 4)))
      : (b[a] = null);
  if (y) {
    for (u = [], d = [], a = 0; a < i; a++)
      if ((o = b[a]) && 16 & o.__u) {
        for (v = 0, f = u.length; v < f;)
          u[(m = (v + f) >> 1)] < o.__i ? (v = m + 1) : (f = m);
        ((u[v] = o.__i), (d[a] = v + 1));
      }
    for (v = u.length; a--;) d[a] && (d[a] == v ? v-- : (b[a].__u |= 4));
  }
  if (g)
    for (a = 0; a < h; a++)
      !(s = n[a]) || 2 & s.__u || (s.__e == r && (r = T(s)), ue(s, s));
  return r;
}
function re(e, t, n, r) {
  var i, a, o, s;
  if (typeof e.type == `function`) {
    if (e.props.__P) return t;
    if ((i = e.__k))
      for (a = 0; a < i.length; a++)
        i[a] && ((i[a].__ = e), (t = re(i[a], t, n, !1)));
    return t;
  }
  for (
    t && !t.parentNode && (t = T(e)) && !t.parentNode && (t = null),
      o = e.__e,
      s = t;
    s && s.nodeType == 8;
  )
    s = s.nextSibling;
  for (
    o != s &&
      (!r && n.moveBefore && o.parentNode
        ? n.moveBefore(o, t)
        : n.insertBefore(o, t || null)),
      t = o;
    (t &&= t.nextSibling) && t.nodeType == 8 && !t.data.startsWith(`$s`);
  );
  return t;
}
function ie(e, t, n, r) {
  var i,
    a = e.key,
    o = e.type,
    s = t[n],
    c = s && !(2 & s.__u);
  if ((s === null && a == null) || (c && a == s.key && o == s.type)) return n;
  if (r > +!!c) {
    for (i = n - 1; i >= 0; i--)
      if ((s = t[i]) && !(2 & s.__u) && a == s.key && o == s.type) return i;
    for (i = n + 1; i < t.length; i++)
      if ((s = t[i]) && !(2 & s.__u) && a == s.key && o == s.type) return i;
  }
  return -1;
}
function k(e, t, n) {
  ((n ??= ``), t[0] == `-` ? e.setProperty(t, n) : (e[t] = n));
}
function ae(e, t, n, r, i) {
  var a, o;
  if (t == `style`) {
    if (typeof n == `string`) e.style.cssText = n;
    else {
      if ((typeof r == `string` && (e.style.cssText = r = ``), r))
        for (t in r) (n && t in n) || k(e.style, t);
      if (n) for (t in n) (r && n[t] == r[t]) || k(e.style, t, n[t]);
    }
  } else if (t[0] == `o` && t[1] == `n`)
    (typeof n != `function` && (n = null),
      typeof r != `function` && (r = null),
      ((e.__e ||= {})[t] = n),
      (n && r) ||
        ((o = f[t] || (f[t] = A(t))),
        ((e.__a ||= {})[t] = d),
        (a = t != (t = t.replace(u, `$1`))),
        (t = t.slice(2))[0] < `a` && (t = t.toLowerCase()),
        n ? e.addEventListener(t, o, a) : e.removeEventListener(t, o, a)));
  else {
    if (i == `http://www.w3.org/2000/svg`)
      t = t.replace(/xlink(H|:h)/, `h`).replace(/sName$/, `s`);
    else if (
      t != `width` &&
      t != `height` &&
      t != `href` &&
      t != `list` &&
      t != `form` &&
      t != `tabIndex` &&
      t != `download` &&
      t != `rowSpan` &&
      t != `colSpan` &&
      t != `role` &&
      t != `popover` &&
      t in e
    )
      try {
        e[t] = n ?? ``;
        return;
      } catch {}
    if (typeof n == `function`) return;
    n == null || (!1 === n && t[4] != `-`)
      ? e.removeAttribute(t)
      : e.setAttribute(t, t == `popover` && n == 1 ? `` : n);
  }
}
function A(e) {
  return function (t) {
    var r = this.__e;
    if (r) {
      if (((r = r[e]), t[l] == null)) t[l] = d++;
      else if (t[l] < this.__a[e]) return;
      return r(n.event ? n.event(t) : t);
    }
  };
}
function j(e, t, r, i, a, o, s, c, l, u) {
  var d,
    f,
    m,
    g,
    v,
    x,
    S,
    E,
    D,
    ee,
    O,
    ne,
    re,
    ie,
    k,
    ae,
    A,
    j,
    M = t.type;
  if (t.constructor !== p) return null;
  (128 & r.__u &&
    ((l = 32 & r.__u), (d = r.__c.__z)) &&
    ((t.__u |= l),
    (f = o = []),
    d.nodeType == 8 ? (c = oe(d, o)) : o.push(d),
    (c = o[0] || c)),
    (d = n.__b) && d(t));
  e: if (typeof M == `function`) {
    m = s.length;
    try {
      if (
        ((E = t.props),
        (D = (d = M.prototype) && d.render),
        (ee = (d = M.contextType) && i[d.__c]),
        (O = d ? (ee ? ee.props.value : d.__) : i),
        (g = r.__c)
          ? ((t.__c = g), 2 & g.__g && (g.__g |= 1))
          : (D
              ? (t.__c = g = new M(E, O))
              : ((t.__c = g = new w(E, O)),
                (g.constructor = M),
                (g.render = de)),
            ee && ee.sub(g),
            g.state || (g.state = {}),
            (g.__n = i),
            (g.__g |= 8),
            (g.__h = []),
            (g.__k = [])),
        D &&
          (g.__s || (g.__s = g.state),
          M.getDerivedStateFromProps &&
            (g.__s == g.state && (g.__s = y({}, g.__s)),
            y(g.__s, M.getDerivedStateFromProps(E, g.__s)))),
        (v = g.props),
        (x = g.state),
        (g.__v = t),
        r.__c)
      ) {
        if (
          (E !== v &&
            D &&
            !M.getDerivedStateFromProps &&
            g.componentWillReceiveProps &&
            g.componentWillReceiveProps(E, O),
          (t.__v == r.__v && !(8 & g.__g)) ||
            (!(4 & g.__g) &&
              g.shouldComponentUpdate &&
              !1 === g.shouldComponentUpdate(E, g.__s, O)))
        ) {
          (t.__v != r.__v && ((g.props = E), (g.state = g.__s), (g.__g &= -9)),
            (t.__e = r.__e),
            (t.__k = r.__k),
            t.__k.some(function (e) {
              e && (e.__ = t);
            }),
            h.push.apply(g.__h, g.__k),
            (g.__k = []),
            g.__h.length && s.push(g),
            (c = T(r)));
          break e;
        }
        (g.componentWillUpdate && g.componentWillUpdate(E, g.__s, O),
          D &&
            g.componentDidUpdate &&
            g.__h.push(function () {
              g.componentDidUpdate(v, x, S);
            }));
      } else
        (D &&
          !M.getDerivedStateFromProps &&
          g.componentWillMount &&
          g.componentWillMount(),
          D && g.componentDidMount && g.__h.push(g.componentDidMount));
      ((g.context = O),
        (g.props = E),
        (g.__P = e),
        (g.__g &= -5),
        (ne = n.__r),
        (re = D ? 25 : 0));
      do
        ((g.__g &= -9),
          ne && ne(t),
          (d = g.render(g.props, (g.state = g.__s), g.context)));
      while (8 & g.__g && ++re < 25);
      (D && (h.push.apply(g.__h, g.__k), (g.__k = [])),
        (g.state = g.__s),
        g.getChildContext && (i = y({}, i, g.getChildContext())),
        D &&
          r.__c &&
          g.getSnapshotBeforeUpdate &&
          (S = g.getSnapshotBeforeUpdate(v, x)),
        (ie = d && d.type === C && d.key == null ? d.props.children : d),
        E.__P &&
          ((d = c),
          (a = (e = E.__P).namespaceURI),
          (l = o = null),
          r.props &&
            r.props.__P != e &&
            (r.__k.some(function (e) {
              e && ue(e, e);
            }),
            (r.__k = null)),
          (c = r.__k ? T(r, 0) : null)),
        (c = te(e, _(ie) ? ie : [ie], t, r, i, a, o, s, c, l, u)),
        E.__P && ((t.__e = null), (c = d)),
        (t.__u &= -161),
        f && f.some(b),
        g.__h.length && s.push(g),
        1 & g.__g && (g.__g &= -4));
    } catch (e) {
      if (((s.length = m), (t.__v = null), l || o)) {
        if (e && e.then) {
          if (((t.__u |= 128 | l), o)) {
            for (
              ~(A = o.indexOf(c || void 0)) || (A = o.length);
              (j = o[A - 1]) && j.nodeType == 8;
            )
              A--;
            for (; A < o.length; A++)
              if ((j = o[A])) {
                if (((o[A] = null), k)) {
                  if (j == ae) break;
                } else {
                  if (j.nodeType != 8) break;
                  j.data.startsWith(`$s`) && (ae = oe((k = j)));
                }
              }
          }
          if (!k) {
            for (; c && c.nodeType == 8 && c.nextSibling;) c = c.nextSibling;
            k = c;
          }
          ((d = oe((k = t.__c.__z || (t.__c.__z = k))))
            ? ((t.__e = k), (c = d))
            : (t.__e = c),
            (c &&= c.nextSibling));
        } else o && o.some(b);
      } else t.__e = r.__e;
      ((t.__k ||= r.__k || []), (e && e.then) || se(t), n.__e(e, t, r));
    }
  } else c = t.__e = ce(r.__e, t, r, i, a, o, s, l, u, e);
  return ((d = n.diffed) && d(t), c);
}
function oe(e, t) {
  if (e && e.nodeType == 8 && e.data.startsWith(`$s`))
    for (var n = 1; (e = e.nextSibling);) {
      if (e.nodeType == 8) {
        if (e.data.startsWith(`$s`)) n++;
        else if (e.data.startsWith(`/$s`) && !--n) return e;
      }
      t && t.push(e);
    }
}
function se(e) {
  e && (e.__c && (e.__c.__g |= 4), e.__k && e.__k.some(se));
}
function M(e, t, r) {
  for (var i = 0; i < r.length;) le(r[i++], r[i++], r[i++]);
  (n.__c && n.__c(t, e),
    e.some(function (t) {
      try {
        ((e = t.__h),
          (t.__h = []),
          e.some(function (e) {
            e.call(t);
          }));
      } catch (e) {
        n.__e(e, t.__v);
      }
    }));
}
function ce(e, t, r, i, a, o, s, c, l, u) {
  var d,
    f,
    p,
    h,
    y,
    x,
    S,
    C,
    w = r.props || m,
    E = t.props,
    D = t.type;
  if (
    (D == `svg`
      ? (a = `http://www.w3.org/2000/svg`)
      : D == `math`
        ? (a = `http://www.w3.org/1998/Math/MathML`)
        : (a ||= `http://www.w3.org/1999/xhtml`),
    o)
  ) {
    for (d = 0; d < o.length; d++)
      if ((y = o[d]) && (D ? y.localName == D : y.nodeType == 3)) {
        ((e = y), (o[d] = null));
        break;
      }
  }
  if (!e) {
    if (((C = u.ownerDocument || document), !D)) return C.createTextNode(E);
    ((e = C.createElementNS(a, D, E.is ? E : u)),
      (c &&= (n.__m && n.__m(t, o), !1)),
      (o = null));
  }
  if (D) {
    if (
      ((u = (D == `template` && e.content) || e),
      (o =
        D == `textarea` && E.defaultValue != null
          ? null
          : o && v.call(u.childNodes)),
      !c && o)
    )
      for (w = {}, d = 0; d < e.attributes.length; d++)
        w[(y = e.attributes[d]).name] = y.value;
    for (d in w)
      ((y = w[d]),
        d == `dangerouslySetInnerHTML`
          ? (p = y)
          : d == `children` ||
            d in E ||
            (d == `value` && `defaultValue` in E) ||
            (d == `checked` && `defaultChecked` in E) ||
            ae(e, d, null, y, a));
    for (d in E)
      ((y = E[d]),
        d == `children`
          ? (h = y)
          : d == `dangerouslySetInnerHTML`
            ? (f = y)
            : d == `value`
              ? (x = y)
              : d == `checked`
                ? (S = y)
                : (c && typeof y != `function`) ||
                  w[d] === y ||
                  ae(e, d, y, w[d], a));
    (f
      ? (c ||
          (p && (f.__html == p.__html || f.__html == e.innerHTML)) ||
          (e.innerHTML = f.__html),
        (t.__k = []))
      : (p && (e.textContent = ``),
        (D == `foreignObject` ||
          (a == `http://www.w3.org/1998/Math/MathML` && g.test(D))) &&
          (a = `http://www.w3.org/1999/xhtml`),
        te(
          u,
          _(h) ? h : [h],
          t,
          r,
          i,
          a,
          o,
          s,
          o ? o[0] : r.__k && T(r, 0),
          c,
          l,
        ),
        o && o.some(b)),
      (c && D != `textarea`) ||
        ((d = `value`),
        D == `progress` && x == null
          ? e.removeAttribute(d)
          : x == null ||
            (x === e[d] && (D != `progress` || x)) ||
            ae(e, d, x, w[d], a),
        (d = `checked`),
        S != null && S != e[d] && ae(e, d, S, w[d], a)));
  } else w === E || (c && e.data == E) || (e.data = E);
  return e;
}
function le(e, t, r, i) {
  try {
    typeof e == `function`
      ? t
        ? (t.__x = e(t) || 1)
        : (i &&= i.__c || i.__e) &&
          (t = i.__x) &&
          ((i.__x = null), typeof t == `function` ? t() : e(null))
      : (e.current = t);
  } catch (e) {
    n.__e(e, r);
  }
}
function ue(e, t, r) {
  var i, a, o, s;
  if (
    (n.unmount && n.unmount(e),
    !(i = e.ref) || (i.current && i.current != e.__e) || le(i, null, t, e),
    (i = e.__c))
  ) {
    if (i.componentWillUnmount)
      try {
        i.componentWillUnmount();
      } catch (e) {
        n.__e(e, t);
      }
    i.__P = i.__n = null;
  }
  if ((i = e.__k))
    for (s = 0; s < i.length; s++)
      i[s] && ue(i[s], t, typeof e.type != `function` || (r && !e.props.__P));
  (!r &&
    (i = e.__c) &&
    (i = i.__z) &&
    (a = oe(i, (o = []))) &&
    (i == e.__e && o.some(b), b(a), b(i)),
    r || b(e.__e),
    (e.__e = e.__c = e.__ = null));
}
function de(e, t, n) {
  return this.constructor(e, n);
}
function fe(e, t) {
  var r, i, a, o;
  (n.__ && n.__(e, t),
    t.nodeType == 9 && (t = t.documentElement),
    (i = (r = e && 32 & e.__u) ? null : t.__k),
    (t.__k = S(C, { children: [e] })),
    (a = []),
    (o = []),
    j(
      t,
      t.__k,
      i || m,
      m,
      t.namespaceURI,
      i ? null : t.firstChild ? v.call(t.childNodes) : null,
      a,
      i ? i.__e : t.firstChild,
      r,
      o,
    ),
    M(a, t.__k, o),
    (t.__k.props.children = null));
}
((n = {
  __e: function (e, t, n, r) {
    for (var i, a, o; (t = t.__);)
      if ((i = t.__c) && !(1 & i.__g)) {
        i.__g |= 4;
        try {
          if (
            ((o = (a = i.constructor) && a.getDerivedStateFromError) &&
              i.setState(a.getDerivedStateFromError(e)),
            i.componentDidCatch && (i.componentDidCatch(e, r || {}), (o = 1)),
            o && 8 & i.__g)
          )
            return void (i.__g |= 2);
        } catch (t) {
          e = t;
        }
      }
    throw ((s = 0), e);
  },
}),
  (r = 0),
  (i = function (e) {
    return e != null && e.constructor === p;
  }),
  (w.prototype.setState = function (e, t) {
    var n = this.__s;
    ((n && n != this.state) || (n = this.__s = y({}, this.state)),
      typeof e == `function` && (e = e(y({}, n), this.props)),
      e && (y(n, e), this.__v && (t && this.__k.push(t), ee(this))));
  }),
  (w.prototype.forceUpdate = function (e) {
    this.__v && ((this.__g |= 4), e && this.__h.push(e), ee(this));
  }),
  (w.prototype.render = C),
  (a = []),
  (s = 0),
  (c = function (e, t) {
    return e.__v.__b - t.__v.__b;
  }),
  (l = Symbol()),
  (u = /(PointerCapture)$|Capture$/i),
  (d = 0),
  (f = {}));
var pe = t({
    useCallback: () => je,
    useContext: () => Me,
    useDebugValue: () => Ne,
    useEffect: () => L,
    useErrorBoundary: () => Pe,
    useId: () => Fe,
    useImperativeHandle: () => ke,
    useLayoutEffect: () => Oe,
    useMemo: () => Ae,
    useReducer: () => De,
    useRef: () => R,
    useState: () => I,
  }),
  N,
  P,
  me,
  he,
  ge = Object.is,
  _e = 0,
  ve = [],
  ye = [],
  F = n,
  be = F.__b,
  xe = F.__r,
  Se = F.diffed,
  Ce = F.__c,
  we = F.unmount,
  Te = F.__;
function Ee(e, t) {
  (F.__h && F.__h(P, e, _e || t), (_e = 0));
  var n = P.__H || (P.__H = { __: [], __h: [] });
  return (e >= n.__.length && n.__.push({}), n.__[e]);
}
function I(e) {
  return ((_e = 1), De(Ue, e));
}
function De(e, t, n) {
  var r = Ee(N++, 2);
  if (
    ((r.t = e),
    !r.__c &&
      ((r.__ = [
        n ? n(t) : Ue(void 0, t),
        function (e) {
          var t = (r.__N || r.__)[0],
            n = r.t(t, e);
          ge(t, n) || ((r.__N = [n, r.__[1]]), r.__c.setState({}));
        },
      ]),
      (r.__c = P),
      !P.__f))
  ) {
    P.__f = !0;
    var i = P.shouldComponentUpdate;
    P.shouldComponentUpdate = function (e, t, n) {
      var r = this.__H;
      if (!r) return !0;
      var a = !1,
        o = this.props != e;
      if (
        (r.__.some(function (e) {
          e.__N && ((a = !0), ge(e.__[0], e.__N[0]) || (o = !0));
        }),
        i)
      ) {
        var s = i.call(this, e, t, n);
        return a ? s || o : s;
      }
      return !a || o;
    };
  }
  return r.__;
}
function L(e, t) {
  var n = Ee(N++, 3);
  !F.__s &&
    He(n.__H, t) &&
    ((n.__P = !0), (n.__ = e), (n.u = t), P.__H.__h.push(n));
}
function Oe(e, t) {
  var n = Ee(N++, 4);
  !F.__s &&
    He(n.__H, t) &&
    ((n.__P = !1), (n.__ = e), (n.u = t), P.__h.push(n));
}
function R(e) {
  return (
    (_e = 5),
    Ae(function () {
      return { current: e };
    }, [])
  );
}
function ke(e, t, n) {
  ((_e = 6),
    Oe(
      function () {
        if (typeof e == `function`) {
          var n = e(t());
          return function () {
            (e(null), typeof n == `function` && n());
          };
        }
        if (e)
          return (
            (e.current = t()),
            function () {
              return (e.current = null);
            }
          );
      },
      n == null ? n : n.concat(e),
    ));
}
function Ae(e, t) {
  var n = Ee(N++, 7);
  return (He(n.__H, t) && ((n.__ = e()), (n.__H = t)), n.__);
}
function je(e, t) {
  return (
    (_e = 8),
    Ae(function () {
      return e;
    }, t)
  );
}
function Me(e) {
  var t = P.context[e.__c],
    n = Ee(N++, 9);
  return (
    (n.c = e),
    t ? (n.__ ?? ((n.__ = !0), t.sub(P)), t.props.value) : e.__
  );
}
function Ne(e, t) {
  F.useDebugValue && F.useDebugValue(t ? t(e) : e);
}
function Pe(e) {
  var t = Ee(N++, 10),
    n = I();
  return (
    (t.__ = e),
    P.componentDidCatch ||
      (P.componentDidCatch = function (e, r) {
        (t.__ && t.__(e, r), n[1](e));
      }),
    [
      n[0],
      function () {
        return n[1]();
      },
    ]
  );
}
function Fe() {
  var e = Ee(N++, 11);
  if (!e.__) {
    for (var t = P.__v; !t.__m && t.__;) t = t.__;
    var n = t.__m || (t.__m = [0, 0]);
    e.__ = `P` + n[0] + `-` + n[1]++;
  }
  return e.__;
}
function Ie() {
  var e;
  do {
    for (; (e = ye.shift());)
      try {
        Be(e);
      } catch (t) {
        F.__e(t, { __: (e = e.__P) && e.__v });
      }
    for (; (e = ve.shift());) {
      var t = e.__H;
      if (e.__P && t)
        try {
          (t.__h.some(Be), t.__h.some(Ve), (t.__h = []));
        } catch (n) {
          ((t.__h = []), F.__e(n, e.__v));
        }
    }
  } while (ye.length);
}
((F.__b = function (e) {
  ((P = null), be && be(e));
}),
  (F.__ = function (e, t) {
    (e && t.__k && t.__k.__m && (e.__m = t.__k.__m), Te && Te(e, t));
  }),
  (F.__r = function (e) {
    (xe && xe(e), (N = 0));
    var t = (P = e.__c).__H;
    (t &&
      (me == P ? (P.__h = []) : (t.__h.some(Be), t.__h.some(Ve), (N = 0)),
      (t.__h = []),
      t.__.some(function (e) {
        (e.__N && (e.__ = e.__N), (e.u = e.__N = void 0));
      })),
      (me = P));
  }),
  (F.diffed = function (e) {
    Se && Se(e);
    var t = e.__c;
    (t &&
      t.__H &&
      (t.__H.__h.length && ze(ve.push(t)),
      t.__H.__.some(function (e) {
        e.u && (e.__H = e.u);
      })),
      (me = P = null));
  }),
  (F.__c = function (e, t) {
    (t.some(function (e) {
      try {
        (e.__h.some(Be),
          (e.__h = e.__h.filter(function (e) {
            return !e.__ || Ve(e);
          })));
      } catch (t) {
        e.__h = [
          function () {
            throw t;
          },
        ];
      }
    }),
      Ce && Ce(e, t));
  }),
  (F.unmount = function (e) {
    we && we(e);
    var t,
      n,
      r = e.__c;
    r &&
      r.__H &&
      (r.__H.__.some(function (r) {
        try {
          if (r.__P && r.__c) {
            if (n === void 0) {
              for (n = e.__; n && (!n.__c || !n.__c.__P);) n = n.__;
              n &&= n.__c;
            }
            ((r.__P = n), ze(ye.push(r)));
          } else Be(r);
        } catch (e) {
          t = e;
        }
      }),
      (r.__H = void 0),
      t && F.__e(t, r.__v));
  }));
var Le = typeof requestAnimationFrame == `function`;
function Re(e) {
  var t,
    n = function () {
      (clearTimeout(r), Le && cancelAnimationFrame(t), setTimeout(e));
    },
    r = setTimeout(n, 35);
  Le && (t = requestAnimationFrame(n));
}
function ze(e) {
  (e != 1 && he == F.requestAnimationFrame) ||
    ((he = F.requestAnimationFrame) || Re)(Ie);
}
function Be(e) {
  var t = P,
    n = e.__c;
  (typeof n == `function` && ((e.__c = void 0), n()), (P = t));
}
function Ve(e) {
  var t = P;
  ((e.__c = e.__()), (P = t));
}
function He(e, t) {
  return (
    !e ||
    e.length != t.length ||
    t.some(function (t, n) {
      return !ge(t, e[n]);
    })
  );
}
function Ue(e, t) {
  return typeof t == `function` ? t(e) : t;
}
var We = {
    "access.access": `Access`,
    "access.address_to_open": `Address to open`,
    "access.copy": `Copy`,
    "access.copied": `Copied`,
    "access.open_it_in_the_browser_of": `Open it in the browser of the tablet, phone or other computer. It only works on your local network.`,
    "access.it_will_work_after_dashhub_restarts": `It will work once DashHub restarts.`,
    "access.view": `View`,
    "access.control": `Control`,
    "access.no_one": `No one`,
    "access.cast_device_can_control": `Cast device, can control`,
    "access.connected": `Connected`,
    "access.not_connected": `Not connected`,
    "access.what_ip_can_do": `What {ip} can do`,
    "access.remove_ip": `Remove {ip}`,
    "access.no_device_allowed_yet": `No device allowed yet. Open the address on the device: it will show up here, and you can allow it in one click.`,
    "access.tried_to_connect": `Tried to connect`,
    "access.allow_ip": `Allow {ip}`,
    "access.device_address": `Device address`,
    "access.add": `Add`,
    "access.view_the_device_sees_the_pages": `View: the device sees the pages, but its taps do nothing. Control: it can do everything, starting apps and commands included.`,
    "access.every_other_device_on_the_network": `Every other device on the network`,
    "access.other_devices_get_an_error_page": `Other devices get an error page. This is the safest setting.`,
    "access.any_device_on_your_network_can_see": `Any device on your local network can see your pages, notifications and messages included, without being able to press anything.`,
    "access.any_device_on_your_network_can_press": `Any device on your local network will be able to press your keys, and so start apps and commands on this PC. Keep this for a network where you know everyone.`,
    "access.let_every_device_control_this_pc": `Let the whole network control this PC`,
    "access.cancel": `Cancel`,
    "access.who_can_use_it": `Who can use it`,
    "access.only_devices_you_allow": `Only this PC and the devices in this list can reach the pages. Settings never open anywhere but on this PC.`,
    "access.dashhub_recognizes_devices_by_their_ip": `DashHub recognizes devices by their IP address. Give them a fixed address in your router's settings, or you'll have to allow them again if it changes.`,
  },
  Ge = {
    "automate.back_to_the_editor": `Back to the editor`,
    "automate.tab_automations": `Automations`,
    "automate.tab_sequences": `Sequences`,
    "automate.tab_templates": `Templates`,
    "automate.tab_activity": `Activity`,
    "automate.runs_in_the_background": `Automations run on the PC, even when this page is closed.`,
    "automate.n_failed_today": `Failed runs in the last 24 hours: {n}`,
    "automate.step_when": `When`,
    "automate.step_only_if": `Only if`,
    "automate.step_then": `Then`,
    "automate.step_options": `Options`,
    "automate.kind_time": `At a set time`,
    "automate.kind_time_hint": `Every day or on the days you pick`,
    "automate.kind_interval": `On a timer`,
    "automate.kind_interval_hint": `Every few minutes`,
    "automate.kind_when": `A condition is met`,
    "automate.kind_when_hint": `Like CPU above 90% or OBS going live`,
    "automate.kind_change": `A value changes`,
    "automate.kind_change_hint": `A new song, another app in front`,
    "automate.kind_start": `DashHub starts`,
    "automate.kind_start_hint": `Once, when the PC is ready`,
    "automate.every": `Every`,
    "automate.minutes": `minutes`,
    "automate.seconds": `seconds`,
    "automate.and_it_stays_true_for": `and it stays true for`,
    "automate.change_hint": `It runs each time this value changes. Add Only if conditions to keep just the changes you care about.`,
    "automate.pick_a_value": `No value picked yet`,
    "automate.when_path_changes": `When {path} changes`,
    "automate.every_n_minutes": `Every {n} min`,
    "automate.only_if_hint": `Optional. When the trigger fires, the actions run only if these conditions are true at that moment.`,
    "automate.remove_the_filter": `Remove the conditions`,
    "automate.at_most_once_every": `Run at most once every`,
    "automate.options_hint": `0 means no limit. An automation that is still running never starts a second time.`,
    "automate.run_now": `Run now`,
    "automate.ran_on_the_pc": `Ran on the PC.`,
    "automate.running_now": `Running now`,
    "automate.check_then_turn_on": `Paused. Check its settings, then turn it on.`,
    "automate.next_run": `Next run: {when}`,
    "automate.listening": `On, waiting for its trigger`,
    "automate.last_run_ok": `Last run {when}`,
    "automate.last_run_failed": `Last run failed {when}`,
    "automate.automations_intro": `An automation runs actions by itself: at a set time, on a timer, or when something changes on the PC.`,
    "automate.start_from_a_template": `Start from a template`,
    "automate.templates": `Templates`,
    "automate.templates_intro": `Ready-made automations and sequences. Add one and change whatever you want.`,
    "automate.show_all": `All`,
    "automate.show_automation": `Automations`,
    "automate.show_sequence": `Sequences`,
    "automate.kind_label_automation": `Automation`,
    "automate.kind_label_sequence": `Sequence`,
    "automate.needs": `Needs {names}`,
    "automate.get_the_extension": `Get the extension`,
    "automate.use_this_template": `Use this template`,
    "automate.sequence_added": `Sequence added. A key can run it with Run a sequence.`,
    "automate.automation_added_paused": `Automation added, paused. Check it, then turn it on.`,
    "automate.activity": `Activity`,
    "automate.activity_intro": `The last 60 runs since DashHub started, with their errors.`,
    "automate.nothing_ran_yet": `Nothing has run yet`,
    "automate.run_by_hand": `Run by hand`,
    "automate.run_by_trigger": `Triggered`,
    "automate.sequence_hint": `Keys and automations run these actions in order with Run a sequence.`,
    "automate.tpl_night": `Night mode`,
    "automate.tpl_night_desc": `At 11:30 pm, mutes the PC, says good night on the hub and turns the screens off.`,
    "automate.tpl_night_note": `Good night`,
    "automate.tpl_break": `Hourly break`,
    "automate.tpl_break_desc": `Every hour, a reminder on the hub to get up and stretch.`,
    "automate.tpl_break_note": `Time for a break`,
    "automate.tpl_break_body": `Get up, stretch, drink some water.`,
    "automate.tpl_cpu": `Hot CPU alert`,
    "automate.tpl_cpu_desc": `Warns you when the CPU stays above 90% for 30 seconds, at most once every 10 minutes.`,
    "automate.tpl_cpu_note": `Your CPU is working hard`,
    "automate.tpl_cpu_body": `Load at {system.cpu}%`,
    "automate.tpl_morning": `Morning routine`,
    "automate.tpl_morning_desc": `On weekdays at 9:00, says good morning and opens your calendar.`,
    "automate.tpl_morning_note": `Good morning`,
    "automate.tpl_song": `Now playing`,
    "automate.tpl_song_desc": `Shows the song on the hub each time the track changes.`,
    "automate.tpl_live": `Going live`,
    "automate.tpl_live_desc": `When OBS starts streaming, pauses your music and confirms on the hub.`,
    "automate.tpl_live_note": `You're live`,
    "automate.tpl_afk": `Away from keyboard`,
    "automate.tpl_afk_desc": `Pauses the music, mutes the mic and locks the PC.`,
    "automate.tpl_golive": `Start the stream`,
    "automate.tpl_golive_desc": `Starts streaming and recording in OBS at the same time.`,
    "automate.tpl_golive_note": `Stream and recording started`,
    "automate.tpl_endlive": `End the stream`,
    "automate.tpl_endlive_desc": `Stops streaming and recording in OBS.`,
    "automate.tpl_endlive_note": `Stream over`,
    "automate.tpl_meeting": `Meeting mode`,
    "automate.tpl_meeting_desc": `Pauses the music and lowers the PC volume by 20.`,
    "automate.tpl_meeting_note": `Meeting mode on`,
    "automate.tpl_counter": `Counter`,
    "automate.tpl_counter_desc": `Adds 1 to a variable and shows the new total on the hub.`,
    "automate.tpl_counter_note": `Counter`,
    "automate.kind_timer": `A timer ends`,
    "automate.kind_timer_hint": `Ring another screen, start a sequence`,
    "automate.any_timer": `Any timer`,
    "automate.when_any_timer_ends": `When a timer ends`,
    "automate.when_name_ends": `When {name} ends`,
    "automate.timer_hint": `It runs on the PC, even if no screen shows the timer.`,
  },
  Ke = {
    "editor.restore_default_layout": `Restore default pages and profiles`,
    "editor.restore_default_layout_hint": `Replaces your current pages and profiles and saves a local backup. Connections and credentials are kept.`,
    "editor.confirm_restore_layout": `Restore pages and profiles`,
    "editor.restoring_layout": `Restoring…`,
    "editor.default_layout_restored": `Default pages and profiles restored.`,
    "editor.that_spot_is_taken_or_goes": `That spot is taken or goes off the page.`,
    "editor.name_w_by_h": `{name}, {w} by {h}`,
    "editor.extension_turned_off": `Extension turned off`,
    "editor.widget_failed": `This widget ran into an error`,
    "editor.this_page_is_empty_pick_an": `This page is empty. Pick an item from the library on the left.`,
    "editor.drag_an_item_to_move_it": `Drag an item from the library to where you want it. On the page, drag an item to move it or pull an edge or a corner to resize it.`,
    "editor.decrease_label": `Decrease {label}`,
    "editor.increase_label": `Increase {label}`,
    "editor.content": `Content`,
    "editor.behavior": `Behavior`,
    "editor.appearance": `Appearance`,
    "editor.button": `Button`,
    "editor.not_enough_room_there": `Not enough room there.`,
    "editor.duplicate_ctrl_d": `Duplicate (Ctrl+D)`,
    "editor.duplicate": `Duplicate`,
    "editor.delete_del": `Delete (Del)`,
    "editor.delete": `Delete`,
    "editor.name_settings": `{name} settings`,
    "editor.these_settings_apply_to_the_whole": `These settings apply to the whole extension, not just this item.`,
    "editor.conditional_display": `Conditional display`,
    "editor.size_and_position": `Size and position`,
    "editor.width": `Width`,
    "editor.height": `Height`,
    "editor.column": `Column`,
    "editor.row": `Row`,
    "editor.the_unit_is_one_button_0": `The unit is one button. 0.5 is half a button.`,
    "editor.some_items_wouldnt_fit_move_them": `Some items wouldn't fit. Move them first.`,
    "editor.page_n_items": `Page, {n} items`,
    "editor.page_n_item": `Page, {n} item`,
    "editor.page": `Page`,
    "editor.name": `Name`,
    "editor.icon_in_the_side_rail": `Icon in the side rail`,
    "editor.grid": `Grid`,
    "editor.columns": `Columns`,
    "editor.rows": `Rows`,
    "editor.how_many_buttons_fit_across_and": `How many buttons fit across and down. Fewer buttons means bigger buttons.`,
    "editor.order_and_delete": `Order and delete`,
    "editor.move_left": `Move left`,
    "editor.move_right": `Move right`,
    "editor.confirm": `Confirm`,
    "editor.delete_page": `Delete page`,
    "editor.click_an_item_in_the_preview": `Click an item in the preview to set it up.`,
    "editor.accent_color": `Accent color`,
    "editor.color_c": `Color {c}`,
    "editor.other_accent_color": `Other accent color`,
    "editor.dim_after_this_many_seconds_0": `Dim after this many seconds (0 for never)`,
    "editor.brightness_when_dimmed_n": `Brightness when dimmed: {n}%`,
    "editor.brightness_when_dimmed": `Brightness when dimmed`,
    "editor.first_tap_only_wakes": `When dimmed, the first tap only wakes the screen`,
    "editor.dashhub_editor": `DashHub editor`,
    "editor.loading_your_setup": `Loading your setup…`,
    "editor.saved": `Saved`,
    "editor.saving": `Saving…`,
    "editor.not_saved": `Not saved`,
    "editor.pages": `Pages`,
    "editor.new_page": `New page`,
    "editor.extensions": `Extensions`,
    "editor.settings": `Settings`,
    "editor.selection_settings": `Selection settings`,
    "editor.is_true": `is true`,
    "editor.is_false": `is false`,
    "editor.equals": `equals`,
    "editor.is_not": `is not`,
    "editor.is_greater_than": `is greater than`,
    "editor.is_less_than": `is less than`,
    "editor.is_at_least": `is at least`,
    "editor.is_at_most": `is at most`,
    "editor.contains": `contains`,
    "editor.advanced_options": `Advanced options`,
    "editor.leave_empty_to_keep_the_current": `Leave empty to keep the current value`,
    "editor.choose_a_page": `Choose a page`,
    "editor.next_page": `Next page`,
    "editor.previous_page": `Previous page`,
    "editor.your_pages": `Your pages`,
    "editor.choose_a_variable": `Choose a variable`,
    "editor.current_value_value": `Current value: {value}`,
    "editor.none": `none`,
    "editor.other_color": `Other color`,
    "editor.nothing_to_choose_yet": `Nothing to choose yet`,
    "editor.choose": `Choose`,
    "editor.remove_name": `Remove {name}`,
    "editor.choose_above_first": `Choose above first`,
    "editor.add": `Add`,
    "editor.always_shown": `Always shown`,
    "editor.value": `value`,
    "editor.value_to_compare": `Value to compare`,
    "editor.right_now_value_the_item_fades": `Right now: {value}. The item fades in and out without moving the others.`,
    "editor.no_value": `no value`,
    "editor.press_the_shortcut": `Press the shortcut…`,
    "editor.click_to_record_a_shortcut": `Click to record a shortcut`,
    "editor.or_type_it_for_example_ctrl": `or type it, for example ctrl+shift+m`,
    "editor.keyboard_shortcut": `Keyboard shortcut`,
    "editor.choose_an_app": `Choose an app`,
    "editor.cant_find_your_app": `Can't find your app?`,
    "editor.browse_this_pc": `Browse this PC`,
    "editor.open": `Open`,
    "editor.installed": `Installed`,
    "editor.search_apps": `Search apps`,
    "editor.looking_for_apps": `Looking for apps…`,
    "editor.no_app_matches": `No app matches.`,
    "editor.no_apps_are_open_right_now": `No apps are open right now.`,
    "editor.choose_a_process": `Choose a process`,
    "editor.search_or_type_a_name_like": `Search, or type a name like game.exe`,
    "editor.search_processes": `Search processes`,
    "editor.use_value": `Use "{value}"`,
    "editor.this_process_isnt_running_right_now": `This process isn't running right now`,
    "editor.reading_processes": `Reading processes…`,
    "editor.no_icon": `No icon`,
    "editor.choose_an_icon": `Choose an icon`,
    "editor.import_an_image": `Import an image`,
    "editor.use_a_program_icon": `Use a program icon`,
    "editor.app_icon_unavailable": `This program's icon is unavailable. Choose another program.`,
    "editor.search_icons_for_example_mic_play": `Search icons (for example mic, play, lock)`,
    "editor.search_icons": `Search icons`,
    "editor.your_images": `Your images`,
    "editor.dashhub_icons": `DashHub icons`,
    "editor.no_icon_has_that_name": `No icon has that name.`,
    "editor.what_the_slider_controls": `What the slider controls`,
    "editor.choose_a_setting": `Choose a setting`,
    "editor.action_unavailable_id": `Action unavailable ({id})`,
    "editor.remove_action": `Remove action`,
    "editor.add_an_action": `Add an action`,
    "editor.actions_ran_on_the_pc": `Actions ran on the PC.`,
    "editor.try_it": `Try it`,
    "editor.condition": `Condition`,
    "editor.value_2": `Value`,
    "editor.text_shown": `Text shown`,
    "editor.icon": `Icon`,
    "editor.background_color": `Background color`,
    "editor.on_or_off": `On or off`,
    "editor.dont_change": `Don't change`,
    "editor.on": `On`,
    "editor.off": `Off`,
    "editor.widget_w_h": `Widget {w} × {h}`,
    "editor.slider": `Slider`,
    "editor.widget": `Widget`,
    "editor.essentials": `Essentials`,
    "editor.add_name_to_the_page": `Add {name} to the page`,
    "editor.library": `Library`,
    "editor.search_buttons_and_widgets": `Search buttons and widgets…`,
    "editor.search_the_library": `Search the library`,
    "editor.favorites": `Favorites`,
    "editor.recent": `Recent`,
    "editor.add_name_to_favorites": `Add {name} to favorites`,
    "editor.remove_name_from_favorites": `Remove {name} from favorites`,
    "editor.show_the_library": `Show the library`,
    "editor.hide_the_library": `Hide the library`,
    "editor.show_the_settings_panel": `Show the settings panel`,
    "editor.hide_the_settings_panel": `Hide the settings panel`,
    "editor.nothing_matches_query": `Nothing matches "{query}".`,
    "editor.n_widgets": `{n} widgets`,
    "editor.n_widget": `{n} widget`,
    "editor.n_ready_made_items": `{n} ready-made items`,
    "editor.n_ready_made_item": `{n} ready-made item`,
    "editor.n_actions": `{n} actions`,
    "editor.n_action": `{n} action`,
    "editor.n_slider_settings": `{n} slider settings`,
    "editor.n_slider_setting": `{n} slider setting`,
    "editor.always_on": `Always on`,
    "editor.turn_on_name": `Turn on {name}`,
    "editor.what_it_adds": `What it adds`,
    "editor.nothing_to_add_to_a_page": `Nothing to add to a page: it works in the background.`,
    "editor.off_its_items_stay_hidden": `It's turned off. Its items won't show up in the library until you turn it on.`,
    "editor.off_it_does_nothing": `It's turned off and isn't running in the background.`,
    "editor.turn_on": `Turn on`,
    "editor.this_extension_has_no_settings": `This extension has no settings.`,
    "editor.a_secret_is_already_saved_its": `A secret is already saved. It's never sent back to this page.`,
    "editor.settings_saved": `Settings saved.`,
    "editor.save": `Save`,
    "editor.off_2": `off`,
    "editor.search_or_type": `Search or type`,
    "editor.search": `Search`,
    "editor.search_the_list": `Search the list`,
    "editor.loading": `Loading…`,
    "editor.nothing_matches": `Nothing matches.`,
    "editor.close": `Close`,
    "editor.hue": `Hue`,
    "editor.brightness": `Brightness`,
    "editor.or_a_color_code": `Or a color code`,
    "editor.color_code": `Color code`,
    "editor.couldnt_save_error": `Couldn't save: {error}`,
    "editor.this_page_is_full_free_up": `This page is full. Free up some space or add a page.`,
    "editor.volume": `Volume`,
    "editor.not_enough_room_for_a_copy": `Not enough room for a copy on this page.`,
    "editor.page_n": `Page {n}`,
    "editor.you_need_to_keep_at_least": `You need to keep at least one page.`,
    "editor.default": `Default`,
    "editor.accent": `Accent`,
    "editor.red": `Red`,
    "editor.orange": `Orange`,
    "editor.amber": `Amber`,
    "editor.green": `Green`,
    "editor.teal": `Teal`,
    "editor.blue": `Blue`,
    "editor.indigo": `Indigo`,
    "editor.purple": `Purple`,
    "editor.pink": `Pink`,
    "editor.gray": `Gray`,
    "editor.general": `General`,
    "editor.credits": `Credits`,
    "editor.this_extension_uses_data_from": `This extension uses data from these sites.`,
    "editor.computer": `Computer`,
    "editor.market_get": `Get from the marketplace`,
    "editor.market_trust": `An extension runs on your PC with the same rights as DashHub. Only install the ones you trust.`,
    "editor.market_find_label": `Search extensions, or paste a marketplace link`,
    "editor.market_loading": `Looking…`,
    "editor.market_not_found": `No published extension has that name.`,
    "editor.market_offline": `Can't reach the marketplace. Check your connection and try again.`,
    "editor.market_by": `by {name}`,
    "editor.market_view": `Open its marketplace page`,
    "editor.market_builtin": `This one already comes with DashHub.`,
    "editor.market_no_release": `This extension has no release yet.`,
    "editor.market_warning": `Version {version} was built for DashHub {dashhub}, and the plugin API has changed since, so it may not work on DashHub {app}. The version picked below fits yours.`,
    "editor.market_needs_update": `Version {version} needs DashHub {dashhub} or later. The version picked below fits yours, or update DashHub to get the latest one.`,
    "editor.market_needs_update_only": `Version {version} needs DashHub {dashhub} or later. Update DashHub before you install it.`,
    "editor.market_none_fits": `No version of this extension fits DashHub {app} yet. You can still install the latest one, but it may not work.`,
    "editor.market_which_version": `Version to install`,
    "editor.market_pick_fits": `{version}, fits your DashHub`,
    "editor.market_pick_latest": `{version}, latest`,
    "editor.market_installed_already": `You already have it. Installing replaces your copy.`,
    "editor.market_cancel": `Cancel`,
    "editor.market_install": `Install`,
    "editor.market_installing": `Installing…`,
    "editor.market_done": `{name} is installed. Restart DashHub to load it.`,
    "editor.market_restart": `Restart now`,
    "editor.market_error_bad_name": `That name isn't valid. Names use lowercase letters, digits and underscores.`,
    "editor.market_error_builtin": `An extension that comes with DashHub already has this name.`,
    "editor.market_error_bad_archive": `The download isn't a valid extension.`,
    "editor.market_error_not_an_extension": `The download has no plugin.py or no dashhub.json.`,
    "editor.market_error_wrong_id": `The dashhub.json in the download gives a different name.`,
    "editor.market_error_too_big": `The download is larger than 20 MB.`,
    "editor.market_error_download_failed": `The download failed. Try again in a moment.`,
    "editor.market_error_bad_source": `The download comes from an address DashHub doesn't trust.`,
    "editor.market_error_bad_release": `That release doesn't exist.`,
    "editor.market_error_blocked": `The moderators paused downloads of this extension.`,
    "editor.market_blocked": `Downloads of this extension are paused while the moderators look into it.`,
    "editor.market_notice": `Note from the moderators: {text}`,
    "editor.market_needs": `It needs`,
    "editor.market_needs_installed": `Installed`,
    "editor.market_needs_get": `Get it`,
    "editor.market_needs_gone": `No longer on the marketplace`,
    "editor.market_needs_app": `Get the app`,
    "editor.market_installed_same": `You already have this version. Installing it again gives you a fresh copy.`,
    "editor.market_installed_older": `You have version {version}. Installing updates it, and your settings and data stay.`,
    "editor.market_installed_newer": `You have version {version}, which is newer than this one. Installing this one takes you back.`,
    "editor.market_update": `Update`,
    "editor.market_reinstall": `Reinstall`,
    "editor.ext_updates_title": `Extension updates`,
    "editor.ext_updates_intro": `These extensions have a new version on the marketplace.`,
    "editor.ext_updates_versions": `{from} → {to}`,
    "editor.ext_updates_disclaimer": `Their authors write and maintain them, not DashHub. DashHub doesn't review their code and isn't responsible for what an update changes. Read the release notes before you update.`,
    "editor.ext_updates_later": `Later`,
    "editor.ext_updates_update_all": `Update all`,
    "editor.ext_updates_updating": `Updating…`,
    "editor.ext_updates_done": `Done. Restart DashHub to load the new versions.`,
    "editor.ext_updates_failed": `These couldn't be updated: {names}.`,
    "editor.ext_check_updates": `Check for updates`,
    "editor.ext_checking": `Checking…`,
    "editor.ext_up_to_date": `You have the latest version.`,
    "editor.ext_update_available": `Version {version} is out.`,
    "editor.ext_update_install": `Update`,
    "editor.ext_check_failed": `Couldn't reach the marketplace. Try again in a moment.`,
    "editor.ext_updates_failed_one": `The update didn't go through. Try again later.`,
    "editor.market_popular": `Most popular`,
    "editor.market_downloads": `{n} downloads`,
    "editor.market_download_one": `1 download`,
    "editor.market_see_site": `See on the site`,
    "editor.market_confirm": `Install {name}?`,
    "editor.market_manual": `Install from a .zip`,
    "editor.market_manual_hint": `Extensions installed this way aren't checked for updates.`,
    "editor.market_manual_link": `Link to a .zip`,
    "editor.market_manual_confirm": `Install this extension?`,
    "editor.market_manual_trust": `This one doesn't come from the marketplace, so nobody reviewed it. It runs on your PC with the same rights as DashHub. Only install it if you trust where it comes from.`,
    "editor.market_error_https": `The link has to start with https://.`,
    "editor.market_results": `Results`,
    "editor.market_offline_title": `Can't reach the marketplace`,
    "editor.market_offline_hint": `Check your connection, then try again.`,
    "editor.market_retry": `Try again`,
    "editor.market_no_match_title": `Nothing matches "{q}"`,
    "editor.market_no_match_hint": `It may still be on the marketplace under its exact name.`,
    "editor.market_look_up": `Look up {q}`,
    "editor.market_empty_title": `No extensions to install yet`,
    "editor.market_empty_hint": `Community extensions show up here once they're published. You can still install one from a .zip below.`,
    "editor.market_drop": `Drop a .zip here, or choose a file`,
    "editor.market_drop_release": `Release to use this file`,
    "editor.market_size": `{n} KB`,
    "editor.market_from_link": `Downloaded from this link`,
    "editor.market_version": `Version`,
    "editor.market_built_for": `Built for`,
    "editor.market_yours": `You have`,
    "editor.market_later": `Later`,
    "editor.sounds": `Sounds`,
    "editor.sounds_hint": `Play a sound when a notification shows up on the hub. Pick one for each case and press play to hear it here.`,
    "editor.where_sounds_play": `Where sounds play`,
    "editor.sound_for_notifications": `Notifications`,
    "editor.sound_when_an_agent_needs_you": `An agent asks for permission or an answer`,
    "editor.sound_when_an_agent_is_done": `An agent is done`,
    "editor.sound_when_an_agent_hits_an_error": `An agent stops on an error`,
    "editor.same_as_notifications": `Same as notifications`,
    "editor.no_sound": `No sound`,
    "editor.listen": `Listen`,
  },
  qe = {
    "hooks.agent_hooks": `Agent hooks`,
    "hooks.hooks_not_installed": `Hooks not installed`,
    "hooks.hooks_installed": `Hooks installed`,
    "hooks.hook_update_available": `Hook update available`,
    "hooks.settings_cannot_be_read": `Settings cannot be read`,
    "hooks.hooks_removed": `Hooks removed.`,
    "hooks.hook_settings_saved": `Hook settings saved.`,
    "hooks.checking_hooks": `Checking hooks…`,
    "hooks.could_not_read_hook_status": `Could not read hook status.`,
    "hooks.try_again": `Try again`,
    "hooks.show_claude_usage_limits": `Show Claude usage limits`,
    "hooks.update_hooks": `Update hooks`,
    "hooks.install_hooks": `Install hooks`,
    "hooks.remove_dashhub_hooks": `Remove DashHub hooks`,
    "hooks.start_a_new_claude_code_session": `Start a new Claude Code session to load the hooks.`,
    "hooks.trust_the_hooks_in_codex_settings": `Trust the hooks in Codex settings or with /hooks in the terminal.`,
    "hooks.updating_hooks": `Updating hooks…`,
    "hooks.restart_name_to_load_the_hooks": `Restart {name} to load the hooks.`,
    "hooks.turn_on_the_plugin_with_hermes": `Turn on the plugin with hermes plugins enable dashhub, then restart Hermes.`,
    "hooks.dashhub_only_tracks_sessions_for_this": `DashHub only tracks sessions for this agent. Answer permission requests in the agent.`,
    "hooks.dashhub_reads_the_usage_then_runs": `DashHub reads the usage, then runs your own status line, so it looks the same as before.`,
  },
  Je = {
    "hub.permission_request": `Permission request`,
    "hub.permission_needed": `Permission needed`,
    "hub.hide_banner": `Hide banner`,
    "hub.connecting_to_pc": `Connecting to PC…`,
    "hub.lost_connection_to_pc": `Lost connection to PC`,
    "hub.pc_not_reachable": `PC not reachable`,
    "hub.continue": `Continue`,
    "hub.sleep": `Sleep`,
    "hub.n": `{n}%`,
    "hub.unmute_name": `Unmute {name}`,
    "hub.mute_name": `Mute {name}`,
    "hub.muted": `Muted`,
    "hub.name_running": `{name}, running`,
    "hub.name_stopped": `{name}, stopped`,
    "hub.timer": `Timer`,
    "hub.stopwatch": `Stopwatch`,
    "hub.done": `Done`,
    "hub.name_over_time": `{name} over time`,
    "hub.used_total_gb": `{used} / {total} GB`,
    "hub.n_gb": `{n} GB`,
    "hub.disk": `Disk`,
    "hub.network": `Network`,
    "hub.down_down_up_up_mb_s": `{down} down, {up} up (Mb/s)`,
    "hub.permission": `Permission`,
    "hub.app_is_asking_for_permission": `{app} is asking for permission`,
    "hub.this_request_is_no_longer_waiting": `This request is no longer waiting in DashHub.`,
    "hub.answer_the_request_in_app": `Answer the request in {app}.`,
    "hub.details_and_options": `Details and options`,
    "hub.error_status": `Error {status}`,
    "hub.the_server_isnt_responding_on_port": `The server isn't responding on port {port}.`,
    "hub.show_only_if": `Show only if`,
    "hub.empty_button": `Empty button`,
    "hub.text": `Text`,
    "hub.you_can_add_a_variable_for": `You can add a variable, for example {system.cpu}%.`,
    "hub.show_text": `Show text`,
    "hub.icon_when_on": `Icon when on`,
    "hub.icon_size": `Icon size`,
    "hub.small": `Small`,
    "hub.medium": `Medium`,
    "hub.large": `Large`,
    "hub.image_fills_the_key": `Image fills the key`,
    "hub.background_color_when_on": `Background color when on`,
    "hub.on_tap": `On tap`,
    "hub.on_long_press": `On long press`,
    "hub.on_double_tap": `On double tap`,
    "hub.states": `States`,
    "hub.next_state_on_each_tap": `Next state on each tap`,
    "hub.setting": `Setting`,
    "hub.style": `Style`,
    "hub.fill_the_tile_fills_up": `Fill: the tile fills up`,
    "hub.glass_graduated_rail_and_value_bubble": `Glass: graduated rail and value bubble`,
    "hub.thin_rail_a_line_and_a": `Thin rail: a line and a knob`,
    "hub.segments_level_bars": `Segments: level bars`,
    "hub.direction": `Direction`,
    "hub.based_on_tile_shape": `Based on tile shape`,
    "hub.vertical": `Vertical`,
    "hub.horizontal": `Horizontal`,
    "hub.show_percentage": `Show percentage`,
    "hub.clock": `Clock`,
    "hub.show_seconds": `Show seconds`,
    "hub.show_date": `Show date`,
    "hub.format": `Format`,
    "hub.24_hour": `24-hour`,
    "hub.12_hour": `12-hour`,
    "hub.clock_digital": `Digital: big numbers`,
    "hub.clock_analog": `Analog: a classic dial`,
    "hub.clock_hour": `Hour only: a bar fills up with the minutes`,
    "hub.clock_words": `In words: it's quarter past three`,
    "hub.clock_binary": `Binary: lit dots for each digit`,
    "hub.time_zone": `Time zone`,
    "hub.local_time": `Local time`,
    "hub.place_name": `Place name`,
    "hub.place_name_help": `Shown under the time. Leave empty to use the city name.`,
    "hub.world_clock": `World clock`,
    "hub.cities": `Cities`,
    "hub.no_city_yet": `No city yet`,
    "hub.pick_cities_in_the_settings": `Pick some in the settings.`,
    "hub.tomorrow": `tomorrow`,
    "hub.yesterday": `yesterday`,
    "hub.city_paris": `Paris`,
    "hub.city_london": `London`,
    "hub.city_new_york": `New York`,
    "hub.city_montreal": `Montreal`,
    "hub.city_los_angeles": `Los Angeles`,
    "hub.city_sao_paulo": `São Paulo`,
    "hub.city_casablanca": `Casablanca`,
    "hub.city_dubai": `Dubai`,
    "hub.city_reunion": `Réunion`,
    "hub.city_mumbai": `Mumbai`,
    "hub.city_beijing": `Beijing`,
    "hub.city_tokyo": `Tokyo`,
    "hub.city_sydney": `Sydney`,
    "hub.city_utc": `UTC`,
    "hub.title": `Title`,
    "hub.mode": `Mode`,
    "hub.countdown": `Countdown`,
    "hub.duration_in_minutes": `Duration in minutes`,
    "hub.put_a_variable_in_curly_braces": `Put a variable in curly braces.`,
    "hub.gauge": `Gauge`,
    "hub.variable": `Variable`,
    "hub.maximum_value": `Maximum value`,
    "hub.unit": `Unit`,
    "hub.turn_red_at_of_maximum": `Turn red at (% of maximum)`,
    "hub.graph": `Graph`,
    "hub.tracked_variable": `Tracked variable`,
    "hub.a_note_a_title_or_variables": `A note, a title, or variables in curly braces.`,
    "hub.size": `Size`,
    "hub.small_2": `Small`,
    "hub.medium_2": `Medium`,
    "hub.large_2": `Large`,
    "hub.alignment": `Alignment`,
    "hub.left": `Left`,
    "hub.centered": `Centered`,
    "hub.ring_gauges": `Ring gauges`,
    "hub.metrics_shown": `Metrics shown`,
    "hub.text_size": `Text size`,
    "hub.fit_the_text_to_the_tile": `Fit the text to the tile`,
    "hub.long_press_duration": `Long press duration`,
    "hub.how_long_to_keep_your_finger": `How long to keep your finger down. A ring fills up on the key during that time.`,
    "hub.normal": `Normal`,
    "hub.extra_large": `Extra large`,
    "hub.each_graphics_card_each_disk_and": `Each graphics card, each disk and each wireless device has its own gauge.`,
    "hub.layout": `Layout`,
    "hub.compact_ring": `Compact ring`,
    "hub.card_title_large_ring_and_number": `Card: title, large ring and number in the middle`,
    "hub.system_disk": `System disk`,
    "hub.cpu": `CPU`,
    "hub.memory": `Memory`,
    "hub.gpu": `GPU`,
    "hub.video_memory": `Video memory`,
    "hub.battery": `Battery`,
    "hub.name_isnt_connected": `{name} isn't connected`,
    "hub.no_wireless_device": `No wireless device`,
    "hub.connected_wireless_devices_show_up_here": `Connected wireless devices show up here with their charge.`,
    "hub.this_screen_can_only_view": `This screen can only view. To let it control the PC, allow it in DashHub's settings.`,
    "hub.app_is_waiting_for_your_answer": `{app} is waiting for your answer`,
    "hub.keyboard": `Keyboard`,
    "hub.keyboard_done": `OK`,
    "hub.keyboard_shift": `Capital letter`,
    "hub.keyboard_erase": `Erase`,
    "hub.numpad": `Number pad`,
    "hub.numpad_range": `From {min} to {max}`,
    "hub.numpad_min": `{min} or more`,
    "hub.numpad_max": `Up to {max}`,
    "hub.keyboard_space": `Space`,
    "hub.keyboard_new_line": `New line`,
    "hub.other_answer": `Other answer`,
    "hub.type_your_own_answer": `Type your own answer`,
    "hub.send_answer": `Send`,
    "hub.what_should_change": `What should change in the plan?`,
    "hub.send_changes": `Send`,
    "hub.back": `Back`,
    "hub.read_the_plan": `Read the plan`,
    "hub.answer": `Answer`,
    "hub.request_answered": `Answered.`,
    "hub.request_expired_back_in_app": `Time ran out. Answer it in {app}.`,
    "hub.app_stopped_waiting": `{app} stopped waiting for this answer.`,
    "hub.request_handed_back_to_app": `Sent back to {app}. Answer it there.`,
    "hub.expired": `Expired`,
    "hub.n_min_left": `{n} min left`,
    "hub.n_s_left": `{n} s left`,
    "hub.this_screen_can_only_view_answer": `This screen can only view. Answer on the PC, on a screen that can control, or in {app}.`,
    "hub.view_only_screen": `View only`,
    "hub.profiles": `Profiles`,
    "hub.this_screen_shows": `What this screen shows. Each screen keeps its own choice.`,
    "hub.all_pages": `All pages`,
    "hub.keep_this_profile": `Keep this profile`,
    "hub.follow_the_app_in_front": `Switch profiles automatically`,
    "hub.locked_this_screen_stays_on": `Locked: this screen stays on this profile whatever app is in front.`,
    "hub.following_switches_when_you_bring": `This screen follows the switch mode set for each profile. It waits while you're using the screen or an agent needs your attention.`,
    "hub.each_screen_keeps_its_own": `Choose the profile to show on this screen.`,
    "hub.profile_name": `Profile: {name}`,
    "hub.show_navigation": `Show navigation`,
    "hub.hide_navigation": `Back to full screen`,
    "hub.text_n": `Text {n}`,
    "hub.remove_text_n": `Remove text {n}`,
    "hub.add_a_text": `Add a text (up to 4)`,
    "hub.position": `Position`,
    "hub.text_color": `Text color`,
    "hub.default_text_color": `Back to the default color`,
    "hub.spot_auto": `Under the icon`,
    "hub.spot_top": `Top`,
    "hub.spot_middle": `Middle`,
    "hub.spot_bottom": `Bottom`,
    "hub.spot_top_left": `Top left`,
    "hub.spot_top_right": `Top right`,
    "hub.spot_bottom_left": `Bottom left`,
    "hub.spot_bottom_right": `Bottom right`,
    "hub.web_page": `Web page`,
    "hub.web_address": `Address`,
    "hub.web_address_help": `Starts with https:// or http://. Variables work too, for example {network.targets.nas.host}. Some sites refuse to be shown inside another page: they stay blank.`,
    "hub.zoom_percent": `Zoom (%)`,
    "hub.reload_every_minutes": `Reload every (minutes)`,
    "hub.reload_help": `0 never reloads the page.`,
    "hub.touch_the_page": `Touch and scroll the page`,
    "hub.no_web_page": `No page yet`,
    "hub.add_an_address_in_the_editor": `Add an address in the editor.`,
    "hub.ext_updates_title": `Extension updates`,
    "hub.ext_updates_body": `{names}. Open the editor on your PC to update them.`,
    "hub.timer_hold_help": `Long press the timer on the Hub to pick another duration.`,
    "hub.sound_at_the_start": `Sound at the start`,
    "hub.sound_at_the_end": `Sound at the end`,
    "hub.sound_plays_on": `Plays on`,
    "hub.pomodoro": `Pomodoro`,
    "hub.focus_length": `Focus time in minutes`,
    "hub.break_length": `Break in minutes`,
    "hub.long_break_length": `Long break in minutes`,
    "hub.rounds_before_a_long_break": `Focus rounds before a long break`,
    "hub.sound_at_each_switch": `Sound when switching between focus and break`,
    "hub.pomodoro_hold_help": `Tap the key on the Hub to start or pause. Long press it to change the focus and break times.`,
    "hub.focus_round": `Focus {n}/{of}`,
    "hub.short_break": `Break`,
    "hub.long_break": `Long break`,
    "hub.focus_time": `Focus time`,
    "hub.break_time": `Break time`,
  },
  Ye = {
    "logic.action_on": `Action on`,
    "logic.add_a_state": `Add a state`,
    "logic.then": `Then`,
    "logic.at_least_one": `At least one`,
    "logic.each_tap_moves_to_the_next": `Each tap moves to the next state, then back to the first.`,
    "logic.how_conditions_combine": `How conditions combine`,
    "logic.gesture": `Gesture`,
    "logic.drag_to_move": `Drag to move`,
    "logic.the_buttons_base_look_set_in": `The button's base look, set in Content and Appearance.`,
    "logic.the_first_state_whose_condition_is": `The first state whose condition is true is shown. Otherwise, the default state.`,
    "logic.now_value": `Now: {value}`,
    "logic.state_name": `State name`,
    "logic.number_of_repeats": `Number of repeats`,
    "logic.note": `Note`,
    "logic.when": `When`,
    "logic.remove_this_else_if": `Remove this Else if`,
    "logic.remove_the_state": `Remove the state`,
    "logic.remove_the_condition": `Remove the condition`,
    "logic.remove_the_else": `Remove the Else`,
    "logic.repeat": `Repeat`,
    "logic.if": `If`,
    "logic.else": `Else`,
    "logic.else_if": `Else if`,
    "logic.all_true": `All true`,
    "logic.a_note_for_yourself_never_run": `A note for yourself, never run`,
    "logic.condition_to_pick": `condition to pick`,
    "logic.and": `and`,
    "logic.times": `times`,
    "logic.or": `or`,
    "logic.n_times_k_actions": `{n} times, {k} actions`,
    "logic.state_n": `State {n}`,
    "logic.tap": `Tap`,
    "logic.long_press": `Long press`,
    "logic.double_tap": `Double tap`,
    "logic.keep_your_finger_down_for_the": `Keep your finger down for the time set below, in "Long press duration".`,
    "logic.two_quick_taps_when_this_list": `Two quick taps. When this list isn't empty, a single tap waits a quarter of a second to see if a second one comes.`,
    "logic.actions": `Actions`,
    "logic.when_dashhub_starts": `When DashHub starts`,
    "logic.no_automations": `No automations`,
    "logic.automation_on": `Automation on`,
    "logic.automations": `Automations`,
    "logic.condition_to_pick_2": `Condition to pick`,
    "logic.create_an_automation": `Create an automation`,
    "logic.trigger": `Trigger`,
    "logic.it_runs_the_moment_the_condition": `It runs the moment the condition becomes true, not for as long as it stays true.`,
    "logic.paused": `Paused`,
    "logic.paused_it_wont_run_on_its": `Paused: it won't run on its own.`,
    "logic.time": `Time`,
    "logic.the_pcs_time_24_hour_clock": `The PC's time, 24-hour clock.`,
    "logic.days": `Days`,
    "logic.automation_name": `Automation name`,
    "logic.new_automation": `New automation`,
    "logic.untitled": `Untitled`,
    "logic.once_the_extensions_are_ready_a": `Once the extensions are ready, a few seconds after the PC starts.`,
    "logic.every_day": `every day`,
    "logic.name_copy": `{name} (copy)`,
    "logic.at_time_days": `At {time}, {days}`,
    "logic.n_times_1_action": `{n} times, 1 action`,
    "logic.when_its_hidden_on_the_hub": `When it's hidden on the Hub, a neighbor with the same height (left or right) or the same width (above or below) takes its place.`,
  },
  Xe = {
    "profiles.profiles": `Profiles`,
    "profiles.exported_name": `Saved as {name} and copied to the clipboard.`,
    "profiles.profile_name": `Profile name`,
    "profiles.export": `Export`,
    "profiles.export_every_page": `Export every page`,
    "profiles.delete_profile": `Delete profile`,
    "profiles.its_pages_stay_in_the_deck": `Its pages stay in the deck.`,
    "profiles.screens_on_this_profile_show_n": `Screens on this profile show these {n} pages.`,
    "profiles.no_page_yet_screens_show_all": `No page picked yet: screens on this profile show every page.`,
    "profiles.apps_that_switch_to_it": `Apps that switch to it`,
    "profiles.remove_app": `Remove {app}`,
    "profiles.add_an_app": `Add an app`,
    "profiles.apps_hint": `Use a process or app name, such as Code.exe, code or Visual Studio Code.app.`,
    "profiles.switch_mode": `Switch to this profile`,
    "profiles.default_page": `Opens on`,
    "profiles.default_page_hint": `The page screens show when they switch to this profile.`,
    "profiles.trigger_foreground": `When an app is in front`,
    "profiles.trigger_fullscreen": `When an app is fullscreen`,
    "profiles.trigger_launch": `When an app launches`,
    "profiles.trigger_manual": `Manually`,
    "profiles.trigger_foreground_hint": `Return to the previous profile when the app leaves the foreground.`,
    "profiles.trigger_fullscreen_hint": `Return to the previous profile when the app exits fullscreen or leaves the foreground.`,
    "profiles.trigger_launch_hint": `Select this profile when an app starts. The selection stays after the app closes.`,
    "profiles.trigger_manual_hint": `Only switch to this profile by choosing it on a screen.`,
    "profiles.trigger_any": `When any app is fullscreen`,
    "profiles.trigger_any_hint": `Handy for games. Return to the previous profile when the app exits fullscreen or closes. A profile made for that exact app goes first.`,
    "profiles.apps_left_out": `Apps left out`,
    "profiles.apps_left_out_hint": `Going fullscreen in these apps doesn't switch to this profile. Add your browser or video player here.`,
    "profiles.hide_navigation": `Hide the navigation`,
    "profiles.hide_navigation_hint": `Pages use the whole screen. A small button in the top right corner brings the navigation back.`,
    "profiles.import_name": `Import {name}`,
    "profiles.n_pages_n_items": `{pages} pages, {items} items`,
    "profiles.older_deck_file": `older deck file`,
    "profiles.also_n_sequences_n_automations": `Also {s} sequences and {a} automations. Automations arrive paused.`,
    "profiles.missing_extensions": `Missing extensions`,
    "profiles.missing_hint": `Items from these extensions show as unavailable until you add or turn on the extension.`,
    "profiles.switched_off_until_you_check": `Switched off until you check them`,
    "profiles.review_hint": `These items run commands, open apps, type text, control your home, reach the network or need an extension you don't have. They stay off until you approve them in the profile settings.`,
    "profiles.nothing_runs_during_the_import": `Nothing runs during the import. The pages are added as a new profile, your own pages stay as they are.`,
    "profiles.cancel": `Cancel`,
    "profiles.import_as_a_new_profile": `Import as a new profile`,
    "profiles.new_profile": `New profile`,
    "profiles.this_file_isnt_valid_json": `This file isn't valid JSON.`,
    "profiles.import": `Import`,
    "profiles.n_pages": `{n} pages`,
    "profiles.imported_check_the_switched_off": `Imported. Check the switched-off actions before turning them on.`,
    "profiles.no_profile_yet": `No profile yet`,
    "profiles.a_profile_groups_pages": `Every screen shows every page. A profile groups some pages, so each screen can show its own set, by hand or with the app in front.`,
    "profiles.create_a_profile": `Create a profile`,
    "profiles.only_if": `Only if`,
    "profiles.only_if_hint": `Optional. The profile switches on only while these conditions are true, for example the vehicle an extension reports. Two profiles for the same app can then take turns.`,
    "profiles.display": `Display`,
    "profiles.to_approve": `Turned off until you approve them`,
    "profiles.to_approve_hint": `This profile was imported. These items can control your PC, your home or your accounts, so they stay off until you turn them on.`,
    "profiles.turn_them_on": `Turn them on`,
  },
  Ze = {
    "sequences.new_sequence": `New sequence`,
    "sequences.n_action": `{n} action`,
    "sequences.n_actions": `{n} actions`,
    "sequences.sequence_name": `Sequence name`,
    "sequences.used_once": `Used by 1 action`,
    "sequences.used_n_times": `Used by {n} actions`,
    "sequences.not_used_yet": `Not used yet. Add the action Run a sequence to a key or an automation.`,
    "sequences.keys_that_call_it_will_show": `The keys that run it will show an error until you change them.`,
    "sequences.no_sequence_yet": `No sequence yet`,
    "sequences.a_sequence_is_a_list": `A sequence is a list of actions with a name. Several keys and automations can run it, and a change to it reaches all of them.`,
    "sequences.create_a_sequence": `Create a sequence`,
    "sequences.sequence_missing": `Missing sequence`,
    "sequences.save_as_sequence": `Save as sequence`,
    "sequences.saved_reuse_it": `Saved. Other keys can run it with the action Run a sequence.`,
    "sequences.save": `Save`,
    "sequences.imported_review_hint": `Imported and switched off. Read its settings, then turn it on.`,
    "sequences.imported_check_it": `Imported, check it`,
  },
  Qe = {
    "setup.apps": `Applications`,
    "setup.which_apps": `Which apps do you use?`,
    "setup.apps_intro": `Pick the apps and devices you want on your display. This step is optional.`,
    "setup.detected": `Detected`,
    "setup.already_enabled": `Already in use`,
    "setup.detecting_apps": `Looking for apps and local devices…`,
    "setup.configure_apps": `Connect your apps`,
    "setup.configure_intro": `Set up any of the selected apps now, or skip and connect them later in Extensions.`,
    "setup.sign_in_spotify": `Sign in to Spotify`,
    "setup.deck_intro": `Choose how DashHub starts on your touchscreen.`,
    "setup.ready_profiles": `Ready-to-use profiles`,
    "setup.ready_profiles_hint": `Four profiles with pages tailored to your apps.`,
    "setup.blank_page": `Start from scratch`,
    "setup.blank_hint": `One empty page, ready to edit.`,
    "setup.opening_profile": `Profile to open first`,
    "setup.profile_general": `Games and audio controls`,
    "setup.profile_dev": `Focus and PC monitoring`,
    "setup.profile_stream": `Live tools and countdown`,
    "setup.profile_record": `Stopwatch and captures`,
    "setup.open_dashboard": `Open dashboard`,
    "setup.this_pcs_address": `This PC's address`,
    "setup.cast_device_address": `Cast device address`,
    "setup.showing": `Showing…`,
    "setup.show_it_on_the_device": `Show it on the device`,
    "setup.showing_on_ip": `Showing on {ip}`,
    "setup.screen_preview": `Screen preview`,
    "setup.devices_found": `Devices found`,
    "setup.random": `Random`,
    "setup.no_screen_yet": `No screen yet`,
    "setup.no_device_found_check_that_the": `No device found. Check that it's on and on the same network as this PC, or use the browser instead.`,
    "setup.automatic": `Automatic`,
    "setup.welcome": `Welcome`,
    "setup.welcome_to_dashhub": `Welcome to DashHub`,
    "setup.this_pc": `This PC`,
    "setup.another_app_already_uses_this_port": `Another app already uses this port. Pick a different one.`,
    "setup.only_change_the_port_if_it": `Only change the port if it clashes with another app. DashHub will restart at the end of setup.`,
    "setup.search_again": `Search again`,
    "setup.get_started": `Get started`,
    "setup.in_oauth2_add_the_redirect_url": `Scroll to Redirects and click Add Redirect. Type {url} in the box, then click Save Changes in the bar that shows up at the bottom.`,
    "setup.dashhub_looks_for_cast_devices": `DashHub looks for Google Cast devices on your network. Pick one with a screen, then show the page on it to check that everything works.`,
    "setup.discord_then_opens_a_window_on": `Click Save. A Discord window opens on this PC and asks whether DashHub can connect: click Authorize. That's it.`,
    "setup.discord_full_guide": `Stuck? The full guide on the website explains each step and how to fix common problems.`,
    "setup.open_the_guide": `Open the guide`,
    "setup.device_selected_ip": `Device selected: {ip}`,
    "setup.the_page_is_showing_on_your": `The page is showing on the device.`,
    "setup.start_dashhub_when_you_sign_in": `Start DashHub when you sign in`,
    "setup.start_dashhub_when_you_sign_in_2": `Start DashHub when you sign in, so your pages are there as soon as the PC is on.`,
    "setup.screen_keyboard": `On-screen keyboard`,
    "setup.keyboard_auto": `Matches the language`,
    "setup.keyboard_french": `French`,
    "setup.keyboard_english": `English`,
    "setup.keyboard_german": `German`,
    "setup.screen_keyboard_hint": `Opens on the Nest Hub when you need to type something, such as your own answer to an agent.`,
    "setup.language": `Language`,
    "setup.the_screen_loads_its_pages_from": `The screen loads its pages from this PC. DashHub found the PC's address on the network and picked a free port at random. If everything works, leave them as they are.`,
    "setup.the_device_didnt_answer_check_that": `The device didn't answer. Check that it's on and on the same network as this PC, then try again.`,
    "setup.only_the_devices_you_allow_can": `Only the devices you allow can show the pages. Settings only open on this PC.`,
    "setup.screen": `Screen`,
    "setup.opening": `Opening…`,
    "setup.open_the_discord_developer_portal_and": `Open the Discord developer portal and sign in with your usual Discord account. The portal is only in English, so the buttons below keep their English names.`,
    "setup.discord_intro": `Discord only talks to apps you create yourself. Making one is free, takes about two minutes and needs no code. Before you start, open Discord on this PC and make sure you're signed in.`,
    "setup.discord_new_application": `Click New Application in the top right. Type DashHub as the name, tick the box to accept the terms, then click Create.`,
    "setup.discord_open_oauth2": `In the menu on the left, click OAuth2.`,
    "setup.open_the_editor": `Open the editor`,
    "setup.open_the_portal": `Open the portal`,
    "setup.no_screen": `No screen`,
    "setup.skip": `Skip`,
    "setup.port": `Port`,
    "setup.searching_the_network": `Searching the network…`,
    "setup.enter_an_address": `Enter an address`,
    "setup.if_yours_isnt_listed": `If yours isn't listed`,
    "setup.your_screen": `Your screen`,
    "setup.a_screen_near_you_becomes": `A screen near you becomes a Stream Deck for this PC: a Nest Hub, a tablet or another computer. Setup takes two minutes, and you can change everything later in the editor.`,
    "setup.still_in_oauth2_copy_the_client": `Back at the top of the same page, under Client ID, click Copy and paste it in the first field below.`,
    "setup.discord_reset_secret": `Under Client Secret, click Reset Secret and confirm with Yes, do it! (Discord may ask for your two-factor code). Copy the code it shows and paste it in the second field. Discord shows it only once: if you lose it, reset it again.`,
    "setup.once_the_page_shows_on_a": `Once the page shows on a Cast device, DashHub puts it back on its own if the device drops it.`,
    "setup.step_n_of_total": `Step {n} of {total}`,
    "setup.steps": `Steps`,
    "setup.no_cast_device_found_check_that": `No Cast device found. Check that it's on and on the same network.`,
    "setup.automatic_ip": `Automatic ({ip})`,
    "setup.another_app_already_uses_this_port_2": `Another app already uses this port.`,
    "setup.same_as_the_system_lang": `Same as the system ({lang})`,
    "setup.connection": `Connection`,
    "setup.save_and_restart": `Save and restart`,
    "setup.search": `Search`,
    "setup.searching": `Searching…`,
    "setup.restarting": `Restarting…`,
    "setup.restart_the_server": `Restart the server`,
    "setup.run_setup_again": `Run setup again`,
    "setup.run_setup_again_hint": `Choose your apps again to regenerate your dashboards. Your settings and saved connections are kept.`,
    "setup.help_on_discord": `Get help on Discord`,
    "setup.skip_setup": `Skip setup`,
    "setup.this_port_cant_be_used_pick": `This port can't be used. Pick a free port between 1024 and 65535.`,
    "setup.your_pages_will_show_up_here": `Your pages will show up here`,
    "setup.system": `System`,
    "setup.this_takes_a_few_seconds": `This takes a few seconds`,
    "setup.dashhub_shows_up_on_a_cast": `DashHub shows up on a Google Cast device with a screen, like a Nest Hub, or in the browser of any device on your network.`,
    "setup.cast_device": `Cast device`,
    "setup.nest_hub_chromecast_tv": `Nest Hub, Chromecast, TV`,
    "setup.web_browser": `Browser`,
    "setup.tablet_phone_other_pc": `Tablet, phone, Echo Show, other PC`,
    "setup.echo_show_hint": `On an Amazon Echo Show, open this address in the Silk browser. Silk can go back to the home screen after a while without use or after a restart: open the page again when that happens.`,
    "setup.display_only_ip": `No touch, {ip}`,
    "setup.open_on_ip": `Open on {ip}`,
    "setup.a_device_allowed_to_view": `A device allowed to view sees the pages but can't press anything. Everything stays on your network.`,
    "setup.if_you_can_give_this_pc": `If you can, give this PC a fixed address. In your internet router's settings, look for “DHCP reservation” or “static lease” and assign an address to the PC. Otherwise it can change when the router restarts.`,
    "setup.do_the_same_for_the_cast": `Do the same for the Cast device, especially a Nest Hub: with a fixed address in your router, DashHub finds it every time.`,
    "setup.qr_code_of_the_page_address": `QR code of the page address`,
    "setup.open_it_in_a_browser": `Open it in a browser instead`,
    "setup.scan_it_or_type_the_address": `Scan it with a tablet or a phone, or type the address. The device still has to be allowed in Access. DashHub never opens access by itself.`,
    "setup.done": `done`,
    "setup.not_yet": `not yet`,
    "setup.the_device_doesnt_answer_at_ip": `Nothing answers at {ip}. Check that the device is on and on the same network as this PC.`,
    "setup.the_device_answers_but_refused_the_cast": `The device answers but didn't show the page. Restart it, then cast again.`,
    "setup.the_page_shows_but_hasnt_connected": `The page is cast but hasn't reached this PC yet. Check that the firewall lets DashHub's port in.`,
    "setup.no_cast_device_chosen": `No Cast device chosen.`,
    "setup.cast_diagnosis": `Cast status`,
    "setup.device_answers_on_the_network": `The device answers at {ip}`,
    "setup.dashhub_page_showing": `DashHub is on the screen`,
    "setup.page_connected_to_this_pc": `The page is connected to this PC`,
    "setup.this_screen_can_act": `This screen can control the PC`,
    "setup.this_screen_can_only_view": `This screen can only view`,
    "setup.cast_again": `Cast again`,
    "setup.check_again": `Check again`,
    "setup.your_deck": `Your dashboard`,
    "setup.keep_my_pages": `Keep my pages`,
    "setup.preview": `Preview`,
    "setup.your_current_pages_are_kept_in": `This deck replaces your pages when you continue. DashHub keeps a copy of the old ones in deck.backup.json.`,
    "setup.the_deck_you_pick_shows_here": `The deck you pick shows up here once you continue.`,
    "setup.cast_screens": `Cast screens`,
    "setup.each_screen_can_follow_the_pc": `Each screen can follow the PC, stay on one profile or show only some pages.`,
    "setup.shows_follows_the_pc": `Follows the PC`,
    "setup.shows_profile": `Profile: {name}`,
    "setup.shows_page": `Page: {name}`,
    "setup.found_on_the_network": `Found on the network`,
    "setup.add_screen": `Add`,
    "setup.enter_an_address_like": `Enter an address like 192.168.1.20.`,
    "setup.cast_phase_idle": `Stopped`,
    "setup.cast_phase_connecting": `Connecting…`,
    "setup.cast_phase_showing": `Showing`,
    "setup.cast_phase_failed": `Not showing`,
    "setup.a_profile": `A profile`,
    "setup.some_pages": `Some pages`,
    "setup.shows_n_pages": `{n} pages`,
    "setup.remove_this_screen": `Remove this screen`,
    "setup.cancel": `Cancel`,
    "setup.what_this_screen_shows": `What this screen shows`,
    "setup.follows_the_pc_hint": `The screen switches profile on its own based on what you do on the PC. You can also change it from the screen.`,
    "setup.pages_list": `Pages: {pages}`,
    "setup.profile_pages_hint": `The screen shows every page in this profile, including pages you add to it later.`,
    "setup.no_profile_yet": `No profile yet. Create one in Profiles, or pick some pages instead.`,
    "setup.this_screen_shows_n_pages": `Pages shown: {n}`,
    "setup.pick_at_least_one_page": `Pick at least one page.`,
    "setup.how_many_screens": `How many screens?`,
    "setup.one_screen": `One screen`,
    "setup.one_screen_hint": `The simplest setup`,
    "setup.several_screens": `Several screens`,
    "setup.several_screens_hint": `A Nest Hub and a TV, for example`,
    "setup.tick_every_screen": `Pick every screen DashHub should show up on.`,
    "setup.no_answer": `No answer`,
    "setup.typed_address": `Typed address`,
    "setup.show_it_on_n_screens": `Show it on the screens ({n})`,
    "setup.each_screen_follows_the_pc_for_now": `For now, every screen follows the PC. Later, in Settings > Connection, you can give each one its own profile or pages.`,
    "setup.showing_on_n_screens": `Showing on {n} screens`,
    "setup.check_speed": `Reaction speed`,
    "setup.check_light": `Light`,
    "setup.check_balanced": `Balanced`,
    "setup.check_fast": `Fast`,
    "setup.check_light_hint": `Checks automations every 3 seconds, the app in front and the PC stats every 5, and extensions refresh half as often. Easiest on the PC, but profiles can take about 10 seconds to switch and values on screen update more slowly.`,
    "setup.check_balanced_hint": `Checks automations every second, the app in front and the PC stats every 2. The default, and plenty for most setups.`,
    "setup.check_fast_hint": `Checks automations twice a second, the app in front and the PC stats every second. Automations and profiles react sooner, and DashHub uses a little more CPU.`,
    "setup.linux": `Linux`,
    "setup.linux_title": `A few Linux tools`,
    "setup.linux_lead": `DashHub uses some standard Linux tools that aren't installed on {distro}.`,
    "setup.linux_install": `Install`,
    "setup.linux_installing": `Installing…`,
    "setup.linux_password": `Enter your password when your system asks. Installing can take a minute.`,
    "setup.linux_cancelled": `Install cancelled. Nothing was changed.`,
    "setup.linux_failed": `The install didn't finish. The package manager said:`,
    "setup.linux_or_run": `Or run this in a terminal`,
    "setup.linux_copy": `Copy`,
    "setup.linux_copied": `Copied`,
    "setup.linux_unknown": `DashHub doesn't know your distribution's package names. Install these tools with your package manager: {tools}`,
    "setup.linux_skip_note": `You can skip this step. The features listed above won't work until their tool is installed.`,
    "setup.linux_all_set": `Everything DashHub needs is installed.`,
    "setup.linux_audio": `PC volume`,
    "setup.linux_audio_hint": `Volume and mute from the Hub`,
    "setup.linux_clipboard": `Clipboard`,
    "setup.linux_clipboard_hint": `Copy, paste and typing text`,
    "setup.linux_focus": `App in front`,
    "setup.linux_focus_hint": `Profiles that follow the active app`,
    "setup.linux_screen": `Mouse position`,
    "setup.linux_screen_hint": `Moving the mouse to a spot on the screen`,
    "setup.linux_links": `Links and files`,
    "setup.linux_links_hint": `Opening a web page or a file`,
    "setup.linux_dialog": `File picker`,
    "setup.linux_dialog_hint": `Choosing a program for a button`,
    "setup.linux_ping": `Ping`,
    "setup.linux_ping_hint": `The Network monitor`,
    "setup.linux_uinput": `Keyboard and mouse`,
    "setup.linux_uinput_hint": `Permission to press keys and move the mouse`,
    "setup.linux_partial": `The install finished, but some tools are still missing. If the keyboard and mouse still don't work, sign out and back in.`,
    "setup.cast_phase_waiting": `Waiting`,
    "setup.cast_waits_for": `{app} is playing on this screen. DashHub will come back when it's done. "Cast again" switches now.`,
    "setup.cast_loading": `The page is loading on the screen.`,
    "setup.cast_wrong_pages": `The screen shows DashHub, but not the pages picked here. DashHub reloads it on its next check.`,
    "setup.cast_wrong_pages_short": `Wrong pages`,
    "setup.cast_reloaded": `The page didn't reach this PC, so DashHub reloaded it. If it happens again, check that the firewall lets DashHub's port through.`,
    "setup.right_pages_loaded": `The right pages are loaded`,
    "setup.cast_failed_because": `The cast failed: {error}`,
    "setup.dont_interrupt": `Don't interrupt what's playing`,
    "setup.dont_interrupt_hint": `Off: DashHub takes the screen back even when Spotify, YouTube or something else is playing. On: it waits until the screen is free. "Cast again" always switches right away.`,
  },
  $e = {
    "updates.title": `Updates`,
    "updates.heading": `DashHub {version}`,
    "updates.status_unsupported": `Updates aren't available.`,
    "updates.status_idle": `Not checked yet.`,
    "updates.status_checking": `Looking for a new version…`,
    "updates.status_up_to_date": `DashHub is up to date.`,
    "updates.status_available": `Version {version} is available.`,
    "updates.status_downloading": `Downloading version {version}…`,
    "updates.status_ready": `Version {version} is downloaded. Restart DashHub to install it.`,
    "updates.status_installing": `Installing… DashHub will restart.`,
    "updates.status_error": `The update didn't go through. Check your connection and try again.`,
    "updates.progress": `{done} of {total}`,
    "updates.last_check": `Last checked: {time}`,
    "updates.notes_for": `What's new in {version}`,
    "updates.automatic": `Update automatically`,
    "updates.admin_password": `Linux will ask for your password to install the package.`,
    "updates.check": `Check now`,
    "updates.update_now": `Update`,
    "updates.restart": `Restart to update`,
    "updates.reason_sources": `DashHub was installed from source. To update it, git pull and run packaging/install-linux.sh again.`,
    "updates.reason_development": `Development build: no automatic updates.`,
    "updates.reason_unmanaged": `The server is running without the DashHub app. Updates go through the app.`,
    "updates.reason_config": `Updates aren't set up in this build.`,
    "updates.reason_starting": `Loading…`,
  },
  et = {
    "access.access": `Accès`,
    "access.address_to_open": `Adresse à ouvrir`,
    "access.copy": `Copier`,
    "access.copied": `Copiée`,
    "access.open_it_in_the_browser_of": `Ouvre-la dans le navigateur de la tablette, du téléphone ou de l'autre PC. Elle ne marche que sur ton réseau local.`,
    "access.it_will_work_after_dashhub_restarts": `Elle marchera une fois DashHub redémarré.`,
    "access.view": `Afficher`,
    "access.control": `Contrôler`,
    "access.no_one": `Personne`,
    "access.cast_device_can_control": `Appareil Cast, peut contrôler`,
    "access.connected": `Connecté`,
    "access.not_connected": `Pas connecté`,
    "access.what_ip_can_do": `Ce que {ip} peut faire`,
    "access.remove_ip": `Retirer {ip}`,
    "access.no_device_allowed_yet": `Aucun appareil autorisé pour l'instant. Ouvre l'adresse sur l'appareil: il apparaîtra ici et tu pourras l'autoriser en un clic.`,
    "access.tried_to_connect": `Ont essayé de se connecter`,
    "access.allow_ip": `Autoriser {ip}`,
    "access.device_address": `Adresse de l'appareil`,
    "access.add": `Ajouter`,
    "access.view_the_device_sees_the_pages": `Afficher: l'appareil voit les pages, mais ses appuis ne font rien. Contrôler: il peut tout faire, lancer des applis et des commandes compris.`,
    "access.every_other_device_on_the_network": `Les autres appareils du réseau`,
    "access.other_devices_get_an_error_page": `Les autres appareils tombent sur une page d'erreur. C'est le réglage le plus sûr.`,
    "access.any_device_on_your_network_can_see": `N'importe quel appareil de ton réseau local peut voir tes pages, notifications et messages compris, sans pouvoir appuyer sur quoi que ce soit.`,
    "access.any_device_on_your_network_can_press": `N'importe quel appareil de ton réseau local pourra appuyer sur tes touches, et donc lancer des applis et des commandes sur ce PC. Garde ça pour un réseau où tu connais tout le monde.`,
    "access.let_every_device_control_this_pc": `Laisser tout le réseau contrôler ce PC`,
    "access.cancel": `Annuler`,
    "access.who_can_use_it": `Qui peut s'en servir`,
    "access.only_devices_you_allow": `Seul ce PC et les appareils de cette liste ont accès aux pages. Les réglages ne s'ouvrent jamais ailleurs que sur ce PC.`,
    "access.dashhub_recognizes_devices_by_their_ip": `DashHub reconnaît les appareils à leur adresse IP. Donne-leur une adresse fixe dans les réglages de ta box, sinon il faudra les autoriser à nouveau si elle change.`,
  },
  tt = {
    "automate.back_to_the_editor": `Retour à l'éditeur`,
    "automate.tab_automations": `Automatisations`,
    "automate.tab_sequences": `Séquences`,
    "automate.tab_templates": `Modèles`,
    "automate.tab_activity": `Activité`,
    "automate.runs_in_the_background": `Les automatisations tournent sur le PC, même quand cette page est fermée.`,
    "automate.n_failed_today": `Exécutions en échec sur les dernières 24 heures : {n}`,
    "automate.step_when": `Quand`,
    "automate.step_only_if": `Seulement si`,
    "automate.step_then": `Alors`,
    "automate.step_options": `Options`,
    "automate.kind_time": `À une heure précise`,
    "automate.kind_time_hint": `Tous les jours ou les jours choisis`,
    "automate.kind_interval": `À intervalle régulier`,
    "automate.kind_interval_hint": `Toutes les X minutes`,
    "automate.kind_when": `Une condition est remplie`,
    "automate.kind_when_hint": `Processeur au-dessus de 90 %, live OBS lancé`,
    "automate.kind_change": `Une valeur change`,
    "automate.kind_change_hint": `Nouveau morceau, autre appli au premier plan`,
    "automate.kind_start": `DashHub démarre`,
    "automate.kind_start_hint": `Une fois, quand le PC est prêt`,
    "automate.every": `Toutes les`,
    "automate.minutes": `minutes`,
    "automate.seconds": `secondes`,
    "automate.and_it_stays_true_for": `et ça reste vrai pendant`,
    "automate.change_hint": `Elle se lance à chaque changement de cette valeur. Ajoute des conditions Seulement si pour garder les changements qui t'intéressent.`,
    "automate.pick_a_value": `Aucune valeur choisie`,
    "automate.when_path_changes": `Quand {path} change`,
    "automate.every_n_minutes": `Toutes les {n} min`,
    "automate.only_if_hint": `Facultatif. Quand le déclencheur part, les actions ne tournent que si ces conditions sont vraies à ce moment-là.`,
    "automate.remove_the_filter": `Retirer les conditions`,
    "automate.at_most_once_every": `Pas plus d'une fois toutes les`,
    "automate.options_hint": `0 veut dire sans limite. Une automatisation encore en cours ne se relance jamais une deuxième fois.`,
    "automate.run_now": `Lancer maintenant`,
    "automate.ran_on_the_pc": `Lancée sur le PC.`,
    "automate.running_now": `En cours`,
    "automate.check_then_turn_on": `En pause. Vérifie ses réglages, puis active-la.`,
    "automate.next_run": `Prochaine exécution : {when}`,
    "automate.listening": `Active, en attente de son déclencheur`,
    "automate.last_run_ok": `Dernière exécution {when}`,
    "automate.last_run_failed": `Dernière exécution en échec {when}`,
    "automate.automations_intro": `Une automatisation lance des actions toute seule : à une heure précise, à intervalle régulier ou quand quelque chose change sur le PC.`,
    "automate.start_from_a_template": `Partir d'un modèle`,
    "automate.templates": `Modèles`,
    "automate.templates_intro": `Des automatisations et des séquences prêtes à l'emploi. Ajoutes-en une et modifie ce que tu veux.`,
    "automate.show_all": `Tout`,
    "automate.show_automation": `Automatisations`,
    "automate.show_sequence": `Séquences`,
    "automate.kind_label_automation": `Automatisation`,
    "automate.kind_label_sequence": `Séquence`,
    "automate.needs": `Demande {names}`,
    "automate.get_the_extension": `Installer l'extension`,
    "automate.use_this_template": `Utiliser ce modèle`,
    "automate.sequence_added": `Séquence ajoutée. Une touche peut la lancer avec l'action Lancer une séquence.`,
    "automate.automation_added_paused": `Automatisation ajoutée, en pause. Vérifie-la, puis active-la.`,
    "automate.activity": `Activité`,
    "automate.activity_intro": `Les 60 dernières exécutions depuis le démarrage de DashHub, avec leurs erreurs.`,
    "automate.nothing_ran_yet": `Rien ne s'est encore lancé`,
    "automate.run_by_hand": `Lancée à la main`,
    "automate.run_by_trigger": `Déclenchée`,
    "automate.sequence_hint": `Les touches et les automatisations lancent ces actions dans l'ordre avec Lancer une séquence.`,
    "automate.tpl_night": `Mode nuit`,
    "automate.tpl_night_desc": `À 23 h 30, coupe le son du PC, dit bonne nuit sur le hub et éteint les écrans.`,
    "automate.tpl_night_note": `Bonne nuit`,
    "automate.tpl_break": `Pause toutes les heures`,
    "automate.tpl_break_desc": `Chaque heure, un rappel sur le hub pour te lever et t'étirer.`,
    "automate.tpl_break_note": `C'est l'heure de la pause`,
    "automate.tpl_break_body": `Lève-toi, étire-toi, bois un verre d'eau.`,
    "automate.tpl_cpu": `Alerte processeur`,
    "automate.tpl_cpu_desc": `Te prévient quand le processeur reste au-dessus de 90 % pendant 30 secondes, au plus une fois toutes les 10 minutes.`,
    "automate.tpl_cpu_note": `Ton processeur chauffe`,
    "automate.tpl_cpu_body": `Charge à {system.cpu} %`,
    "automate.tpl_morning": `Routine du matin`,
    "automate.tpl_morning_desc": `En semaine à 9 h, dit bonjour et ouvre ton agenda.`,
    "automate.tpl_morning_note": `Bonjour`,
    "automate.tpl_song": `Morceau en cours`,
    "automate.tpl_song_desc": `Affiche le morceau sur le hub à chaque changement de piste.`,
    "automate.tpl_live": `Passage en live`,
    "automate.tpl_live_desc": `Quand OBS lance le stream, met ta musique en pause et le confirme sur le hub.`,
    "automate.tpl_live_note": `Tu es en live`,
    "automate.tpl_afk": `Je m'absente`,
    "automate.tpl_afk_desc": `Met la musique en pause, coupe le micro et verrouille le PC.`,
    "automate.tpl_golive": `Lancer le live`,
    "automate.tpl_golive_desc": `Lance le stream et l'enregistrement dans OBS en même temps.`,
    "automate.tpl_golive_note": `Stream et enregistrement lancés`,
    "automate.tpl_endlive": `Terminer le live`,
    "automate.tpl_endlive_desc": `Arrête le stream et l'enregistrement dans OBS.`,
    "automate.tpl_endlive_note": `Live terminé`,
    "automate.tpl_meeting": `Mode réunion`,
    "automate.tpl_meeting_desc": `Met la musique en pause et baisse le volume du PC de 20.`,
    "automate.tpl_meeting_note": `Mode réunion activé`,
    "automate.tpl_counter": `Compteur`,
    "automate.tpl_counter_desc": `Ajoute 1 à une variable et affiche le nouveau total sur le hub.`,
    "automate.tpl_counter_note": `Compteur`,
    "automate.kind_timer": `Un minuteur se termine`,
    "automate.kind_timer_hint": `Sonner sur un autre écran, lancer une séquence`,
    "automate.any_timer": `N'importe quel minuteur`,
    "automate.when_any_timer_ends": `Quand un minuteur se termine`,
    "automate.when_name_ends": `Quand {name} se termine`,
    "automate.timer_hint": `Ça se déclenche sur le PC, même si aucun écran n'affiche le minuteur.`,
  },
  nt = {
    "editor.restore_default_layout": `Rétablir les pages et profils par défaut`,
    "editor.restore_default_layout_hint": `Remplace les pages et profils actuels et crée une sauvegarde locale. Les connexions et les identifiants sont conservés.`,
    "editor.confirm_restore_layout": `Rétablir les pages et profils`,
    "editor.restoring_layout": `Restauration…`,
    "editor.default_layout_restored": `Pages et profils par défaut rétablis.`,
    "editor.that_spot_is_taken_or_goes": `Cet emplacement est pris ou sort de la page.`,
    "editor.name_w_by_h": `{name}, {w} sur {h}`,
    "editor.extension_turned_off": `Extension désactivée`,
    "editor.widget_failed": `Ce widget a rencontré une erreur`,
    "editor.this_page_is_empty_pick_an": `Cette page est vide. Choisis un élément dans la bibliothèque, à gauche.`,
    "editor.drag_an_item_to_move_it": `Glisse un élément de la bibliothèque à l'endroit voulu. Sur la page, glisse un élément pour le déplacer ou tire un bord ou un coin pour changer sa taille.`,
    "editor.decrease_label": `Diminuer {label}`,
    "editor.increase_label": `Augmenter {label}`,
    "editor.content": `Contenu`,
    "editor.behavior": `Comportement`,
    "editor.appearance": `Apparence`,
    "editor.button": `Bouton`,
    "editor.not_enough_room_there": `Pas assez de place à cet endroit.`,
    "editor.duplicate_ctrl_d": `Dupliquer (Ctrl+D)`,
    "editor.duplicate": `Dupliquer`,
    "editor.delete_del": `Supprimer (Suppr)`,
    "editor.delete": `Supprimer`,
    "editor.name_settings": `Réglages de {name}`,
    "editor.these_settings_apply_to_the_whole": `Ces réglages valent pour toute l'extension, pas seulement pour cet élément.`,
    "editor.conditional_display": `Affichage conditionnel`,
    "editor.size_and_position": `Taille et position`,
    "editor.width": `Largeur`,
    "editor.height": `Hauteur`,
    "editor.column": `Colonne`,
    "editor.row": `Ligne`,
    "editor.the_unit_is_one_button_0": `L'unité est le bouton. 0,5 correspond à un demi-bouton.`,
    "editor.some_items_wouldnt_fit_move_them": `Des éléments dépasseraient. Déplace-les d'abord.`,
    "editor.page_n_items": `Page, {n} éléments`,
    "editor.page_n_item": `Page, {n} élément`,
    "editor.page": `Page`,
    "editor.name": `Nom`,
    "editor.icon_in_the_side_rail": `Icône dans le rail`,
    "editor.grid": `Grille`,
    "editor.columns": `Colonnes`,
    "editor.rows": `Lignes`,
    "editor.how_many_buttons_fit_across_and": `Le nombre de boutons en largeur et en hauteur. Moins il y en a, plus ils sont gros.`,
    "editor.order_and_delete": `Ordre et suppression`,
    "editor.move_left": `Avancer`,
    "editor.move_right": `Reculer`,
    "editor.confirm": `Confirmer`,
    "editor.delete_page": `Supprimer la page`,
    "editor.click_an_item_in_the_preview": `Clique un élément sur l'aperçu pour le régler.`,
    "editor.accent_color": `Couleur d'accent`,
    "editor.color_c": `Couleur {c}`,
    "editor.other_accent_color": `Autre couleur d'accent`,
    "editor.dim_after_this_many_seconds_0": `Mise en veille après, en secondes (0 pour jamais)`,
    "editor.brightness_when_dimmed_n": `Luminosité en veille: {n} %`,
    "editor.brightness_when_dimmed": `Luminosité en veille`,
    "editor.first_tap_only_wakes": `En veille, le premier appui ne fait que réveiller l'écran`,
    "editor.dashhub_editor": `DashHub, éditeur`,
    "editor.loading_your_setup": `Chargement de la configuration…`,
    "editor.saved": `Enregistré`,
    "editor.saving": `Enregistrement…`,
    "editor.not_saved": `Non enregistré`,
    "editor.pages": `Pages`,
    "editor.new_page": `Nouvelle page`,
    "editor.extensions": `Extensions`,
    "editor.settings": `Réglages`,
    "editor.selection_settings": `Réglages de la sélection`,
    "editor.is_true": `est vrai`,
    "editor.is_false": `est faux`,
    "editor.equals": `est égal à`,
    "editor.is_not": `est différent de`,
    "editor.is_greater_than": `est supérieur à`,
    "editor.is_less_than": `est inférieur à`,
    "editor.is_at_least": `est au moins`,
    "editor.is_at_most": `est au plus`,
    "editor.contains": `contient`,
    "editor.advanced_options": `Options avancées`,
    "editor.leave_empty_to_keep_the_current": `Laisse vide pour garder la valeur actuelle`,
    "editor.choose_a_page": `Choisir une page`,
    "editor.next_page": `Page suivante`,
    "editor.previous_page": `Page précédente`,
    "editor.your_pages": `Tes pages`,
    "editor.choose_a_variable": `Choisir une variable`,
    "editor.current_value_value": `Valeur actuelle: {value}`,
    "editor.none": `aucune`,
    "editor.other_color": `Autre couleur`,
    "editor.nothing_to_choose_yet": `Rien à choisir pour l'instant`,
    "editor.choose": `Choisir`,
    "editor.remove_name": `Retirer {name}`,
    "editor.choose_above_first": `Choisis d'abord au-dessus`,
    "editor.add": `Ajouter`,
    "editor.always_shown": `Toujours affiché`,
    "editor.value": `valeur`,
    "editor.value_to_compare": `Valeur à comparer`,
    "editor.right_now_value_the_item_fades": `En ce moment: {value}. L'élément apparaît et disparaît en douceur, sans déplacer les autres.`,
    "editor.no_value": `aucune valeur`,
    "editor.press_the_shortcut": `Appuie sur le raccourci…`,
    "editor.click_to_record_a_shortcut": `Cliquer pour enregistrer un raccourci`,
    "editor.or_type_it_for_example_ctrl": `ou saisis-le, par exemple ctrl+shift+m`,
    "editor.keyboard_shortcut": `Raccourci au clavier`,
    "editor.choose_an_app": `Choisir une appli`,
    "editor.cant_find_your_app": `Ton appli n'est pas dans la liste ?`,
    "editor.browse_this_pc": `Parcourir le PC`,
    "editor.open": `Ouvertes`,
    "editor.installed": `Installées`,
    "editor.search_apps": `Chercher une appli`,
    "editor.looking_for_apps": `Recherche des applis…`,
    "editor.no_app_matches": `Aucune appli ne correspond.`,
    "editor.no_apps_are_open_right_now": `Aucune appli ouverte pour l'instant.`,
    "editor.choose_a_process": `Choisir un processus`,
    "editor.search_or_type_a_name_like": `Chercher, ou saisir un nom comme jeu.exe`,
    "editor.search_processes": `Chercher un processus`,
    "editor.use_value": `Utiliser « {value} »`,
    "editor.this_process_isnt_running_right_now": `Ce processus ne tourne pas en ce moment`,
    "editor.reading_processes": `Lecture des processus…`,
    "editor.no_icon": `Aucune icône`,
    "editor.choose_an_icon": `Choisir une icône`,
    "editor.import_an_image": `Importer une image`,
    "editor.use_a_program_icon": `Utiliser l’icône d’un programme`,
    "editor.app_icon_unavailable": `L’icône de ce programme est indisponible. Choisissez un autre programme.`,
    "editor.search_icons_for_example_mic_play": `Chercher une icône (en anglais: mic, play, lock)`,
    "editor.search_icons": `Chercher une icône`,
    "editor.your_images": `Tes images`,
    "editor.dashhub_icons": `Icônes DashHub`,
    "editor.no_icon_has_that_name": `Aucune icône ne porte ce nom.`,
    "editor.what_the_slider_controls": `Ce que le curseur règle`,
    "editor.choose_a_setting": `Choisir un réglage`,
    "editor.action_unavailable_id": `Action indisponible ({id})`,
    "editor.remove_action": `Retirer l'action`,
    "editor.add_an_action": `Ajouter une action`,
    "editor.actions_ran_on_the_pc": `Actions lancées sur le PC.`,
    "editor.try_it": `Essayer`,
    "editor.condition": `Condition`,
    "editor.value_2": `Valeur`,
    "editor.text_shown": `Texte affiché`,
    "editor.icon": `Icône`,
    "editor.background_color": `Couleur de fond`,
    "editor.on_or_off": `Allumage`,
    "editor.dont_change": `Ne pas changer`,
    "editor.on": `Allumé`,
    "editor.off": `Éteint`,
    "editor.widget_w_h": `Widget {w} × {h}`,
    "editor.slider": `Curseur`,
    "editor.widget": `Widget`,
    "editor.essentials": `Essentiels`,
    "editor.add_name_to_the_page": `Ajouter {name} à la page`,
    "editor.library": `Bibliothèque`,
    "editor.search_buttons_and_widgets": `Chercher un bouton, un widget…`,
    "editor.search_the_library": `Chercher dans la bibliothèque`,
    "editor.favorites": `Favoris`,
    "editor.recent": `Récents`,
    "editor.add_name_to_favorites": `Ajouter {name} aux favoris`,
    "editor.remove_name_from_favorites": `Retirer {name} des favoris`,
    "editor.show_the_library": `Afficher la bibliothèque`,
    "editor.hide_the_library": `Masquer la bibliothèque`,
    "editor.show_the_settings_panel": `Afficher le panneau de réglages`,
    "editor.hide_the_settings_panel": `Masquer le panneau de réglages`,
    "editor.nothing_matches_query": `Rien ne correspond à « {query} ».`,
    "editor.n_widgets": `{n} widgets`,
    "editor.n_widget": `{n} widget`,
    "editor.n_ready_made_items": `{n} éléments préfaits`,
    "editor.n_ready_made_item": `{n} élément préfait`,
    "editor.n_actions": `{n} actions`,
    "editor.n_action": `{n} action`,
    "editor.n_slider_settings": `{n} réglages pour curseur`,
    "editor.n_slider_setting": `{n} réglage pour curseur`,
    "editor.always_on": `Toujours active`,
    "editor.turn_on_name": `Activer {name}`,
    "editor.what_it_adds": `Ce qu'elle apporte`,
    "editor.nothing_to_add_to_a_page": `Rien à ajouter à une page: elle travaille en arrière-plan.`,
    "editor.off_its_items_stay_hidden": `Elle est désactivée. Ses éléments n'apparaissent pas dans la bibliothèque tant qu'elle reste éteinte.`,
    "editor.off_it_does_nothing": `Elle est désactivée et ne tourne pas en arrière-plan.`,
    "editor.turn_on": `Activer`,
    "editor.this_extension_has_no_settings": `Cette extension n'a rien à régler.`,
    "editor.a_secret_is_already_saved_its": `Un secret est déjà enregistré. Il n'est jamais renvoyé à cette page.`,
    "editor.settings_saved": `Réglages enregistrés.`,
    "editor.save": `Enregistrer`,
    "editor.off_2": `désactivée`,
    "editor.search_or_type": `Chercher ou saisir`,
    "editor.search": `Chercher`,
    "editor.search_the_list": `Chercher dans la liste`,
    "editor.loading": `Chargement…`,
    "editor.nothing_matches": `Rien ne correspond.`,
    "editor.close": `Fermer`,
    "editor.hue": `Teinte`,
    "editor.brightness": `Luminosité`,
    "editor.or_a_color_code": `Ou un code couleur`,
    "editor.color_code": `Code couleur`,
    "editor.couldnt_save_error": `Enregistrement impossible: {error}`,
    "editor.this_page_is_full_free_up": `Cette page est pleine. Libère de la place ou ajoute une page.`,
    "editor.volume": `Volume`,
    "editor.not_enough_room_for_a_copy": `Pas assez de place pour une copie sur cette page.`,
    "editor.page_n": `Page {n}`,
    "editor.you_need_to_keep_at_least": `Il faut garder au moins une page.`,
    "editor.default": `Par défaut`,
    "editor.accent": `Accent`,
    "editor.red": `Rouge`,
    "editor.orange": `Orange`,
    "editor.amber": `Ambre`,
    "editor.green": `Vert`,
    "editor.teal": `Sarcelle`,
    "editor.blue": `Bleu`,
    "editor.indigo": `Indigo`,
    "editor.purple": `Violet`,
    "editor.pink": `Rose`,
    "editor.gray": `Gris`,
    "editor.general": `Général`,
    "editor.credits": `Crédits`,
    "editor.this_extension_uses_data_from": `Cette extension utilise des données de ces sites.`,
    "editor.computer": `Ordinateur`,
    "editor.market_get": `Ajouter depuis la boutique`,
    "editor.market_trust": `Une extension tourne sur ton PC avec les mêmes droits que DashHub. N'installe que celles en qui tu as confiance.`,
    "editor.market_find_label": `Cherche une extension, ou colle un lien de la boutique`,
    "editor.market_loading": `Recherche…`,
    "editor.market_not_found": `Aucune extension publiée ne porte ce nom.`,
    "editor.market_offline": `Impossible de joindre la boutique. Vérifie ta connexion et réessaie.`,
    "editor.market_by": `par {name}`,
    "editor.market_view": `Ouvrir sa page dans la boutique`,
    "editor.market_builtin": `Celle-ci est déjà fournie avec DashHub.`,
    "editor.market_no_release": `Cette extension n'a encore aucune version publiée.`,
    "editor.market_warning": `La version {version} a été faite pour DashHub {dashhub}, et l'API des plugins a changé depuis: elle risque de ne pas marcher sur DashHub {app}. La version choisie ci-dessous convient à la tienne.`,
    "editor.market_needs_update": `La version {version} demande DashHub {dashhub} ou plus récent. La version choisie ci-dessous convient à la tienne, ou mets DashHub à jour pour avoir la dernière.`,
    "editor.market_needs_update_only": `La version {version} demande DashHub {dashhub} ou plus récent. Mets DashHub à jour avant de l'installer.`,
    "editor.market_none_fits": `Aucune version de cette extension ne convient encore à DashHub {app}. Tu peux quand même installer la dernière, mais elle risque de ne pas marcher.`,
    "editor.market_which_version": `Version à installer`,
    "editor.market_pick_fits": `{version}, compatible`,
    "editor.market_pick_latest": `{version}, la plus récente`,
    "editor.market_installed_already": `Tu l'as déjà. L'installer remplace ta copie.`,
    "editor.market_cancel": `Annuler`,
    "editor.market_install": `Installer`,
    "editor.market_installing": `Installation…`,
    "editor.market_done": `{name} est installée. Redémarre DashHub pour la charger.`,
    "editor.market_restart": `Redémarrer`,
    "editor.market_error_bad_name": `Ce nom n'est pas valide. Il ne contient que des minuscules, des chiffres et des tirets bas.`,
    "editor.market_error_builtin": `Une extension fournie avec DashHub porte déjà ce nom.`,
    "editor.market_error_bad_archive": `Le téléchargement n'est pas une extension valide.`,
    "editor.market_error_not_an_extension": `Le téléchargement n'a pas de plugin.py ou pas de dashhub.json.`,
    "editor.market_error_wrong_id": `Le dashhub.json du téléchargement donne un autre nom.`,
    "editor.market_error_too_big": `Le téléchargement dépasse 20 Mo.`,
    "editor.market_error_download_failed": `Le téléchargement a échoué. Réessaie dans un instant.`,
    "editor.market_error_bad_source": `Le téléchargement vient d'une adresse à laquelle DashHub ne fait pas confiance.`,
    "editor.market_error_bad_release": `Cette version n'existe pas.`,
    "editor.market_error_blocked": `Les modérateurs ont suspendu les téléchargements de cette extension.`,
    "editor.market_blocked": `Les téléchargements de cette extension sont suspendus le temps que les modérateurs vérifient quelque chose.`,
    "editor.market_notice": `Note des modérateurs : {text}`,
    "editor.market_needs": `Il a besoin de`,
    "editor.market_needs_installed": `Installée`,
    "editor.market_needs_get": `La récupérer`,
    "editor.market_needs_gone": `Plus sur le marketplace`,
    "editor.market_needs_app": `Télécharger l'app`,
    "editor.market_installed_same": `Tu as déjà cette version. L'installer la remet à neuf.`,
    "editor.market_installed_older": `Tu as la version {version}. L'installer la met à jour, tes réglages et tes données restent.`,
    "editor.market_installed_newer": `Tu as la version {version}, plus récente que celle-ci. L'installer te fait revenir en arrière.`,
    "editor.market_update": `Mettre à jour`,
    "editor.market_reinstall": `Réinstaller`,
    "editor.ext_updates_title": `Mises à jour d'extensions`,
    "editor.ext_updates_intro": `Ces extensions ont une nouvelle version sur la boutique.`,
    "editor.ext_updates_versions": `{from} → {to}`,
    "editor.ext_updates_disclaimer": `Leurs auteurs les écrivent et les maintiennent, pas DashHub. DashHub ne relit pas leur code et n'est pas responsable de ce que la mise à jour change. Lis les notes de version avant de mettre à jour.`,
    "editor.ext_updates_later": `Plus tard`,
    "editor.ext_updates_update_all": `Tout mettre à jour`,
    "editor.ext_updates_updating": `Mise à jour…`,
    "editor.ext_updates_done": `C'est fait. Redémarre DashHub pour charger les nouvelles versions.`,
    "editor.ext_updates_failed": `La mise à jour a échoué pour {names}.`,
    "editor.ext_check_updates": `Rechercher une mise à jour`,
    "editor.ext_checking": `Recherche…`,
    "editor.ext_up_to_date": `Tu as la dernière version.`,
    "editor.ext_update_available": `La version {version} est sortie.`,
    "editor.ext_update_install": `Mettre à jour`,
    "editor.ext_check_failed": `Impossible de joindre la boutique. Réessaie dans un moment.`,
    "editor.ext_updates_failed_one": `La mise à jour n'a pas abouti. Réessaie plus tard.`,
    "editor.market_popular": `Les plus populaires`,
    "editor.market_downloads": `{n} téléchargements`,
    "editor.market_download_one": `1 téléchargement`,
    "editor.market_see_site": `Voir sur le site`,
    "editor.market_confirm": `Installer {name} ?`,
    "editor.market_manual": `Installer depuis un .zip`,
    "editor.market_manual_hint": `Les extensions installées ainsi ne sont pas suivies pour les mises à jour.`,
    "editor.market_manual_link": `Lien vers un .zip`,
    "editor.market_manual_confirm": `Installer cette extension ?`,
    "editor.market_manual_trust": `Elle ne vient pas de la boutique, donc personne ne l'a vérifiée. Elle tourne sur ton PC avec les mêmes droits que DashHub. Ne l'installe que si tu as confiance en sa source.`,
    "editor.market_error_https": `Le lien doit commencer par https://.`,
    "editor.market_results": `Résultats`,
    "editor.market_offline_title": `Impossible de joindre la boutique`,
    "editor.market_offline_hint": `Vérifie ta connexion, puis réessaie.`,
    "editor.market_retry": `Réessayer`,
    "editor.market_no_match_title": `Rien ne correspond à « {q} »`,
    "editor.market_no_match_hint": `Elle est peut-être dans la boutique sous son nom exact.`,
    "editor.market_look_up": `Chercher {q}`,
    "editor.market_empty_title": `Aucune extension à installer pour l'instant`,
    "editor.market_empty_hint": `Les extensions de la communauté apparaîtront ici dès leur publication. Tu peux quand même en installer une depuis un .zip, plus bas.`,
    "editor.market_drop": `Dépose un .zip ici, ou choisis un fichier`,
    "editor.market_drop_release": `Lâche pour utiliser ce fichier`,
    "editor.market_size": `{n} Ko`,
    "editor.market_from_link": `Téléchargée depuis ce lien`,
    "editor.market_version": `Version`,
    "editor.market_built_for": `Faite pour`,
    "editor.market_yours": `Tu as`,
    "editor.market_later": `Plus tard`,
    "editor.sounds": `Sons`,
    "editor.sounds_hint": `Joue un son quand une notification s'affiche sur le hub. Choisis-en un pour chaque cas et appuie sur lecture pour l'écouter ici.`,
    "editor.where_sounds_play": `Où jouer les sons`,
    "editor.sound_for_notifications": `Notifications`,
    "editor.sound_when_an_agent_needs_you": `Un agent demande une permission ou une réponse`,
    "editor.sound_when_an_agent_is_done": `Un agent a terminé`,
    "editor.sound_when_an_agent_hits_an_error": `Un agent s'arrête sur une erreur`,
    "editor.same_as_notifications": `Comme les notifications`,
    "editor.no_sound": `Aucun son`,
    "editor.listen": `Écouter`,
  },
  rt = {
    "hooks.agent_hooks": `Hooks des agents`,
    "hooks.hooks_not_installed": `Hooks non installés`,
    "hooks.hooks_installed": `Hooks installés`,
    "hooks.hook_update_available": `Mise à jour des hooks disponible`,
    "hooks.settings_cannot_be_read": `Réglages illisibles`,
    "hooks.hooks_removed": `Hooks retirés.`,
    "hooks.hook_settings_saved": `Réglages des hooks enregistrés.`,
    "hooks.checking_hooks": `Vérification des hooks…`,
    "hooks.could_not_read_hook_status": `Impossible de lire l’état des hooks.`,
    "hooks.try_again": `Réessayer`,
    "hooks.show_claude_usage_limits": `Afficher les quotas Claude`,
    "hooks.update_hooks": `Mettre à jour les hooks`,
    "hooks.install_hooks": `Installer les hooks`,
    "hooks.remove_dashhub_hooks": `Retirer les hooks DashHub`,
    "hooks.start_a_new_claude_code_session": `Ouvre une nouvelle session Claude Code pour charger les hooks.`,
    "hooks.trust_the_hooks_in_codex_settings": `Valide les hooks dans les réglages de Codex ou avec /hooks dans le terminal.`,
    "hooks.updating_hooks": `Modification des hooks…`,
    "hooks.restart_name_to_load_the_hooks": `Redémarre {name} pour charger les hooks.`,
    "hooks.turn_on_the_plugin_with_hermes": `Active l’extension avec hermes plugins enable dashhub, puis redémarre Hermes.`,
    "hooks.dashhub_only_tracks_sessions_for_this": `Suivi des sessions seulement. Les permissions se donnent dans l’agent.`,
    "hooks.dashhub_reads_the_usage_then_runs": `DashHub lit l'usage puis lance ta propre ligne d'état, qui reste donc identique.`,
  },
  it = {
    "hub.permission_request": `Demande de permission`,
    "hub.permission_needed": `Permission demandée`,
    "hub.hide_banner": `Masquer le bandeau`,
    "hub.connecting_to_pc": `Connexion au PC…`,
    "hub.lost_connection_to_pc": `Connexion au PC perdue`,
    "hub.pc_not_reachable": `PC indétectable`,
    "hub.continue": `Continuer`,
    "hub.sleep": `Veille`,
    "hub.n": `{n} %`,
    "hub.unmute_name": `Rétablir {name}`,
    "hub.mute_name": `Couper {name}`,
    "hub.muted": `Muet`,
    "hub.name_running": `{name}, en cours`,
    "hub.name_stopped": `{name}, arrêté`,
    "hub.timer": `Minuteur`,
    "hub.stopwatch": `Chronomètre`,
    "hub.done": `Terminé`,
    "hub.name_over_time": `Évolution de {name}`,
    "hub.used_total_gb": `{used} / {total} Go`,
    "hub.n_gb": `{n} Go`,
    "hub.disk": `Disque`,
    "hub.network": `Réseau`,
    "hub.down_down_up_up_mb_s": `{down} reçus, {up} envoyés (Mb/s)`,
    "hub.permission": `Permission`,
    "hub.app_is_asking_for_permission": `{app} demande une permission`,
    "hub.this_request_is_no_longer_waiting": `Cette demande n’est plus en attente dans DashHub.`,
    "hub.answer_the_request_in_app": `Réponds à la demande dans {app}.`,
    "hub.details_and_options": `Détails et options`,
    "hub.error_status": `Erreur {status}`,
    "hub.the_server_isnt_responding_on_port": `Le serveur ne répond pas sur le port {port}.`,
    "hub.show_only_if": `Afficher seulement si`,
    "hub.empty_button": `Bouton vide`,
    "hub.text": `Texte`,
    "hub.you_can_add_a_variable_for": `Tu peux y glisser une variable, par exemple {system.cpu} %.`,
    "hub.show_text": `Afficher le texte`,
    "hub.icon_when_on": `Icône quand il est allumé`,
    "hub.icon_size": `Taille de l'icône`,
    "hub.small": `Petite`,
    "hub.medium": `Moyenne`,
    "hub.large": `Grande`,
    "hub.image_fills_the_key": `Image sur toute la touche`,
    "hub.background_color_when_on": `Couleur de fond quand il est allumé`,
    "hub.on_tap": `Au toucher`,
    "hub.on_long_press": `À l'appui long`,
    "hub.on_double_tap": `Au double appui`,
    "hub.states": `États`,
    "hub.next_state_on_each_tap": `Changer d'état à chaque appui`,
    "hub.setting": `Réglage`,
    "hub.style": `Style`,
    "hub.fill_the_tile_fills_up": `Remplissage: la tuile se remplit`,
    "hub.glass_graduated_rail_and_value_bubble": `Verre: rail gradué et bulle de valeur`,
    "hub.thin_rail_a_line_and_a": `Rail fin: un trait et une pastille`,
    "hub.segments_level_bars": `Segments: barres de niveau`,
    "hub.direction": `Sens`,
    "hub.based_on_tile_shape": `Selon la forme de la tuile`,
    "hub.vertical": `Vertical`,
    "hub.horizontal": `Horizontal`,
    "hub.show_percentage": `Afficher le pourcentage`,
    "hub.clock": `Horloge`,
    "hub.show_seconds": `Afficher les secondes`,
    "hub.show_date": `Afficher la date`,
    "hub.format": `Format`,
    "hub.24_hour": `24 heures`,
    "hub.12_hour": `12 heures`,
    "hub.clock_digital": `Numérique: les chiffres en grand`,
    "hub.clock_analog": `À aiguilles: un cadran classique`,
    "hub.clock_hour": `Heure seule: une barre se remplit avec les minutes`,
    "hub.clock_words": `En toutes lettres: il est trois heures et quart`,
    "hub.clock_binary": `Binaire: des points allumés pour chaque chiffre`,
    "hub.time_zone": `Fuseau horaire`,
    "hub.local_time": `Heure locale`,
    "hub.place_name": `Nom du lieu`,
    "hub.place_name_help": `Affiché sous l'heure. Laisse vide pour garder le nom de la ville.`,
    "hub.world_clock": `Horloge mondiale`,
    "hub.cities": `Villes`,
    "hub.no_city_yet": `Aucune ville`,
    "hub.pick_cities_in_the_settings": `Choisis-en dans les réglages.`,
    "hub.tomorrow": `demain`,
    "hub.yesterday": `hier`,
    "hub.city_paris": `Paris`,
    "hub.city_london": `Londres`,
    "hub.city_new_york": `New York`,
    "hub.city_montreal": `Montréal`,
    "hub.city_los_angeles": `Los Angeles`,
    "hub.city_sao_paulo": `São Paulo`,
    "hub.city_casablanca": `Casablanca`,
    "hub.city_dubai": `Dubaï`,
    "hub.city_reunion": `La Réunion`,
    "hub.city_mumbai": `Bombay`,
    "hub.city_beijing": `Pékin`,
    "hub.city_tokyo": `Tokyo`,
    "hub.city_sydney": `Sydney`,
    "hub.city_utc": `UTC`,
    "hub.title": `Titre`,
    "hub.mode": `Mode`,
    "hub.countdown": `Compte à rebours`,
    "hub.duration_in_minutes": `Durée en minutes`,
    "hub.put_a_variable_in_curly_braces": `Mets une variable entre accolades.`,
    "hub.gauge": `Jauge`,
    "hub.variable": `Variable`,
    "hub.maximum_value": `Valeur maximale`,
    "hub.unit": `Unité`,
    "hub.turn_red_at_of_maximum": `Passer en rouge à partir de (en % du maximum)`,
    "hub.graph": `Graphique`,
    "hub.tracked_variable": `Variable suivie`,
    "hub.a_note_a_title_or_variables": `Une note, un titre, ou des variables entre accolades.`,
    "hub.size": `Taille`,
    "hub.small_2": `Petit`,
    "hub.medium_2": `Moyen`,
    "hub.large_2": `Grand`,
    "hub.alignment": `Alignement`,
    "hub.left": `À gauche`,
    "hub.centered": `Centré`,
    "hub.ring_gauges": `Jauges en anneau`,
    "hub.metrics_shown": `Mesures affichées`,
    "hub.text_size": `Taille du texte`,
    "hub.fit_the_text_to_the_tile": `Adapter le texte à la case`,
    "hub.long_press_duration": `Durée de l'appui long`,
    "hub.how_long_to_keep_your_finger": `Le temps à garder le doigt posé. Un anneau se remplit sur la touche pendant ce temps.`,
    "hub.normal": `Normal`,
    "hub.extra_large": `Très grand`,
    "hub.each_graphics_card_each_disk_and": `Chaque carte graphique, chaque disque et chaque appareil sans fil a sa propre jauge.`,
    "hub.layout": `Présentation`,
    "hub.compact_ring": `Anneau compact`,
    "hub.card_title_large_ring_and_number": `Carte: titre, grand anneau et chiffre au centre`,
    "hub.system_disk": `Disque système`,
    "hub.cpu": `Processeur`,
    "hub.memory": `Mémoire`,
    "hub.gpu": `Carte graphique`,
    "hub.video_memory": `Mémoire vidéo`,
    "hub.battery": `Batterie`,
    "hub.name_isnt_connected": `{name} n'est pas connecté`,
    "hub.no_wireless_device": `Aucun appareil sans fil`,
    "hub.connected_wireless_devices_show_up_here": `Les appareils sans fil connectés apparaissent ici avec leur charge.`,
    "hub.this_screen_can_only_view": `Cet écran peut seulement afficher. Pour qu'il contrôle le PC, autorise-le dans les réglages de DashHub.`,
    "hub.app_is_waiting_for_your_answer": `{app} attend ta réponse`,
    "hub.keyboard": `Clavier`,
    "hub.keyboard_done": `OK`,
    "hub.keyboard_shift": `Majuscule`,
    "hub.keyboard_erase": `Effacer`,
    "hub.numpad": `Pavé numérique`,
    "hub.numpad_range": `De {min} à {max}`,
    "hub.numpad_min": `{min} ou plus`,
    "hub.numpad_max": `Jusqu'à {max}`,
    "hub.keyboard_space": `Espace`,
    "hub.keyboard_new_line": `Nouvelle ligne`,
    "hub.other_answer": `Autre réponse`,
    "hub.type_your_own_answer": `Écris ta propre réponse`,
    "hub.send_answer": `Envoyer`,
    "hub.what_should_change": `Qu'est-ce qui doit changer dans le plan ?`,
    "hub.send_changes": `Envoyer`,
    "hub.back": `Retour`,
    "hub.read_the_plan": `Lire le plan`,
    "hub.answer": `Répondre`,
    "hub.request_answered": `Réponse envoyée.`,
    "hub.request_expired_back_in_app": `Délai écoulé. Réponds dans {app}.`,
    "hub.app_stopped_waiting": `{app} n'attend plus cette réponse.`,
    "hub.request_handed_back_to_app": `Renvoyée à {app}. Réponds là-bas.`,
    "hub.expired": `Expirée`,
    "hub.n_min_left": `Encore {n} min`,
    "hub.n_s_left": `Encore {n} s`,
    "hub.this_screen_can_only_view_answer": `Cet écran peut seulement regarder. Réponds sur le PC, sur un écran qui peut agir ou dans {app}.`,
    "hub.view_only_screen": `Lecture seule`,
    "hub.profiles": `Profils`,
    "hub.this_screen_shows": `Ce que cet écran affiche. Chaque écran garde son propre choix.`,
    "hub.all_pages": `Toutes les pages`,
    "hub.keep_this_profile": `Garder ce profil`,
    "hub.follow_the_app_in_front": `Basculer automatiquement`,
    "hub.locked_this_screen_stays_on": `Verrouillé : cet écran reste sur ce profil quelle que soit l'appli devant.`,
    "hub.following_switches_when_you_bring": `Cet écran suit le mode de bascule de chaque profil. Il attend si tu utilises l’écran ou si un agent a besoin de ton attention.`,
    "hub.each_screen_keeps_its_own": `Choisis le profil à afficher sur cet écran.`,
    "hub.profile_name": `Profil : {name}`,
    "hub.show_navigation": `Afficher la navigation`,
    "hub.hide_navigation": `Repasser en plein écran`,
    "hub.text_n": `Texte {n}`,
    "hub.remove_text_n": `Retirer le texte {n}`,
    "hub.add_a_text": `Ajouter un texte (4 au maximum)`,
    "hub.position": `Position`,
    "hub.text_color": `Couleur du texte`,
    "hub.default_text_color": `Revenir à la couleur par défaut`,
    "hub.spot_auto": `Sous l'icône`,
    "hub.spot_top": `En haut`,
    "hub.spot_middle": `Au milieu`,
    "hub.spot_bottom": `En bas`,
    "hub.spot_top_left": `En haut à gauche`,
    "hub.spot_top_right": `En haut à droite`,
    "hub.spot_bottom_left": `En bas à gauche`,
    "hub.spot_bottom_right": `En bas à droite`,
    "hub.web_page": `Page web`,
    "hub.web_address": `Adresse`,
    "hub.web_address_help": `Commence par https:// ou http://. Les variables marchent aussi, par exemple {network.targets.nas.host}. Certains sites refusent de s'afficher dans une autre page : ils restent vides.`,
    "hub.zoom_percent": `Zoom (%)`,
    "hub.reload_every_minutes": `Recharger toutes les (minutes)`,
    "hub.reload_help": `0 pour ne jamais recharger.`,
    "hub.touch_the_page": `Toucher et faire défiler la page`,
    "hub.no_web_page": `Pas encore de page`,
    "hub.add_an_address_in_the_editor": `Ajoute une adresse dans l'éditeur.`,
    "hub.ext_updates_title": `Extensions à mettre à jour`,
    "hub.ext_updates_body": `{names}. Ouvre l'éditeur sur ton PC pour les mettre à jour.`,
    "hub.timer_hold_help": `Restez appuyé sur le minuteur du Hub pour choisir une autre durée.`,
    "hub.sound_at_the_start": `Son au départ`,
    "hub.sound_at_the_end": `Son à la fin`,
    "hub.sound_plays_on": `Sonne sur`,
    "hub.pomodoro": `Pomodoro`,
    "hub.focus_length": `Temps de focus en minutes`,
    "hub.break_length": `Pause en minutes`,
    "hub.long_break_length": `Longue pause en minutes`,
    "hub.rounds_before_a_long_break": `Séances de focus avant une longue pause`,
    "hub.sound_at_each_switch": `Son au passage entre focus et pause`,
    "hub.pomodoro_hold_help": `Touchez la touche du Hub pour lancer ou mettre en pause. Restez appuyé pour changer les temps de focus et de pause.`,
    "hub.focus_round": `Focus {n}/{of}`,
    "hub.short_break": `Pause`,
    "hub.long_break": `Longue pause`,
    "hub.focus_time": `Temps de focus`,
    "hub.break_time": `Temps de pause`,
  },
  at = {
    "logic.action_on": `Action active`,
    "logic.add_a_state": `Ajouter un état`,
    "logic.then": `Alors`,
    "logic.at_least_one": `Au moins une`,
    "logic.each_tap_moves_to_the_next": `Chaque appui passe à l'état suivant, puis revient au premier.`,
    "logic.how_conditions_combine": `Combinaison des conditions`,
    "logic.gesture": `Geste`,
    "logic.drag_to_move": `Glisser pour déplacer`,
    "logic.the_buttons_base_look_set_in": `L'apparence de base du bouton, réglée dans Contenu et Apparence.`,
    "logic.the_first_state_whose_condition_is": `Le premier état dont la condition est vraie s'affiche. Sinon, l'état par défaut.`,
    "logic.now_value": `Maintenant: {value}`,
    "logic.state_name": `Nom de l'état`,
    "logic.number_of_repeats": `Nombre de répétitions`,
    "logic.note": `Note`,
    "logic.when": `Quand`,
    "logic.remove_this_else_if": `Retirer ce Sinon si`,
    "logic.remove_the_state": `Retirer l'état`,
    "logic.remove_the_condition": `Retirer la condition`,
    "logic.remove_the_else": `Retirer le Sinon`,
    "logic.repeat": `Répéter`,
    "logic.if": `Si`,
    "logic.else": `Sinon`,
    "logic.else_if": `Sinon si`,
    "logic.all_true": `Toutes vraies`,
    "logic.a_note_for_yourself_never_run": `Une note pour toi, jamais exécutée`,
    "logic.condition_to_pick": `condition à choisir`,
    "logic.and": `et`,
    "logic.times": `fois`,
    "logic.or": `ou`,
    "logic.n_times_k_actions": `{n} fois, {k} actions`,
    "logic.state_n": `État {n}`,
    "logic.tap": `Appui`,
    "logic.long_press": `Appui long`,
    "logic.double_tap": `Double appui`,
    "logic.keep_your_finger_down_for_the": `Le doigt reste posé le temps réglé plus bas, dans « Durée de l'appui long ».`,
    "logic.two_quick_taps_when_this_list": `Deux appuis rapides. Quand cette liste n'est pas vide, l'appui simple attend un quart de seconde pour savoir s'il y en a un second.`,
    "logic.actions": `Actions`,
    "logic.when_dashhub_starts": `Au démarrage de DashHub`,
    "logic.no_automations": `Aucune automatisation`,
    "logic.automation_on": `Automatisation active`,
    "logic.automations": `Automatisations`,
    "logic.condition_to_pick_2": `Condition à choisir`,
    "logic.create_an_automation": `Créer une automatisation`,
    "logic.trigger": `Déclencheur`,
    "logic.it_runs_the_moment_the_condition": `Elle se lance au moment où la condition devient vraie, pas tant qu'elle le reste.`,
    "logic.paused": `En pause`,
    "logic.paused_it_wont_run_on_its": `En pause: elle ne se lancera pas toute seule.`,
    "logic.time": `Heure`,
    "logic.the_pcs_time_24_hour_clock": `Heure du PC, sur 24 heures.`,
    "logic.days": `Jours`,
    "logic.automation_name": `Nom de l'automatisation`,
    "logic.new_automation": `Nouvelle automatisation`,
    "logic.untitled": `Sans nom`,
    "logic.once_the_extensions_are_ready_a": `Une fois les extensions prêtes, quelques secondes après le démarrage du PC.`,
    "logic.every_day": `chaque jour`,
    "logic.name_copy": `{name} (copie)`,
    "logic.at_time_days": `À {time}, {days}`,
    "logic.n_times_1_action": `{n} fois, 1 action`,
    "logic.when_its_hidden_on_the_hub": `Quand il est masqué sur le Hub, un voisin de même hauteur (à gauche ou à droite) ou de même largeur (au-dessus ou en dessous) prend sa place.`,
  },
  ot = {
    "profiles.profiles": `Profils`,
    "profiles.exported_name": `Enregistré sous {name} et copié dans le presse-papiers.`,
    "profiles.profile_name": `Nom du profil`,
    "profiles.export": `Exporter`,
    "profiles.export_every_page": `Exporter toutes les pages`,
    "profiles.delete_profile": `Supprimer le profil`,
    "profiles.its_pages_stay_in_the_deck": `Ses pages restent dans le deck.`,
    "profiles.screens_on_this_profile_show_n": `Les écrans sur ce profil affichent ces {n} pages.`,
    "profiles.no_page_yet_screens_show_all": `Aucune page choisie : les écrans sur ce profil affichent toutes les pages.`,
    "profiles.apps_that_switch_to_it": `Applis qui basculent dessus`,
    "profiles.remove_app": `Retirer {app}`,
    "profiles.add_an_app": `Ajouter une appli`,
    "profiles.apps_hint": `Saisissez un nom de processus ou d’application, par exemple Code.exe, code ou Visual Studio Code.app.`,
    "profiles.switch_mode": `Basculer sur ce profil`,
    "profiles.default_page": `S’ouvre sur`,
    "profiles.default_page_hint": `La page que les écrans affichent en passant sur ce profil.`,
    "profiles.trigger_foreground": `Quand une appli passe au premier plan`,
    "profiles.trigger_fullscreen": `Quand une appli passe en plein écran`,
    "profiles.trigger_launch": `Au lancement d’une appli`,
    "profiles.trigger_manual": `Manuellement`,
    "profiles.trigger_foreground_hint": `Revient au profil précédent quand l’application quitte le premier plan.`,
    "profiles.trigger_fullscreen_hint": `Revient au profil précédent quand l’application quitte le plein écran ou le premier plan.`,
    "profiles.trigger_launch_hint": `Sélectionne ce profil au démarrage de l’application. Le profil reste sélectionné après sa fermeture.`,
    "profiles.trigger_manual_hint": `Ce profil s’affiche quand vous le choisissez sur un écran.`,
    "profiles.trigger_any": `Quand n’importe quelle appli passe en plein écran`,
    "profiles.trigger_any_hint": `Pratique pour les jeux. Revient au profil précédent quand l’appli quitte le plein écran ou se ferme. Un profil prévu pour cette appli précise passe en premier.`,
    "profiles.apps_left_out": `Applis exclues`,
    "profiles.apps_left_out_hint": `Le plein écran de ces applis ne bascule pas sur ce profil. Ajoutez-y un navigateur ou un lecteur vidéo, par exemple.`,
    "profiles.hide_navigation": `Masquer la navigation`,
    "profiles.hide_navigation_hint": `Les pages occupent tout l’écran. Un petit bouton en haut à droite fait revenir la navigation.`,
    "profiles.import_name": `Importer {name}`,
    "profiles.n_pages_n_items": `{pages} pages, {items} éléments`,
    "profiles.older_deck_file": `ancien fichier de deck`,
    "profiles.also_n_sequences_n_automations": `Aussi {s} séquences et {a} automations. Les automations arrivent en pause.`,
    "profiles.missing_extensions": `Extensions manquantes`,
    "profiles.missing_hint": `Les éléments de ces extensions restent indisponibles tant que l'extension n'est pas ajoutée ou activée.`,
    "profiles.switched_off_until_you_check": `Désactivées jusqu'à ta vérification`,
    "profiles.review_hint": `Ces éléments lancent des commandes, ouvrent des applis, tapent du texte, pilotent ta maison, contactent le réseau ou demandent une extension absente. Ils restent éteints jusqu'à ta validation dans les réglages du profil.`,
    "profiles.nothing_runs_during_the_import": `Rien ne s'exécute pendant l'import. Les pages arrivent dans un nouveau profil, tes pages restent telles quelles.`,
    "profiles.cancel": `Annuler`,
    "profiles.import_as_a_new_profile": `Importer comme nouveau profil`,
    "profiles.new_profile": `Nouveau profil`,
    "profiles.this_file_isnt_valid_json": `Ce fichier n'est pas un JSON valide.`,
    "profiles.import": `Importer`,
    "profiles.n_pages": `{n} pages`,
    "profiles.imported_check_the_switched_off": `Importé. Vérifie les actions désactivées avant de les activer.`,
    "profiles.no_profile_yet": `Aucun profil`,
    "profiles.a_profile_groups_pages": `Chaque écran affiche toutes les pages. Un profil regroupe certaines pages, pour que chaque écran affiche les siennes, à la main ou selon l'appli au premier plan.`,
    "profiles.create_a_profile": `Créer un profil`,
    "profiles.only_if": `Seulement si`,
    "profiles.only_if_hint": `Facultatif. Le profil ne s'active que tant que ces conditions sont vraies, par exemple le véhicule qu'une extension signale. Deux profils pour la même application peuvent alors se relayer.`,
    "profiles.display": `Affichage`,
    "profiles.to_approve": `Désactivés jusqu'à ta validation`,
    "profiles.to_approve_hint": `Ce profil a été importé. Ces éléments peuvent piloter ton PC, ta maison ou tes comptes, ils restent éteints tant que tu ne les actives pas.`,
    "profiles.turn_them_on": `Les activer`,
  },
  st = {
    "sequences.new_sequence": `Nouvelle séquence`,
    "sequences.n_action": `{n} action`,
    "sequences.n_actions": `{n} actions`,
    "sequences.sequence_name": `Nom de la séquence`,
    "sequences.used_once": `Utilisée par 1 action`,
    "sequences.used_n_times": `Utilisée par {n} actions`,
    "sequences.not_used_yet": `Pas encore utilisée. Ajoute l'action Lancer une séquence à une touche ou une automation.`,
    "sequences.keys_that_call_it_will_show": `Les touches qui la lancent afficheront une erreur tant que tu ne les modifies pas.`,
    "sequences.no_sequence_yet": `Aucune séquence`,
    "sequences.a_sequence_is_a_list": `Une séquence est une liste d'actions avec un nom. Plusieurs touches et automations peuvent la lancer, et une modification les touche toutes.`,
    "sequences.create_a_sequence": `Créer une séquence`,
    "sequences.sequence_missing": `Séquence introuvable`,
    "sequences.save_as_sequence": `Enregistrer comme séquence`,
    "sequences.saved_reuse_it": `Enregistrée. D'autres touches peuvent la lancer avec l'action Lancer une séquence.`,
    "sequences.save": `Enregistrer`,
    "sequences.imported_review_hint": `Importée et désactivée. Lis ses réglages, puis active-la.`,
    "sequences.imported_check_it": `Importée, à vérifier`,
  },
  ct = {
    "setup.apps": `Applications`,
    "setup.which_apps": `Quelles applis utilises-tu ?`,
    "setup.apps_intro": `Choisis les applis et appareils à retrouver sur ton écran. Cette étape est facultative.`,
    "setup.detected": `Détecté`,
    "setup.already_enabled": `Déjà utilisé`,
    "setup.detecting_apps": `Recherche des applis et appareils locaux…`,
    "setup.configure_apps": `Connecter tes applis`,
    "setup.configure_intro": `Configure les applis de ton choix maintenant, ou passe et connecte-les plus tard dans Extensions.`,
    "setup.sign_in_spotify": `Se connecter à Spotify`,
    "setup.deck_intro": `Choisis comment DashHub démarre sur ton écran tactile.`,
    "setup.ready_profiles": `Profils prêts à l’emploi`,
    "setup.ready_profiles_hint": `Quatre profils avec des pages adaptées à tes applis.`,
    "setup.blank_page": `Partir de zéro`,
    "setup.blank_hint": `Une page vide à personnaliser.`,
    "setup.opening_profile": `Profil à ouvrir en premier`,
    "setup.profile_general": `Jeux et commandes audio`,
    "setup.profile_dev": `Concentration et suivi du PC`,
    "setup.profile_stream": `Direct et compte à rebours`,
    "setup.profile_record": `Chronomètre et captures`,
    "setup.open_dashboard": `Ouvrir le tableau de bord`,
    "setup.this_pcs_address": `Adresse de ce PC`,
    "setup.cast_device_address": `Adresse de l'appareil Cast`,
    "setup.showing": `Affichage…`,
    "setup.show_it_on_the_device": `Afficher sur l'appareil`,
    "setup.showing_on_ip": `Affiché sur {ip}`,
    "setup.screen_preview": `Aperçu de l'écran`,
    "setup.devices_found": `Appareils trouvés`,
    "setup.random": `Au hasard`,
    "setup.no_screen_yet": `Aucun écran pour l'instant`,
    "setup.no_device_found_check_that_the": `Aucun appareil trouvé. Vérifie qu'il est allumé et sur le même réseau que ce PC, ou passe par le navigateur.`,
    "setup.automatic": `Automatique`,
    "setup.welcome": `Bienvenue`,
    "setup.welcome_to_dashhub": `Bienvenue dans DashHub`,
    "setup.this_pc": `Ce PC`,
    "setup.another_app_already_uses_this_port": `Ce port est déjà pris par une autre appli. Choisis-en un autre.`,
    "setup.only_change_the_port_if_it": `Change le port seulement s'il gêne une autre appli. DashHub redémarrera à la fin de l'assistant.`,
    "setup.search_again": `Chercher à nouveau`,
    "setup.get_started": `Commencer`,
    "setup.in_oauth2_add_the_redirect_url": `Descends jusqu'à Redirects et clique sur Add Redirect. Tape {url} dans la case, puis clique sur Save Changes dans la barre qui apparaît en bas.`,
    "setup.dashhub_looks_for_cast_devices": `DashHub cherche les appareils Google Cast de ton réseau. Choisis-en un qui a un écran, puis affiche la page dessus pour vérifier que tout marche.`,
    "setup.discord_then_opens_a_window_on": `Clique sur Enregistrer. Une fenêtre Discord s'ouvre sur ce PC et demande si DashHub peut se connecter: clique sur Autoriser. C'est tout.`,
    "setup.discord_full_guide": `Bloqué ? Le guide complet sur le site détaille chaque étape et comment régler les problèmes courants.`,
    "setup.open_the_guide": `Ouvrir le guide`,
    "setup.device_selected_ip": `Appareil choisi: {ip}`,
    "setup.the_page_is_showing_on_your": `La page est affichée sur l'appareil.`,
    "setup.start_dashhub_when_you_sign_in": `Lancer DashHub à l'ouverture de session`,
    "setup.start_dashhub_when_you_sign_in_2": `Lancer DashHub à l'ouverture de session, pour que tes pages soient là dès que le PC s'allume.`,
    "setup.screen_keyboard": `Clavier à l'écran`,
    "setup.keyboard_auto": `Selon la langue`,
    "setup.keyboard_french": `Français`,
    "setup.keyboard_english": `Anglais`,
    "setup.keyboard_german": `Allemand`,
    "setup.screen_keyboard_hint": `S'ouvre sur le Nest Hub quand il faut écrire quelque chose, comme ta propre réponse à un agent.`,
    "setup.language": `Langue`,
    "setup.the_screen_loads_its_pages_from": `L'écran charge ses pages depuis ce PC. DashHub a trouvé l'adresse du PC sur le réseau et choisi un port libre au hasard. Si tout marche, ne change rien.`,
    "setup.the_device_didnt_answer_check_that": `L'appareil n'a pas répondu. Vérifie qu'il est allumé et sur le même réseau que ce PC, puis réessaie.`,
    "setup.only_the_devices_you_allow_can": `Seuls les appareils que tu autorises peuvent afficher les pages. Les réglages ne s'ouvrent que sur ce PC.`,
    "setup.screen": `Écran`,
    "setup.opening": `Ouverture…`,
    "setup.open_the_discord_developer_portal_and": `Ouvre le portail des développeurs Discord et connecte-toi avec ton compte Discord habituel. Le portail n'existe qu'en anglais, alors les boutons gardent ici leur nom anglais.`,
    "setup.discord_intro": `Discord ne parle qu'aux applis que tu crées toi-même. En créer une est gratuit, prend environ deux minutes et ne demande aucun code. Avant de commencer, ouvre Discord sur ce PC et vérifie que tu es connecté.`,
    "setup.discord_new_application": `Clique sur New Application en haut à droite. Tape DashHub comme nom, coche la case pour accepter les conditions, puis clique sur Create.`,
    "setup.discord_open_oauth2": `Dans le menu de gauche, clique sur OAuth2.`,
    "setup.open_the_editor": `Ouvrir l'éditeur`,
    "setup.open_the_portal": `Ouvrir le portail`,
    "setup.no_screen": `Pas d'écran`,
    "setup.skip": `Passer`,
    "setup.port": `Port`,
    "setup.searching_the_network": `Recherche sur le réseau…`,
    "setup.enter_an_address": `Saisir une adresse`,
    "setup.if_yours_isnt_listed": `S'il n'apparaît pas`,
    "setup.your_screen": `Ton écran`,
    "setup.a_screen_near_you_becomes": `Un écran près de toi devient un Stream Deck pour ce PC: un Nest Hub, une tablette ou un autre ordinateur. Le réglage prend deux minutes, et tu pourras tout changer plus tard dans l'éditeur.`,
    "setup.still_in_oauth2_copy_the_client": `En haut de la même page, sous Client ID, clique sur Copy et colle-le dans le premier champ ci-dessous.`,
    "setup.discord_reset_secret": `Sous Client Secret, clique sur Reset Secret et confirme avec Yes, do it! (Discord peut demander ton code à deux facteurs). Copie le code affiché et colle-le dans le deuxième champ. Discord ne le montre qu'une fois: si tu le perds, réinitialise-le à nouveau.`,
    "setup.once_the_page_shows_on_a": `Une fois la page affichée sur un appareil Cast, DashHub la remet toute seule s'il l'oublie.`,
    "setup.step_n_of_total": `Étape {n} sur {total}`,
    "setup.steps": `Étapes`,
    "setup.no_cast_device_found_check_that": `Aucun appareil Cast trouvé. Vérifie qu'il est allumé et sur le même réseau.`,
    "setup.automatic_ip": `Automatique ({ip})`,
    "setup.another_app_already_uses_this_port_2": `Ce port est déjà pris par une autre appli.`,
    "setup.same_as_the_system_lang": `Comme le système ({lang})`,
    "setup.connection": `Connexion`,
    "setup.save_and_restart": `Enregistrer et redémarrer`,
    "setup.search": `Rechercher`,
    "setup.searching": `Recherche…`,
    "setup.restarting": `Redémarrage…`,
    "setup.restart_the_server": `Redémarrer le serveur`,
    "setup.run_setup_again": `Relancer l'assistant`,
    "setup.run_setup_again_hint": `Choisissez à nouveau vos applications pour recréer vos tableaux de bord. Vos réglages et vos connexions enregistrées sont conservés.`,
    "setup.help_on_discord": `Aide sur Discord`,
    "setup.skip_setup": `Tout passer`,
    "setup.this_port_cant_be_used_pick": `Ce port n'est pas utilisable. Choisis un port libre entre 1024 et 65535.`,
    "setup.your_pages_will_show_up_here": `Tes pages apparaîtront ici`,
    "setup.system": `Système`,
    "setup.this_takes_a_few_seconds": `Ça prend quelques secondes`,
    "setup.dashhub_shows_up_on_a_cast": `DashHub s'affiche sur un appareil Google Cast avec écran, comme un Nest Hub, ou dans le navigateur de n'importe quel appareil de ton réseau.`,
    "setup.cast_device": `Appareil Cast`,
    "setup.nest_hub_chromecast_tv": `Nest Hub, Chromecast, TV`,
    "setup.web_browser": `Navigateur`,
    "setup.tablet_phone_other_pc": `Tablette, téléphone, Echo Show, autre PC`,
    "setup.echo_show_hint": `Sur un Amazon Echo Show, ouvre cette adresse dans le navigateur Silk. Silk peut revenir à l'accueil après un moment sans utilisation ou après un redémarrage: rouvre alors la page.`,
    "setup.display_only_ip": `Sans tactile, {ip}`,
    "setup.open_on_ip": `Ouvert sur {ip}`,
    "setup.a_device_allowed_to_view": `Un appareil autorisé à afficher voit les pages sans pouvoir appuyer dessus. Tout reste sur ton réseau.`,
    "setup.if_you_can_give_this_pc": `Si tu peux, donne une adresse fixe à ce PC. Dans les réglages de ta box internet, cherche « bail DHCP statique » ou « réservation d'adresse IP » et attribue une adresse au PC. Sans ça, elle peut changer quand la box redémarre.`,
    "setup.do_the_same_for_the_cast": `Fais pareil pour l'appareil Cast, surtout un Nest Hub: avec une adresse fixe dans ta box, DashHub le retrouve à chaque fois.`,
    "setup.qr_code_of_the_page_address": `QR code de l'adresse de la page`,
    "setup.open_it_in_a_browser": `Ouvre-la plutôt dans un navigateur`,
    "setup.scan_it_or_type_the_address": `Scanne-le avec une tablette ou un téléphone, ou tape l'adresse. L'appareil doit quand même être autorisé dans Accès. DashHub n'ouvre jamais l'accès de lui-même.`,
    "setup.done": `fait`,
    "setup.not_yet": `pas encore`,
    "setup.the_device_doesnt_answer_at_ip": `Rien ne répond à {ip}. Vérifie que l'appareil est allumé et sur le même réseau que ce PC.`,
    "setup.the_device_answers_but_refused_the_cast": `L'appareil répond mais n'affiche pas la page. Redémarre-le, puis relance la diffusion.`,
    "setup.the_page_shows_but_hasnt_connected": `La page est diffusée mais n'a pas encore joint ce PC. Vérifie que le pare-feu laisse passer le port de DashHub.`,
    "setup.no_cast_device_chosen": `Aucun appareil Cast choisi.`,
    "setup.cast_diagnosis": `État de la diffusion`,
    "setup.device_answers_on_the_network": `L'appareil répond à {ip}`,
    "setup.dashhub_page_showing": `DashHub est à l'écran`,
    "setup.page_connected_to_this_pc": `La page est reliée à ce PC`,
    "setup.this_screen_can_act": `Cet écran peut agir sur le PC`,
    "setup.this_screen_can_only_view": `Cet écran peut seulement regarder`,
    "setup.cast_again": `Relancer la diffusion`,
    "setup.check_again": `Vérifier à nouveau`,
    "setup.your_deck": `Ton tableau de bord`,
    "setup.keep_my_pages": `Garder mes pages`,
    "setup.preview": `Aperçu`,
    "setup.your_current_pages_are_kept_in": `Ce deck remplace tes pages quand tu continues. DashHub garde une copie des anciennes dans deck.backup.json.`,
    "setup.the_deck_you_pick_shows_here": `Le deck choisi apparaît ici dès que tu continues.`,
    "setup.cast_screens": `Écrans Cast`,
    "setup.each_screen_can_follow_the_pc": `Chaque écran peut suivre le PC, rester sur un profil ou n'afficher que certaines pages.`,
    "setup.shows_follows_the_pc": `Suit le PC`,
    "setup.shows_profile": `Profil : {name}`,
    "setup.shows_page": `Page : {name}`,
    "setup.found_on_the_network": `Trouvés sur le réseau`,
    "setup.add_screen": `Ajouter`,
    "setup.enter_an_address_like": `Entre une adresse comme 192.168.1.20.`,
    "setup.cast_phase_idle": `Arrêté`,
    "setup.cast_phase_connecting": `Connexion…`,
    "setup.cast_phase_showing": `Affiché`,
    "setup.cast_phase_failed": `Pas affiché`,
    "setup.a_profile": `Un profil`,
    "setup.some_pages": `Des pages`,
    "setup.shows_n_pages": `{n} pages`,
    "setup.remove_this_screen": `Retirer cet écran`,
    "setup.cancel": `Annuler`,
    "setup.what_this_screen_shows": `Ce que cet écran affiche`,
    "setup.follows_the_pc_hint": `L'écran change de profil tout seul selon ce que tu fais sur le PC. Tu peux aussi le changer depuis l'écran.`,
    "setup.pages_list": `Pages : {pages}`,
    "setup.profile_pages_hint": `L'écran affiche toutes les pages de ce profil, y compris celles que tu y ajouteras plus tard.`,
    "setup.no_profile_yet": `Aucun profil pour l'instant. Crée-en un dans Profils, ou choisis plutôt des pages.`,
    "setup.this_screen_shows_n_pages": `Pages affichées : {n}`,
    "setup.pick_at_least_one_page": `Choisis au moins une page.`,
    "setup.how_many_screens": `Combien d'écrans ?`,
    "setup.one_screen": `Un écran`,
    "setup.one_screen_hint": `Le plus simple`,
    "setup.several_screens": `Plusieurs écrans`,
    "setup.several_screens_hint": `Un Nest Hub et une télé, par exemple`,
    "setup.tick_every_screen": `Choisis tous les écrans où DashHub doit s'afficher.`,
    "setup.no_answer": `Pas de réponse`,
    "setup.typed_address": `Adresse saisie`,
    "setup.show_it_on_n_screens": `Afficher sur les écrans ({n})`,
    "setup.each_screen_follows_the_pc_for_now": `Pour l'instant, chaque écran suit le PC. Plus tard, dans Réglages > Connexion, tu pourras donner à chacun son profil ou ses pages.`,
    "setup.showing_on_n_screens": `Affiché sur {n} écrans`,
    "setup.check_speed": `Vitesse de réaction`,
    "setup.check_light": `Économe`,
    "setup.check_balanced": `Équilibrée`,
    "setup.check_fast": `Rapide`,
    "setup.check_light_hint": `Vérifie les automatisations toutes les 3 secondes, l’appli au premier plan et les stats du PC toutes les 5, et les extensions se mettent à jour deux fois moins souvent. Le plus léger pour le PC, mais un profil peut mettre une dizaine de secondes à basculer et les valeurs à l’écran bougent moins vite.`,
    "setup.check_balanced_hint": `Vérifie les automatisations chaque seconde, l’appli au premier plan et les stats du PC toutes les 2. Le réglage par défaut, largement suffisant la plupart du temps.`,
    "setup.check_fast_hint": `Vérifie les automatisations deux fois par seconde, l’appli au premier plan et les stats du PC chaque seconde. Automatisations et profils réagissent plus vite, et DashHub utilise un peu plus de processeur.`,
    "setup.linux": `Linux`,
    "setup.linux_title": `Quelques outils Linux`,
    "setup.linux_lead": `DashHub utilise des outils Linux courants qui ne sont pas installés sur {distro}.`,
    "setup.linux_install": `Installer`,
    "setup.linux_installing": `Installation…`,
    "setup.linux_password": `Saisis ton mot de passe quand le système le demande. L'installation peut prendre une minute.`,
    "setup.linux_cancelled": `Installation annulée. Rien n'a changé.`,
    "setup.linux_failed": `L'installation n'a pas abouti. Le gestionnaire de paquets a répondu :`,
    "setup.linux_or_run": `Ou lance ceci dans un terminal`,
    "setup.linux_copy": `Copier`,
    "setup.linux_copied": `Copié`,
    "setup.linux_unknown": `DashHub ne connaît pas les noms de paquets de ta distribution. Installe ces outils avec ton gestionnaire de paquets : {tools}`,
    "setup.linux_skip_note": `Tu peux passer cette étape. Les fonctions listées au-dessus ne marcheront pas tant que leur outil n'est pas installé.`,
    "setup.linux_all_set": `Tout ce dont DashHub a besoin est installé.`,
    "setup.linux_audio": `Volume du PC`,
    "setup.linux_audio_hint": `Le volume et la sourdine depuis le Hub`,
    "setup.linux_clipboard": `Presse-papiers`,
    "setup.linux_clipboard_hint": `Copier, coller et taper du texte`,
    "setup.linux_focus": `Appli au premier plan`,
    "setup.linux_focus_hint": `Les profils qui suivent l'appli active`,
    "setup.linux_screen": `Position de la souris`,
    "setup.linux_screen_hint": `Déplacer la souris à un endroit de l'écran`,
    "setup.linux_links": `Liens et fichiers`,
    "setup.linux_links_hint": `Ouvrir une page web ou un fichier`,
    "setup.linux_dialog": `Choix de fichier`,
    "setup.linux_dialog_hint": `Choisir un programme pour un bouton`,
    "setup.linux_ping": `Ping`,
    "setup.linux_ping_hint": `Le moniteur réseau`,
    "setup.linux_uinput": `Clavier et souris`,
    "setup.linux_uinput_hint": `L'autorisation d'appuyer sur des touches et de bouger la souris`,
    "setup.linux_partial": `L'installation est terminée, mais il manque encore des outils. Si le clavier et la souris ne marchent toujours pas, déconnecte-toi puis reconnecte-toi.`,
    "setup.cast_phase_waiting": `En attente`,
    "setup.cast_waits_for": `{app} est en cours sur cet écran. DashHub reviendra quand ce sera fini. « Relancer la diffusion » bascule tout de suite.`,
    "setup.cast_loading": `La page se charge sur l'écran.`,
    "setup.cast_wrong_pages": `L'écran affiche DashHub, mais pas les pages choisies ici. DashHub la recharge à sa prochaine vérification.`,
    "setup.cast_wrong_pages_short": `Mauvaises pages`,
    "setup.cast_reloaded": `La page n'a pas joint ce PC, DashHub l'a rechargée. Si ça recommence, vérifie que le pare-feu laisse passer le port de DashHub.`,
    "setup.right_pages_loaded": `Les bonnes pages sont chargées`,
    "setup.cast_failed_because": `La diffusion a échoué : {error}`,
    "setup.dont_interrupt": `Ne pas interrompre une activité en cours`,
    "setup.dont_interrupt_hint": `Désactivé : DashHub reprend l'écran même si Spotify, YouTube ou autre chose est en cours. Activé : il attend que l'écran soit libre. « Relancer la diffusion » bascule toujours tout de suite.`,
  },
  lt = {
    "updates.title": `Mises à jour`,
    "updates.heading": `DashHub {version}`,
    "updates.status_unsupported": `Les mises à jour ne sont pas disponibles.`,
    "updates.status_idle": `Pas encore vérifié.`,
    "updates.status_checking": `Recherche d'une nouvelle version…`,
    "updates.status_up_to_date": `DashHub est à jour.`,
    "updates.status_available": `La version {version} est disponible.`,
    "updates.status_downloading": `Téléchargement de la version {version}…`,
    "updates.status_ready": `La version {version} est téléchargée. Redémarre DashHub pour l'installer.`,
    "updates.status_installing": `Installation… DashHub va redémarrer.`,
    "updates.status_error": `La mise à jour n'a pas abouti. Vérifie la connexion et réessaie.`,
    "updates.progress": `{done} sur {total}`,
    "updates.last_check": `Dernière recherche: {time}`,
    "updates.notes_for": `Nouveautés de la version {version}`,
    "updates.automatic": `Mettre à jour automatiquement`,
    "updates.admin_password": `Linux demandera ton mot de passe pour installer le paquet.`,
    "updates.check": `Rechercher`,
    "updates.update_now": `Mettre à jour`,
    "updates.restart": `Redémarrer et mettre à jour`,
    "updates.reason_sources": `DashHub a été installé depuis les sources. Pour le mettre à jour: git pull, puis relance packaging/install-linux.sh.`,
    "updates.reason_development": `Build de développement: pas de mises à jour automatiques.`,
    "updates.reason_unmanaged": `Le serveur tourne sans l'appli DashHub. Les mises à jour passent par l'appli.`,
    "updates.reason_config": `Les mises à jour ne sont pas configurées dans cette version.`,
    "updates.reason_starting": `Chargement…`,
  },
  ut = Symbol.for(`preact-signals`);
function dt() {
  if (B > 1) B--;
  else {
    var e,
      t = !1;
    for (
      (function () {
        var e = yt;
        for (yt = void 0; e !== void 0;) {
          var t = e.S;
          if (t.v === e.v)
            for (var n = t.t; n !== void 0; n = n.x) n.i === e.i && (n.i = t.i);
          e = e.o;
        }
      })();
      ht !== void 0;
    ) {
      var n = ht;
      for (ht = void 0, gt++; n !== void 0;) {
        var r = n.u;
        if (((n.u = void 0), (n.f &= -3), !(8 & n.f) && St(n)))
          try {
            n.c();
          } catch (n) {
            t ||= ((e = n), !0);
          }
        n = r;
      }
    }
    if (((gt = 0), B--, t)) throw e;
  }
}
function ft(e) {
  if (B > 0) return e();
  ((vt = ++_t), B++);
  try {
    return e();
  } finally {
    dt();
  }
}
var pt,
  z = void 0;
function mt(e) {
  var t = z,
    n = pt;
  ((z = void 0), (pt = void 0));
  try {
    return e();
  } finally {
    ((z = t), (pt = n));
  }
}
var ht = void 0,
  B = 0,
  gt = 0,
  _t = 0,
  vt = 0,
  yt = void 0,
  bt = 0;
function xt(e) {
  if (z !== void 0) {
    var t = e.n;
    if (t === void 0 || t.t !== z)
      return (
        (t = {
          i: 0,
          S: e,
          p: z.s,
          n: void 0,
          t: z,
          e: void 0,
          x: void 0,
          r: t,
        }),
        z.s !== void 0 && (z.s.n = t),
        (z.s = t),
        (e.n = t),
        32 & z.f && e.S(t),
        t
      );
    if (t.i === -1)
      return (
        (t.i = 0),
        t.n !== void 0 &&
          ((t.n.p = t.p),
          t.p !== void 0 && (t.p.n = t.n),
          (t.p = z.s),
          (t.n = void 0),
          (z.s.n = t),
          (z.s = t)),
        t
      );
  }
}
function V(e, t) {
  ((this.v = e),
    (this.i = 0),
    (this.n = void 0),
    (this.t = void 0),
    (this.l = 0),
    (this.W = t?.watched),
    (this.Z = t?.unwatched),
    (this.name = t?.name));
}
((V.prototype.brand = ut),
  (V.prototype.h = function () {
    return !0;
  }),
  (V.prototype.S = function (e) {
    var t = this,
      n = this.t;
    n !== e &&
      e.e === void 0 &&
      ((e.x = n),
      (this.t = e),
      n === void 0
        ? mt(function () {
            var e;
            (e = t.W) == null || e.call(t);
          })
        : (n.e = e));
  }),
  (V.prototype.U = function (e) {
    var t = this;
    if (this.t !== void 0) {
      var n = e.e,
        r = e.x;
      (n !== void 0 && ((n.x = r), (e.e = void 0)),
        r !== void 0 && ((r.e = n), (e.x = void 0)),
        e === this.t &&
          ((this.t = r),
          r === void 0 &&
            mt(function () {
              var e;
              (e = t.Z) == null || e.call(t);
            })));
    }
  }),
  (V.prototype.subscribe = function (e) {
    var t = this;
    return jt(
      function () {
        var n = t.value;
        mt(function () {
          return e(n);
        });
      },
      { name: `sub` },
    );
  }),
  (V.prototype.valueOf = function () {
    return this.value;
  }),
  (V.prototype.toString = function () {
    return this.value + ``;
  }),
  (V.prototype.toJSON = function () {
    return this.value;
  }),
  (V.prototype.peek = function () {
    var e = this;
    return mt(function () {
      return e.value;
    });
  }),
  Object.defineProperty(V.prototype, "value", {
    get: function () {
      var e = xt(this);
      return (e !== void 0 && (e.i = this.i), this.v);
    },
    set: function (e) {
      if (e !== this.v) {
        if (gt > 100) throw Error(`Cycle detected`);
        ((function (e) {
          B !== 0 &&
            gt === 0 &&
            e.l !== vt &&
            ((e.l = vt), (yt = { S: e, v: e.v, i: e.i, o: yt }));
        })(this),
          (this.v = e),
          this.i++,
          bt++,
          B++);
        try {
          for (var t = this.t; t !== void 0; t = t.x) t.t.N();
        } finally {
          dt();
        }
      }
    },
  }));
function H(e, t) {
  return new V(e, t);
}
function St(e) {
  for (var t = e.s; t !== void 0; t = t.n)
    if (t.S.i !== t.i || !t.S.h() || t.S.i !== t.i) return !0;
  return !1;
}
function Ct(e) {
  for (var t = e.s; t !== void 0; t = t.n) {
    var n = t.S.n;
    if ((n !== void 0 && (t.r = n), (t.S.n = t), (t.i = -1), t.n === void 0)) {
      e.s = t;
      break;
    }
  }
}
function wt(e) {
  for (var t = e.s, n = void 0; t !== void 0;) {
    var r = t.p;
    (t.i === -1
      ? (t.S.U(t), r !== void 0 && (r.n = t.n), t.n !== void 0 && (t.n.p = r))
      : (n = t),
      (t.S.n = t.r),
      t.r !== void 0 && (t.r = void 0),
      (t = r));
  }
  e.s = n;
}
function Tt(e, t) {
  (V.call(this, void 0, t),
    (this.x = e),
    (this.s = void 0),
    (this.g = bt - 1),
    (this.f = 4));
}
((Tt.prototype = new V()),
  (Tt.prototype.h = function () {
    if (((this.f &= -3), 1 & this.f)) return !1;
    if ((36 & this.f) == 32 || ((this.f &= -5), this.g === bt)) return !0;
    if (((this.g = bt), (this.f |= 1), this.i > 0 && !St(this)))
      return ((this.f &= -2), !0);
    var e = z;
    try {
      (Ct(this), (z = this));
      var t = this.x();
      (16 & this.f || this.v !== t || this.i === 0) &&
        ((this.v = t), (this.f &= -17), this.i++);
    } catch (e) {
      ((this.v = e), (this.f |= 16), this.i++);
    }
    return ((z = e), wt(this), (this.f &= -2), !0);
  }),
  (Tt.prototype.S = function (e) {
    if (this.t === void 0) {
      this.f |= 36;
      for (var t = this.s; t !== void 0; t = t.n) t.S.S(t);
    }
    V.prototype.S.call(this, e);
  }),
  (Tt.prototype.U = function (e) {
    if (this.t !== void 0 && (V.prototype.U.call(this, e), this.t === void 0)) {
      this.f &= -33;
      for (var t = this.s; t !== void 0; t = t.n) t.S.U(t);
    }
  }),
  (Tt.prototype.N = function () {
    if (!(2 & this.f)) {
      this.f |= 6;
      for (var e = this.t; e !== void 0; e = e.x) e.t.N();
    }
  }),
  Object.defineProperty(Tt.prototype, "value", {
    get: function () {
      if (1 & this.f) throw Error(`Cycle detected`);
      var e = xt(this);
      if ((this.h(), e !== void 0 && (e.i = this.i), 16 & this.f)) throw this.v;
      return this.v;
    },
  }));
function Et(e, t) {
  return new Tt(e, t);
}
function Dt(e) {
  var t = e.j;
  if (((e.j = void 0), typeof t == `function`)) {
    B++;
    var n = z;
    z = void 0;
    try {
      t();
    } catch (t) {
      throw ((e.f &= -2), (e.f |= 8), Ot(e), t);
    } finally {
      ((z = n), dt());
    }
  }
}
function Ot(e) {
  for (var t = e.s; t !== void 0; t = t.n) t.S.U(t);
  ((e.x = void 0), (e.s = void 0), Dt(e));
}
function kt(e) {
  if (z !== this) throw Error(`Out-of-order effect`);
  (wt(this), (z = e), (this.f &= -2));
  try {
    8 & this.f && Ot(this);
  } finally {
    dt();
  }
}
function At(e, t) {
  ((this.x = e),
    (this.j = void 0),
    (this.s = void 0),
    (this.u = void 0),
    (this.f = 32),
    (this.name = t?.name),
    pt && pt.push(this));
}
((At.prototype.c = function () {
  var e = this.S();
  try {
    if (8 & this.f || this.x === void 0) return;
    var t = this.x();
    typeof t == `function` && (this.j = t);
  } finally {
    e();
  }
}),
  (At.prototype.S = function () {
    if (1 & this.f) throw Error(`Cycle detected`);
    ((this.f |= 1), (this.f &= -9), Dt(this), Ct(this), B++);
    var e = z;
    return ((z = this), kt.bind(this, e));
  }),
  (At.prototype.N = function () {
    2 & this.f || ((this.f |= 2), (this.u = ht), (ht = this));
  }),
  (At.prototype.d = function () {
    ((this.f |= 8), 1 & this.f || Ot(this));
  }),
  (At.prototype.dispose = function () {
    this.d();
  }));
function jt(e, t) {
  var n = new At(e, t);
  try {
    n.c();
  } catch (e) {
    throw (n.d(), e);
  }
  var r = n.d.bind(n);
  return ((r[Symbol.dispose] = r), r);
}
var Mt,
  Nt,
  Pt = typeof window < `u` && !!window.__PREACT_SIGNALS_DEVTOOLS__,
  Ft = [];
jt(function () {
  Mt = this.N;
})();
function It(e, t) {
  n[e] = t.bind(null, n[e] || function () {});
}
function Lt(e) {
  if (Nt) {
    var t = Nt;
    ((Nt = void 0), t());
  }
  Nt = e && e.S();
}
function Rt(e) {
  var t = this,
    n = e.data,
    r = Bt(n);
  ((r.name = `ReactiveDom`), (r.value = n));
  var a = Ae(function () {
      for (var e = t, n = t.__v; (n = n.__);)
        if (n.__c) {
          n.__c.__$f |= 4;
          break;
        }
      var a = Et(function () {
          var e = r.value.value;
          return e === 0 ? 0 : !0 === e ? `` : e || ``;
        }),
        o = Et(function () {
          return !Array.isArray(a.value) && !i(a.value);
        }),
        s = jt(function () {
          if (((this.N = Ut), o.value)) {
            var t = a.value;
            e.__v &&
              e.__v.__e &&
              e.__v.__e.nodeType === 3 &&
              (e.__v.__e.data = t);
          }
        }),
        c = t.__$u.d;
      return (
        (t.__$u.d = function () {
          (s(), c.call(this));
        }),
        [o, a]
      );
    }, []),
    o = a[0],
    s = a[1];
  return o.value ? s.peek() : s.value;
}
((Rt.displayName = `ReactiveTextNode`),
  Object.defineProperties(V.prototype, {
    constructor: { configurable: !0, value: x(C, null).constructor },
    type: { configurable: !0, value: Rt },
    props: {
      configurable: !0,
      get: function () {
        var e = this;
        return {
          data: {
            get value() {
              return e.value;
            },
          },
        };
      },
    },
    __b: { configurable: !0, value: 1 },
  }),
  It(`__b`, function (e, t) {
    if ((Lt(), typeof t.type == `string`)) {
      var n,
        r = t.props;
      for (var i in r)
        if (i !== `children`) {
          var a = r[i];
          a instanceof V &&
            (n || (t.__np = n = {}), (n[i] = a), (r[i] = a.peek()));
        }
    }
    e(t);
  }),
  It(`__r`, function (e, t) {
    if ((e(t), t.type !== C)) {
      Lt();
      var n,
        r = t.__c;
      (r &&
        ((r.__$f &= -2),
        (n = r.__$u) === void 0 &&
          (r.__$u = n =
            (function (e, t) {
              var n;
              return (
                jt(
                  function () {
                    n = this;
                  },
                  { name: t },
                ),
                (n.c = e),
                n
              );
            })(
              (function (e) {
                return function () {
                  var t;
                  (Pt && ((t = this.y) == null || t.call(this)),
                    (e.__$f |= 1),
                    e.setState({}));
                };
              })(r),
              typeof t.type == `function`
                ? t.type.displayName || t.type.name
                : ``,
            ))),
        Lt(n));
    }
  }),
  It(`__e`, function (e, t, n, r) {
    (Lt(), e(t, n, r));
  }),
  It(`diffed`, function (e, t) {
    Lt();
    var n;
    if (typeof t.type == `string` && (n = t.__e)) {
      var r = t.__np,
        i = t.props,
        a = n.U;
      if (a)
        for (var o in a) {
          var s = a[o];
          s === void 0 || (r && o in r) || (s.d(), (a[o] = void 0));
        }
      if (r)
        for (var c in (a || ((a = {}), (n.U = a)), r)) {
          var l = a[c],
            u = r[c];
          l === void 0 ? ((l = zt(n, c, u, i)), (a[c] = l)) : l.o(u, i);
        }
    }
    e(t);
  }));
function zt(e, t, n, r) {
  var i = t in e && e.ownerSVGElement === void 0,
    a = H(n);
  return {
    o: function (e, t) {
      ((a.value = e), (r = t));
    },
    d: jt(function () {
      this.N = Ut;
      var n = a.value.value;
      r[t] !== n &&
        ((r[t] = n),
        i
          ? (e[t] = n)
          : n != null && (!1 !== n || t[4] === `-`)
            ? e.setAttribute(t, n)
            : e.removeAttribute(t));
    }),
  };
}
(It(`unmount`, function (e, t) {
  if (typeof t.type == `string`) {
    var n = t.__e;
    if (n) {
      var r = n.U;
      if (r)
        for (var i in ((n.U = void 0), r)) {
          var a = r[i];
          a && a.d();
        }
    }
    var o = t.__np;
    if (o) {
      var s = t.props;
      for (var c in o) s[c] = o[c];
    }
    t.__np = void 0;
  } else {
    var l = t.__c;
    if (l) {
      l.__$f |= 8;
      var u = l.__$u;
      u && ((l.__$u = void 0), u.d());
    }
  }
  e(t);
}),
  It(`__h`, function (e, t, n, r) {
    (r < 3 && (t.__$f |= 2), e(t, n, r));
  }),
  (w.prototype.shouldComponentUpdate = function (e, t) {
    if (this.__R) return !0;
    var n = this.__$u,
      r = n && n.s !== void 0;
    for (var i in t) return !0;
    if (this.__f || (typeof this.u == `boolean` && !0 === this.u)) {
      var a = 2 & this.__$f;
      if (!(r || a || 4 & this.__$f) || 1 & this.__$f) return !0;
    } else if (!(r || 4 & this.__$f) || 3 & this.__$f) return !0;
    for (var o in e) if (o !== `__source` && e[o] !== this.props[o]) return !0;
    for (var s in this.props) if (!(s in e)) return !0;
    return !1;
  }));
function Bt(e, t) {
  return Ae(function () {
    return H(e, t);
  }, []);
}
var Vt = function (e) {
  queueMicrotask(function () {
    queueMicrotask(e);
  });
};
function Ht() {
  ft(function () {
    for (var e; (e = Ft.shift());) Mt.call(e);
  });
}
function Ut() {
  Ft.push(this) === 1 && (n.requestAnimationFrame || Vt)(Ht);
}
var Wt = Object.assign({
  "../i18n/en/access.json": We,
  "../i18n/en/automate.json": Ge,
  "../i18n/en/editor.json": Ke,
  "../i18n/en/hooks.json": qe,
  "../i18n/en/hub.json": Je,
  "../i18n/en/logic.json": Ye,
  "../i18n/en/profiles.json": Xe,
  "../i18n/en/sequences.json": Ze,
  "../i18n/en/setup.json": Qe,
  "../i18n/en/updates.json": $e,
  "../i18n/fr/access.json": et,
  "../i18n/fr/automate.json": tt,
  "../i18n/fr/editor.json": nt,
  "../i18n/fr/hooks.json": rt,
  "../i18n/fr/hub.json": it,
  "../i18n/fr/logic.json": at,
  "../i18n/fr/profiles.json": ot,
  "../i18n/fr/sequences.json": st,
  "../i18n/fr/setup.json": ct,
  "../i18n/fr/updates.json": lt,
});
function Gt(e) {
  let t = {};
  for (let [n, r] of Object.entries(Wt))
    n.split(`/`).at(-2) === e && Object.assign(t, r);
  return t;
}
var Kt = Gt(`en`),
  U = H(`en`),
  qt = Kt,
  Jt = {};
function Yt(e, t = {}) {
  ((qt = { ...Kt, ...Gt(e) }),
    (Jt = t),
    (document.documentElement.lang = e),
    (U.value = e));
}
function W(e, t) {
  U.value;
  let n = qt[e] ?? Jt[e] ?? e;
  return (
    t && (n = n.replace(/\{(\w+)\}/g, (e, n) => (n in t ? String(t[n]) : e))),
    n
  );
}
function Xt() {
  return { fr: `fr-FR`, en: `en-US` }[U.value] ?? U.value;
}
var Zt = {
    home: `M21 20C21 20.5523 20.5523 21 20 21H4C3.44772 21 3 20.5523 3 20V9.48907C3 9.18048 3.14247 8.88917 3.38606 8.69972L11.3861 2.47749C11.7472 2.19663 12.2528 2.19663 12.6139 2.47749L20.6139 8.69972C20.8575 8.88917 21 9.18048 21 9.48907V20ZM19 19V9.97815L12 4.53371L5 9.97815V19H19Z`,
    grid: `M21 3C21.5523 3 22 3.44772 22 4V20C22 20.5523 21.5523 21 21 21H3C2.44772 21 2 20.5523 2 20V4C2 3.44772 2.44772 3 3 3H21ZM11 13H4V19H11V13ZM20 13H13V19H20V13ZM11 5H4V11H11V5ZM20 5H13V11H20V5Z`,
    mic: `M11.9998 3C10.3429 3 8.99976 4.34315 8.99976 6V10C8.99976 11.6569 10.3429 13 11.9998 13C13.6566 13 14.9998 11.6569 14.9998 10V6C14.9998 4.34315 13.6566 3 11.9998 3ZM11.9998 1C14.7612 1 16.9998 3.23858 16.9998 6V10C16.9998 12.7614 14.7612 15 11.9998 15C9.23833 15 6.99976 12.7614 6.99976 10V6C6.99976 3.23858 9.23833 1 11.9998 1ZM3.05469 11H5.07065C5.55588 14.3923 8.47329 17 11.9998 17C15.5262 17 18.4436 14.3923 18.9289 11H20.9448C20.4837 15.1716 17.1714 18.4839 12.9998 18.9451V23H10.9998V18.9451C6.82814 18.4839 3.51584 15.1716 3.05469 11Z`,
    "mic-wave": `M5 7H7V17H5V7ZM1 10H3V14H1V10ZM9 2H11V20H9V2ZM13 4H15V22H13V4ZM17 7H19V17H17V7ZM21 10H23V14H21V10Z`,
    "mic-off": `M16.4249 17.839L21.1925 22.6066L22.6068 21.1924L2.80777 1.3934L1.39355 2.80761L7.00016 8.41421V10C7.00016 12.7614 9.23873 15 12.0002 15C12.4825 15 12.9489 14.9317 13.3902 14.8042L14.9404 16.3544C14.0464 16.7688 13.0503 17 12.0002 17C8.47368 17 5.55627 14.3923 5.07105 11H3.05509C3.51623 15.1716 6.82854 18.4839 11.0002 18.9451V23H13.0002V18.9451C14.2341 18.8087 15.3929 18.4228 16.4249 17.839ZM11.5528 12.9669C10.2541 12.7727 9.22745 11.7461 9.03328 10.4473L11.5528 12.9669ZM19.3747 15.1604L17.9323 13.7179C18.4407 12.9084 18.788 11.9874 18.9293 11H20.9452C20.7754 12.5366 20.2187 13.9565 19.3747 15.1604ZM16.4658 12.2514L14.9173 10.703C14.9715 10.4775 15.0002 10.2421 15.0002 10V6C15.0002 4.34315 13.657 3 12.0002 3C10.7059 3 9.6031 3.81956 9.18237 4.96802L7.68575 3.47139C8.55427 1.99268 10.1613 1 12.0002 1C14.7616 1 17.0002 3.23858 17.0002 6V10C17.0002 10.8099 16.8076 11.5748 16.4658 12.2514Z`,
    headphones: `M12 4C7.58172 4 4 7.58172 4 12H7C8.10457 12 9 12.8954 9 14V19C9 20.1046 8.10457 21 7 21H4C2.89543 21 2 20.1046 2 19V12C2 6.47715 6.47715 2 12 2C17.5228 2 22 6.47715 22 12V19C22 20.1046 21.1046 21 20 21H17C15.8954 21 15 20.1046 15 19V14C15 12.8954 15.8954 12 17 12H20C20 7.58172 16.4183 4 12 4ZM4 14V19H7V14H4ZM17 14V19H20V14H17Z`,
    "headphones-off": `M10 7.22056L6.60282 10.0001H3V14.0001H6.60282L10 16.7796V7.22056ZM5.88889 16.0001H2C1.44772 16.0001 1 15.5524 1 15.0001V9.00007C1 8.44778 1.44772 8.00007 2 8.00007H5.88889L11.1834 3.66821C11.3971 3.49335 11.7121 3.52485 11.887 3.73857C11.9601 3.8279 12 3.93977 12 4.05519V19.9449C12 20.2211 11.7761 20.4449 11.5 20.4449C11.3846 20.4449 11.2727 20.405 11.1834 20.3319L5.88889 16.0001ZM20.4142 12.0001L23.9497 15.5356L22.5355 16.9498L19 13.4143L15.4645 16.9498L14.0503 15.5356L17.5858 12.0001L14.0503 8.46454L15.4645 7.05032L19 10.5859L22.5355 7.05032L23.9497 8.46454L20.4142 12.0001Z`,
    volume: `M6.60282 10.0001L10 7.22056V16.7796L6.60282 14.0001H3V10.0001H6.60282ZM2 16.0001H5.88889L11.1834 20.3319C11.2727 20.405 11.3846 20.4449 11.5 20.4449C11.7761 20.4449 12 20.2211 12 19.9449V4.05519C12 3.93977 11.9601 3.8279 11.887 3.73857C11.7121 3.52485 11.3971 3.49335 11.1834 3.66821L5.88889 8.00007H2C1.44772 8.00007 1 8.44778 1 9.00007V15.0001C1 15.5524 1.44772 16.0001 2 16.0001ZM23 12C23 15.292 21.5539 18.2463 19.2622 20.2622L17.8445 18.8444C19.7758 17.1937 21 14.7398 21 12C21 9.26016 19.7758 6.80629 17.8445 5.15557L19.2622 3.73779C21.5539 5.75368 23 8.70795 23 12ZM18 12C18 10.0883 17.106 8.38548 15.7133 7.28673L14.2842 8.71584C15.3213 9.43855 16 10.64 16 12C16 13.36 15.3213 14.5614 14.2842 15.2841L15.7133 16.7132C17.106 15.6145 18 13.9116 18 12Z`,
    "volume-off": `M10 7.22056L6.60282 10.0001H3V14.0001H6.60282L10 16.7796V7.22056ZM5.88889 16.0001H2C1.44772 16.0001 1 15.5524 1 15.0001V9.00007C1 8.44778 1.44772 8.00007 2 8.00007H5.88889L11.1834 3.66821C11.3971 3.49335 11.7121 3.52485 11.887 3.73857C11.9601 3.8279 12 3.93977 12 4.05519V19.9449C12 20.2211 11.7761 20.4449 11.5 20.4449C11.3846 20.4449 11.2727 20.405 11.1834 20.3319L5.88889 16.0001ZM20.4142 12.0001L23.9497 15.5356L22.5355 16.9498L19 13.4143L15.4645 16.9498L14.0503 15.5356L17.5858 12.0001L14.0503 8.46454L15.4645 7.05032L19 10.5859L22.5355 7.05032L23.9497 8.46454L20.4142 12.0001Z`,
    play: `M19.376 12.4161L8.77735 19.4818C8.54759 19.635 8.23715 19.5729 8.08397 19.3432C8.02922 19.261 8 19.1645 8 19.0658V4.93433C8 4.65818 8.22386 4.43433 8.5 4.43433C8.59871 4.43433 8.69522 4.46355 8.77735 4.5183L19.376 11.584C19.6057 11.7372 19.6678 12.0477 19.5146 12.2774C19.478 12.3323 19.4309 12.3795 19.376 12.4161Z`,
    pause: `M6 5H8V19H6V5ZM16 5H18V19H16V5Z`,
    next: `M16 12.6667L5.77735 19.4818C5.54759 19.6349 5.23715 19.5729 5.08397 19.3431C5.02922 19.261 5 19.1645 5 19.0657V4.93426C5 4.65812 5.22386 4.43426 5.5 4.43426C5.59871 4.43426 5.69522 4.46348 5.77735 4.51823L16 11.3333V5C16 4.44772 16.4477 4 17 4C17.5523 4 18 4.44772 18 5V19C18 19.5523 17.5523 20 17 20C16.4477 20 16 19.5523 16 19V12.6667ZM7 7.73703V16.263L13.3944 12L7 7.73703Z`,
    prev: `M7 4C7.55228 4 8 4.44772 8 5V11.3333L18.2227 4.51823C18.4524 4.36506 18.7628 4.42714 18.916 4.65691C18.9708 4.73904 19 4.83555 19 4.93426V19.0657C19 19.3419 18.7761 19.5657 18.5 19.5657C18.4013 19.5657 18.3048 19.5365 18.2227 19.4818L8 12.6667V19C8 19.5523 7.55228 20 7 20C6.44772 20 6 19.5523 6 19V5C6 4.44772 6.44772 4 7 4ZM17 7.73703L10.6056 12L17 16.263V7.73703Z`,
    music: `M20 3V17C20 19.2091 18.2091 21 16 21C13.7909 21 12 19.2091 12 17C12 14.7909 13.7909 13 16 13C16.7286 13 17.4117 13.1948 18 13.5351V5H9V17C9 19.2091 7.20914 21 5 21C2.79086 21 1 19.2091 1 17C1 14.7909 2.79086 13 5 13C5.72857 13 6.41165 13.1948 7 13.5351V3H20ZM5 19C6.10457 19 7 18.1046 7 17C7 15.8954 6.10457 15 5 15C3.89543 15 3 15.8954 3 17C3 18.1046 3.89543 19 5 19ZM16 19C17.1046 19 18 18.1046 18 17C18 15.8954 17.1046 15 16 15C14.8954 15 14 15.8954 14 17C14 18.1046 14.8954 19 16 19Z`,
    gamepad: `M17 4C20.3137 4 23 6.68629 23 10V14C23 17.3137 20.3137 20 17 20H7C3.68629 20 1 17.3137 1 14V10C1 6.68629 3.68629 4 7 4H17ZM17 6H7C4.8578 6 3.10892 7.68397 3.0049 9.80036L3 10V14C3 16.1422 4.68397 17.8911 6.80036 17.9951L7 18H17C19.1422 18 20.8911 16.316 20.9951 14.1996L21 14V10C21 7.8578 19.316 6.10892 17.1996 6.0049L17 6ZM10 9V11H12V13H9.999L10 15H8L7.999 13H6V11H8V9H10ZM18 13V15H16V13H18ZM16 9V11H14V9H16Z`,
    chat: `M10 3H14C18.4183 3 22 6.58172 22 11C22 15.4183 18.4183 19 14 19V22.5C9 20.5 2 17.5 2 11C2 6.58172 5.58172 3 10 3ZM12 17H14C17.3137 17 20 14.3137 20 11C20 7.68629 17.3137 5 14 5H10C6.68629 5 4 7.68629 4 11C4 14.61 6.46208 16.9656 12 19.4798V17Z`,
    discord: `M8.52062 13.8458C7.48059 13.8458 6.63159 12.9014 6.63159 11.7446 6.63159 10.5879 7.45936 9.64331 8.52062 9.64331 9.57123 9.64331 10.4308 10.5879 10.4096 11.7446 10.4096 12.9014 9.57123 13.8458 8.52062 13.8458ZM15.4941 13.8458C14.454 13.8458 13.604 12.9014 13.604 11.7446 13.604 10.5879 14.4328 9.64331 15.4941 9.64331 16.5447 9.64331 17.4043 10.5879 17.3831 11.7446 17.3831 12.9014 16.5553 13.8458 15.4941 13.8458ZM10.1253 4.32296 9.81655 3.76001 9.18323 3.86556C7.71915 4.10958 6.32658 4.54677 5.02544 5.14604L4.79651 5.25148 4.65507 5.46009C2.0418 9.31441 1.3258 13.1087 1.68032 16.8362L1.71897 17.2425 2.04912 17.4824C3.78851 18.7465 5.47417 19.5189 7.12727 20.0257L7.91657 20.2676 9.03013 17.5506C10.9397 18.0226 13.0592 18.0228 14.969 17.5511L16.0757 20.2683 16.8668 20.0256C18.5173 19.5193 20.2137 18.7472 21.9466 17.4811L22.2726 17.243 22.3131 16.8414C22.7491 12.5213 21.616 8.75773 19.3547 5.45652L19.2128 5.24944 18.9846 5.14504C17.6767 4.54685 16.2852 4.10981 14.8309 3.86573L14.2132 3.76207 13.8987 4.30369C13.8112 4.45445 13.7215 4.62464 13.6364 4.79687 12.5441 4.6847 11.456 4.68446 10.3726 4.79652 10.2882 4.62736 10.2025 4.4638 10.1253 4.32296ZM6.71436 16.6102C6.91235 16.7243 7.11973 16.8358 7.32557 16.9381L6.8764 18.034C5.75585 17.6259 4.61837 17.0637 3.4476 16.2557 3.22313 13.1178 3.86092 9.951 6.01196 6.68626 6.90962 6.29123 7.8535 5.98279 8.83606 5.77295 8.89631 5.89831 8.95235 6.02066 8.99839 6.12917L9.27128 6.77238 9.96259 6.67098C11.3152 6.4726 12.6772 6.47234 14.0523 6.67124L14.7424 6.77106 15.0147 6.12917C15.0621 6.01743 15.1167 5.89547 15.1743 5.77322 16.1525 5.98326 17.098 6.29212 18.0029 6.68812 19.8781 9.50857 20.8241 12.6544 20.5486 16.2552 19.3837 17.0625 18.2422 17.6249 17.1193 18.0335L16.6735 16.939C16.8799 16.8365 17.0879 16.7246 17.2865 16.6102 17.7763 16.328 18.3039 15.976 18.6402 15.6397L17.3606 14.3602C17.1969 14.5239 16.837 14.7808 16.3831 15.0423 15.9388 15.2983 15.498 15.5052 15.2164 15.5983 13.2126 16.2608 10.7883 16.2608 8.78443 15.5983 8.50285 15.5052 8.06205 15.2983 7.61772 15.0423 7.16383 14.7808 6.80392 14.5239 6.64017 14.3602L5.36065 15.6397C5.6969 15.976 6.2245 16.328 6.71436 16.6102Z`,
    "phone-off": `M9.36556 10.6821C10.302 12.3288 11.6712 13.698 13.3179 14.6344L14.2024 13.3961C14.4965 12.9845 15.0516 12.8573 15.4956 13.0998C16.9024 13.8683 18.4571 14.3353 20.0789 14.4637C20.599 14.5049 21 14.9389 21 15.4606V19.9234C21 20.4361 20.6122 20.8657 20.1022 20.9181C19.5723 20.9726 19.0377 21 18.5 21C9.93959 21 3 14.0604 3 5.5C3 4.96227 3.02742 4.42771 3.08189 3.89776C3.1343 3.38775 3.56394 3 4.07665 3H8.53942C9.0611 3 9.49513 3.40104 9.5363 3.92109C9.66467 5.54288 10.1317 7.09764 10.9002 8.50444C11.1427 8.9484 11.0155 9.50354 10.6039 9.79757L9.36556 10.6821ZM6.84425 10.0252L8.7442 8.66809C8.20547 7.50514 7.83628 6.27183 7.64727 5H5.00907C5.00303 5.16632 5 5.333 5 5.5C5 12.9558 11.0442 19 18.5 19C18.667 19 18.8337 18.997 19 18.9909V16.3527C17.7282 16.1637 16.4949 15.7945 15.3319 15.2558L13.9748 17.1558C13.4258 16.9425 12.8956 16.6915 12.3874 16.4061L12.3293 16.373C10.3697 15.2587 8.74134 13.6303 7.627 11.6707L7.59394 11.6126C7.30849 11.1044 7.05754 10.5742 6.84425 10.0252Z`,
    lock: `M19 10H20C20.5523 10 21 10.4477 21 11V21C21 21.5523 20.5523 22 20 22H4C3.44772 22 3 21.5523 3 21V11C3 10.4477 3.44772 10 4 10H5V9C5 5.13401 8.13401 2 12 2C15.866 2 19 5.13401 19 9V10ZM5 12V20H19V12H5ZM11 14H13V18H11V14ZM17 10V9C17 6.23858 14.7614 4 12 4C9.23858 4 7 6.23858 7 9V10H17Z`,
    sliders: `M6.17071 18C6.58254 16.8348 7.69378 16 9 16C10.3062 16 11.4175 16.8348 11.8293 18H22V20H11.8293C11.4175 21.1652 10.3062 22 9 22C7.69378 22 6.58254 21.1652 6.17071 20H2V18H6.17071ZM12.1707 11C12.5825 9.83481 13.6938 9 15 9C16.3062 9 17.4175 9.83481 17.8293 11H22V13H17.8293C17.4175 14.1652 16.3062 15 15 15C13.6938 15 12.5825 14.1652 12.1707 13H2V11H12.1707ZM6.17071 4C6.58254 2.83481 7.69378 2 9 2C10.3062 2 11.4175 2.83481 11.8293 4H22V6H11.8293C11.4175 7.16519 10.3062 8 9 8C7.69378 8 6.58254 7.16519 6.17071 6H2V4H6.17071ZM9 6C9.55228 6 10 5.55228 10 5C10 4.44772 9.55228 4 9 4C8.44772 4 8 4.44772 8 5C8 5.55228 8.44772 6 9 6ZM15 13C15.5523 13 16 12.5523 16 12C16 11.4477 15.5523 11 15 11C14.4477 11 14 11.4477 14 12C14 12.5523 14.4477 13 15 13ZM9 20C9.55228 20 10 19.5523 10 19C10 18.4477 9.55228 18 9 18C8.44772 18 8 18.4477 8 19C8 19.5523 8.44772 20 9 20Z`,
    plug: `M13 18V20H19V22H13C11.8954 22 11 21.1046 11 20V18H8C5.79086 18 4 16.2091 4 14V7C4 6.44772 4.44772 6 5 6H8V2H10V6H14V2H16V6H19C19.5523 6 20 6.44772 20 7V14C20 16.2091 18.2091 18 16 18H13ZM8 16H16C17.1046 16 18 15.1046 18 14V11H6V14C6 15.1046 6.89543 16 8 16ZM18 8H6V9H18V8ZM12 14.5C11.4477 14.5 11 14.0523 11 13.5C11 12.9477 11.4477 12.5 12 12.5C12.5523 12.5 13 12.9477 13 13.5C13 14.0523 12.5523 14.5 12 14.5Z`,
    bell: `M20 17H22V19H2V17H4V10C4 5.58172 7.58172 2 12 2C16.4183 2 20 5.58172 20 10V17ZM18 17V10C18 6.68629 15.3137 4 12 4C8.68629 4 6 6.68629 6 10V17H18ZM9 21H15V23H9V21Z`,
    clock: `M12 22C6.47715 22 2 17.5228 2 12C2 6.47715 6.47715 2 12 2C17.5228 2 22 6.47715 22 12C22 17.5228 17.5228 22 12 22ZM12 20C16.4183 20 20 16.4183 20 12C20 7.58172 16.4183 4 12 4C7.58172 4 4 7.58172 4 12C4 16.4183 7.58172 20 12 20ZM13 12H17V14H11V7H13V12Z`,
    cpu: `M6 18H18V6H6V18ZM14 20H10V22H8V20H5C4.44772 20 4 19.5523 4 19V16H2V14H4V10H2V8H4V5C4 4.44772 4.44772 4 5 4H8V2H10V4H14V2H16V4H19C19.5523 4 20 4.44772 20 5V8H22V10H20V14H22V16H20V19C20 19.5523 19.5523 20 19 20H16V22H14V20ZM8 8H16V16H8V8Z`,
    monitor: `M4 16H20V5H4V16ZM13 18V20H17V22H7V20H11V18H2.9918C2.44405 18 2 17.5511 2 16.9925V4.00748C2 3.45107 2.45531 3 2.9918 3H21.0082C21.556 3 22 3.44892 22 4.00748V16.9925C22 17.5489 21.5447 18 21.0082 18H13Z`,
    memory: `M3 7H21V17H19V15H17V17H15V15H13V17H11V15H9V17H7V15H5V17H3V7ZM2 5C1.44772 5 1 5.44772 1 6V18C1 18.5523 1.44772 19 2 19H22C22.5523 19 23 18.5523 23 18V6C23 5.44772 22.5523 5 22 5H2ZM11 9H5V12H11V9ZM13 9H19V12H13V9Z`,
    disk: `M5 14H19V4H5V14ZM5 16V20H19V16H5ZM4 2H20C20.5523 2 21 2.44772 21 3V21C21 21.5523 20.5523 22 20 22H4C3.44772 22 3 21.5523 3 21V3C3 2.44772 3.44772 2 4 2ZM15 17H17V19H15V17Z`,
    app: `M7 11.5C4.51472 11.5 2.5 9.48528 2.5 7C2.5 4.51472 4.51472 2.5 7 2.5C9.48528 2.5 11.5 4.51472 11.5 7C11.5 9.48528 9.48528 11.5 7 11.5ZM7 21.5C4.51472 21.5 2.5 19.4853 2.5 17C2.5 14.5147 4.51472 12.5 7 12.5C9.48528 12.5 11.5 14.5147 11.5 17C11.5 19.4853 9.48528 21.5 7 21.5ZM17 11.5C14.5147 11.5 12.5 9.48528 12.5 7C12.5 4.51472 14.5147 2.5 17 2.5C19.4853 2.5 21.5 4.51472 21.5 7C21.5 9.48528 19.4853 11.5 17 11.5ZM17 21.5C14.5147 21.5 12.5 19.4853 12.5 17C12.5 14.5147 14.5147 12.5 17 12.5C19.4853 12.5 21.5 14.5147 21.5 17C21.5 19.4853 19.4853 21.5 17 21.5ZM7 9.5C8.38071 9.5 9.5 8.38071 9.5 7C9.5 5.61929 8.38071 4.5 7 4.5C5.61929 4.5 4.5 5.61929 4.5 7C4.5 8.38071 5.61929 9.5 7 9.5ZM7 19.5C8.38071 19.5 9.5 18.3807 9.5 17C9.5 15.6193 8.38071 14.5 7 14.5C5.61929 14.5 4.5 15.6193 4.5 17C4.5 18.3807 5.61929 19.5 7 19.5ZM17 9.5C18.3807 9.5 19.5 8.38071 19.5 7C19.5 5.61929 18.3807 4.5 17 4.5C15.6193 4.5 14.5 5.61929 14.5 7C14.5 8.38071 15.6193 9.5 17 9.5ZM17 19.5C18.3807 19.5 19.5 18.3807 19.5 17C19.5 15.6193 18.3807 14.5 17 14.5C15.6193 14.5 14.5 15.6193 14.5 17C14.5 18.3807 15.6193 19.5 17 19.5Z`,
    folder: `M4 5V19H20V7H11.5858L9.58579 5H4ZM12.4142 5H21C21.5523 5 22 5.44772 22 6V20C22 20.5523 21.5523 21 21 21H3C2.44772 21 2 20.5523 2 20V4C2 3.44772 2.44772 3 3 3H10.4142L12.4142 5Z`,
    terminal: `M3 3H21C21.5523 3 22 3.44772 22 4V20C22 20.5523 21.5523 21 21 21H3C2.44772 21 2 20.5523 2 20V4C2 3.44772 2.44772 3 3 3ZM4 5V19H20V5H4ZM12 15H18V17H12V15ZM8.66685 12L5.83842 9.17157L7.25264 7.75736L11.4953 12L7.25264 16.2426L5.83842 14.8284L8.66685 12Z`,
    keyboard: `M3 17H21V19H3V17ZM3 11H6V14H3V11ZM8 11H11V14H8V11ZM3 5H6V8H3V5ZM13 5H16V8H13V5ZM18 5H21V8H18V5ZM13 11H16V14H13V11ZM18 11H21V14H18V11ZM8 5H11V8H8V5Z`,
    mouse: `M11.1411 4C9.5587 4 8.75361 4.16876 8.01266 4.56502C7.38342 4.90155 6.90155 5.38342 6.56502 6.01266C6.16876 6.75361 6 7.5587 6 9.14111V14.8589C6 16.4413 6.16876 17.2464 6.56502 17.9873C6.90155 18.6166 7.38342 19.0985 8.01266 19.435C8.75361 19.8312 9.5587 20 11.1411 20H12.8589C14.4413 20 15.2464 19.8312 15.9873 19.435C16.6166 19.0985 17.0985 18.6166 17.435 17.9873C17.8312 17.2464 18 16.4413 18 14.8589V9.14111C18 7.5587 17.8312 6.75361 17.435 6.01266C17.0985 5.38342 16.6166 4.90155 15.9873 4.56502C15.2464 4.16876 14.4413 4 12.8589 4H11.1411ZM11.1411 2H12.8589C14.8728 2 15.9528 2.27848 16.9305 2.8014C17.9083 3.32432 18.6757 4.09169 19.1986 5.06946C19.7215 6.04724 20 7.12721 20 9.14111V14.8589C20 16.8728 19.7215 17.9528 19.1986 18.9305C18.6757 19.9083 17.9083 20.6757 16.9305 21.1986C15.9528 21.7215 14.8728 22 12.8589 22H11.1411C9.12721 22 8.04724 21.7215 7.06946 21.1986C6.09169 20.6757 5.32432 19.9083 4.8014 18.9305C4.27848 17.9528 4 16.8728 4 14.8589V9.14111C4 7.12721 4.27848 6.04724 4.8014 5.06946C5.32432 4.09169 6.09169 3.32432 7.06946 2.8014C8.04724 2.27848 9.12721 2 11.1411 2ZM11 6H13V11H11V6Z`,
    globe: `M12 22C6.47715 22 2 17.5228 2 12C2 6.47715 6.47715 2 12 2C17.5228 2 22 6.47715 22 12C22 17.5228 17.5228 22 12 22ZM9.71002 19.6674C8.74743 17.6259 8.15732 15.3742 8.02731 13H4.06189C4.458 16.1765 6.71639 18.7747 9.71002 19.6674ZM10.0307 13C10.1811 15.4388 10.8778 17.7297 12 19.752C13.1222 17.7297 13.8189 15.4388 13.9693 13H10.0307ZM19.9381 13H15.9727C15.8427 15.3742 15.2526 17.6259 14.29 19.6674C17.2836 18.7747 19.542 16.1765 19.9381 13ZM4.06189 11H8.02731C8.15732 8.62577 8.74743 6.37407 9.71002 4.33256C6.71639 5.22533 4.458 7.8235 4.06189 11ZM10.0307 11H13.9693C13.8189 8.56122 13.1222 6.27025 12 4.24799C10.8778 6.27025 10.1811 8.56122 10.0307 11ZM14.29 4.33256C15.2526 6.37407 15.8427 8.62577 15.9727 11H19.9381C19.542 7.8235 17.2836 5.22533 14.29 4.33256Z`,
    moon: `M10 7C10 10.866 13.134 14 17 14C18.9584 14 20.729 13.1957 21.9995 11.8995C22 11.933 22 11.9665 22 12C22 17.5228 17.5228 22 12 22C6.47715 22 2 17.5228 2 12C2 6.47715 6.47715 2 12 2C12.0335 2 12.067 2 12.1005 2.00049C10.8043 3.27098 10 5.04157 10 7ZM4 12C4 16.4183 7.58172 20 12 20C15.0583 20 17.7158 18.2839 19.062 15.7621C18.3945 15.9187 17.7035 16 17 16C12.0294 16 8 11.9706 8 7C8 6.29648 8.08133 5.60547 8.2379 4.938C5.71611 6.28423 4 8.9417 4 12Z`,
    sun: `M12 18C8.68629 18 6 15.3137 6 12C6 8.68629 8.68629 6 12 6C15.3137 6 18 8.68629 18 12C18 15.3137 15.3137 18 12 18ZM12 16C14.2091 16 16 14.2091 16 12C16 9.79086 14.2091 8 12 8C9.79086 8 8 9.79086 8 12C8 14.2091 9.79086 16 12 16ZM11 1H13V4H11V1ZM11 20H13V23H11V20ZM3.51472 4.92893L4.92893 3.51472L7.05025 5.63604L5.63604 7.05025L3.51472 4.92893ZM16.9497 18.364L18.364 16.9497L20.4853 19.0711L19.0711 20.4853L16.9497 18.364ZM19.0711 3.51472L20.4853 4.92893L18.364 7.05025L16.9497 5.63604L19.0711 3.51472ZM5.63604 16.9497L7.05025 18.364L4.92893 20.4853L3.51472 19.0711L5.63604 16.9497ZM23 11V13H20V11H23ZM4 11V13H1V11H4Z`,
    cloud: `M12 2C15.866 2 19 5.13401 19 9C19 9.11351 18.9973 9.22639 18.992 9.33857C21.3265 10.16 23 12.3846 23 15C23 18.3137 20.3137 21 17 21H7C3.68629 21 1 18.3137 1 15C1 12.3846 2.67346 10.16 5.00804 9.33857C5.0027 9.22639 5 9.11351 5 9C5 5.13401 8.13401 2 12 2ZM12 4C9.23858 4 7 6.23858 7 9C7 9.08147 7.00193 9.16263 7.00578 9.24344L7.07662 10.7309L5.67183 11.2252C4.0844 11.7837 3 13.2889 3 15C3 17.2091 4.79086 19 7 19H17C19.2091 19 21 17.2091 21 15C21 12.79 19.21 11 17 11C15.233 11 13.7337 12.1457 13.2042 13.7347L11.3064 13.1021C12.1005 10.7185 14.35 9 17 9C17 6.23858 14.7614 4 12 4Z`,
    "cloud-sun": `M9.98392 5.05991C11.1323 3.22236 13.1734 2 15.5 2C19.0899 2 22 4.91015 22 8.5C22 9.58031 21.7365 10.5991 21.2701 11.4955C22.3351 12.4985 23 13.9216 23 15.5C23 18.5376 20.5376 21 17.5 21H9C4.58172 21 1 17.4183 1 13C1 8.58172 4.58172 5 9 5C9.33312 5 9.66149 5.02036 9.98392 5.05991ZM12.0554 5.60419C14.0675 6.43637 15.6662 8.06578 16.4576 10.0986C16.7951 10.0339 17.1436 10 17.5 10C18.2351 10 18.9366 10.1442 19.5776 10.4059C19.8486 9.82719 20 9.18128 20 8.5C20 6.01472 17.9853 4 15.5 4C14.1177 4 12.8809 4.6233 12.0554 5.60419ZM17.5 19C19.433 19 21 17.433 21 15.5C21 13.567 19.433 12 17.5 12C16.5205 12 15.6351 12.4023 14.9998 13.0507C14.9999 13.0338 15 13.0169 15 13C15 9.68629 12.3137 7 9 7C5.68629 7 3 9.68629 3 13C3 16.3137 5.68629 19 9 19H17.5Z`,
    rain: `M16 18V16H17C19.2091 16 21 14.2091 21 12C21 9.79086 19.2091 8 17 8C16.2057 8 15.4654 8.23153 14.8431 8.63079C14.2236 5.97685 11.8427 4 9 4C5.68629 4 3 6.68629 3 10C3 12.973 5.16229 15.441 8 15.917V17.9381C4.05369 17.446 1 14.0796 1 10C1 5.58172 4.58172 2 9 2C11.9967 2 14.6086 3.64768 15.9791 6.08651C16.3109 6.02963 16.652 6 17 6C20.3137 6 23 8.68629 23 12C23 15.3137 20.3137 18 17 18H16ZM10.2322 18.7322L12 16.9645L13.7678 18.7322C14.7441 19.7085 14.7441 21.2915 13.7678 22.2678C12.7915 23.2441 11.2085 23.2441 10.2322 22.2678C9.25592 21.2915 9.25592 19.7085 10.2322 18.7322Z`,
    snow: `M13 16.268L14.9641 15.134L15.9641 16.866L14 18L15.9641 19.134L14.9641 20.866L13 19.732V22H11V19.732L9.0359 20.866L8.0359 19.134L10 18L8.0359 16.866L9.0359 15.134L11 16.268V14H13V16.268ZM17 18V16H17.5C19.433 16 21 14.433 21 12.5C21 10.567 19.433 9 17.5 9C16.5205 9 15.6351 9.40232 14.9998 10.0507C14.9999 10.0338 15 10.0169 15 10C15 6.68629 12.3137 4 9 4C5.68629 4 3 6.68629 3 10C3 12.6124 4.66962 14.8349 7 15.6586V17.748C3.54955 16.8599 1 13.7277 1 10C1 5.58172 4.58172 2 9 2C12.3949 2 15.2959 4.11466 16.4576 7.09864C16.7951 7.0339 17.1436 7 17.5 7C20.5376 7 23 9.46243 23 12.5C23 15.5376 20.5376 18 17.5 18H17Z`,
    fog: `M1.5843 13.0069C1.20753 12.0786 1 11.0635 1 10C1 5.58172 4.58172 2 9 2C12.3949 2 15.2959 4.11466 16.4576 7.09864C16.7951 7.0339 17.1436 7 17.5 7C20.5376 7 23 9.46243 23 12.5C23 12.6709 22.9922 12.8399 22.977 13.0069H20.9636C20.9876 12.8414 21 12.6721 21 12.5C21 10.567 19.433 9 17.5 9C16.5205 9 15.6351 9.40232 14.9998 10.0507C14.9999 10.0338 15 10.0169 15 10C15 6.68629 12.3137 4 9 4C5.68629 4 3 6.68629 3 10C3 11.0957 3.2937 12.1228 3.80666 13.0069H1.5843ZM4 19H21V21H4V19ZM2 15H23V17H2V15Z`,
    bolt: `M13 9H21L11 24V15H4L13 0V9ZM11 11V7.22063L7.53238 13H13V17.3944L17.263 11H11Z`,
    drop: `M12 3.09723L7.05025 8.04697C4.31658 10.7806 4.31658 15.2128 7.05025 17.9465C9.78392 20.6801 14.2161 20.6801 16.9497 17.9465C19.6834 15.2128 19.6834 10.7806 16.9497 8.04697L12 3.09723ZM12 0.268799L18.364 6.63276C21.8787 10.1475 21.8787 15.846 18.364 19.3607C14.8492 22.8754 9.15076 22.8754 5.63604 19.3607C2.12132 15.846 2.12132 10.1475 5.63604 6.63276L12 0.268799Z`,
    branch: `M7.10508 15.2101C8.21506 15.6501 9 16.7334 9 18C9 19.6569 7.65685 21 6 21C4.34315 21 3 19.6569 3 18C3 16.6938 3.83481 15.5825 5 15.1707V8.82929C3.83481 8.41746 3 7.30622 3 6C3 4.34315 4.34315 3 6 3C7.65685 3 9 4.34315 9 6C9 7.30622 8.16519 8.41746 7 8.82929V11.9996C7.83566 11.3719 8.87439 11 10 11H14C15.3835 11 16.5482 10.0635 16.8949 8.78991C15.7849 8.34988 15 7.26661 15 6C15 4.34315 16.3431 3 18 3C19.6569 3 21 4.34315 21 6C21 7.3332 20.1303 8.46329 18.9274 8.85392C18.5222 11.2085 16.4703 13 14 13H10C8.61653 13 7.45179 13.9365 7.10508 15.2101ZM6 17C5.44772 17 5 17.4477 5 18C5 18.5523 5.44772 19 6 19C6.55228 19 7 18.5523 7 18C7 17.4477 6.55228 17 6 17ZM6 5C5.44772 5 5 5.44772 5 6C5 6.55228 5.44772 7 6 7C6.55228 7 7 6.55228 7 6C7 5.44772 6.55228 5 6 5ZM18 5C17.4477 5 17 5.44772 17 6C17 6.55228 17.4477 7 18 7C18.5523 7 19 6.55228 19 6C19 5.44772 18.5523 5 18 5Z`,
    grip: `M8.5 7C9.32843 7 10 6.32843 10 5.5C10 4.67157 9.32843 4 8.5 4C7.67157 4 7 4.67157 7 5.5C7 6.32843 7.67157 7 8.5 7ZM8.5 13.5C9.32843 13.5 10 12.8284 10 12C10 11.1716 9.32843 10.5 8.5 10.5C7.67157 10.5 7 11.1716 7 12C7 12.8284 7.67157 13.5 8.5 13.5ZM10 18.5C10 19.3284 9.32843 20 8.5 20C7.67157 20 7 19.3284 7 18.5C7 17.6716 7.67157 17 8.5 17C9.32843 17 10 17.6716 10 18.5ZM15.5 7C16.3284 7 17 6.32843 17 5.5C17 4.67157 16.3284 4 15.5 4C14.6716 4 14 4.67157 14 5.5C14 6.32843 14.6716 7 15.5 7ZM17 12C17 12.8284 16.3284 13.5 15.5 13.5C14.6716 13.5 14 12.8284 14 12C14 11.1716 14.6716 10.5 15.5 10.5C16.3284 10.5 17 11.1716 17 12ZM15.5 20C16.3284 20 17 19.3284 17 18.5C17 17.6716 16.3284 17 15.5 17C14.6716 17 14 17.6716 14 18.5C14 19.3284 14.6716 20 15.5 20Z`,
    repeat: `M6 4H21C21.5523 4 22 4.44772 22 5V12H20V6H6V9L1 5L6 1V4ZM18 20H3C2.44772 20 2 19.5523 2 19V12H4V18H18V15L23 19L18 23V20Z`,
    variable: `M4 18V14.3C4 13.4716 3.32843 12.8 2.5 12.8H2V11.2H2.5C3.32843 11.2 4 10.5284 4 9.7V6C4 4.34315 5.34315 3 7 3H8V5H7C6.44772 5 6 5.44772 6 6V10.1C6 10.9858 5.42408 11.7372 4.62623 12C5.42408 12.2628 6 13.0142 6 13.9V18C6 18.5523 6.44772 19 7 19H8V21H7C5.34315 21 4 19.6569 4 18ZM20 14.3V18C20 19.6569 18.6569 21 17 21H16V19H17C17.5523 19 18 18.5523 18 18V13.9C18 13.0142 18.5759 12.2628 19.3738 12C18.5759 11.7372 18 10.9858 18 10.1V6C18 5.44772 17.5523 5 17 5H16V3H17C18.6569 3 20 4.34315 20 6V9.7C20 10.5284 20.6716 11.2 21.5 11.2H22V12.8H21.5C20.6716 12.8 20 13.4716 20 14.3Z`,
    note: `M21 15L15 20.996L4.00221 21C3.4487 21 3 20.5551 3 20.0066V3.9934C3 3.44476 3.44495 3 3.9934 3H20.0066C20.5552 3 21 3.45576 21 4.00247V15ZM19 5H5V19H13V14C13 13.4872 13.386 13.0645 13.8834 13.0067L14 13L19 12.999V5ZM18.171 14.999L15 15V18.169L18.171 14.999Z`,
    layers: `M20.0833 15.1999L21.2854 15.9212C21.5221 16.0633 21.5989 16.3704 21.4569 16.6072C21.4146 16.6776 21.3557 16.7365 21.2854 16.7787L12.5144 22.0412C12.1977 22.2313 11.8021 22.2313 11.4854 22.0412L2.71451 16.7787C2.47772 16.6366 2.40093 16.3295 2.54301 16.0927C2.58523 16.0223 2.64413 15.9634 2.71451 15.9212L3.9166 15.1999L11.9999 20.0499L20.0833 15.1999ZM20.0833 10.4999L21.2854 11.2212C21.5221 11.3633 21.5989 11.6704 21.4569 11.9072C21.4146 11.9776 21.3557 12.0365 21.2854 12.0787L11.9999 17.6499L2.71451 12.0787C2.47772 11.9366 2.40093 11.6295 2.54301 11.3927C2.58523 11.3223 2.64413 11.2634 2.71451 11.2212L3.9166 10.4999L11.9999 15.3499L20.0833 10.4999ZM12.5144 1.30864L21.2854 6.5712C21.5221 6.71327 21.5989 7.0204 21.4569 7.25719C21.4146 7.32757 21.3557 7.38647 21.2854 7.42869L11.9999 12.9999L2.71451 7.42869C2.47772 7.28662 2.40093 6.97949 2.54301 6.7427C2.58523 6.67232 2.64413 6.61343 2.71451 6.5712L11.4854 1.30864C11.8021 1.11864 12.1977 1.11864 12.5144 1.30864ZM11.9999 3.33233L5.88723 6.99995L11.9999 10.6676L18.1126 6.99995L11.9999 3.33233Z`,
    type: `M11.246 15H4.75416L2.75416 20H0.600098L7.0001 4H9.0001L15.4001 20H13.246L11.246 15ZM10.446 13L8.0001 6.88516L5.55416 13H10.446ZM21.0001 12.5351V12H23.0001V20H21.0001V19.4649C20.4118 19.8052 19.7287 20 19.0001 20C16.791 20 15.0001 18.2091 15.0001 16C15.0001 13.7909 16.791 12 19.0001 12C19.7287 12 20.4118 12.1948 21.0001 12.5351ZM19.0001 18C20.1047 18 21.0001 17.1046 21.0001 16C21.0001 14.8954 20.1047 14 19.0001 14C17.8955 14 17.0001 14.8954 17.0001 16C17.0001 17.1046 17.8955 18 19.0001 18Z`,
    puzzle: `M7 5C7 2.79086 8.79086 1 11 1C13.2091 1 15 2.79086 15 5H18C18.5523 5 19 5.44772 19 6V9C21.2091 9 23 10.7909 23 13C23 15.2091 21.2091 17 19 17V20C19 20.5523 18.5523 21 18 21H4C3.44772 21 3 20.5523 3 20V6C3 5.44772 3.44772 5 4 5H7ZM11 3C9.89543 3 9 3.89543 9 5C9 5.23554 9.0403 5.45952 9.11355 5.66675C9.22172 5.97282 9.17461 6.31235 8.98718 6.57739C8.79974 6.84243 8.49532 7 8.17071 7H5V19H17V15.8293C17 15.5047 17.1576 15.2003 17.4226 15.0128C17.6877 14.8254 18.0272 14.7783 18.3332 14.8865C18.5405 14.9597 18.7645 15 19 15C20.1046 15 21 14.1046 21 13C21 11.8954 20.1046 11 19 11C18.7645 11 18.5405 11.0403 18.3332 11.1135C18.0272 11.2217 17.6877 11.1746 17.4226 10.9872C17.1576 10.7997 17 10.4953 17 10.1707V7H13.8293C13.5047 7 13.2003 6.84243 13.0128 6.57739C12.8254 6.31235 12.7783 5.97282 12.8865 5.66675C12.9597 5.45952 13 5.23555 13 5C13 3.89543 12.1046 3 11 3Z`,
    star: `M12.0006 18.26L4.94715 22.2082L6.52248 14.2799L0.587891 8.7918L8.61493 7.84006L12.0006 0.5L15.3862 7.84006L23.4132 8.7918L17.4787 14.2799L19.054 22.2082L12.0006 18.26ZM12.0006 15.968L16.2473 18.3451L15.2988 13.5717L18.8719 10.2674L14.039 9.69434L12.0006 5.27502L9.96214 9.69434L5.12921 10.2674L8.70231 13.5717L7.75383 18.3451L12.0006 15.968Z`,
    heart: `M12.001 4.52853C14.35 2.42 17.98 2.49 20.2426 4.75736C22.5053 7.02472 22.583 10.637 20.4786 12.993L11.9999 21.485L3.52138 12.993C1.41705 10.637 1.49571 7.01901 3.75736 4.75736C6.02157 2.49315 9.64519 2.41687 12.001 4.52853ZM18.827 6.1701C17.3279 4.66794 14.9076 4.60701 13.337 6.01687L12.0019 7.21524L10.6661 6.01781C9.09098 4.60597 6.67506 4.66808 5.17157 6.17157C3.68183 7.66131 3.60704 10.0473 4.97993 11.6232L11.9999 18.6543L19.0201 11.6232C20.3935 10.0467 20.319 7.66525 18.827 6.1701Z`,
    power: `M6.26489 3.80698L7.41191 5.44558C5.34875 6.89247 4 9.28873 4 12C4 16.4183 7.58172 20 12 20C16.4183 20 20 16.4183 20 12C20 9.28873 18.6512 6.89247 16.5881 5.44558L17.7351 3.80698C20.3141 5.61559 22 8.61091 22 12C22 17.5228 17.5228 22 12 22C6.47715 22 2 17.5228 2 12C2 8.61091 3.68594 5.61559 6.26489 3.80698ZM11 12V2H13V12H11Z`,
    camera: `M9.82843 5L7.82843 7H4V19H20V7H16.1716L14.1716 5H9.82843ZM9 3H15L17 5H21C21.5523 5 22 5.44772 22 6V20C22 20.5523 21.5523 21 21 21H3C2.44772 21 2 20.5523 2 20V6C2 5.44772 2.44772 5 3 5H7L9 3ZM12 18C8.96243 18 6.5 15.5376 6.5 12.5C6.5 9.46243 8.96243 7 12 7C15.0376 7 17.5 9.46243 17.5 12.5C17.5 15.5376 15.0376 18 12 18ZM12 16C13.933 16 15.5 14.433 15.5 12.5C15.5 10.567 13.933 9 12 9C10.067 9 8.5 10.567 8.5 12.5C8.5 14.433 10.067 16 12 16Z`,
    video: `M3 3.9934C3 3.44476 3.44495 3 3.9934 3H20.0066C20.5552 3 21 3.44495 21 3.9934V20.0066C21 20.5552 20.5551 21 20.0066 21H3.9934C3.44476 21 3 20.5551 3 20.0066V3.9934ZM5 5V19H19V5H5ZM10.6219 8.41459L15.5008 11.6672C15.6846 11.7897 15.7343 12.0381 15.6117 12.2219C15.5824 12.2658 15.5447 12.3035 15.5008 12.3328L10.6219 15.5854C10.4381 15.708 10.1897 15.6583 10.0672 15.4745C10.0234 15.4088 10 15.3316 10 15.2526V8.74741C10 8.52649 10.1791 8.34741 10.4 8.34741C10.479 8.34741 10.5562 8.37078 10.6219 8.41459Z`,
    record: `M12 22C6.47715 22 2 17.5228 2 12C2 6.47715 6.47715 2 12 2C17.5228 2 22 6.47715 22 12C22 17.5228 17.5228 22 12 22ZM12 20C16.4183 20 20 16.4183 20 12C20 7.58172 16.4183 4 12 4C7.58172 4 4 7.58172 4 12C4 16.4183 7.58172 20 12 20ZM12 15C10.3431 15 9 13.6569 9 12C9 10.3431 10.3431 9 12 9C13.6569 9 15 10.3431 15 12C15 13.6569 13.6569 15 12 15Z`,
    broadcast: `M4.92893 2.92896L6.34315 4.34317C4.89543 5.79088 4 7.79088 4 10C4 12.2092 4.89543 14.2092 6.34315 15.6569L4.92893 17.0711C3.11929 15.2614 2 12.7614 2 10C2 7.2386 3.11929 4.7386 4.92893 2.92896ZM19.0711 2.92896C20.8807 4.7386 22 7.2386 22 10C22 12.7614 20.8807 15.2614 19.0711 17.0711L17.6569 15.6569C19.1046 14.2092 20 12.2092 20 10C20 7.79088 19.1046 5.79088 17.6569 4.34317L19.0711 2.92896ZM7.75736 5.75738L9.17157 7.1716C8.44771 7.89545 8 8.89545 8 10C8 11.1046 8.44771 12.1046 9.17157 12.8285L7.75736 14.2427C6.67157 13.1569 6 11.6569 6 10C6 8.34317 6.67157 6.84317 7.75736 5.75738ZM16.2426 5.75738C17.3284 6.84317 18 8.34317 18 10C18 11.6569 17.3284 13.1569 16.2426 14.2427L14.8284 12.8285C15.5523 12.1046 16 11.1046 16 10C16 8.89545 15.5523 7.89545 14.8284 7.1716L16.2426 5.75738ZM12 12C10.8954 12 10 11.1046 10 10C10 8.89545 10.8954 8.00002 12 8.00002C13.1046 8.00002 14 8.89545 14 10C14 11.1046 13.1046 12 12 12ZM11 14H13V22H11V14Z`,
    user: `M4 22C4 17.5817 7.58172 14 12 14C16.4183 14 20 17.5817 20 22H18C18 18.6863 15.3137 16 12 16C8.68629 16 6 18.6863 6 22H4ZM12 13C8.685 13 6 10.315 6 7C6 3.685 8.685 1 12 1C15.315 1 18 3.685 18 7C18 10.315 15.315 13 12 13ZM12 11C14.21 11 16 9.21 16 7C16 4.79 14.21 3 12 3C9.79 3 8 4.79 8 7C8 9.21 9.79 11 12 11Z`,
    bot: `M13.5 2C13.5 2.44425 13.3069 2.84339 13 3.11805V5H18C19.6569 5 21 6.34315 21 8V18C21 19.6569 19.6569 21 18 21H6C4.34315 21 3 19.6569 3 18V8C3 6.34315 4.34315 5 6 5H11V3.11805C10.6931 2.84339 10.5 2.44425 10.5 2C10.5 1.17157 11.1716 0.5 12 0.5C12.8284 0.5 13.5 1.17157 13.5 2ZM6 7C5.44772 7 5 7.44772 5 8V18C5 18.5523 5.44772 19 6 19H18C18.5523 19 19 18.5523 19 18V8C19 7.44772 18.5523 7 18 7H13H11H6ZM2 10H0V16H2V10ZM22 10H24V16H22V10ZM9 14.5C9.82843 14.5 10.5 13.8284 10.5 13C10.5 12.1716 9.82843 11.5 9 11.5C8.17157 11.5 7.5 12.1716 7.5 13C7.5 13.8284 8.17157 14.5 9 14.5ZM15 14.5C15.8284 14.5 16.5 13.8284 16.5 13C16.5 12.1716 15.8284 11.5 15 11.5C14.1716 11.5 13.5 12.1716 13.5 13C13.5 13.8284 14.1716 14.5 15 14.5Z`,
    battery: `M11 6H7V20H17V6H13V4H11V6ZM9 4V3C9 2.44772 9.44772 2 10 2H14C14.5523 2 15 2.44772 15 3V4H18C18.5523 4 19 4.44772 19 5V21C19 21.5523 18.5523 22 18 22H6C5.44772 22 5 21.5523 5 21V5C5 4.44772 5.44772 4 6 4H9Z`,
    settings: `M3.33946 17.0002C2.90721 16.2515 2.58277 15.4702 2.36133 14.6741C3.3338 14.1779 3.99972 13.1668 3.99972 12.0002C3.99972 10.8345 3.3348 9.824 2.36353 9.32741C2.81025 7.71651 3.65857 6.21627 4.86474 4.99001C5.7807 5.58416 6.98935 5.65534 7.99972 5.072C9.01009 4.48866 9.55277 3.40635 9.4962 2.31604C11.1613 1.8846 12.8847 1.90004 14.5031 2.31862C14.4475 3.40806 14.9901 4.48912 15.9997 5.072C17.0101 5.65532 18.2187 5.58416 19.1346 4.99007C19.7133 5.57986 20.2277 6.25151 20.66 7.00021C21.0922 7.7489 21.4167 8.53025 21.6381 9.32628C20.6656 9.82247 19.9997 10.8336 19.9997 12.0002C19.9997 13.166 20.6646 14.1764 21.6359 14.673C21.1892 16.2839 20.3409 17.7841 19.1347 19.0104C18.2187 18.4163 17.0101 18.3451 15.9997 18.9284C14.9893 19.5117 14.4467 20.5941 14.5032 21.6844C12.8382 22.1158 11.1148 22.1004 9.49633 21.6818C9.55191 20.5923 9.00929 19.5113 7.99972 18.9284C6.98938 18.3451 5.78079 18.4162 4.86484 19.0103C4.28617 18.4205 3.77172 17.7489 3.33946 17.0002ZM8.99972 17.1964C10.0911 17.8265 10.8749 18.8227 11.2503 19.9659C11.7486 20.0133 12.2502 20.014 12.7486 19.9675C13.1238 18.8237 13.9078 17.8268 14.9997 17.1964C16.0916 16.5659 17.347 16.3855 18.5252 16.6324C18.8146 16.224 19.0648 15.7892 19.2729 15.334C18.4706 14.4373 17.9997 13.2604 17.9997 12.0002C17.9997 10.74 18.4706 9.5632 19.2729 8.6665C19.1688 8.4405 19.0538 8.21822 18.9279 8.00021C18.802 7.78219 18.667 7.57148 18.5233 7.36842C17.3457 7.61476 16.0911 7.43414 14.9997 6.80405C13.9083 6.17395 13.1246 5.17768 12.7491 4.03455C12.2509 3.98714 11.7492 3.98646 11.2509 4.03292C10.8756 5.17671 10.0916 6.17364 8.99972 6.80405C7.9078 7.43447 6.65245 7.61494 5.47428 7.36803C5.18485 7.77641 4.93463 8.21117 4.72656 8.66637C5.52881 9.56311 5.99972 10.74 5.99972 12.0002C5.99972 13.2604 5.52883 14.4372 4.72656 15.3339C4.83067 15.5599 4.94564 15.7822 5.07152 16.0002C5.19739 16.2182 5.3324 16.4289 5.47612 16.632C6.65377 16.3857 7.90838 16.5663 8.99972 17.1964ZM11.9997 15.0002C10.3429 15.0002 8.99972 13.6571 8.99972 12.0002C8.99972 10.3434 10.3429 9.00021 11.9997 9.00021C13.6566 9.00021 14.9997 10.3434 14.9997 12.0002C14.9997 13.6571 13.6566 15.0002 11.9997 15.0002ZM11.9997 13.0002C12.552 13.0002 12.9997 12.5525 12.9997 12.0002C12.9997 11.4479 12.552 11.0002 11.9997 11.0002C11.4474 11.0002 10.9997 11.4479 10.9997 12.0002C10.9997 12.5525 11.4474 13.0002 11.9997 13.0002Z`,
    alert: `M12.8659 3.00017L22.3922 19.5002C22.6684 19.9785 22.5045 20.5901 22.0262 20.8662C21.8742 20.954 21.7017 21.0002 21.5262 21.0002H2.47363C1.92135 21.0002 1.47363 20.5525 1.47363 20.0002C1.47363 19.8246 1.51984 19.6522 1.60761 19.5002L11.1339 3.00017C11.41 2.52187 12.0216 2.358 12.4999 2.63414C12.6519 2.72191 12.7782 2.84815 12.8659 3.00017ZM4.20568 19.0002H19.7941L11.9999 5.50017L4.20568 19.0002ZM10.9999 16.0002H12.9999V18.0002H10.9999V16.0002ZM10.9999 9.00017H12.9999V14.0002H10.9999V9.00017Z`,
    image: `M2.9918 21C2.44405 21 2 20.5551 2 20.0066V3.9934C2 3.44476 2.45531 3 2.9918 3H21.0082C21.556 3 22 3.44495 22 3.9934V20.0066C22 20.5552 21.5447 21 21.0082 21H2.9918ZM20 15V5H4V19L14 9L20 15ZM20 17.8284L14 11.8284L6.82843 19H20V17.8284ZM8 11C6.89543 11 6 10.1046 6 9C6 7.89543 6.89543 7 8 7C9.10457 7 10 7.89543 10 9C10 10.1046 9.10457 11 8 11Z`,
    plus: `M11 11V5H13V11H19V13H13V19H11V13H5V11H11Z`,
    minus: `M5 11V13H19V11H5Z`,
    x: `M11.9997 10.5865L16.9495 5.63672L18.3637 7.05093L13.4139 12.0007L18.3637 16.9504L16.9495 18.3646L11.9997 13.4149L7.04996 18.3646L5.63574 16.9504L10.5855 12.0007L5.63574 7.05093L7.04996 5.63672L11.9997 10.5865Z`,
    check: `M9.9997 15.1709L19.1921 5.97852L20.6063 7.39273L9.9997 17.9993L3.63574 11.6354L5.04996 10.2212L9.9997 15.1709Z`,
    trash: `M17 6H22V8H20V21C20 21.5523 19.5523 22 19 22H5C4.44772 22 4 21.5523 4 21V8H2V6H7V3C7 2.44772 7.44772 2 8 2H16C16.5523 2 17 2.44772 17 3V6ZM18 8H6V20H18V8ZM9 11H11V17H9V11ZM13 11H15V17H13V11ZM9 4V6H15V4H9Z`,
    copy: `M6.9998 6V3C6.9998 2.44772 7.44752 2 7.9998 2H19.9998C20.5521 2 20.9998 2.44772 20.9998 3V17C20.9998 17.5523 20.5521 18 19.9998 18H16.9998V20.9991C16.9998 21.5519 16.5499 22 15.993 22H4.00666C3.45059 22 3 21.5554 3 20.9991L3.0026 7.00087C3.0027 6.44811 3.45264 6 4.00942 6H6.9998ZM5.00242 8L5.00019 20H14.9998V8H5.00242ZM8.9998 6H16.9998V16H18.9998V4H8.9998V6Z`,
    "chevron-up": `M11.9999 10.8284L7.0502 15.7782L5.63599 14.364L11.9999 8L18.3639 14.364L16.9497 15.7782L11.9999 10.8284Z`,
    "chevron-down": `M11.9999 13.1714L16.9497 8.22168L18.3639 9.63589L11.9999 15.9999L5.63599 9.63589L7.0502 8.22168L11.9999 13.1714Z`,
    "chevron-left": `M10.8284 12.0007L15.7782 16.9504L14.364 18.3646L8 12.0007L14.364 5.63672L15.7782 7.05093L10.8284 12.0007Z`,
    "chevron-right": `M13.1717 12.0007L8.22192 7.05093L9.63614 5.63672L16.0001 12.0007L9.63614 18.3646L8.22192 16.9504L13.1717 12.0007Z`,
    bluetooth: `M14.3116 12L18.6548 16.3431L12.9979 22H10.9979V15.3137L6.63394 19.6777L5.21973 18.2635L10.9979 12.4853V11.5147L5.21973 5.73654L6.63394 4.32233L10.9979 8.68629V2H12.9979L18.6548 7.65685L14.3116 12ZM12.9979 13.5147V19.1716L15.8263 16.3431L12.9979 13.5147ZM12.9979 10.4853L15.8263 7.65685L12.9979 4.82843V10.4853Z`,
    "battery-charging": `M13 12H16L11 19V14H8L13 7V12ZM11 6H7V20H17V6H13V4H11V6ZM9 4V3C9 2.44772 9.44772 2 10 2H14C14.5523 2 15 2.44772 15 3V4H18C18.5523 4 19 4.44772 19 5V21C19 21.5523 18.5523 22 18 22H6C5.44772 22 5 21.5523 5 21V5C5 4.44772 5.44772 4 6 4H9Z`,
    "battery-low": `M4 7V17H18V7H4ZM3 5H19C19.5523 5 20 5.44772 20 6V18C20 18.5523 19.5523 19 19 19H3C2.44772 19 2 18.5523 2 18V6C2 5.44772 2.44772 5 3 5ZM5 8H9V16H5V8ZM21 9H23V15H21V9Z`,
    download: `M13 10H18L12 16L6 10H11V3H13V10ZM4 19H20V12H22V20C22 20.5523 21.5523 21 21 21H3C2.44772 21 2 20.5523 2 20V12H4V19Z`,
    upload: `M4 19H20V12H22V20C22 20.5523 21.5523 21 21 21H3C2.44772 21 2 20.5523 2 20V12H4V19ZM13 9V16H11V9H6L12 3L18 9H13Z`,
    shuffle: `M18 17.8832V16L23 19L18 22V19.9095C14.9224 19.4698 12.2513 17.4584 11.0029 14.5453L11 14.5386L10.9971 14.5453C9.57893 17.8544 6.32508 20 2.72483 20H2V18H2.72483C5.52503 18 8.05579 16.3312 9.15885 13.7574L9.91203 12L9.15885 10.2426C8.05579 7.66878 5.52503 6 2.72483 6H2V4H2.72483C6.32508 4 9.57893 6.14557 10.9971 9.45473L11 9.46141L11.0029 9.45473C12.2513 6.5416 14.9224 4.53022 18 4.09051V2L23 5L18 8V6.11684C15.7266 6.53763 13.7737 8.0667 12.8412 10.2426L12.088 12L12.8412 13.7574C13.7737 15.9333 15.7266 17.4624 18 17.8832Z`,
    wifi: `M0.689453 6.99659C3.78027 4.49704 7.71526 3 11.9999 3C16.2845 3 20.2195 4.49704 23.3104 6.99659L22.0536 8.55252C19.3062 6.3307 15.8085 5 11.9999 5C8.19133 5 4.69356 6.3307 1.94617 8.55252L0.689453 6.99659ZM3.83124 10.8864C6.0635 9.08119 8.90544 8 11.9999 8C15.0944 8 17.9363 9.08119 20.1686 10.8864L18.9118 12.4424C17.023 10.9149 14.6183 10 11.9999 10C9.38151 10 6.97679 10.9149 5.08796 12.4424L3.83124 10.8864ZM6.97304 14.7763C8.34673 13.6653 10.0956 13 11.9999 13C13.9042 13 15.6531 13.6653 17.0268 14.7763L15.7701 16.3322C14.7398 15.499 13.4281 15 11.9999 15C10.5717 15 9.26002 15.499 8.22975 16.3322L6.97304 14.7763ZM10.1148 18.6661C10.63 18.2495 11.2858 18 11.9999 18C12.714 18 13.3698 18.2495 13.885 18.6661L11.9999 21L10.1148 18.6661Z`,
    speed: `M12 13.3334L2.77735 19.4818C2.54759 19.635 2.23715 19.5729 2.08397 19.3432C2.02922 19.261 2 19.1645 2 19.0658V4.93433C2 4.65818 2.22386 4.43433 2.5 4.43433C2.59871 4.43433 2.69522 4.46355 2.77735 4.5183L12 10.6667V4.93433C12 4.65818 12.2239 4.43433 12.5 4.43433C12.5987 4.43433 12.6952 4.46355 12.7774 4.5183L23.376 11.584C23.6057 11.7372 23.6678 12.0477 23.5146 12.2774C23.478 12.3323 23.4309 12.3795 23.376 12.4161L12.7774 19.4818C12.5476 19.635 12.2372 19.5729 12.084 19.3432C12.0292 19.261 12 19.1645 12 19.0658V13.3334ZM10.3944 12.0001L4 7.7371V16.263L10.3944 12.0001ZM14 7.7371V16.263L20.3944 12.0001L14 7.7371Z`,
    lightbulb: `M9.97308 18H11V13H13V18H14.0269C14.1589 16.7984 14.7721 15.8065 15.7676 14.7226C15.8797 14.6006 16.5988 13.8564 16.6841 13.7501C17.5318 12.6931 18 11.385 18 10C18 6.68629 15.3137 4 12 4C8.68629 4 6 6.68629 6 10C6 11.3843 6.46774 12.6917 7.31462 13.7484C7.40004 13.855 8.12081 14.6012 8.23154 14.7218C9.22766 15.8064 9.84103 16.7984 9.97308 18ZM10 20V21H14V20H10ZM5.75395 14.9992C4.65645 13.6297 4 11.8915 4 10C4 5.58172 7.58172 2 12 2C16.4183 2 20 5.58172 20 10C20 11.8925 19.3428 13.6315 18.2443 15.0014C17.624 15.7748 16 17 16 18.5V21C16 22.1046 15.1046 23 14 23H10C8.89543 23 8 22.1046 8 21V18.5C8 17 6.37458 15.7736 5.75395 14.9992Z`,
    thermometer: `M8 5C8 2.79086 9.79086 1 12 1C14.2091 1 16 2.79086 16 5V10.2547C17.8135 11.5196 19 13.6213 19 16C19 19.866 15.866 23 12 23C8.13401 23 5 19.866 5 16C5 13.6213 6.18652 11.5196 8 10.2547V5ZM9.1442 11.8951C7.80943 12.8261 7 14.3432 7 16C7 18.7614 9.23858 21 12 21C14.7614 21 17 18.7614 17 16C17 14.3432 16.1906 12.8261 14.8558 11.8951L14 11.2981V5C14 3.89543 13.1046 3 12 3C10.8954 3 10 3.89543 10 5V11.2981L9.1442 11.8951ZM11 12.126V5H13V12.126C14.7252 12.5701 16 14.1362 16 16C16 18.2091 14.2091 20 12 20C9.79086 20 8 18.2091 8 16C8 14.1362 9.27477 12.5701 11 12.126ZM12 18C13.1046 18 14 17.1046 14 16C14 14.8954 13.1046 14 12 14C10.8954 14 10 14.8954 10 16C10 17.1046 10.8954 18 12 18Z`,
    "lock-open": `M7 10H20C20.5523 10 21 10.4477 21 11V21C21 21.5523 20.5523 22 20 22H4C3.44772 22 3 21.5523 3 21V11C3 10.4477 3.44772 10 4 10H5V9C5 5.13401 8.13401 2 12 2C14.7405 2 17.1131 3.5748 18.2624 5.86882L16.4731 6.76344C15.6522 5.12486 13.9575 4 12 4C9.23858 4 7 6.23858 7 9V10ZM5 12V20H19V12H5ZM10 15H14V17H10V15Z`,
    door: `M1.99805 21.0001V19.0001L3.99805 18.9999V4.83465C3.99805 4.35136 4.34367 3.93723 4.81916 3.85078L14.2907 2.12868C14.6167 2.0694 14.9291 2.28564 14.9884 2.61167C14.9948 2.64708 14.998 2.68301 14.998 2.719V3.9999L18.998 4.00007C19.5503 4.00007 19.998 4.44779 19.998 5.00007V18.9999L21.998 19.0001V21.0001H17.998V6.00007L14.998 5.9999V21.0001H1.99805ZM12.998 4.3965L5.99805 5.66923V19.0001H12.998V4.3965ZM11.998 11.0001V13.0001H9.99805V11.0001H11.998Z`,
    shield: `M3.78307 2.82598L12 1L20.2169 2.82598C20.6745 2.92766 21 3.33347 21 3.80217V13.7889C21 15.795 19.9974 17.6684 18.3282 18.7812L12 23L5.6718 18.7812C4.00261 17.6684 3 15.795 3 13.7889V3.80217C3 3.33347 3.32553 2.92766 3.78307 2.82598ZM5 4.60434V13.7889C5 15.1263 5.6684 16.3752 6.7812 17.1171L12 20.5963L17.2188 17.1171C18.3316 16.3752 19 15.1263 19 13.7889V4.60434L12 3.04879L5 4.60434Z`,
    tv: `M15.4142 4.99998H21.0082C21.556 4.99998 22 5.44461 22 6.00085V19.9991C22 20.5519 21.5447 21 21.0082 21H2.9918C2.44405 21 2 20.5553 2 19.9991V6.00085C2 5.44808 2.45531 4.99998 2.9918 4.99998H8.58579L6.05025 2.46445L7.46447 1.05023L11.4142 4.99998H12.5858L16.5355 1.05023L17.9497 2.46445L15.4142 4.99998ZM4 6.99998V19H20V6.99998H4Z`,
    speaker: `M5 4V20H19V4H5ZM4 2H20C20.5523 2 21 2.44772 21 3V21C21 21.5523 20.5523 22 20 22H4C3.44772 22 3 21.5523 3 21V3C3 2.44772 3.44772 2 4 2ZM12 17C13.3807 17 14.5 15.8807 14.5 14.5C14.5 13.1193 13.3807 12 12 12C10.6193 12 9.5 13.1193 9.5 14.5C9.5 15.8807 10.6193 17 12 17ZM12 19C9.51472 19 7.5 16.9853 7.5 14.5C7.5 12.0147 9.51472 10 12 10C14.4853 10 16.5 12.0147 16.5 14.5C16.5 16.9853 14.4853 19 12 19ZM12 8.5C11.1716 8.5 10.5 7.82843 10.5 7C10.5 6.17157 11.1716 5.5 12 5.5C12.8284 5.5 13.5 6.17157 13.5 7C13.5 7.82843 12.8284 8.5 12 8.5Z`,
    fire: `M12 23C16.1421 23 19.5 19.6421 19.5 15.5C19.5 14.6345 19.2697 13.8032 19 13.0296C17.3333 14.6765 16.0667 15.5 15.2 15.5C19.1954 8.5 17 5.5 11 1.5C11.5 6.49951 8.20403 8.77375 6.86179 10.0366C5.40786 11.4045 4.5 13.3462 4.5 15.5C4.5 19.6421 7.85786 23 12 23ZM12.7094 5.23498C15.9511 7.98528 15.9666 10.1223 13.463 14.5086C12.702 15.8419 13.6648 17.5 15.2 17.5C15.8884 17.5 16.5841 17.2992 17.3189 16.9051C16.6979 19.262 14.5519 21 12 21C8.96243 21 6.5 18.5376 6.5 15.5C6.5 13.9608 7.13279 12.5276 8.23225 11.4932C8.35826 11.3747 8.99749 10.8081 9.02477 10.7836C9.44862 10.4021 9.7978 10.0663 10.1429 9.69677C11.3733 8.37932 12.2571 6.91631 12.7094 5.23498Z`,
    leaf: `M20.998 3V5C20.998 14.6274 15.6255 19 8.99805 19L5.24077 18.9999C5.0786 19.912 4.99805 20.907 4.99805 22H2.99805C2.99805 20.6373 3.11376 19.3997 3.34381 18.2682C3.1133 16.9741 2.99805 15.2176 2.99805 13C2.99805 7.47715 7.4752 3 12.998 3C14.998 3 16.998 4 20.998 3ZM12.998 5C8.57977 5 4.99805 8.58172 4.99805 13C4.99805 13.3624 5.00125 13.7111 5.00759 14.0459C6.26198 12.0684 8.09902 10.5048 10.5019 9.13176L11.4942 10.8682C8.6393 12.4996 6.74554 14.3535 5.77329 16.9998L8.99805 17C15.0132 17 18.8692 13.0269 18.9949 5.38766C17.6229 5.52113 16.3481 5.436 14.7754 5.20009C13.6243 5.02742 13.3988 5 12.998 5Z`,
    gift: `M15.0049 2.00281C17.214 2.00281 19.0049 3.79367 19.0049 6.00281C19.0049 6.73184 18.8098 7.41532 18.4691 8.00392L23.0049 8.00281V10.0028H21.0049V20.0028C21.0049 20.5551 20.5572 21.0028 20.0049 21.0028H4.00488C3.4526 21.0028 3.00488 20.5551 3.00488 20.0028V10.0028H1.00488V8.00281L5.54065 8.00392C5.19992 7.41532 5.00488 6.73184 5.00488 6.00281C5.00488 3.79367 6.79574 2.00281 9.00488 2.00281C10.2001 2.00281 11.2729 2.52702 12.0058 3.35807C12.7369 2.52702 13.8097 2.00281 15.0049 2.00281ZM11.0049 10.0028H5.00488V19.0028H11.0049V10.0028ZM19.0049 10.0028H13.0049V19.0028H19.0049V10.0028ZM9.00488 4.00281C7.90031 4.00281 7.00488 4.89824 7.00488 6.00281C7.00488 7.05717 7.82076 7.92097 8.85562 7.99732L9.00488 8.00281H11.0049V6.00281C11.0049 5.00116 10.2686 4.1715 9.30766 4.02558L9.15415 4.00829L9.00488 4.00281ZM15.0049 4.00281C13.9505 4.00281 13.0867 4.81869 13.0104 5.85355L13.0049 6.00281V8.00281H15.0049C16.0592 8.00281 16.923 7.18693 16.9994 6.15207L17.0049 6.00281C17.0049 4.89824 16.1095 4.00281 15.0049 4.00281Z`,
    "user-add": `M14 14.252V16.3414C13.3744 16.1203 12.7013 16 12 16C8.68629 16 6 18.6863 6 22H4C4 17.5817 7.58172 14 12 14C12.6906 14 13.3608 14.0875 14 14.252ZM12 13C8.685 13 6 10.315 6 7C6 3.685 8.685 1 12 1C15.315 1 18 3.685 18 7C18 10.315 15.315 13 12 13ZM12 11C14.21 11 16 9.21 16 7C16 4.79 14.21 3 12 3C9.79 3 8 4.79 8 7C8 9.21 9.79 11 12 11ZM18 17V14H20V17H23V19H20V22H18V19H15V17H18Z`,
    coin: `M12.0049 4.00281C18.08 4.00281 23.0049 6.6891 23.0049 10.0028V14.0028C23.0049 17.3165 18.08 20.0028 12.0049 20.0028C6.03824 20.0028 1.18114 17.4116 1.00957 14.1797L1.00488 14.0028V10.0028C1.00488 6.6891 5.92975 4.00281 12.0049 4.00281ZM12.0049 16.0028C8.28443 16.0028 4.99537 14.9953 3.00466 13.4533L3.00488 14.0028C3.00488 15.885 6.88751 18.0028 12.0049 18.0028C17.0156 18.0028 20.8426 15.9723 20.9999 14.1207L21.0049 14.0028L21.0061 13.4525C19.0155 14.995 15.726 16.0028 12.0049 16.0028ZM12.0049 6.00281C6.88751 6.00281 3.00488 8.12061 3.00488 10.0028C3.00488 11.885 6.88751 14.0028 12.0049 14.0028C17.1223 14.0028 21.0049 11.885 21.0049 10.0028C21.0049 8.12061 17.1223 6.00281 12.0049 6.00281Z`,
    megaphone: `M9 17C9 17 16 18 19 21H20C20.5523 21 21 20.5523 21 20V13.937C21.8626 13.715 22.5 12.9319 22.5 12C22.5 11.0681 21.8626 10.285 21 10.063V4C21 3.44772 20.5523 3 20 3H19C16 6 9 7 9 7H5C3.89543 7 3 7.89543 3 9V15C3 16.1046 3.89543 17 5 17H6L7 22H9V17ZM11 8.6612C11.6833 8.5146 12.5275 8.31193 13.4393 8.04373C15.1175 7.55014 17.25 6.77262 19 5.57458V18.4254C17.25 17.2274 15.1175 16.4499 13.4393 15.9563C12.5275 15.6881 11.6833 15.4854 11 15.3388V8.6612ZM5 9H9V15H5V9Z`,
    trophy: `M13.0049 16.9409V19.0027H18.0049V21.0027H6.00488V19.0027H11.0049V16.9409C7.05857 16.4488 4.00488 13.0824 4.00488 9.00275V3.00275H20.0049V9.00275C20.0049 13.0824 16.9512 16.4488 13.0049 16.9409ZM6.00488 5.00275V9.00275C6.00488 12.3165 8.69117 15.0027 12.0049 15.0027C15.3186 15.0027 18.0049 12.3165 18.0049 9.00275V5.00275H6.00488ZM1.00488 5.00275H3.00488V9.00275H1.00488V5.00275ZM21.0049 5.00275H23.0049V9.00275H21.0049V5.00275Z`,
    flag: `M12.382 3C12.7607 3 13.107 3.214 13.2764 3.55279L14 5H20C20.5523 5 21 5.44772 21 6V17C21 17.5523 20.5523 18 20 18H13.618C13.2393 18 12.893 17.786 12.7236 17.4472L12 16H5V22H3V3H12.382ZM11.7639 5H5V14H13.2361L14.2361 16H19V7H12.7639L11.7639 5Z`,
    eye: `M12.0003 3C17.3924 3 21.8784 6.87976 22.8189 12C21.8784 17.1202 17.3924 21 12.0003 21C6.60812 21 2.12215 17.1202 1.18164 12C2.12215 6.87976 6.60812 3 12.0003 3ZM12.0003 19C16.2359 19 19.8603 16.052 20.7777 12C19.8603 7.94803 16.2359 5 12.0003 5C7.7646 5 4.14022 7.94803 3.22278 12C4.14022 16.052 7.7646 19 12.0003 19ZM12.0003 16.5C9.51498 16.5 7.50026 14.4853 7.50026 12C7.50026 9.51472 9.51498 7.5 12.0003 7.5C14.4855 7.5 16.5003 9.51472 16.5003 12C16.5003 14.4853 14.4855 16.5 12.0003 16.5ZM12.0003 14.5C13.381 14.5 14.5003 13.3807 14.5003 12C14.5003 10.6193 13.381 9.5 12.0003 9.5C10.6196 9.5 9.50026 10.6193 9.50026 12C9.50026 13.3807 10.6196 14.5 12.0003 14.5Z`,
    "eye-off": `M17.8827 19.2968C16.1814 20.3755 14.1638 21.0002 12.0003 21.0002C6.60812 21.0002 2.12215 17.1204 1.18164 12.0002C1.61832 9.62282 2.81932 7.5129 4.52047 5.93457L1.39366 2.80777L2.80788 1.39355L22.6069 21.1925L21.1927 22.6068L17.8827 19.2968ZM5.9356 7.3497C4.60673 8.56015 3.6378 10.1672 3.22278 12.0002C4.14022 16.0521 7.7646 19.0002 12.0003 19.0002C13.5997 19.0002 15.112 18.5798 16.4243 17.8384L14.396 15.8101C13.7023 16.2472 12.8808 16.5002 12.0003 16.5002C9.51498 16.5002 7.50026 14.4854 7.50026 12.0002C7.50026 11.1196 7.75317 10.2981 8.19031 9.60442L5.9356 7.3497ZM12.9139 14.328L9.67246 11.0866C9.5613 11.3696 9.50026 11.6777 9.50026 12.0002C9.50026 13.3809 10.6196 14.5002 12.0003 14.5002C12.3227 14.5002 12.6309 14.4391 12.9139 14.328ZM20.8068 16.5925L19.376 15.1617C20.0319 14.2268 20.5154 13.1586 20.7777 12.0002C19.8603 7.94818 16.2359 5.00016 12.0003 5.00016C11.1544 5.00016 10.3329 5.11773 9.55249 5.33818L7.97446 3.76015C9.22127 3.26959 10.5793 3.00016 12.0003 3.00016C17.3924 3.00016 21.8784 6.87992 22.8189 12.0002C22.5067 13.6998 21.8038 15.2628 20.8068 16.5925ZM11.7229 7.50857C11.8146 7.50299 11.9071 7.50016 12.0003 7.50016C14.4855 7.50016 16.5003 9.51488 16.5003 12.0002C16.5003 12.0933 16.4974 12.1858 16.4919 12.2775L11.7229 7.50857Z`,
    scissors: `M9.44618 8.02867L12 10.5825L18.7279 3.85457C19.509 3.07352 20.7753 3.07352 21.5563 3.85457L9.44618 15.9647C9.79807 16.5603 10 17.2549 10 17.9967C10 20.2058 8.20914 21.9967 6 21.9967C3.79086 21.9967 2 20.2058 2 17.9967C2 15.7876 3.79086 13.9967 6 13.9967C6.74181 13.9967 7.43645 14.1986 8.03197 14.5505L10.5858 11.9967L8.03197 9.44289C7.43645 9.79478 6.74181 9.9967 6 9.9967C3.79086 9.9967 2 8.20584 2 5.9967C2 3.78756 3.79086 1.9967 6 1.9967C8.20914 1.9967 10 3.78756 10 5.9967C10 6.73851 9.79807 7.43316 9.44618 8.02867ZM14.8255 13.408L21.5563 20.1388C20.7753 20.9199 19.509 20.9199 18.7279 20.1388L13.4113 14.8222L14.8255 13.408ZM7.41421 16.5825C7.05228 16.2206 6.55228 15.9967 6 15.9967C4.89543 15.9967 4 16.8921 4 17.9967C4 19.1013 4.89543 19.9967 6 19.9967C7.10457 19.9967 8 19.1013 8 17.9967C8 17.4444 7.77614 16.9444 7.41421 16.5825ZM7.41421 7.41092C7.77614 7.04899 8 6.54899 8 5.9967C8 4.89213 7.10457 3.9967 6 3.9967C4.89543 3.9967 4 4.89213 4 5.9967C4 7.10127 4.89543 7.9967 6 7.9967C6.55228 7.9967 7.05228 7.77285 7.41421 7.41092Z`,
    film: `M2 3.9934C2 3.44476 2.45531 3 2.9918 3H21.0082C21.556 3 22 3.44495 22 3.9934V20.0066C22 20.5552 21.5447 21 21.0082 21H2.9918C2.44405 21 2 20.5551 2 20.0066V3.9934ZM8 5V19H16V5H8ZM4 5V7H6V5H4ZM18 5V7H20V5H18ZM4 9V11H6V9H4ZM18 9V11H20V9H18ZM4 13V15H6V13H4ZM18 13V15H20V13H18ZM4 17V19H6V17H4ZM18 17V19H20V17H18Z`,
    timer: `M17.6177 5.9681L19.0711 4.51472L20.4853 5.92893L19.0319 7.38231C20.2635 8.92199 21 10.875 21 13C21 17.9706 16.9706 22 12 22C7.02944 22 3 17.9706 3 13C3 8.02944 7.02944 4 12 4C14.125 4 16.078 4.73647 17.6177 5.9681ZM12 20C15.866 20 19 16.866 19 13C19 9.13401 15.866 6 12 6C8.13401 6 5 9.13401 5 13C5 16.866 8.13401 20 12 20ZM11 8H13V14H11V8ZM8 1H16V3H8V1Z`,
    pulse: `M9 7.53861L15 21.5386L18.6594 13H23V11H17.3406L15 16.4614L9 2.46143L5.3406 11H1V13H6.6594L9 7.53861Z`,
    refresh: `M5.46257 4.43262C7.21556 2.91688 9.5007 2 12 2C17.5228 2 22 6.47715 22 12C22 14.1361 21.3302 16.1158 20.1892 17.7406L17 12H20C20 7.58172 16.4183 4 12 4C9.84982 4 7.89777 4.84827 6.46023 6.22842L5.46257 4.43262ZM18.5374 19.5674C16.7844 21.0831 14.4993 22 12 22C6.47715 22 2 17.5228 2 12C2 9.86386 2.66979 7.88416 3.8108 6.25944L7 12H4C4 16.4183 7.58172 20 12 20C14.1502 20 16.1022 19.1517 17.5398 17.7716L18.5374 19.5674Z`,
    swap: `M12.0049 22.0027C6.48204 22.0027 2.00488 17.5256 2.00488 12.0027C2.00488 6.4799 6.48204 2.00275 12.0049 2.00275C17.5277 2.00275 22.0049 6.4799 22.0049 12.0027C22.0049 17.5256 17.5277 22.0027 12.0049 22.0027ZM12.0049 20.0027C16.4232 20.0027 20.0049 16.421 20.0049 12.0027C20.0049 7.58447 16.4232 4.00275 12.0049 4.00275C7.5866 4.00275 4.00488 7.58447 4.00488 12.0027C4.00488 16.421 7.5866 20.0027 12.0049 20.0027ZM7.00488 9.00275L10.0049 5.50275L13.0049 9.00275H11.0049V13.0027H9.00488V9.00275H7.00488ZM17.0049 15.0027L14.0049 18.5027L11.0049 15.0027H13.0049V11.0027H15.0049V15.0027H17.0049Z`,
    stop: `M6 5H18C18.5523 5 19 5.44772 19 6V18C19 18.5523 18.5523 19 18 19H6C5.44772 19 5 18.5523 5 18V6C5 5.44772 5.44772 5 6 5Z`,
    group: `M2 22C2 17.5817 5.58172 14 10 14C14.4183 14 18 17.5817 18 22H16C16 18.6863 13.3137 16 10 16C6.68629 16 4 18.6863 4 22H2ZM10 13C6.685 13 4 10.315 4 7C4 3.685 6.685 1 10 1C13.315 1 16 3.685 16 7C16 10.315 13.315 13 10 13ZM10 11C12.21 11 14 9.21 14 7C14 4.79 12.21 3 10 3C7.79 3 6 4.79 6 7C6 9.21 7.79 11 10 11ZM18.2837 14.7028C21.0644 15.9561 23 18.752 23 22H21C21 19.564 19.5483 17.4671 17.4628 16.5271L18.2837 14.7028ZM17.5962 3.41321C19.5944 4.23703 21 6.20361 21 8.5C21 11.3702 18.8042 13.7252 16 13.9776V11.9646C17.6967 11.7222 19 10.264 19 8.5C19 7.11935 18.2016 5.92603 17.041 5.35635L17.5962 3.41321Z`,
    send: `M21.7267 2.95694L16.2734 22.0432C16.1225 22.5716 15.7979 22.5956 15.5563 22.1126L11 13L1.9229 9.36919C1.41322 9.16532 1.41953 8.86022 1.95695 8.68108L21.0432 2.31901C21.5716 2.14285 21.8747 2.43866 21.7267 2.95694ZM19.0353 5.09647L6.81221 9.17085L12.4488 11.4255L15.4895 17.5068L19.0353 5.09647Z`,
    list: `M8 4H21V6H8V4ZM3 3.5H6V6.5H3V3.5ZM3 10.5H6V13.5H3V10.5ZM3 17.5H6V20.5H3V17.5ZM8 11H21V13H8V11ZM8 18H21V20H8V18Z`,
    "map-pin": `M12 20.8995L16.9497 15.9497C19.6834 13.2161 19.6834 8.78392 16.9497 6.05025C14.2161 3.31658 9.78392 3.31658 7.05025 6.05025C4.31658 8.78392 4.31658 13.2161 7.05025 15.9497L12 20.8995ZM12 23.7279L5.63604 17.364C2.12132 13.8492 2.12132 8.15076 5.63604 4.63604C9.15076 1.12132 14.8492 1.12132 18.364 4.63604C21.8787 8.15076 21.8787 13.8492 18.364 17.364L12 23.7279ZM12 13C13.1046 13 14 12.1046 14 11C14 9.89543 13.1046 9 12 9C10.8954 9 10 9.89543 10 11C10 12.1046 10.8954 13 12 13ZM12 15C9.79086 15 8 13.2091 8 11C8 8.79086 9.79086 7 12 7C14.2091 7 16 8.79086 16 11C16 13.2091 14.2091 15 12 15Z`,
    rocket: `M4.99958 12.9999C4.99958 7.91198 7.90222 3.5636 11.9996 1.81799C16.0969 3.5636 18.9996 7.91198 18.9996 12.9999C18.9996 13.8229 18.9236 14.6264 18.779 15.4027L20.7194 17.2353C20.8845 17.3913 20.9238 17.6389 20.815 17.8383L18.3196 22.4133C18.1873 22.6557 17.8836 22.7451 17.6412 22.6128C17.5993 22.59 17.5608 22.5612 17.5271 22.5274L15.2925 20.2928C15.1049 20.1053 14.8506 19.9999 14.5854 19.9999H9.41379C9.14857 19.9999 8.89422 20.1053 8.70668 20.2928L6.47209 22.5274C6.27683 22.7227 5.96025 22.7227 5.76498 22.5274C5.73122 22.4937 5.70246 22.4552 5.67959 22.4133L3.18412 17.8383C3.07537 17.6389 3.11464 17.3913 3.27975 17.2353L5.22014 15.4027C5.07551 14.6264 4.99958 13.8229 4.99958 12.9999ZM6.47542 19.6957L7.29247 18.8786C7.85508 18.316 8.61814 17.9999 9.41379 17.9999H14.5854C15.381 17.9999 16.1441 18.316 16.7067 18.8786L17.5237 19.6957L18.5056 17.8955L17.4058 16.8568C16.9117 16.3901 16.6884 15.7045 16.8128 15.0364C16.9366 14.3722 16.9996 13.6911 16.9996 12.9999C16.9996 9.13037 15.0045 5.69965 11.9996 4.04033C8.99462 5.69965 6.99958 9.13037 6.99958 12.9999C6.99958 13.6911 7.06255 14.3722 7.18631 15.0364C7.31078 15.7045 7.08746 16.3901 6.59338 16.8568L5.49353 17.8955L6.47542 19.6957ZM11.9996 12.9999C10.895 12.9999 9.99958 12.1045 9.99958 10.9999C9.99958 9.89537 10.895 8.99994 11.9996 8.99994C13.1041 8.99994 13.9996 9.89537 13.9996 10.9999C13.9996 12.1045 13.1041 12.9999 11.9996 12.9999Z`,
    chart: `M3 12H5V21H3V12ZM19 8H21V21H19V8ZM11 2H13V21H11V2Z`,
    cart: `M4.00488 16V4H2.00488V2H5.00488C5.55717 2 6.00488 2.44772 6.00488 3V15H18.4433L20.4433 7H8.00488V5H21.7241C22.2764 5 22.7241 5.44772 22.7241 6C22.7241 6.08176 22.7141 6.16322 22.6942 6.24254L20.1942 16.2425C20.083 16.6877 19.683 17 19.2241 17H5.00488C4.4526 17 4.00488 16.5523 4.00488 16ZM6.00488 23C4.90031 23 4.00488 22.1046 4.00488 21C4.00488 19.8954 4.90031 19 6.00488 19C7.10945 19 8.00488 19.8954 8.00488 21C8.00488 22.1046 7.10945 23 6.00488 23ZM18.0049 23C16.9003 23 16.0049 22.1046 16.0049 21C16.0049 19.8954 16.9003 19 18.0049 19C19.1095 19 20.0049 19.8954 20.0049 21C20.0049 22.1046 19.1095 23 18.0049 23Z`,
    key: `M12.917 13C12.441 15.8377 9.973 18 7 18C3.68629 18 1 15.3137 1 12C1 8.68629 3.68629 6 7 6C9.973 6 12.441 8.16229 12.917 11H23V13H21V17H19V13H17V17H15V13H12.917ZM7 16C9.20914 16 11 14.2091 11 12C11 9.79086 9.20914 8 7 8C4.79086 8 3 9.79086 3 12C3 14.2091 4.79086 16 7 16Z`,
    window: `M21 3C21.5523 3 22 3.44772 22 4V20C22 20.5523 21.5523 21 21 21H3C2.44772 21 2 20.5523 2 20V4C2 3.44772 2.44772 3 3 3H21ZM20 11H4V19H20V11ZM20 5H4V9H20V5ZM11 6V8H9V6H11ZM7 6V8H5V6H7Z`,
    sparkle: `M14 4.4375C15.3462 4.4375 16.4375 3.34619 16.4375 2H17.5625C17.5625 3.34619 18.6538 4.4375 20 4.4375V5.5625C18.6538 5.5625 17.5625 6.65381 17.5625 8H16.4375C16.4375 6.65381 15.3462 5.5625 14 5.5625V4.4375ZM1 11C4.31371 11 7 8.31371 7 5H9C9 8.31371 11.6863 11 15 11V13C11.6863 13 9 15.6863 9 19H7C7 15.6863 4.31371 13 1 13V11ZM4.87601 12C6.18717 12.7276 7.27243 13.8128 8 15.124 8.72757 13.8128 9.81283 12.7276 11.124 12 9.81283 11.2724 8.72757 10.1872 8 8.87601 7.27243 10.1872 6.18717 11.2724 4.87601 12ZM17.25 14C17.25 15.7949 15.7949 17.25 14 17.25V18.75C15.7949 18.75 17.25 20.2051 17.25 22H18.75C18.75 20.2051 20.2051 18.75 22 18.75V17.25C20.2051 17.25 18.75 15.7949 18.75 14H17.25Z`,
    search: `M18.031 16.6168L22.3137 20.8995L20.8995 22.3137L16.6168 18.031C15.0769 19.263 13.124 20 11 20C6.032 20 2 15.968 2 11C2 6.032 6.032 2 11 2C15.968 2 20 6.032 20 11C20 13.124 19.263 15.0769 18.031 16.6168ZM16.0247 15.8748C17.2475 14.6146 18 12.8956 18 11C18 7.1325 14.8675 4 11 4C7.1325 4 4 7.1325 4 11C4 14.8675 7.1325 18 11 18C12.8956 18 14.6146 17.2475 15.8748 16.0247L16.0247 15.8748Z`,
    webcam: `M11 21V19.9291C7.60771 19.4439 5 16.5265 5 13V8C5 4.13401 8.13401 1 12 1C15.866 1 19 4.13401 19 8V13C19 16.5265 16.3923 19.4439 13 19.9291V21H17V23H7V21H11ZM12 3C9.23858 3 7 5.23858 7 8V13C7 15.7614 9.23858 18 12 18C14.7614 18 17 15.7614 17 13V8C17 5.23858 14.7614 3 12 3ZM12 9C12.5523 9 13 8.55228 13 8C13 7.44772 12.5523 7 12 7C11.4477 7 11 7.44772 11 8C11 8.55228 11.4477 9 12 9ZM12 11C10.3431 11 9 9.65685 9 8C9 6.34315 10.3431 5 12 5C13.6569 5 15 6.34315 15 8C15 9.65685 13.6569 11 12 11Z`,
    screenshot: `M3 3H5V5H3V3ZM7 3H9V5H7V3ZM11 3H13V5H11V3ZM15 3H17V5H15V3ZM19 3H21V5H19V3ZM19 7H21V9H19V7ZM3 19H5V21H3V19ZM3 15H5V17H3V15ZM3 11H5V13H3V11ZM3 7H5V9H3V7ZM10.6667 11L11.7031 9.4453C11.8886 9.1671 12.2008 9 12.5352 9H15.4648C15.7992 9 16.1114 9.1671 16.2969 9.4453L17.3333 11H20C20.5523 11 21 11.4477 21 12V20C21 20.5523 20.5523 21 20 21H8C7.44772 21 7 20.5523 7 20V12C7 11.4477 7.44772 11 8 11H10.6667ZM9 19H19V13H16.263L14.9296 11H13.0704L11.737 13H9V19ZM14 18C12.8954 18 12 17.1046 12 16C12 14.8954 12.8954 14 14 14C15.1046 14 16 14.8954 16 16C16 17.1046 15.1046 18 14 18Z`,
    bookmark: `M5 2H19C19.5523 2 20 2.44772 20 3V22.1433C20 22.4194 19.7761 22.6434 19.5 22.6434C19.4061 22.6434 19.314 22.6168 19.2344 22.5669L12 18.0313L4.76559 22.5669C4.53163 22.7136 4.22306 22.6429 4.07637 22.4089C4.02647 22.3293 4 22.2373 4 22.1433V3C4 2.44772 4.44772 2 5 2ZM18 4H6V19.4324L12 15.6707L18 19.4324V4Z`,
    windy: `M10.5 17H4V15H10.5C12.433 15 14 16.567 14 18.5C14 20.433 12.433 22 10.5 22C8.99957 22 7.71966 21.0559 7.22196 19.7293L9.09513 19.0268C9.30843 19.5954 9.85696 20 10.5 20C11.3284 20 12 19.3284 12 18.5C12 17.6716 11.3284 17 10.5 17ZM5 11H18.5C20.433 11 22 12.567 22 14.5C22 16.433 20.433 18 18.5 18C16.9996 18 15.7197 17.0559 15.222 15.7293L17.0951 15.0268C17.3084 15.5954 17.857 16 18.5 16C19.3284 16 20 15.3284 20 14.5C20 13.6716 19.3284 13 18.5 13H5C3.34315 13 2 11.6569 2 10C2 8.34315 3.34315 7 5 7H13.5C14.3284 7 15 6.32843 15 5.5C15 4.67157 14.3284 4 13.5 4C12.857 4 12.3084 4.40463 12.0951 4.97317L10.222 4.27073C10.7197 2.94414 11.9996 2 13.5 2C15.433 2 17 3.567 17 5.5C17 7.433 15.433 9 13.5 9H5C4.44772 9 4 9.44772 4 10C4 10.5523 4.44772 11 5 11Z`,
    snowflake: `M12.0007 3.29814L14.446 1.66794L15.5554 3.33204L13.0007 5.03517V10.2678L17.5323 7.65149L17.7299 4.58748L19.7257 4.7162L19.5366 7.64899L22.171 8.95159L21.2846 10.7444L18.5323 9.38354L14.001 11.9996L18.5326 14.616L21.2849 13.2551L22.1714 15.0479L19.537 16.3505L19.7261 19.2833L17.7302 19.412L17.5326 16.348L13.0007 13.7315V18.9648L15.5554 20.6679L14.446 22.332L12.0007 20.7018L9.55544 22.332L8.44604 20.6679L11.0007 18.9648V13.7319L6.46884 16.3484L6.27123 19.4124L4.27538 19.2836L4.46452 16.3508L1.83008 15.0483L2.71653 13.2554L5.46884 14.6163L10.001 11.9996L5.46922 9.38319L2.71691 10.7441L1.83046 8.95124L4.4649 7.64864L4.27576 4.71585L6.27161 4.58713L6.46922 7.65113L11.0007 10.2674V5.03517L8.44604 3.33204L9.55544 1.66794L12.0007 3.29814Z`,
    garage: `M19 21H5C4.44772 21 4 20.5523 4 20V11L1 11L11.3273 1.6115C11.7087 1.26475 12.2913 1.26475 12.6727 1.6115L23 11L20 11V20C20 20.5523 19.5523 21 19 21ZM6 19H18V9.15745L12 3.7029L6 9.15745V19ZM8.59117 13.8089C8.52937 13.5486 8.49666 13.277 8.49666 12.9978C8.49666 12.7186 8.52936 12.4471 8.59115 12.1868L7.60001 11.6145L8.59952 9.88333L9.59136 10.456C9.98427 10.0843 10.4633 9.80273 10.9954 9.64436V8.49998H12.9945V9.64436C13.5266 9.80272 14.0056 10.0843 14.3985 10.4559L15.3904 9.88323L16.39 11.6144L15.3987 12.1867C15.4605 12.447 15.4932 12.7186 15.4932 12.9978C15.4932 13.277 15.4605 13.5485 15.3988 13.8088L16.39 14.381L15.3905 16.1122L14.3986 15.5396C14.0057 15.9112 13.5267 16.1928 12.9946 16.3512V17.4956H10.9955V16.3512C10.4634 16.1929 9.98437 15.9114 9.59144 15.5397L8.59957 16.1123L7.60001 14.3811L8.59117 13.8089ZM11.995 14.4971C12.823 14.4971 13.4942 13.8258 13.4942 12.9978C13.4942 12.1698 12.823 11.4985 11.995 11.4985C11.1669 11.4985 10.4957 12.1698 10.4957 12.9978C10.4957 13.8258 11.1669 14.4971 11.995 14.4971Z`,
    sofa: `M9.00065 3C5.68694 3 3.00065 5.68629 3.00065 9V9.35115C1.47959 10.0975 0.633328 11.916 1.2667 13.6578L1.5792 14.5172C1.85802 15.2839 2.00065 16.0935 2.00065 16.9094V19.5C2.00065 20.3284 2.67222 21 3.50065 21H20.5006C21.3291 21 22.0006 20.3284 22.0006 19.5V16.9094C22.0006 16.0935 22.1433 15.2839 22.4221 14.5172L22.7346 13.6578C23.368 11.916 22.5217 10.0975 21.0006 9.35115V9C21.0006 5.68629 18.3144 3 15.0006 3H9.00065ZM19.0006 9.03175C17.3064 9.2618 16.0006 10.7141 16.0006 12.4715L16.0006 14H8.00065V12.4715C8.00065 10.7141 6.69488 9.2618 5.00065 9.03175V9C5.00065 6.79086 6.79151 5 9.00065 5H15.0006C17.2098 5 19.0006 6.79086 19.0006 9V9.03175ZM16.0006 16L16.0006 17H18.0006V12.4715C18.0006 11.6588 18.6595 11 19.4721 11C20.4933 11 21.204 12.0147 20.855 12.9743L20.5425 13.8337C20.184 14.8195 20.0006 15.8604 20.0006 16.9094V19H4.00065V16.9094C4.00065 15.8604 3.81727 14.8195 3.45879 13.8337L3.14629 12.9743C2.79732 12.0147 3.50802 11 4.52917 11C5.34185 11 6.00065 11.6588 6.00065 12.4715V17H8.00065V16H16.0006Z`,
    water: `M12.0049 3.10321L7.05514 8.05295C4.32147 10.7866 4.32147 15.2188 7.05514 17.9524C9.78881 20.6861 14.221 20.6861 16.9546 17.9524C19.6883 15.2188 19.6883 10.7866 16.9546 8.05296L12.0049 3.10321ZM12.0049 0.27478L18.3688 6.63874C21.8836 10.1535 21.8836 15.8519 18.3688 19.3667C14.8541 22.8814 9.15564 22.8814 5.64092 19.3667C2.1262 15.8519 2.1262 10.1535 5.64092 6.63874L12.0049 0.27478ZM13.0049 11.0027H15.5049L11.0049 17.5027V13.0027H8.50488L13.0049 6.5027V11.0027Z`,
    siren: `M4.00001 20V14C4.00001 9.58172 7.58173 6 12 6C16.4183 6 20 9.58172 20 14V20H21V22H3.00001V20H4.00001ZM6.00001 20H18V14C18 10.6863 15.3137 8 12 8C8.6863 8 6.00001 10.6863 6.00001 14V20ZM11 2H13V5H11V2ZM19.7782 4.80761L21.1924 6.22183L19.0711 8.34315L17.6569 6.92893L19.7782 4.80761ZM2.80762 6.22183L4.22183 4.80761L6.34315 6.92893L4.92894 8.34315L2.80762 6.22183ZM7.00001 14C7.00001 11.2386 9.23858 9 12 9V11C10.3432 11 9.00001 12.3431 9.00001 14H7.00001Z`,
    walk: `M7.61713 8.71233L10.8222 6.38373C11.174 6.12735 11.6087 5.98543 12.065 6.0008C13.1764 6.02813 14.1524 6.75668 14.4919 7.82036C14.6782 8.40431 14.8481 8.79836 15.0017 9.0025C15.914 10.2155 17.3655 11 19.0002 11V13C16.8255 13 14.8825 12.0083 13.5986 10.4526L12.901 14.4085L14.9621 16.138L17.1853 22.246L15.3059 22.93L13.266 17.3256L9.87576 14.4808C9.32821 14.0382 9.03139 13.3192 9.16231 12.5767L9.67091 9.6923L8.99407 10.1841L6.86706 13.1116L5.24902 11.9361L7.60016 8.7L7.61713 8.71233ZM13.5002 5.5C12.3956 5.5 11.5002 4.60457 11.5002 3.5C11.5002 2.39543 12.3956 1.5 13.5002 1.5C14.6047 1.5 15.5002 2.39543 15.5002 3.5C15.5002 4.60457 14.6047 5.5 13.5002 5.5ZM10.5286 18.6813L7.31465 22.5116L5.78257 21.226L8.75774 17.6803L9.50426 15.5L11.2954 17L10.5286 18.6813Z`,
    menu: `M3 4H21V6H3V4ZM3 11H21V13H3V11ZM3 18H21V20H3V18Z`,
    plane: `M14 8.94737L22 14V16L14 13.4737V18.8333L17 20.5V22L12.5 21L8 22V20.5L11 18.8333V13.4737L3 16V14L11 8.94737V3.5C11 2.67157 11.6716 2 12.5 2C13.3284 2 14 2.67157 14 3.5V8.94737Z`,
    backspace: `M6.53451 3H20.9993C21.5516 3 21.9993 3.44772 21.9993 4V20C21.9993 20.5523 21.5516 21 20.9993 21H6.53451C6.20015 21 5.88792 20.8329 5.70246 20.5547L0.369122 12.5547C0.145189 12.2188 0.145189 11.7812 0.369122 11.4453L5.70246 3.4453C5.88792 3.1671 6.20015 3 6.53451 3ZM7.06969 5L2.40302 12L7.06969 19H19.9993V5H7.06969ZM12.9993 10.5858L15.8277 7.75736L17.242 9.17157L14.4135 12L17.242 14.8284L15.8277 16.2426L12.9993 13.4142L10.1709 16.2426L8.75668 14.8284L11.5851 12L8.75668 9.17157L10.1709 7.75736L12.9993 10.5858Z`,
    shift: `M13.0001 7.82843V20H11.0001V7.82843L5.63614 13.1924L4.22192 11.7782L12.0001 4L19.7783 11.7782L18.3641 13.1924L13.0001 7.82843Z`,
    steam: `M17.0011 4C19.7625 4 22.0011 6.23858 22.0011 9C22.0011 11.7614 19.7625 14 17.0011 14C16.6966 14 16.3985 13.9728 16.1091 13.9207L13.4577 15.9089C13.4863 16.1018 13.5011 16.2992 13.5011 16.5C13.5011 18.7091 11.7102 20.5 9.50106 20.5C7.29192 20.5 5.50106 18.7091 5.50106 16.5C5.50106 16.3225 5.51262 16.1477 5.53503 15.9764L1.70898 14.4303L2.4582 12.576L6.28509 14.121C7.01383 13.1375 8.183 12.5 9.50106 12.5C9.66379 12.5 9.82424 12.5097 9.98188 12.5286L12.0226 9.4676C12.0084 9.31365 12.0011 9.15768 12.0011 9C12.0011 6.23858 14.2396 4 17.0011 4ZM9.50106 14.5C9.03676 14.5 8.6094 14.6582 8.26998 14.9237L9.87567 15.5728C10.3877 15.7797 10.6351 16.3625 10.4282 16.8746C10.2214 17.3867 9.63853 17.6341 9.12646 17.4272L7.52032 16.7787C7.65592 17.7513 8.49106 18.5 9.50106 18.5C10.6056 18.5 11.5011 17.6046 11.5011 16.5C11.5011 15.3954 10.6056 14.5 9.50106 14.5ZM12.8647 11.8099L11.8821 13.2855C12.1661 13.4963 12.4213 13.7438 12.6405 14.021L14.0009 13.0002C13.5599 12.669 13.1755 12.2665 12.8647 11.8099ZM17.0011 6C15.3442 6 14.0011 7.34315 14.0011 9C14.0011 10.6569 15.3442 12 17.0011 12C18.6579 12 20.0011 10.6569 20.0011 9C20.0011 7.34315 18.6579 6 17.0011 6ZM17.0011 7C18.1056 7 19.0011 7.89543 19.0011 9C19.0011 10.1046 18.1056 11 17.0011 11C15.8965 11 15.0011 10.1046 15.0011 9C15.0011 7.89543 15.8965 7 17.0011 7Z`,
    spotify: `M12.001 2C17.551 2 22.001 6.5 22.001 12C22.001 17.5 17.501 22 12.001 22C6.50098 22 2.00098 17.5 2.00098 12C2.00098 6.5 6.50098 2 12.001 2ZM12.001 4C7.60555 4 4.00098 7.60457 4.00098 12C4.00098 16.3954 7.60555 20 12.001 20C16.3964 20 20.001 16.3954 20.001 12C20.001 7.58572 16.4276 4 12.001 4ZM15.751 16.65C13.401 15.2 10.451 14.8992 6.95014 15.6992C6.60181 15.8008 6.30098 15.55 6.20098 15.25C6.10098 14.8992 6.35098 14.6 6.65098 14.5C10.451 13.6492 13.751 14 16.351 15.6C16.701 15.75 16.7501 16.1492 16.6018 16.45C16.4018 16.7492 16.0518 16.85 15.751 16.65ZM16.7501 13.95C14.051 12.3 9.95098 11.8 6.80098 12.8C6.40181 12.9 5.95098 12.7 5.85098 12.3C5.75098 11.9 5.95098 11.4492 6.35098 11.3492C10.001 10.25 14.501 10.8008 17.601 12.7C17.9018 12.8508 18.051 13.35 17.8018 13.7C17.551 14.05 17.101 14.2 16.7501 13.95ZM6.30098 9.75083C5.80098 9.9 5.30098 9.6 5.15098 9.15C5.00098 8.64917 5.30098 8.15 5.75098 7.99917C9.30098 6.94917 15.151 7.14917 18.8518 9.35C19.301 9.6 19.451 10.2 19.201 10.65C18.9518 11.0008 18.351 11.1492 17.9018 10.9C14.701 9 9.35098 8.8 6.30098 9.75083Z`,
    twitch: `M4.30098 3H21.001V14.7L16.301 19.4H12.401L9.90098 21.8H7.00098V19.4H3.00098V6.2L4.30098 3ZM5.00098 17.4H9.00098V19.8H9.09636L11.5964 17.4H15.4725L19.001 13.8716V5H5.00098V17.4ZM15.001 8H17.001V12.7H15.001V8ZM15.001 8H17.001V12.7H15.001V8ZM10.001 8H12.001V12.7H10.001V8Z`,
    youtube: `M19.6069 6.99482C19.5307 6.69695 19.3152 6.47221 19.0684 6.40288C18.6299 6.28062 16.501 6 12.001 6C7.50098 6 5.37252 6.28073 4.93225 6.40323C4.68776 6.47123 4.4723 6.69593 4.3951 6.99482C4.2863 7.41923 4.00098 9.19595 4.00098 12C4.00098 14.804 4.2863 16.5808 4.3954 17.0064C4.47126 17.3031 4.68676 17.5278 4.93251 17.5968C5.37252 17.7193 7.50098 18 12.001 18C16.501 18 18.6299 17.7194 19.0697 17.5968C19.3142 17.5288 19.5297 17.3041 19.6069 17.0052C19.7157 16.5808 20.001 14.8 20.001 12C20.001 9.2 19.7157 7.41923 19.6069 6.99482ZM21.5442 6.49818C22.001 8.28 22.001 12 22.001 12C22.001 12 22.001 15.72 21.5442 17.5018C21.2897 18.4873 20.547 19.2618 19.6056 19.5236C17.8971 20 12.001 20 12.001 20C12.001 20 6.10837 20 4.39637 19.5236C3.45146 19.2582 2.70879 18.4836 2.45774 17.5018C2.00098 15.72 2.00098 12 2.00098 12C2.00098 12 2.00098 8.28 2.45774 6.49818C2.71227 5.51273 3.45495 4.73818 4.39637 4.47636C6.10837 4 12.001 4 12.001 4C12.001 4 17.8971 4 19.6056 4.47636C20.5505 4.74182 21.2932 5.51636 21.5442 6.49818ZM10.001 15.5V8.5L16.001 12L10.001 15.5Z`,
    external: `M10 6V8H5V19H16V14H18V20C18 20.5523 17.5523 21 17 21H4C3.44772 21 3 20.5523 3 20V7C3 6.44772 3.44772 6 4 6H10ZM21 3V11H19L18.9999 6.413L11.2071 14.2071L9.79289 12.7929L17.5849 5H13V3H21Z`,
    store: `M21 13.2422V20H22V22H2V20H3V13.2422C1.79401 12.435 1 11.0602 1 9.5C1 8.67286 1.22443 7.87621 1.63322 7.19746L4.3453 2.5C4.52393 2.1906 4.85406 2 5.21132 2H18.7887C19.1459 2 19.4761 2.1906 19.6547 2.5L22.3575 7.18172C22.7756 7.87621 23 8.67286 23 9.5C23 11.0602 22.206 12.435 21 13.2422ZM19 13.9725C18.8358 13.9907 18.669 14 18.5 14C17.2409 14 16.0789 13.478 15.25 12.6132C14.4211 13.478 13.2591 14 12 14C10.7409 14 9.5789 13.478 8.75 12.6132C7.9211 13.478 6.75911 14 5.5 14C5.331 14 5.16417 13.9907 5 13.9725V20H19V13.9725ZM5.78865 4L3.35598 8.21321C3.12409 8.59843 3 9.0389 3 9.5C3 10.8807 4.11929 12 5.5 12C6.53096 12 7.44467 11.3703 7.82179 10.4295C8.1574 9.59223 9.3426 9.59223 9.67821 10.4295C10.0553 11.3703 10.969 12 12 12C13.031 12 13.9447 11.3703 14.3218 10.4295C14.6574 9.59223 15.8426 9.59223 16.1782 10.4295C16.5553 11.3703 17.469 12 18.5 12C19.8807 12 21 10.8807 21 9.5C21 9.0389 20.8759 8.59843 20.6347 8.19746L18.2113 4H5.78865Z`,
    "wifi-off": `M12.0001 18C12.7144 18 13.3704 18.2497 13.8856 18.6665L12.0001 21L10.1145 18.6665C10.6297 18.2497 11.2857 18 12.0001 18ZM2.80766 1.39343L20.4853 19.0711L19.0711 20.4853L13.8913 15.3042C13.2967 15.1069 12.6609 15 12.0001 15C10.5719 15 9.26024 15.499 8.22998 16.3322L6.97363 14.7759C8.24961 13.7442 9.84925 13.0969 11.5964 13.01L9.00025 10.414C7.55273 10.8234 6.22651 11.5217 5.0878 12.4426L3.83099 10.8868C4.89946 10.0226 6.10763 9.32438 7.41633 8.83118L5.13168 6.5451C3.98878 7.08913 2.92058 7.76472 1.94666 8.55228L0.689453 6.99674C1.60358 6.25747 2.59156 5.60589 3.64058 5.05479L1.39345 2.80765L2.80766 1.39343ZM14.5004 10.2854L12.2165 8.00243L12 8C15.0947 8 17.9369 9.08141 20.1693 10.8869L18.9123 12.4426C17.6438 11.4167 16.1427 10.6672 14.5004 10.2854ZM12.0001 3.00003C16.2849 3.00003 20.22 4.49719 23.3109 6.99691L22.0534 8.55228C19.3061 6.33062 15.8085 5.00003 12.0001 5.00003C11.122 5.00003 10.2604 5.07077 9.42075 5.20685L7.72455 3.51088C9.09498 3.17702 10.5268 3.00003 12.0001 3.00003Z`,
    "file-zip": `M20 22H4C3.44772 22 3 21.5523 3 21V3C3 2.44772 3.44772 2 4 2H20C20.5523 2 21 2.44772 21 3V21C21 21.5523 20.5523 22 20 22ZM19 20V4H5V20H19ZM14 12V17H10V14H12V12H14ZM12 4H14V6H12V4ZM10 6H12V8H10V6ZM12 8H14V10H12V8ZM10 10H12V12H10V10Z`,
    fullscreen: `M8 3V5H4V9H2V3H8ZM2 21V15H4V19H8V21H2ZM22 21H16V19H20V15H22V21ZM22 9H20V5H16V3H22V9Z`,
    "panel-left": `M21 3C21.5523 3 22 3.44772 22 4V20C22 20.5523 21.5523 21 21 21H3C2.44772 21 2 20.5523 2 20V4C2 3.44772 2.44772 3 3 3H21ZM7 5H4V19H7V5ZM20 5H9V19H20V5Z`,
    "panel-right": `M21 3C21.5523 3 22 3.44772 22 4V20C22 20.5523 21.5523 21 21 21H3C2.44772 21 2 20.5523 2 20V4C2 3.44772 2.44772 3 3 3H21ZM15 5H4V19H15V5ZM20 5H17V19H20V5Z`,
  },
  Qt = Symbol.for(`pv`),
  $t = 0;
Array.isArray;
function G(e, t, r, i, a, o) {
  t ||= {};
  var s,
    c,
    l = t;
  if (`ref` in l && typeof e != `function`)
    for (c in ((l = {}), t)) c == `ref` ? (s = t[c]) : (l[c] = t[c]);
  var u = {
    type: e,
    props: l,
    key: r,
    ref: s,
    __k: null,
    __: null,
    __b: 0,
    __e: null,
    __c: null,
    constructor: Qt,
    __v: --$t,
    __i: -1,
    __u: 0,
  };
  return (
    (a || o) && ((u.__source = a), (u.__self = o)),
    n.vnode && n.vnode(u),
    u
  );
}
var en = Zt;
function K({ name: e, size: t = 24 }) {
  return e?.startsWith(`img:`)
    ? G(`img`, {
        class: `icon-img`,
        src: `/icons/${encodeURIComponent(e.slice(4))}`,
        width: t,
        height: t,
        alt: ``,
      })
    : G(`svg`, {
        class: `icon`,
        viewBox: `0 0 24 24`,
        width: t,
        height: t,
        fill: `currentColor`,
        "aria-hidden": `true`,
        children: G(`path`, { d: en[e ?? ``] ?? en.grid }),
      });
}
function tn(e, t) {
  let n = e;
  for (let e of String(t).split(`.`)) {
    if (n == null) return;
    n = n[e];
  }
  return n;
}
function nn(e, t, n) {
  let r = e;
  for (let e of t.split(`.`)) {
    if (r == null) return;
    r =
      r[
        e.replace(/\{(\w+)(?:\|(\w+))?\}/g, (e, t, r) => {
          let i = String(n[t] ?? ``);
          return r === `lower` ? i.toLowerCase() : i;
        })
      ];
  }
  return r;
}
var rn = (e) => (e == null || e === `` || isNaN(Number(e)) ? null : Number(e));
function an(e, t, n, r) {
  let i = tn(e, t);
  if (n === `true`) return !!i;
  if (n === `false`) return !i;
  if (n === `contains`)
    return String(i ?? ``)
      .toLowerCase()
      .includes(String(r).toLowerCase());
  let a = rn(i),
    o = rn(r);
  return n === `==` || n === `!=`
    ? (a !== null && o !== null
        ? a === o
        : String(i).toLowerCase() === String(r).toLowerCase()) ==
        (n === `==`)
    : a === null || o === null
      ? !1
      : ({ ">": a > o, "<": a < o, ">=": a >= o, "<=": a <= o }[n] ?? !1);
}
function on(e, t, n) {
  let r = (t) => an(e, t.path, t.op, t.value);
  return n === `or` ? t.some(r) : t.every(r);
}
function sn(e, t) {
  return String(e ?? ``).replace(/\{([\w.]+)\}/g, (e, n) => {
    let r = tn(t, n);
    return r == null ? `` : String(r);
  });
}
function cn(e, t = ``, n = 0, r = []) {
  if (e && typeof e == `object` && !Array.isArray(e) && n < 4)
    for (let i of Object.keys(e)) cn(e[i], t ? `${t}.${i}` : i, n + 1, r);
  else t && !Array.isArray(e) && r.push(t);
  return r;
}
var ln = function (e, t, n, r) {
    var i;
    t[0] = 0;
    for (var a = 1; a < t.length; a++) {
      var o = t[a++],
        s = t[a] ? ((t[0] |= o ? 1 : 2), n[t[a++]]) : t[++a];
      o === 3
        ? (r[0] = s)
        : o === 4
          ? (r[1] = Object.assign(r[1] || {}, s))
          : o === 5
            ? ((r[1] = r[1] || {})[t[++a]] = s)
            : o === 6
              ? (r[1][t[++a]] += s + ``)
              : o
                ? ((i = e.apply(s, ln(e, s, n, [``, null]))),
                  r.push(i),
                  s[0] ? (t[0] |= 2) : ((t[a - 2] = 0), (t[a] = i)))
                : r.push(s);
    }
    return r;
  },
  un = new Map();
function dn(e) {
  var t = un.get(this);
  return (
    t || ((t = new Map()), un.set(this, t)),
    (t = ln(
      this,
      t.get(e) ||
        (t.set(
          e,
          (t = (function (e) {
            for (
              var t,
                n,
                r = 1,
                i = ``,
                a = ``,
                o = [0],
                s = function (e) {
                  (r === 1 && (e || (i = i.replace(/^\s*\n\s*|\s*\n\s*$/g, ``)))
                    ? o.push(0, e, i)
                    : r === 3 && (e || i)
                      ? (o.push(3, e, i), (r = 2))
                      : r === 2 && i === `...` && e
                        ? o.push(4, e, 0)
                        : r === 2 && i && !e
                          ? o.push(5, 0, !0, i)
                          : r >= 5 &&
                            ((i || (!e && r === 5)) &&
                              (o.push(r, 0, i, n), (r = 6)),
                            e && (o.push(r, e, 0, n), (r = 6))),
                    (i = ``));
                },
                c = 0;
              c < e.length;
              c++
            ) {
              c && (r === 1 && s(), s(c));
              for (var l = 0; l < e[c].length; l++)
                ((t = e[c][l]),
                  r === 1
                    ? t === `<`
                      ? (s(), (o = [o]), (r = 3))
                      : (i += t)
                    : r === 4
                      ? i === `--` && t === `>`
                        ? ((r = 1), (i = ``))
                        : (i = t + i[0])
                      : a
                        ? t === a
                          ? (a = ``)
                          : (i += t)
                        : t === `"` || t === `'`
                          ? (a = t)
                          : t === `>`
                            ? (s(), (r = 1))
                            : r &&
                              (t === `=`
                                ? ((r = 5), (n = i), (i = ``))
                                : t === `/` && (r < 5 || e[c][l + 1] === `>`)
                                  ? (s(),
                                    r === 3 && (o = o[0]),
                                    (r = o),
                                    (o = o[0]).push(2, 0, r),
                                    (r = 0))
                                  : t === ` ` ||
                                      t === `	` ||
                                      t ===
                                        `
` ||
                                      t === `\r`
                                    ? (s(), (r = 2))
                                    : (i += t)),
                  r === 3 && i === `!--` && ((r = 4), (o = o[0])));
            }
            return (s(), o);
          })(e)),
        ),
        t),
      arguments,
      [],
    )).length > 1
      ? t
      : t[0]
  );
}
var fn = H(`auto`),
  pn = typeof navigator < `u` && /CrKey|Fuchsia/.test(navigator.userAgent),
  mn = {
    azerty: [`azertyuiop`, `qsdfghjklm`, `wxcvbn'`],
    qwerty: [`qwertyuiop`, `asdfghjkl`, `zxcvbnm`],
    qwertz: [`qwertzuiopü`, `asdfghjklöä`, `yxcvbnmß`],
  },
  hn = [`1234567890`, `@#€&*-+=()`, `/:;!?"%_`],
  gn = [`éèêëàâä`, `ùûüôöîïÿ`, `çœæñ`],
  _n = 2e3,
  vn = H(null);
function yn(e) {
  return e === `auto`
    ? U.value.startsWith(`fr`)
      ? `azerty`
      : U.value.startsWith(`de`)
        ? `qwertz`
        : `qwerty`
    : e;
}
function bn(e = {}) {
  return (
    vn.value?.resolve(null),
    new Promise((t) => {
      vn.value = {
        value: e.value ?? ``,
        label: e.label ?? ``,
        multiline: !!e.multiline,
        resolve: t,
      };
    })
  );
}
function xn(e) {
  let t = vn.value;
  ((vn.value = null), t?.resolve(e));
}
function Sn() {
  let e = vn.value,
    [t, n] = I(``),
    [r, i] = I(`abc`),
    [a, o] = I(!1),
    s = R(``);
  s.current = t;
  let c = R(null);
  L(() => {
    c.current?.scrollTo(0, c.current.scrollHeight);
  }, [t]);
  let l = R(void 0);
  L(() => {
    e && (n(e.value), i(`abc`), o(!e.value));
  }, [e]);
  let u = (e) => {
      (n((t) => (t + e).slice(0, _n)), o(!1));
    },
    d = () => n((e) => [...e].slice(0, -1).join(``)),
    f = () => clearTimeout(l.current);
  if (
    (L(() => {
      if (!e) return;
      let t = (t) => {
        if (!(t.ctrlKey || t.metaKey || t.altKey)) {
          if (t.key === `Escape`) xn(null);
          else if (t.key === `Enter` && (!e.multiline || !t.shiftKey))
            xn(s.current);
          else if (t.key === `Enter`)
            u(`
`);
          else if (t.key === `Backspace`) d();
          else if (t.key.length === 1) u(t.key);
          else return;
          (t.preventDefault(), t.stopImmediatePropagation());
        }
      };
      return (
        window.addEventListener(`keydown`, t, !0),
        () => {
          (window.removeEventListener(`keydown`, t, !0), f());
        }
      );
    }, [e]),
    !e)
  )
    return null;
  let p = r === `123` ? hn : r === `accents` ? gn : mn[yn(fn.value)],
    m = a && r !== `123`,
    h = (e) => {
      let t = m ? e.toUpperCase() : e;
      return G(
        `button`,
        { type: `button`, class: `kb-key`, onClick: () => u(t), children: t },
        e,
      );
    },
    g = (e) => {
      (e.currentTarget.setPointerCapture(e.pointerId), d());
      let t = (e) => {
        l.current = setTimeout(() => {
          (d(), t(60));
        }, e);
      };
      t(450);
    };
  return G(`div`, {
    class: `kb`,
    role: `dialog`,
    "aria-modal": `true`,
    "aria-label": e.label || W(`hub.keyboard`),
    "data-noswipe": !0,
    onPointerDown: (e) => e.stopPropagation(),
    children: G(`div`, {
      class: `kb-panel`,
      children: [
        G(`div`, {
          class: `kb-head`,
          children: [
            G(`button`, {
              type: `button`,
              class: `kb-close`,
              "aria-label": W(`editor.close`),
              onClick: () => xn(null),
              children: G(K, { name: `x`, size: 22 }),
            }),
            G(`div`, {
              class: `kb-field`,
              children: [
                e.label && G(`span`, { class: `kb-label`, children: e.label }),
                G(`output`, {
                  ref: c,
                  class: `kb-text`,
                  "aria-live": `polite`,
                  children: [
                    t,
                    G(`span`, { class: `kb-caret`, "aria-hidden": `true` }),
                  ],
                }),
              ],
            }),
            G(`button`, {
              type: `button`,
              class: `kb-done`,
              onClick: () => xn(t),
              children: [
                G(K, { name: `check`, size: 22 }),
                W(`hub.keyboard_done`),
              ],
            }),
          ],
        }),
        G(`div`, {
          class: `kb-keys`,
          children: [
            p.map((e, t) =>
              G(
                `div`,
                {
                  class: `kb-row`,
                  children: [
                    t === p.length - 1 &&
                      r !== `123` &&
                      G(`button`, {
                        type: `button`,
                        class: `kb-key kb-wide${a ? ` on` : ``}`,
                        "aria-label": W(`hub.keyboard_shift`),
                        "aria-pressed": a,
                        onClick: () => o(!a),
                        children: G(K, { name: `shift`, size: 22 }),
                      }),
                    [...e].map(h),
                    t === p.length - 1 &&
                      G(`button`, {
                        type: `button`,
                        class: `kb-key kb-wide`,
                        "aria-label": W(`hub.keyboard_erase`),
                        onPointerDown: g,
                        onPointerUp: f,
                        onPointerCancel: f,
                        onLostPointerCapture: f,
                        onClick: (e) => e.detail === 0 && d(),
                        children: G(K, { name: `backspace`, size: 22 }),
                      }),
                  ],
                },
                `${r}-${t}`,
              ),
            ),
            G(`div`, {
              class: `kb-row`,
              children: [
                G(`button`, {
                  type: `button`,
                  class: `kb-key kb-wide kb-mode`,
                  onClick: () => i(r === `123` ? `abc` : `123`),
                  children: r === `123` ? `ABC` : `?123`,
                }),
                G(`button`, {
                  type: `button`,
                  class: `kb-key kb-wide kb-mode`,
                  onClick: () => i(r === `accents` ? `abc` : `accents`),
                  children: r === `accents` ? `ABC` : `àé`,
                }),
                h(`,`),
                G(`button`, {
                  type: `button`,
                  class: `kb-key kb-space`,
                  "aria-label": W(`hub.keyboard_space`),
                  onClick: () => u(` `),
                }),
                h(`.`),
                e.multiline &&
                  G(`button`, {
                    type: `button`,
                    class: `kb-key kb-wide`,
                    "aria-label": W(`hub.keyboard_new_line`),
                    onClick: () =>
                      u(`
`),
                    children: `↵`,
                  }),
              ],
            }),
          ],
        }),
      ],
    }),
  });
}
function Cn({
  value: e,
  onInput: t,
  label: n,
  placeholder: r,
  multiline: i,
  rows: a = 3,
  disabled: o,
  ...s
}) {
  let c = { ...s, value: e, placeholder: r, disabled: o, "aria-label": n };
  if (!pn) {
    let e = (e) => t(e.currentTarget.value);
    return i
      ? G(`textarea`, { rows: a, ...c, onInput: e })
      : G(`input`, { type: `text`, ...c, onInput: e });
  }
  let l = () => {
      o ||
        bn({ value: e, label: n ?? r, multiline: i }).then(
          (e) => e !== null && t(e),
        );
    },
    u = {
      ...c,
      readOnly: !0,
      inputMode: `none`,
      onClick: l,
      onKeyDown: (e) => e.key === `Enter` && (e.preventDefault(), l()),
    };
  return i
    ? G(`textarea`, { rows: a, ...u })
    : G(`input`, { type: `text`, ...u });
}
var wn = { active: null, locked: !1, follow: !0 };
function Tn(e) {
  return {
    active: (e.auto && !e.locked ? e.previous : e.active) ?? null,
    manual: e.manual,
    locked: e.locked === !0,
    follow: e.version !== 2 || e.follow !== !1,
  };
}
var En = (e) =>
    e
      .trim()
      .toLowerCase()
      .split(/[\\/]/)
      .pop()
      .replace(/\.(exe|app)$/, ``),
  Dn = (e) => `${En(e.app)}:${e.fullscreen === !0}`,
  On = (e) => e.trigger ?? `foreground`;
function kn(e, t, n, r) {
  if (!n.follow || n.locked || r) return n;
  let i = new Set(t.started.map(En)),
    a = e.find((e) => On(e) === `launch` && e.apps.some((e) => i.has(En(e))));
  if (a) return An(n, a.id, t);
  let o = En(t.app),
    s = o ? Dn(t) : void 0;
  if (s === n.dismissed && s !== void 0) return n;
  let c = e.filter((e) => o && e.apps.some((e) => En(e) === o)),
    l = e.find((e) => e.id === n.automatic),
    u = (e) => !!e.anyFullscreen && On(e) !== `manual`,
    d =
      l &&
      (u(l) ||
        (l.apps.length && (On(l) === `foreground` || On(l) === `fullscreen`))),
    f = t.fullscreen === !0 ? c.find((e) => On(e) === `fullscreen`) : void 0,
    p =
      t.fullscreen === !0 && o
        ? e.find((e) => u(e) && !e.exclude?.some((e) => En(e) === o))
        : void 0,
    m =
      (!o && d) ||
      (t.fullscreen === void 0 &&
        l &&
        (u(l) || (On(l) === `fullscreen` && c.includes(l))))
        ? l.id
        : (f ?? c.find((e) => On(e) === `foreground`) ?? p)?.id,
    h = o ? void 0 : n.dismissed;
  return m === n.automatic && h === n.dismissed
    ? n
    : { ...n, automatic: m, dismissed: h };
}
function An(e, t, n) {
  return {
    ...e,
    active: t,
    automatic: void 0,
    dismissed: n?.app ? Dn(n) : void 0,
    manual: !0,
  };
}
function jn(e, t, n) {
  return t.automatic && e.some((e) => e.id === t.automatic)
    ? t.automatic
    : t.active === null && t.manual
      ? null
      : e.some((e) => e.id === t.active)
        ? t.active
        : (n ?? null);
}
var Mn = (e, t) => e.filter((e) => !e.only?.conds?.length || t(e.only)),
  Nn = (e, t) => !!e?.immersive && t !== e.id;
function Pn(e, t, n) {
  let r = n ? t.find((e) => e.id === n) : void 0,
    i = r ? e.filter((e) => r.pages.includes(e.id)) : [];
  return i.length ? i : e;
}
function Fn(e, t, n) {
  let r = t.find((e) => e.id === n),
    i = [r?.defaultPage, ...(r?.pages ?? [])].find((t) =>
      e.some((e) => e.id === t),
    );
  return Math.max(
    0,
    e.findIndex((e) => e.id === i),
  );
}
var In = H(null),
  q = H({}),
  Ln = H([]),
  Rn = H(!1),
  zn = H(null),
  Bn = H(null),
  Vn = H(0),
  Hn = `dashhub.profile`;
function Un() {
  try {
    return Tn(JSON.parse(localStorage.getItem(Hn) ?? `{}`));
  } catch {
    return wn;
  }
}
var Wn = typeof location > `u` ? null : new URLSearchParams(location.search),
  Gn = Wn?.get(`profile`),
  Kn = Wn?.get(`pages`)?.split(`,`) ?? [],
  qn = H(
    Gn
      ? { active: Gn, manual: !0, locked: !0, follow: !1 }
      : typeof localStorage > `u`
        ? wn
        : Un(),
  );
typeof localStorage < `u` &&
  jt(() => {
    let { active: e, manual: t, locked: n, follow: r } = qn.value;
    localStorage.setItem(
      Hn,
      JSON.stringify({
        version: 2,
        active: e,
        manual: t,
        locked: n,
        follow: r,
      }),
    );
  });
var Jn = Et(() =>
    jn(In.value?.profiles ?? [], qn.value, In.value?.defaultProfile),
  ),
  Yn = Et(() => new Set(Ln.value.filter((e) => e.enabled).map((e) => e.id))),
  Xn = Et(() => {
    let e = In.value;
    if (!e) return [];
    if (J.value) return e.pages;
    let t = Yn.value,
      n = e.pages.filter((e) => !e.requires || t.has(e.requires)),
      r = e.pages.filter((e) => Kn.includes(e.id));
    return r.length
      ? r
      : Pn(n.length ? n : e.pages, e.profiles ?? [], Jn.value);
  });
function Zn() {
  Vn.value = Fn(Xn.value, In.value?.profiles ?? [], Jn.value);
}
var J = H(!1),
  Qn = H(null),
  $n = H(null),
  er = H(`control`);
function tr(e, t = {}) {
  J.value || (Qn.value = { component: e, props: t });
}
function nr() {
  Qn.value = null;
}
var rr = Et(
    () => new Map(Ln.value.flatMap((e) => e.actions).map((e) => [e.id, e])),
  ),
  ir = Et(
    () => new Map(Ln.value.flatMap((e) => e.controls).map((e) => [e.id, e])),
  ),
  ar = !1;
async function or(e, t, n) {
  if (ar && e !== `GET`) throw Error(W(`hub.this_screen_can_only_view`));
  let r = await fetch(t, {
    method: e,
    headers: n === void 0 ? void 0 : { "Content-Type": `application/json` },
    body: n === void 0 ? void 0 : JSON.stringify(n),
  });
  if (!r.ok)
    throw Error(
      (await r.text()) || W(`hub.error_status`, { status: r.status }),
    );
  return r.json();
}
var sr = 0;
function cr(e) {
  ((Bn.value = e),
    clearTimeout(sr),
    (sr = window.setTimeout(() => (Bn.value = null), 4e3)));
}
async function lr(e, t) {
  try {
    let n = await or(`POST`, e, t ?? {});
    for (let e of n.client ?? []) e.do === `flow.page` && ur(e.page);
    n.errors?.length && cr(n.errors[0]);
  } catch (e) {
    cr(String(e.message || e));
  }
}
function ur(e) {
  let t = Xn.value;
  if (!t.length) return;
  let n = typeof e == `number` ? e : t.findIndex((t) => t.id === e);
  (e === `next` && (n = (Vn.value + 1) % t.length),
    e === `prev` && (n = (Vn.value - 1 + t.length) % t.length),
    n >= 0 && n < t.length && (Vn.value = n));
}
var dr = new Set();
async function fr() {
  let e = await or(`GET`, `/api/manifest`);
  ((ar = e.access === `view`),
    (er.value = e.access ?? `control`),
    document.documentElement.toggleAttribute(`data-view-only`, ar),
    Yt(
      e.lang,
      Object.assign({}, e.strings, ...e.plugins.map((e) => e.strings ?? {})),
    ),
    (fn.value = e.keyboard ?? `auto`));
  let t = async (e, t) => {
    if (e && !dr.has(e)) {
      if ((dr.add(e), /\.css(\?|$)/.test(e)))
        return void document.head.append(
          Object.assign(document.createElement(`link`), {
            rel: `stylesheet`,
            href: e,
          }),
        );
      try {
        await import(e);
      } catch (n) {
        console.error(`${t}: ${e} failed to load`, n);
      }
    }
  };
  (await Promise.all((e.shared ?? []).map((e) => t(e, `Shared code`))),
    await Promise.all(
      e.plugins.flatMap((e) => [
        t(e.style, `Extension ${e.id}`),
        t(e.script, `Extension ${e.id}`),
      ]),
    ),
    (Ln.value = e.plugins));
}
var pr = (Date.now() - performance.now()) / 1e3,
  mr = () => performance.now() / 1e3 + pr,
  Y = H(`up`),
  hr = H(0),
  gr = 30,
  _r = !1,
  vr = 0;
function yr() {
  (clearTimeout(vr),
    (vr = window.setTimeout(
      () => void br(),
      (Y.value === `sleep` ? gr : 30) * 1e3,
    )));
}
async function br(e = !1) {
  if (
    await fetch(`/api/ping`, {
      cache: `no-store`,
      signal: AbortSignal.timeout(5e3),
    }).then(
      (e) => e.ok,
      () => !1,
    )
  ) {
    if ((Y.value !== `up` || _r) && !Rn.value) return location.reload();
    ((_r = !1), (Y.value = `up`));
  } else
    e || (Y.value === `up` && !_r)
      ? (Y.value = `down`)
      : Y.value === `down` && (Y.value = `sleep`);
  (hr.value++, yr());
}
var xr = yr;
function Sr() {
  ((_r = !0), (Y.value = `up`));
}
function Cr() {
  ((Y.value = `sleep`), yr());
}
var wr = (e) =>
  void (
    e &&
    e !== `none` &&
    new Audio(`/sounds/${e}.wav`).play().catch(() => {})
  );
function Tr(e = !1) {
  let t = new EventSource(`/api/events${location.search}`);
  (e &&
    t.addEventListener(
      `sound`,
      (e) => void new Audio(JSON.parse(e.data).url).play().catch(() => {}),
    ),
    t.addEventListener(
      `time`,
      (e) => (pr = Number(e.data) - performance.now() / 1e3),
    ),
    (t.onopen = () => {
      ((Rn.value = !0), (_r = !1), (Y.value = `up`));
    }),
    (t.onerror = () => {
      ((Rn.value = !1),
        t.readyState === EventSource.CLOSED &&
          setTimeout(() => location.reload(), 5e3));
    }));
  let n = null;
  (t.addEventListener(`build`, (e) => {
    let t = e.data;
    (n !== null && n !== t && location.reload(), (n = t));
  }),
    t.addEventListener(`deck`, (e) => {
      (J.value && In.value) || (In.value = JSON.parse(e.data));
    }),
    t.addEventListener(`state`, (e) => {
      let t = { ...q.value };
      for (let [n, r] of Object.entries(JSON.parse(e.data)))
        r === null ? delete t[n] : (t[n] = r);
      q.value = t;
    }),
    t.addEventListener(`notify`, (e) => (zn.value = JSON.parse(e.data))),
    t.addEventListener(`power`, (e) => {
      JSON.parse(e.data).state === `sleep` && !J.value && Cr();
    }));
  let r = 0;
  t.addEventListener(`manifest`, () => {
    (clearTimeout(r), (r = window.setTimeout(() => void fr(), 250)));
  });
}
function Er(e) {
  return q.value.agents_approvals?.[e];
}
var Dr = {
  answered: `hub.request_answered`,
  expired: `hub.request_expired_back_in_app`,
  disconnected: `hub.app_stopped_waiting`,
  deferred: `hub.request_handed_back_to_app`,
  elsewhere: `agents.answered_in_app`,
};
function Or(e) {
  let [t, n] = I(() => (e ? Math.ceil(e - mr()) : 1 / 0));
  return (
    L(() => {
      if (!e) return;
      let t = () => n(Math.ceil(e - mr()));
      t();
      let r = setInterval(t, 1e3);
      return () => clearInterval(r);
    }, [e]),
    t
  );
}
function kr({ request: e, left: t }) {
  if (!e.expires || !e.since || t === 1 / 0) return null;
  let n = Math.max(1, e.expires - e.since),
    r =
      t <= 0
        ? W(`hub.expired`)
        : t >= 120
          ? W(`hub.n_min_left`, { n: Math.ceil(t / 60) })
          : W(`hub.n_s_left`, { n: t });
  return G(`span`, {
    class: `approval-deadline${t <= 10 ? ` soon` : ``}`,
    role: `timer`,
    "aria-label": r,
    children: [
      G(`span`, {
        class: `approval-deadline-bar`,
        style: { transform: `scaleX(${Math.max(0, Math.min(1, t / n))})` },
      }),
      G(`span`, { class: `approval-deadline-text`, children: r }),
    ],
  });
}
function Ar({ id: e }) {
  let t = Er(e),
    n = t?.kind === `question` || t?.kind === `plan`;
  return G(`div`, {
    class: `sheet-body`,
    children: [
      G(`h2`, {
        class: `sheet-title`,
        children: t ? t.project : W(`hub.permission`),
      }),
      t &&
        G(`p`, {
          class: `sheet-sub`,
          children: W(
            n
              ? `hub.app_is_waiting_for_your_answer`
              : `hub.app_is_asking_for_permission`,
            { app: t.app },
          ),
        }),
      G(Fr, { id: e, expanded: !0 }),
    ],
  });
}
function jr(e, t = !1) {
  return e
    .split(/(`[^`]+`|\*\*[^*]+\*\*|\[[^\]]+\]\(https?:\/\/[^)\s]+\))/g)
    .map((e, n) => {
      if (e.startsWith("`") && e.endsWith("`") && e.length > 1)
        return G(`code`, { children: e.slice(1, -1) }, n);
      if (e.startsWith(`**`) && e.endsWith(`**`) && e.length > 3)
        return G(`strong`, { children: jr(e.slice(2, -2), t) }, n);
      let r = e.match(/^\[([^\]]+)\]\((https?:\/\/[^)\s]+)\)$/);
      return r
        ? t
          ? G(
              `a`,
              {
                href: r[2],
                target: `_blank`,
                rel: `noopener noreferrer`,
                children: r[1],
              },
              n,
            )
          : r[1]
        : e;
    });
}
function Mr({ text: e, links: t }) {
  let n = [],
    r = e.replace(/\r/g, ``).split(`
`);
  for (let e = 0; e < r.length; e++) {
    let i = r[e];
    if (i.startsWith("```")) {
      let t = [];
      for (; ++e < r.length && !r[e].startsWith("```");) t.push(r[e]);
      n.push(
        G(
          `pre`,
          {
            dir: `ltr`,
            children: t.join(`
`),
          },
          e,
        ),
      );
    } else if (/^#{1,6}\s/.test(i))
      n.push(
        G(
          `p`,
          {
            class: `md-h md-h${i.match(/^#+/)[0].length}`,
            children: jr(i.replace(/^#+\s*/, ``), t),
          },
          e,
        ),
      );
    else if (/^\s*([-*+]|\d+[.)])\s/.test(i)) {
      let a = /^\s*\d/.test(i),
        o = [];
      for (; e < r.length && /^\s*([-*+]|\d+[.)])\s/.test(r[e]); e++)
        o.push(
          G(
            `li`,
            { children: jr(r[e].replace(/^\s*([-*+]|\d+[.)])\s+/, ``), t) },
            e,
          ),
        );
      (e--, n.push(G(a ? `ol` : `ul`, { children: o }, e)));
    } else i.trim() && n.push(G(`p`, { children: jr(i, t) }, e));
  }
  return G(`div`, { class: `md`, children: n });
}
function Nr({ request: e, disabled: t, send: n }) {
  let r = e.questions ?? [],
    [i, a] = I({}),
    o = (e) => i[e.question] ?? { labels: [], other: `` },
    s = (e, t) => a({ ...i, [e.question]: t }),
    c = (e, t) => {
      let n = o(e);
      if (!e.multiSelect) return s(e, { labels: [t], other: `` });
      s(e, {
        ...n,
        labels: n.labels.includes(t)
          ? n.labels.filter((e) => e !== t)
          : [...n.labels, t],
      });
    },
    l = r.every((e) => o(e).labels.length || o(e).other.trim());
  return G(`form`, {
    class: `ask-form`,
    onSubmit: (e) => {
      (e.preventDefault(), l && n(`answer`, { answers: i }));
    },
    children: [
      r.map((n, r) =>
        G(
          `fieldset`,
          {
            class: `ask-q`,
            children: [
              G(`legend`, {
                children: [
                  n.header &&
                    G(`span`, { class: `ask-chip`, children: n.header }),
                  G(`span`, { class: `ask-text`, children: n.question }),
                ],
              }),
              n.options.map((i) =>
                G(
                  `label`,
                  {
                    class: `ask-option`,
                    children: [
                      G(`input`, {
                        type: n.multiSelect ? `checkbox` : `radio`,
                        name: `${e.id}-${r}`,
                        disabled: t,
                        checked: o(n).labels.includes(i.label),
                        onChange: () => c(n, i.label),
                      }),
                      G(`span`, {
                        children: [
                          G(`b`, { children: i.label }),
                          i.description &&
                            G(`small`, { children: i.description }),
                        ],
                      }),
                    ],
                  },
                  i.label,
                ),
              ),
              e.other !== !1 &&
                G(`label`, {
                  class: `ask-other`,
                  children: [
                    G(`span`, { children: W(`hub.other_answer`) }),
                    G(Cn, {
                      disabled: t,
                      value: o(n).other,
                      placeholder: W(`hub.type_your_own_answer`),
                      label: n.question,
                      onInput: (e) =>
                        s(n, {
                          labels: n.multiSelect || !e.trim() ? o(n).labels : [],
                          other: e,
                        }),
                    }),
                  ],
                }),
            ],
          },
          n.question,
        ),
      ),
      G(`div`, {
        class: `approval-buttons`,
        children: [
          G(`button`, {
            type: `submit`,
            class: `approve`,
            disabled: t || !l,
            children: W(`hub.send_answer`),
          }),
          e.options.map((e) =>
            G(
              `button`,
              {
                type: `button`,
                disabled: t,
                onClick: () => n(e.id),
                children: e.label,
              },
              e.id,
            ),
          ),
        ],
      }),
    ],
  });
}
function Pr({ request: e, disabled: t, send: n }) {
  let [r, i] = I(!1),
    [a, o] = I(``);
  return G(C, {
    children: [
      G(Mr, { text: e.plan ?? `` }),
      r
        ? G(`form`, {
            class: `ask-form`,
            onSubmit: (e) => {
              (e.preventDefault(), a.trim() && n(`changes`, { message: a }));
            },
            children: [
              G(`label`, {
                class: `ask-other`,
                children: [
                  G(`span`, { children: W(`hub.what_should_change`) }),
                  G(Cn, {
                    multiline: !0,
                    disabled: t,
                    value: a,
                    label: W(`hub.what_should_change`),
                    onInput: o,
                  }),
                ],
              }),
              G(`div`, {
                class: `approval-buttons`,
                children: [
                  G(`button`, {
                    type: `submit`,
                    class: `approve`,
                    disabled: t || !a.trim(),
                    children: W(`hub.send_changes`),
                  }),
                  G(`button`, {
                    type: `button`,
                    disabled: t,
                    onClick: () => i(!1),
                    children: W(`hub.back`),
                  }),
                ],
              }),
            ],
          })
        : G(`div`, {
            class: `approval-buttons`,
            children: e.options.map((e) =>
              G(
                `button`,
                {
                  type: `button`,
                  class: e.id === `accept` ? `approve` : void 0,
                  disabled: t,
                  onClick: () => (e.id === `changes` ? i(!0) : n(e.id)),
                  children: e.label,
                },
                e.id,
              ),
            ),
          }),
    ],
  });
}
function Fr({ id: e, expanded: t = !1 }) {
  let n = Er(e),
    [r, i] = I(!1),
    a = Or(n?.expires);
  if (!n) {
    let t = q.value.agents_resolved?.[e];
    return G(`span`, {
      class: `approval-ended`,
      role: `status`,
      children: t
        ? W(Dr[t.state], { app: t.app })
        : W(`hub.this_request_is_no_longer_waiting`),
    });
  }
  let o = er.value === `view` || n.redacted,
    s = r || J.value || !Rn.value || a <= 0,
    c = n.kind === `question` || n.kind === `plan`,
    l = n.cwd ? `${n.cwd}\n${n.detail}` : n.detail,
    u =
      c ||
      l.length > 200 ||
      l.split(`
`).length > 7,
    d = c
      ? []
      : n.options.filter(
          (e) =>
            t || (!e.scope && e.id !== `defer` && (e.id !== `allow` || !u)),
        ),
    f = !t && !o && (u || d.length < n.options.length);
  async function p(t, r = {}) {
    if (!s) {
      i(!0);
      try {
        (await or(`POST`, `/p/agents/decide`, { id: e, choice: t, ...r }),
          zn.value?.approval_id === e && (zn.value = null),
          t === `defer` &&
            cr(W(`hub.answer_the_request_in_app`, { app: n?.app })));
      } catch (e) {
        cr(e.message);
      } finally {
        i(!1);
      }
    }
  }
  return G(`div`, {
    class: `approval-controls${t ? ` approval-expanded` : ``}`,
    "data-noswipe": !0,
    onPointerDown: (e) => e.stopPropagation(),
    children: [
      G(`span`, { class: `approval-tool`, children: n.tool }),
      G(kr, { request: n, left: a }),
      o
        ? G(`p`, {
            class: `approval-ask`,
            children: W(`hub.this_screen_can_only_view_answer`, { app: n.app }),
          })
        : t && n.kind === `question`
          ? G(Nr, { request: n, disabled: s, send: p })
          : t && n.kind === `plan`
            ? G(Pr, { request: n, disabled: s, send: p })
            : G(C, {
                children: [
                  c
                    ? n.detail &&
                      G(`p`, { class: `approval-ask`, children: n.detail })
                    : (t || !u) &&
                      G(`pre`, {
                        class: `approval-detail`,
                        dir: `ltr`,
                        children: l,
                      }),
                  G(`div`, {
                    class: `approval-buttons`,
                    children: [
                      d.map((e) =>
                        G(
                          `div`,
                          {
                            class: e.scope ? `approval-rule` : void 0,
                            children: [
                              e.scope &&
                                G(`code`, { dir: `ltr`, children: e.scope }),
                              G(`button`, {
                                type: `button`,
                                class: e.id === `allow` ? `approve` : void 0,
                                disabled: s,
                                onClick: () => p(e.id),
                                children: e.label,
                              }),
                            ],
                          },
                          e.id,
                        ),
                      ),
                      f &&
                        G(`button`, {
                          type: `button`,
                          class: c ? `approve` : void 0,
                          disabled: J.value,
                          onClick: () => {
                            (zn.value?.approval_id === e && (zn.value = null),
                              tr(Ar, { id: e }));
                          },
                          children: W(
                            c
                              ? n.kind === `plan`
                                ? `hub.read_the_plan`
                                : `hub.answer`
                              : `hub.details_and_options`,
                          ),
                        }),
                    ],
                  }),
                ],
              }),
    ],
  });
}
var Ir = H(null),
  Lr = 9;
function Rr(e = {}) {
  Ir.value?.resolve(null);
  let t = Math.max(0, Math.min(6, Math.floor(e.decimals ?? 0)));
  return new Promise((n) => {
    Ir.value = {
      value:
        e.value == null || !Number.isFinite(e.value)
          ? ``
          : String(+e.value.toFixed(t)),
      label: e.label ?? ``,
      unit: e.unit ?? ``,
      min: e.min,
      max: e.max,
      decimals: t,
      resolve: n,
    };
  });
}
function zr(e) {
  let t = Ir.value;
  ((Ir.value = null), t?.resolve(e));
}
function Br() {
  let e = Ir.value,
    [t, n] = I(``),
    [r, i] = I(!0),
    a = R({ text: t, fresh: r });
  a.current = { text: t, fresh: r };
  let o = R(void 0);
  L(() => {
    e && (n(e.value), i(!0));
  }, [e]);
  let s = e?.min != null && e.min < 0,
    c = t === `` || t === `-` || t === `.` ? null : Number(t),
    l =
      c != null &&
      Number.isFinite(c) &&
      (e?.min == null || c >= e.min) &&
      (e?.max == null || c <= e.max),
    u = (t) => {
      if (!e) return;
      let r = a.current.fresh ? `` : a.current.text;
      if ((i(!1), t === `-`))
        return n(r.startsWith(`-`) ? r.slice(1) : `-${r}`);
      if (t === `.`) return e.decimals && !r.includes(`.`) && n(`${r || `0`}.`);
      let [, o = ``] = r.split(`.`);
      r.replace(/\D/g, ``).length >= Lr ||
        (r.includes(`.`) && o.length >= e.decimals) ||
        n(r === `0` ? t : r === `-0` ? `-${t}` : r + t);
    },
    d = () => {
      (i(!1), n((e) => e.slice(0, -1)));
    },
    f = () => {
      let { text: t } = a.current,
        n = Number(t);
      t &&
        Number.isFinite(n) &&
        (e?.min == null || n >= e.min) &&
        (e?.max == null || n <= e.max) &&
        zr(n);
    },
    p = () => clearTimeout(o.current);
  if (
    (L(() => {
      if (!e) return;
      let t = (e) => {
        if (!(e.ctrlKey || e.metaKey || e.altKey)) {
          if (e.key === `Escape`) zr(null);
          else if (e.key === `Enter`) f();
          else if (e.key === `Backspace`) d();
          else if (/^\d$/.test(e.key)) u(e.key);
          else if (e.key === `.` || e.key === `,`) u(`.`);
          else if (e.key === `-` && s) u(`-`);
          else return;
          (e.preventDefault(), e.stopImmediatePropagation());
        }
      };
      return (
        window.addEventListener(`keydown`, t, !0),
        () => {
          (window.removeEventListener(`keydown`, t, !0), p());
        }
      );
    }, [e, s]),
    !e)
  )
    return null;
  let m = (e) => {
      (e.currentTarget.setPointerCapture(e.pointerId), d());
      let t = (e) => {
        o.current = setTimeout(() => {
          (d(), t(70));
        }, e);
      };
      t(450);
    },
    h = (e) => e.toLocaleString(U.value),
    g =
      e.min != null && e.max != null
        ? W(`hub.numpad_range`, { min: h(e.min), max: h(e.max) })
        : e.min == null
          ? e.max == null
            ? ``
            : W(`hub.numpad_max`, { max: h(e.max) })
          : W(`hub.numpad_min`, { min: h(e.min) }),
    _ = e.decimals ? `.` : s ? `-` : null,
    v = (e) =>
      G(
        `button`,
        {
          type: `button`,
          class: `np-key`,
          onClick: () => u(e),
          children: e === `-` ? `±` : e,
        },
        e,
      );
  return G(`div`, {
    class: `kb np`,
    role: `dialog`,
    "aria-modal": `true`,
    "aria-label": e.label || W(`hub.numpad`),
    "data-noswipe": !0,
    onPointerDown: (e) => e.stopPropagation(),
    children: G(`div`, {
      class: `np-panel`,
      children: [
        G(`div`, {
          class: `np-side`,
          children: [
            G(`div`, {
              class: `np-top`,
              children: [
                G(`span`, { class: `np-label`, children: e.label }),
                G(`button`, {
                  type: `button`,
                  class: `kb-close`,
                  "aria-label": W(`editor.close`),
                  onClick: () => zr(null),
                  children: G(K, { name: `x`, size: 22 }),
                }),
              ],
            }),
            G(`output`, {
              class: `np-value${r && t ? ` fresh` : ``}`,
              "aria-live": `polite`,
              children: [
                G(`span`, { class: `np-digits`, children: t || `0` }),
                e.unit && G(`span`, { class: `np-unit`, children: e.unit }),
              ],
            }),
            G(`span`, {
              class: `np-range${c != null && !l ? ` bad` : ``}`,
              children: g,
            }),
            G(`button`, {
              type: `button`,
              class: `kb-done np-done`,
              disabled: !l,
              onClick: f,
              children: [
                G(K, { name: `check`, size: 24 }),
                W(`hub.keyboard_done`),
              ],
            }),
          ],
        }),
        G(`div`, {
          class: `np-keys`,
          children: [
            [`1`, `2`, `3`, `4`, `5`, `6`, `7`, `8`, `9`].map(v),
            _ ? v(_) : G(`span`, {}),
            v(`0`),
            G(`button`, {
              type: `button`,
              class: `np-key np-erase`,
              "aria-label": W(`hub.keyboard_erase`),
              onPointerDown: m,
              onPointerUp: p,
              onPointerCancel: p,
              onLostPointerCapture: p,
              onClick: (e) => e.detail === 0 && d(),
              children: G(K, { name: `backspace`, size: 26 }),
            }),
          ],
        }),
      ],
    }),
  });
}
var Vr = [`cpu`, `ram`, `gpu`],
  Hr = {
    cpu: `cpu`,
    ram: `memory`,
    gpu: `monitor`,
    vram: `layers`,
    disk: `disk`,
    battery: `battery`,
  },
  Ur = 20,
  Wr = (e) => {
    let t = e.indexOf(`:`);
    return t < 0 ? [e, ``] : [e.slice(0, t), e.slice(t + 1)];
  },
  Gr = (e, t, n, r, i = t) => ({
    key: e,
    name: t,
    label: i,
    icon: n,
    level: r,
    high: (r ?? 0) >= 85,
    off: !1,
  });
function Kr(e) {
  let t = e.system ?? {},
    n = t.gpus?.length ? t.gpus : [{ gpu: t.gpu, vram: t.vram }],
    r = t.disks?.length ? t.disks : [{ name: ``, percent: t.disk, system: !0 }],
    i = [
      Gr(`cpu`, `CPU`, `cpu`, t.cpu, W(`hub.cpu`)),
      Gr(`ram`, `RAM`, `memory`, t.ram, W(`hub.memory`)),
    ];
  n.forEach((e, t) => {
    let r = n.length > 1 ? ` ${t + 1}` : ``,
      a = t ? `:${t + 1}` : ``,
      o = e.name ? `, ${e.name}` : ``;
    (i.push(
      Gr(`gpu${a}`, `GPU${r}`, `monitor`, e.gpu, `${W(`hub.gpu`)}${r}${o}`),
    ),
      i.push(
        Gr(
          `vram${a}`,
          `VRAM${r}`,
          `layers`,
          e.vram,
          `${W(`hub.video_memory`)}${r}${o}`,
        ),
      ));
  });
  for (let e of r) {
    let t = r.length > 1 ? e.name : W(`hub.disk`);
    i.push(
      Gr(
        e.system ? `disk` : `disk:${e.name}`,
        t,
        `disk`,
        e.percent,
        e.system ? W(`hub.system_disk`) : `${W(`hub.disk`)} ${e.name}`,
      ),
    );
  }
  for (let t of e.battery?.list ?? []) i.push(qr(t));
  return i;
}
function qr(e, t = `battery:${e.name}`) {
  let n = e.level <= Ur && !e.charging && !e.offline,
    r = e.charging ? `battery-charging` : n ? `battery-low` : `battery`;
  return {
    key: t,
    name: e.name,
    label: `${W(`hub.battery`)}, ${e.name}`,
    icon: e.charging ? `battery-charging` : e.icon || `battery`,
    glyph: r,
    level: e.level,
    high: n,
    off: !!e.offline,
  };
}
function Jr(e) {
  let [t, n] = Wr(e),
    r =
      n ||
      (t === `battery`
        ? W(`hub.battery`)
        : t === `disk`
          ? W(`hub.disk`)
          : t.toUpperCase());
  return {
    key: e,
    name: r,
    label: r,
    icon: Hr[t] ?? `grid`,
    level: void 0,
    high: !1,
    off: !0,
  };
}
function Yr(e, t, n) {
  let r = Kr(e),
    i = e.battery?.list ?? [];
  return t.flatMap((e) => {
    if (e === `battery`) {
      let t = n
        ? i.find((e) => String(e.name).toLowerCase() === n.trim().toLowerCase())
        : i[0];
      return t ? [qr(t, e)] : [];
    }
    return [r.find((t) => t.key === e) ?? Jr(e)];
  });
}
function Xr(e, t) {
  let n = Kr(e);
  return [...n, ...t.filter((e) => !n.some((t) => t.key === e)).map(Jr)].map(
    (e) => [e.key, e.label],
  );
}
var Zr = [
  [`Europe/Paris`, `hub.city_paris`],
  [`Europe/London`, `hub.city_london`],
  [`America/New_York`, `hub.city_new_york`],
  [`America/Toronto`, `hub.city_montreal`],
  [`America/Los_Angeles`, `hub.city_los_angeles`],
  [`America/Sao_Paulo`, `hub.city_sao_paulo`],
  [`Africa/Casablanca`, `hub.city_casablanca`],
  [`Asia/Dubai`, `hub.city_dubai`],
  [`Indian/Reunion`, `hub.city_reunion`],
  [`Asia/Kolkata`, `hub.city_mumbai`],
  [`Asia/Shanghai`, `hub.city_beijing`],
  [`Asia/Tokyo`, `hub.city_tokyo`],
  [`Australia/Sydney`, `hub.city_sydney`],
  [`UTC`, `hub.city_utc`],
];
function Qr(e) {
  if (e && typeof e == `string`)
    try {
      return (new Intl.DateTimeFormat(`en-US`, { timeZone: e }), e);
    } catch {
      return;
    }
}
var $r = new Map();
function ei(e, t) {
  let n = t ?? ``,
    r = $r.get(n);
  r ||
    ((r = new Intl.DateTimeFormat(`en-US`, {
      timeZone: t,
      hourCycle: `h23`,
      year: `numeric`,
      month: `numeric`,
      day: `numeric`,
      hour: `numeric`,
      minute: `numeric`,
      second: `numeric`,
    })),
    $r.set(n, r));
  let i = {};
  for (let t of r.formatToParts(e)) i[t.type] = Number(t.value);
  let a = i.hour % 24;
  return {
    h: a,
    m: i.minute,
    s: i.second,
    minutes: Date.UTC(i.year, i.month - 1, i.day, a, i.minute) / 6e4,
  };
}
var ti = [
    `minuit`,
    `une`,
    `deux`,
    `trois`,
    `quatre`,
    `cinq`,
    `six`,
    `sept`,
    `huit`,
    `neuf`,
    `dix`,
    `onze`,
    `midi`,
  ],
  ni = [
    `midnight`,
    `one`,
    `two`,
    `three`,
    `four`,
    `five`,
    `six`,
    `seven`,
    `eight`,
    `nine`,
    `ten`,
    `eleven`,
    `noon`,
  ];
function ri(e, t, n) {
  let r = Math.round(t / 5) * 5,
    i = r > 30,
    a = (e + +!!i) % 24,
    o = i ? 60 - r : r,
    s = a === 0 ? 0 : a === 12 ? 12 : a % 12;
  if (n === `fr`) {
    let e =
        s === 0 || s === 12
          ? ti[s]
          : `${ti[s]} ${s === 1 ? `heure` : `heures`}`,
      t = i
        ? [
            ``,
            `moins cinq`,
            `moins dix`,
            `moins le quart`,
            `moins vingt`,
            `moins vingt-cinq`,
          ][o / 5]
        : [
            ``,
            `cinq`,
            `dix`,
            `et quart`,
            `vingt`,
            `vingt-cinq`,
            s === 0 || s === 12 ? `et demi` : `et demie`,
          ][o / 5];
    return [`Il est`, t ? `${e} ${t}` : e];
  }
  let c = ni[s];
  return o
    ? [
        `It's`,
        `${[``, `five`, `ten`, `quarter`, `twenty`, `twenty-five`, `half`][o / 5]} ${i ? `to` : `past`} ${c}`,
      ]
    : [`It's`, s === 0 || s === 12 ? c : `${c} o'clock`];
}
var ii = new Map(),
  ai = H(0);
function oi(e) {
  return (t) => {
    let [n] = Pe((e) =>
      console.error(`DashHub: the ${t.w.type} widget failed`, e),
    );
    return n
      ? x(
          `div`,
          { class: `missing` },
          x(K, { name: `alert`, size: 22 }),
          x(`span`, null, W(`editor.widget_failed`)),
        )
      : x(e, t);
  };
}
function X(e, t) {
  (ii.set(e, oi(t)), ai.value++);
}
var si = new Map();
function ci(e, t) {
  si.set(e, t);
}
function li(e) {
  let t = e.open && si.get(e.open.plugin);
  return (
    e.page && (nr(), ur(e.page)),
    t && t(e.open.params),
    e.tap && lr(`/api/tap/${encodeURIComponent(String(e.id))}`),
    !!(t || e.page || e.tap)
  );
}
function ui(e) {
  return (ai.value, ii.get(e));
}
var Z = (e, t, n = {}) => ({ key: e, label: t, kind: `text`, ...n }),
  di = (e, t, n) => ({ key: e, label: t, kind: `bool`, default: n }),
  Q = (e, t, n, r) => ({
    key: e,
    label: t,
    kind: `select`,
    choices: n,
    default: r,
  }),
  fi = (e, t, n, r) => ({
    key: e,
    label: t,
    kind: `variant`,
    choices: n,
    default: r,
  }),
  pi = {
    key: `bg`,
    get label() {
      return W(`editor.background_color`);
    },
    kind: `bgcolor`,
  },
  mi = { s: 0.85, m: 1, l: 1.2, xl: 1.45 },
  hi = {
    key: `textSize`,
    get label() {
      return W(`hub.text_size`);
    },
    kind: `select`,
    default: `m`,
    get choices() {
      return [
        [`s`, W(`hub.small_2`)],
        [`m`, W(`hub.normal`)],
        [`l`, W(`hub.large_2`)],
        [`xl`, W(`hub.extra_large`)],
      ];
    },
  },
  gi = {
    key: `showWhen`,
    get label() {
      return W(`hub.show_only_if`);
    },
    kind: `condition`,
  },
  _i = [
    {
      type: `button`,
      label: `hub.empty_button`,
      icon: `app`,
      w: 2,
      h: 2,
      fields: [
        {
          key: `labels`,
          label: `hub.text`,
          kind: `labels`,
          help: `hub.you_can_add_a_variable_for`,
        },
        di(`showLabel`, `hub.show_text`, !0),
        { key: `icon`, label: `editor.icon`, kind: `icon` },
        { key: `iconOn`, label: `hub.icon_when_on`, kind: `icon` },
        Q(
          `iconSize`,
          `hub.icon_size`,
          [
            [`s`, `hub.small`],
            [`m`, `hub.medium`],
            [`l`, `hub.large`],
            [`fill`, `hub.image_fills_the_key`],
          ],
          `m`,
        ),
        {
          key: `bgOn`,
          label: `hub.background_color_when_on`,
          kind: `bgcolor`,
          source: `on`,
        },
        { key: `actions`, label: `hub.on_tap`, kind: `actions` },
        { key: `holdActions`, label: `hub.on_long_press`, kind: `actions` },
        {
          key: `holdTime`,
          label: `hub.long_press_duration`,
          kind: `range`,
          default: 0.6,
          min: 0.3,
          max: 3,
          step: 0.1,
          plus: `s`,
          help: `hub.how_long_to_keep_your_finger`,
        },
        { key: `doubleActions`, label: `hub.on_double_tap`, kind: `actions` },
        { key: `rules`, label: `hub.states`, kind: `rules` },
        di(`cycle`, `hub.next_state_on_each_tap`, !1),
      ],
    },
    {
      type: `slider`,
      label: `editor.slider`,
      icon: `sliders`,
      w: 2,
      h: 6,
      fields: [
        { key: `control`, label: `hub.setting`, kind: `control` },
        Z(`label`, `hub.text`),
        { key: `icon`, label: `editor.icon`, kind: `icon` },
        fi(
          `design`,
          `hub.style`,
          [
            [`fill`, `hub.fill_the_tile_fills_up`],
            [`glass`, `hub.glass_graduated_rail_and_value_bubble`],
            [`rail`, `hub.thin_rail_a_line_and_a`],
            [`seg`, `hub.segments_level_bars`],
          ],
          `fill`,
        ),
        Q(
          `direction`,
          `hub.direction`,
          [
            [`auto`, `hub.based_on_tile_shape`],
            [`v`, `hub.vertical`],
            [`h`, `hub.horizontal`],
          ],
          `auto`,
        ),
        di(`showValue`, `hub.show_percentage`, !0),
      ],
    },
    {
      type: `clock`,
      label: `hub.clock`,
      icon: `clock`,
      w: 4,
      h: 2,
      fields: [
        fi(
          `design`,
          `hub.style`,
          [
            [`digital`, `hub.clock_digital`],
            [`analog`, `hub.clock_analog`],
            [`hour`, `hub.clock_hour`],
            [`words`, `hub.clock_words`],
            [`binary`, `hub.clock_binary`],
          ],
          `digital`,
        ),
        Q(`zone`, `hub.time_zone`, [[``, `hub.local_time`], ...Zr], ``),
        Z(`label`, `hub.place_name`, { help: `hub.place_name_help` }),
        di(`seconds`, `hub.show_seconds`, !1),
        di(`date`, `hub.show_date`, !0),
        Q(
          `hours`,
          `hub.format`,
          [
            [`24`, `hub.24_hour`],
            [`12`, `hub.12_hour`],
          ],
          `24`,
        ),
      ],
    },
    {
      type: `worldclock`,
      label: `hub.world_clock`,
      icon: `globe`,
      w: 4,
      h: 4,
      fields: [
        {
          key: `zones`,
          label: `hub.cities`,
          kind: `multi`,
          choices: Zr,
          default: [`Europe/London`, `America/New_York`, `Asia/Tokyo`],
        },
        Q(
          `hours`,
          `hub.format`,
          [
            [`24`, `hub.24_hour`],
            [`12`, `hub.12_hour`],
          ],
          `24`,
        ),
      ],
    },
    {
      type: `timer`,
      label: `hub.timer`,
      icon: `clock`,
      w: 4,
      h: 2,
      fields: [
        Z(`label`, `hub.title`),
        Q(
          `mode`,
          `hub.mode`,
          [
            [`down`, `hub.countdown`],
            [`up`, `hub.stopwatch`],
          ],
          `down`,
        ),
        {
          key: `minutes`,
          label: `hub.duration_in_minutes`,
          kind: `number`,
          default: 5,
          help: `hub.timer_hold_help`,
        },
        {
          key: `startSound`,
          label: `hub.sound_at_the_start`,
          kind: `sound`,
          default: ``,
        },
        {
          key: `sound`,
          label: `hub.sound_at_the_end`,
          kind: `sound`,
          default: ``,
        },
        {
          key: `soundWhere`,
          label: `hub.sound_plays_on`,
          kind: `remote`,
          url: `/api/admin/speakers`,
          default: `screens`,
        },
      ],
    },
    {
      type: `pomodoro`,
      label: `hub.pomodoro`,
      icon: `timer`,
      w: 4,
      h: 2,
      fields: [
        {
          key: `work`,
          label: `hub.focus_length`,
          kind: `number`,
          default: 25,
          help: `hub.pomodoro_hold_help`,
        },
        { key: `rest`, label: `hub.break_length`, kind: `number`, default: 5 },
        {
          key: `long`,
          label: `hub.long_break_length`,
          kind: `number`,
          default: 15,
        },
        {
          key: `rounds`,
          label: `hub.rounds_before_a_long_break`,
          kind: `number`,
          default: 4,
        },
        {
          key: `sound`,
          label: `hub.sound_at_each_switch`,
          kind: `sound`,
          default: `chime`,
        },
      ],
    },
    {
      type: `value`,
      label: `editor.value_2`,
      icon: `type`,
      w: 2,
      h: 2,
      fields: [
        Z(`label`, `hub.title`),
        { key: `icon`, label: `editor.icon`, kind: `icon` },
        Z(`text`, `hub.text`, {
          default: `{system.cpu} %`,
          help: `hub.put_a_variable_in_curly_braces`,
        }),
        di(`fit`, `hub.fit_the_text_to_the_tile`, !0),
      ],
    },
    {
      type: `gauge`,
      label: `hub.gauge`,
      icon: `battery`,
      w: 4,
      h: 2,
      fields: [
        Z(`label`, `hub.title`),
        {
          key: `path`,
          label: `hub.variable`,
          kind: `path`,
          default: `system.cpu`,
        },
        {
          key: `max`,
          label: `hub.maximum_value`,
          kind: `number`,
          default: 100,
        },
        Z(`unit`, `hub.unit`, { default: `%` }),
        {
          key: `alert`,
          label: `hub.turn_red_at_of_maximum`,
          kind: `number`,
          default: 85,
        },
      ],
    },
    {
      type: `graph`,
      label: `hub.graph`,
      icon: `sliders`,
      w: 4,
      h: 2,
      fields: [
        Z(`label`, `hub.title`),
        {
          key: `path`,
          label: `hub.tracked_variable`,
          kind: `path`,
          default: `system.cpu`,
        },
        {
          key: `max`,
          label: `hub.maximum_value`,
          kind: `number`,
          default: 100,
        },
        Z(`unit`, `hub.unit`, { default: `%` }),
      ],
    },
    {
      type: `rings`,
      label: `hub.ring_gauges`,
      icon: `cpu`,
      w: 4,
      h: 2,
      fields: [
        {
          key: `metrics`,
          label: `hub.metrics_shown`,
          kind: `multi`,
          default: Vr,
          choicesFrom: Xr,
          help: `hub.each_graphics_card_each_disk_and`,
        },
        fi(
          `design`,
          `hub.layout`,
          [
            [`ring`, `hub.compact_ring`],
            [`card`, `hub.card_title_large_ring_and_number`],
          ],
          `ring`,
        ),
      ],
    },
    {
      type: `text`,
      label: `hub.text`,
      icon: `type`,
      w: 4,
      h: 2,
      fields: [
        Z(`text`, `hub.text`, {
          kind: `textarea`,
          help: `hub.a_note_a_title_or_variables`,
        }),
        Q(
          `size`,
          `hub.size`,
          [
            [`s`, `hub.small_2`],
            [`m`, `hub.medium_2`],
            [`l`, `hub.large_2`],
          ],
          `m`,
        ),
        Q(
          `align`,
          `hub.alignment`,
          [
            [`left`, `hub.left`],
            [`center`, `hub.centered`],
          ],
          `left`,
        ),
      ],
    },
    {
      type: `web`,
      label: `hub.web_page`,
      icon: `globe`,
      w: 6,
      h: 4,
      fields: [
        Z(`url`, `hub.web_address`, { help: `hub.web_address_help` }),
        {
          key: `zoom`,
          label: `hub.zoom_percent`,
          kind: `number`,
          default: 100,
        },
        {
          key: `reload`,
          label: `hub.reload_every_minutes`,
          kind: `number`,
          default: 0,
          help: `hub.reload_help`,
        },
        di(`interactive`, `hub.touch_the_page`, !0),
      ],
    },
  ],
  vi = (e) => ({
    ...e,
    label: W(e.label),
    ...(e.help && { help: W(e.help) }),
    ...(e.choices && { choices: e.choices.map(([e, t]) => [e, W(t)]) }),
  });
function yi() {
  return [
    ..._i.map((e) => ({ ...e, label: W(e.label), fields: e.fields.map(vi) })),
    ...Ln.value.flatMap((e) => e.widgets),
  ];
}
var bi = dn.bind(x);
window.DashHub = {
  h: x,
  html: bi,
  hooks: pe,
  effect: jt,
  Icon: K,
  Approval: Fr,
  registerWidget: X,
  state: q,
  deck: In,
  editing: J,
  ambient: $n,
  resolve: tn,
  render: sn,
  test: an,
  lookup: nn,
  t: W,
  locale: Xt,
  now: mr,
  run: (e, t, n = {}) => lr(`/api/do/${e.id}`, { do: t, ...n }),
  openSheet: tr,
  closeSheet: nr,
  keyboard: bn,
  TextField: Cn,
  numpad: Rr,
  sound: wr,
  registerOpener: ci,
  openNotification: li,
};
var xi = [
    `auto`,
    `top`,
    `middle`,
    `bottom`,
    `top-left`,
    `top-right`,
    `bottom-left`,
    `bottom-right`,
  ],
  Si = { s: 0.8, m: 1, l: 1.3, xl: 1.7 };
function Ci(e, t) {
  return (
    e.labels?.length
      ? e.labels
          .slice(0, 4)
          .map((t, n) => (n ? t : { ...t, text: e.label ?? t.text }))
      : [{ text: e.label ?? `` }]
  ).map((e, n) => {
    let r = t?.[n ? `label${n + 1}` : `label`];
    return { ...e, text: (typeof r == `string` && r) || e.text || `` };
  });
}
function wi(e) {
  let t = e.slice(0, 4),
    n = t.length === 1 && !t[0].pos && !t[0].size && !t[0].color;
  return { label: t[0]?.text ?? ``, labels: n || !t.length ? void 0 : t };
}
var Ti = 36,
  Ei = 220,
  Di = 100;
function Oi(e, t, n, r, i) {
  let a = r ? 1 : 0.94,
    o = { cols: 1, rows: 1, dial: 0, side: !1, big: !1 };
  for (let s = 1; s <= n; s++) {
    let c = Math.ceil(n / s),
      l = (e - 12 * (s - 1)) / s,
      u = (t - 12 * (c - 1)) / c;
    for (let e of [!1, !0]) {
      let t = (t) => {
          let n = e
            ? [r ? 76 : 60, r ? 96 : 84][+t] * i
            : [r ? 30 : 36, r ? 34 : 52][+t] * i;
          return Math.min(
            Ei,
            e ? Math.min(l - n - 10, u / a) : Math.min(l, (u - n) / a),
          );
        },
        n = t(!0) >= Di,
        d = t(!!n);
      d * (e ? 0.92 : 1) > o.dial * (o.side ? 0.92 : 1) &&
        (o = { cols: s, rows: c, dial: d, side: e, big: n });
    }
  }
  return o;
}
function ki(e, t, n, r, i = 1) {
  for (let a = n; a > 1; a--) {
    let n = Oi(e, t, a, r, i);
    if (n.dial >= Ti) return { ...n, shown: a };
  }
  let a = Oi(e, t, 1, r, i);
  return { ...a, dial: Math.max(16, a.dial), shown: 1 };
}
var Ai = () => matchMedia(`(prefers-reduced-motion: reduce)`).matches,
  ji = 600,
  Mi = 250;
function Ni(e, t) {
  let n = e.querySelector(`.ember`);
  if (!n || Ai()) return;
  let r = e.getBoundingClientRect(),
    i = t.clientX - r.left,
    a = t.clientY - r.top;
  n.animate(
    [
      { clipPath: `circle(0px at ${i}px ${a}px)`, opacity: 1 },
      {
        clipPath: `circle(${Math.hypot(r.width, r.height)}px at ${i}px ${a}px)`,
        opacity: 0,
      },
    ],
    { duration: 420, easing: `cubic-bezier(0.16, 1, 0.3, 1)` },
  );
}
function Pi(e, t = !1) {
  Ai() ||
    e.animate(
      [
        { transform: `scale(0.94)` },
        { transform: `scale(${t ? 1.07 : 1.035})`, offset: 0.5 },
        { transform: `scale(1)` },
      ],
      { duration: t ? 460 : 340, easing: `cubic-bezier(0.22, 1, 0.36, 1)` },
    );
}
function Fi(e) {
  let t = R(null),
    n = R(0),
    r = R(0),
    i = R(null),
    a = R(null),
    o = Math.min(Math.max(e.holdMs ?? ji, 200), 5e3);
  L(() => () => clearTimeout(r.current), []);
  let s = () => {
      if (!e.onDouble) return e.onPress();
      if (r.current)
        return (clearTimeout(r.current), (r.current = 0), e.onDouble());
      r.current = window.setTimeout(() => {
        ((r.current = 0), e.onPress());
      }, Mi);
    },
    c = (e) => {
      (clearTimeout(n.current),
        a.current?.cancel(),
        (a.current = null),
        e.classList.remove(`down`));
      let r = t.current;
      return ((t.current = null), r);
    };
  return G(`button`, {
    class: `key${e.active ? ` on` : ``} ${e.class ?? ``}`,
    style: e.background ? { background: e.background } : void 0,
    "aria-label": e.label,
    "aria-pressed": e.active,
    onPointerDown: (r) => {
      if (J.value) return;
      let s = r.currentTarget;
      ((t.current = { x: r.clientX, y: r.clientY, held: !1 }),
        s.classList.add(`down`),
        Ni(s, r),
        e.onHold &&
          ((a.current =
            i.current?.animate(
              [
                { transform: `scaleY(0)`, opacity: 0 },
                { opacity: 0, offset: Math.min(0.2, 100 / o) },
                { opacity: 1, offset: Math.min(0.35, 220 / o) },
                { transform: `scaleY(1)`, opacity: 1 },
              ],
              { duration: o, easing: `linear`, fill: `forwards` },
            ) ?? null),
          (n.current = window.setTimeout(() => {
            t.current &&
              ((t.current.held = !0),
              a.current?.cancel(),
              (a.current = null),
              s.classList.remove(`down`),
              navigator.vibrate?.(18),
              Ai() ||
                (i.current?.animate(
                  [
                    {
                      transform: `none`,
                      opacity: 1,
                      filter: `brightness(1.8)`,
                    },
                    { transform: `none`, opacity: 0, filter: `brightness(1)` },
                  ],
                  { duration: 420, easing: `ease-out` },
                ),
                Pi(s, !0)),
              e.onHold());
          }, o))));
    },
    onPointerMove: (e) => {
      let n = t.current;
      n &&
        Math.hypot(e.clientX - n.x, e.clientY - n.y) >= 12 &&
        c(e.currentTarget);
    },
    onPointerUp: (e) => {
      let t = c(e.currentTarget);
      t && !t.held && (Pi(e.currentTarget), s());
    },
    onPointerCancel: (e) => c(e.currentTarget),
    onPointerLeave: (e) => c(e.currentTarget),
    onClick: (e) => {
      e.detail !== 0 || J.value || (Pi(e.currentTarget), s());
    },
    children: [
      G(`span`, { class: `ember` }),
      e.onHold && G(`span`, { class: `hold`, ref: i }),
      e.children,
    ],
  });
}
function Ii({ w: e }) {
  let t = q.value,
    n = (e.actions ?? [])[0],
    r = n && rr.value.get(n.do),
    i = r?.active ? !!nn(t, r.active, n) : !1,
    { icon: a } = e,
    o;
  i && e.iconOn && (a = e.iconOn);
  let s = e.rules ?? [],
    c = e.cycle
      ? s[(t.states?.[e.id] ?? 0) - 1]
      : s.find((e) =>
          e.conds?.length
            ? on(t, e.conds, e.join)
            : e.path && an(t, e.path, e.op, e.value),
        );
  (c &&
    ((a = c.icon || a),
    (o = c.color || void 0),
    typeof c.active == `boolean` && (i = c.active)),
    i && e.bgOn && !c?.color && (o = e.bgOn));
  let l = Ci(e, c).map((e) => ({ ...e, text: sn(e.text, t) })),
    u = e.showLabel === !1 ? [] : l.filter((e) => e.text),
    d = { s: 22, m: 30, l: 44 }[e.iconSize ?? `m`] ?? 30;
  return G(Fi, {
    active: i,
    background: o,
    label:
      l
        .map((e) => e.text)
        .filter(Boolean)
        .join(`, `) || e.type,
    holdMs: (Number(e.holdTime) || ji / 1e3) * 1e3,
    onPress: () => lr(`/api/press/${e.id}?gesture=tap`),
    onHold: e.holdActions?.length
      ? () => lr(`/api/press/${e.id}?gesture=hold`)
      : void 0,
    onDouble: e.doubleActions?.length
      ? () => lr(`/api/press/${e.id}?gesture=double`)
      : void 0,
    children: [
      a &&
        (e.iconSize === `fill` && a.startsWith(`img:`)
          ? G(`img`, {
              class: `key-fill`,
              src: `/icons/${encodeURIComponent(a.slice(4))}`,
              alt: ``,
            })
          : G(K, { name: a, size: d })),
      u.map((e, t) =>
        G(
          `span`,
          {
            class: `key-label${e.pos && e.pos !== `auto` ? ` at at-${e.pos}` : ``}`,
            style: { "--ls": Si[e.size ?? `m`] ?? 1, color: e.color || void 0 },
            children: e.text,
          },
          t,
        ),
      ),
    ],
  });
}
function Li({ w: e }) {
  let t = ir.value.get(e.control),
    n = q.value,
    r = t?.value ? Number(nn(n, t.value, e) ?? 0) : 0,
    i = t?.muted ? !!nn(n, t.muted, e) : !1,
    [a, o] = I(null),
    s = R(null),
    c = R({ busy: !1, next: null }),
    l = R(0),
    u = e.direction === `v` || (e.direction !== `h` && e.h >= e.w),
    d = a ?? r,
    f = (t) => {
      let n = c.current;
      n.busy
        ? (n.next = t)
        : ((n.busy = !0),
          or(`POST`, `/api/control/${e.id}`, { value: t })
            .catch((e) => {
              (cr(e.message), o(null));
            })
            .finally(() => {
              n.busy = !1;
              let e = n.next;
              ((n.next = null), e !== null && f(e));
            }));
    },
    p = (e, t) => {
      let n = e < 0.01 ? 0 : e > 0.99 ? 1 : e;
      (o(n),
        f(n),
        clearTimeout(l.current),
        t && (l.current = window.setTimeout(() => o(null), 6e3)));
    };
  (L(() => {
    a !== null && !s.current && Math.abs(r - a) < 0.02 && o(null);
  }, [r, a]),
    L(() => () => clearTimeout(l.current), []));
  let m = (e) => (u ? -e.clientY : e.clientX),
    h = e.design || `fill`,
    g = (e) => {
      let t = e.querySelector(`.slider-rail`);
      return t
        ? Math.max(40, u ? t.clientHeight : t.clientWidth)
        : Math.max(40, (u ? e.clientHeight : e.clientWidth) - 24);
    },
    _ = W(`hub.n`, { n: Math.round(d * 100) });
  return G(`div`, {
    class: `slider ${u ? `v` : `h`}${h === `fill` ? `` : ` rail d-${h}`}${i ? ` muted` : ``}`,
    style: { "--v": `${d * 100}%` },
    "data-noswipe": !0,
    role: `slider`,
    tabIndex: 0,
    "aria-label": e.label,
    "aria-orientation": u ? `vertical` : `horizontal`,
    "aria-valuemin": 0,
    "aria-valuemax": 100,
    "aria-valuenow": Math.round(d * 100),
    onPointerDown: (e) => {
      J.value ||
        e.target.closest(`.slider-tap`) ||
        (e.currentTarget.setPointerCapture(e.pointerId),
        (s.current = { from: m(e), value: d, moved: !1 }));
    },
    onPointerMove: (e) => {
      let t = s.current;
      if (!t || (!t.moved && Math.abs(m(e) - t.from) <= 3)) return;
      t.moved = !0;
      let n = t.value + (m(e) - t.from) / g(e.currentTarget);
      ((n < 0 || n > 1) &&
        Object.assign(t, { from: m(e), value: Math.min(1, Math.max(0, n)) }),
        p(n, !1));
    },
    onPointerUp: (e) => {
      let t = s.current;
      ((s.current = null),
        t?.moved && p(t.value + (m(e) - t.from) / g(e.currentTarget), !0));
    },
    onPointerCancel: () => {
      (s.current?.moved && (l.current = window.setTimeout(() => o(null), 6e3)),
        (s.current = null));
    },
    onKeyDown: (e) => {
      let t = {
        ArrowUp: 0.05,
        ArrowRight: 0.05,
        ArrowDown: -0.05,
        ArrowLeft: -0.05,
      }[e.key];
      if (e.target !== e.currentTarget || J.value) return;
      let n = e.key === `Home` ? 0 : e.key === `End` ? 1 : t && d + t;
      n !== void 0 && (e.preventDefault(), p(n, !0));
    },
    children: [
      h === `fill`
        ? G(`div`, {
            class: `slider-fill`,
            style: u ? { height: `${d * 100}%` } : { width: `${d * 100}%` },
          })
        : G(`div`, {
            class: `slider-rail`,
            children: [
              G(`i`, { class: `slider-rail-fill` }),
              G(`i`, { class: `slider-knob` }),
            ],
          }),
      h === `glass` &&
        G(`span`, {
          class: `slider-ico`,
          "aria-hidden": `true`,
          children: G(K, { name: e.icon || `volume`, size: 22 }),
        }),
      G(`button`, {
        class: `slider-tap`,
        "aria-label": W(i ? `hub.unmute_name` : `hub.mute_name`, {
          name: e.label ?? ``,
        }),
        "aria-pressed": i,
        disabled: !t?.tap,
        onClick: () => !J.value && lr(`/api/tap/${e.id}`),
        children: G(K, {
          name: i ? `volume-off` : e.icon || `volume`,
          size: 24,
        }),
      }),
      e.label && G(`span`, { class: `slider-label`, children: e.label }),
      (e.showValue !== !1 || i) &&
        G(`span`, { class: `slider-pct`, children: i ? W(`hub.muted`) : _ }),
    ],
  });
}
function Ri(e) {
  let [t, n] = I(new Date());
  return (
    L(() => {
      let t = setInterval(() => n(new Date()), e ? 1e3 : 5e3);
      return () => clearInterval(t);
    }, [e]),
    t
  );
}
var zi = (e) =>
  W(Zr.find(([t]) => t === e)?.[1] ?? e.split(`/`).pop().replace(/_/g, ` `));
function Bi({ w: e }) {
  let t = e.design || `digital`,
    n = Ri(!!e.seconds && [`digital`, `analog`, `binary`].includes(t)),
    r = Qr(e.zone),
    i = ei(n, r),
    a = e.hours === `12`,
    o = n.toLocaleTimeString(Xt(), {
      timeZone: r,
      hour: `2-digit`,
      minute: `2-digit`,
      second: e.seconds ? `2-digit` : void 0,
      hour12: a,
    }),
    s = (e) =>
      n.toLocaleDateString(Xt(), {
        timeZone: r,
        weekday: e ? `long` : `short`,
        day: `numeric`,
        month: e ? `long` : `short`,
      }),
    c = e.label || (r ? zi(r) : ``),
    l =
      (c || e.date !== !1) &&
      G(`span`, {
        class: `clock-date`,
        children: [
          c && G(`b`, { children: c }),
          e.date !== !1 &&
            G(`span`, {
              children: [
                G(`span`, { class: `long`, children: s(!0) }),
                G(`span`, { class: `short`, children: s(!1) }),
              ],
            }),
        ],
      });
  if (t === `analog`)
    return G(`div`, {
      class: `clock analog`,
      children: [
        G(`svg`, {
          class: `dial`,
          viewBox: `-50 -50 100 100`,
          role: `img`,
          "aria-label": o,
          children: [
            G(`circle`, { class: `dial-face`, r: `48` }),
            Array.from({ length: 12 }, (e, t) =>
              G(
                `line`,
                {
                  class: t % 3 ? `tick` : `tick major`,
                  y1: -43,
                  y2: t % 3 ? -39 : -35,
                  transform: `rotate(${t * 30})`,
                },
                t,
              ),
            ),
            G(`line`, {
              class: `hand hour`,
              y1: `5`,
              y2: `-23`,
              transform: `rotate(${(i.h % 12) * 30 + i.m / 2})`,
            }),
            G(`line`, {
              class: `hand minute`,
              y1: `7`,
              y2: `-36`,
              transform: `rotate(${i.m * 6 + i.s / 10})`,
            }),
            e.seconds &&
              G(`line`, {
                class: `hand second`,
                y1: `9`,
                y2: `-40`,
                transform: `rotate(${i.s * 6})`,
              }),
            G(`circle`, { class: `pin`, r: `2.6` }),
          ],
        }),
        l,
      ],
    });
  if (t === `hour`)
    return G(`div`, {
      class: `clock hour`,
      children: [
        G(`span`, {
          class: `clock-time`,
          "aria-label": o,
          children: G(`span`, {
            "aria-hidden": `true`,
            children: n.toLocaleTimeString(Xt(), {
              timeZone: r,
              hour: `numeric`,
              hour12: a,
            }),
          }),
        }),
        G(`span`, {
          class: `clock-bar`,
          "aria-hidden": `true`,
          children: G(`i`, { style: { width: `${(i.m / 60) * 100}%` } }),
        }),
        l,
      ],
    });
  if (t === `words`) {
    let [e, t] = ri(i.h, i.m, U.value);
    return G(`div`, {
      class: `clock words`,
      children: [
        G(`span`, { class: `clock-lead`, children: e }),
        G(`span`, { class: `clock-words`, children: t }),
        l,
      ],
    });
  }
  if (t === `binary`)
    return G(`div`, {
      class: `clock binary`,
      children: [
        G(`span`, {
          class: `bits`,
          role: `img`,
          "aria-label": o,
          children: [
            ...[
              Hi(a ? i.h % 12 || 12 : i.h),
              Hi(i.m),
              ...(e.seconds ? [Hi(i.s)] : []),
            ].join(``),
          ].map((e, t) =>
            G(
              `span`,
              {
                class: `bit-col`,
                children: [
                  [8, 4, 2, 1].map((t) =>
                    G(`i`, { class: Number(e) & t ? `on` : void 0 }, t),
                  ),
                  G(`small`, { children: e }),
                ],
              },
              t,
            ),
          ),
        }),
        l,
      ],
    });
  let u = o.split(`:`);
  return G(`div`, {
    class: `clock${e.seconds ? ` secs` : ``}`,
    children: [
      G(`span`, {
        class: `clock-time`,
        "aria-label": o,
        children: u.map((e, t) =>
          G(
            `span`,
            {
              class: `clock-part`,
              "aria-hidden": `true`,
              children: [t > 0 && G(`i`, { children: `:` }), e],
            },
            t,
          ),
        ),
      }),
      l,
    ],
  });
}
function Vi({ w: e }) {
  let t = Ri(!1),
    n = ei(t),
    r = (Array.isArray(e.zones) ? e.zones : []).map(Qr).filter((e) => !!e);
  return r.length
    ? G(`div`, {
        class: `world`,
        style: { "--n": r.length },
        children: r.map((r) => {
          let i = ei(t, r),
            a = Math.floor(i.minutes / 1440) - Math.floor(n.minutes / 1440),
            o = i.minutes - n.minutes,
            s = o
              ? `${o > 0 ? `+` : `-`}${Math.floor(Math.abs(o) / 60)}${Math.abs(o) % 60 ? `:${Hi(Math.abs(o) % 60)}` : ``} h`
              : ``,
            c = i.h < 7 || i.h >= 20;
          return G(
            `div`,
            {
              class: `world-row${c ? ` night` : ``}`,
              children: [
                G(K, { name: c ? `moon` : `sun`, size: 18 }),
                G(`span`, {
                  class: `world-city`,
                  children: [
                    zi(r),
                    G(`small`, {
                      children: [
                        a ? W(a > 0 ? `hub.tomorrow` : `hub.yesterday`) : ``,
                        s,
                      ]
                        .filter(Boolean)
                        .join(`, `),
                    }),
                  ],
                }),
                G(`span`, {
                  class: `world-time`,
                  children: t.toLocaleTimeString(Xt(), {
                    timeZone: r,
                    hour: `2-digit`,
                    minute: `2-digit`,
                    hour12: e.hours === `12`,
                  }),
                }),
              ],
            },
            r,
          );
        }),
      })
    : G(fa, {
        icon: `globe`,
        title: W(`hub.no_city_yet`),
        hint: W(`hub.pick_cities_in_the_settings`),
      });
}
var Hi = (e) => String(Math.floor(e)).padStart(2, `0`),
  Ui = (e) =>
    e >= 3600
      ? `${Math.floor(e / 3600)}:${Hi((e % 3600) / 60)}:${Hi(e % 60)}`
      : `${Hi(e / 60)}:${Hi(e % 60)}`,
  $ = () => mr() * 1e3,
  Wi = new Map(),
  Gi = (e, t) =>
    e.before + (e.since === null ? 0 : Math.max(0, t - e.since) / 1e3);
function Ki(e, t, n = () => {}) {
  (clearTimeout(Wi.get(e)),
    Wi.delete(e),
    t !== null &&
      Wi.set(
        e,
        window.setTimeout(() => {
          (Wi.delete(e), n());
        }, t),
      ));
}
function qi(e, t) {
  let n = q.value.timer?.[e.id],
    [r, i] = I(null);
  L(() => i(null), [n]);
  let a = r ?? n ?? { since: null, before: 0 },
    [o, s] = I($);
  return {
    clock: a,
    now: o,
    setNow: s,
    keep: (t) => (
      i(t),
      s($()),
      lr(`/api/do/${e.id}`, { do: `timer.set`, widget: e.id, run: t }),
      t
    ),
    set: a.was === t ? a.set : void 0,
  };
}
var Ji = (e, t) => Rr({ value: t, label: e, unit: `min`, min: 1, max: 999 });
function Yi({ w: e }) {
  let t = e.mode !== `up`,
    { clock: n, now: r, setNow: i, keep: a, set: o } = qi(e, String(e.minutes)),
    s = Math.max(1, Number(o?.[0] ?? e.minutes) || 5) * 60,
    c = n.since !== null,
    l = Gi(n, r),
    u = t && l >= s;
  L(() => {
    if (!c || u) return;
    let e = setInterval(() => i($()), 250);
    return () => clearInterval(e);
  }, [c, u]);
  let d = t ? Math.max(0, s - l) : l,
    f = e.label || W(t ? `hub.timer` : `hub.stopwatch`),
    p = u ? W(`hub.done`) : Ui(d),
    m = ea(!0, u ? p : String(p.length), 1),
    h = (n, r = s) => {
      (n.before === 0 && wr(e.startSound),
        a({
          ...n,
          ends: t && n.since !== null ? n.since + (r - n.before) * 1e3 : void 0,
        }));
    },
    g = () => a({ before: 0, since: null, set: n.set, was: n.was });
  return G(Fi, {
    active: u,
    label: `${W(c && !u ? `hub.name_running` : `hub.name_stopped`, { name: f })} · ${p}`,
    class: `timer`,
    onPress: () => {
      if (u) return g();
      let e = $(),
        t = { ...n, before: Gi(n, e), since: c ? null : e };
      c ? a({ ...t, ends: void 0 }) : h(t);
    },
    onHold: async () => {
      if (!t) return g();
      let n = await Ji(f, s / 60);
      n !== null &&
        h({ before: 0, since: $(), set: [n], was: String(e.minutes) }, n * 60);
    },
    children: [
      G(`span`, {
        class: `value-head`,
        children: [
          G(K, { name: u ? `check` : c ? `pause` : `play`, size: 16 }),
          G(`span`, { children: f }),
        ],
      }),
      G(`span`, {
        class: `timer-time`,
        ref: m,
        children: u
          ? p
          : p
              .split(`:`)
              .map((e, t) =>
                G(
                  `span`,
                  {
                    children: [
                      t > 0 &&
                        G(`span`, { class: `timer-colon`, children: `:` }),
                      e,
                    ],
                  },
                  t,
                ),
              ),
      }),
    ],
  });
}
function Xi(e, t, n, r) {
  let i = [];
  for (let a = 1; a <= r; a++)
    (i.push({ kind: `work`, seconds: e * 60, round: a }),
      i.push({
        kind: a < r ? `break` : `long`,
        seconds: (a < r ? t : n) * 60,
        round: a,
      }));
  return i.filter((e) => e.seconds > 0);
}
function Zi(e, t) {
  let n = t % e.reduce((e, t) => e + t.seconds, 0);
  for (let t of e) {
    if (n < t.seconds) return { phase: t, left: t.seconds - n };
    n -= t.seconds;
  }
  return { phase: e[0], left: e[0].seconds };
}
var Qi = (e, t, n = 1) => Math.max(n, Number(e ?? t) || (n ? t : 0));
function $i({ w: e }) {
  let t = `${e.work}/${e.rest}`,
    { clock: n, now: r, setNow: i, keep: a, set: o } = qi(e, t),
    s = (n) => {
      let r = n.was === t ? n.set : void 0;
      return Xi(
        r?.[0] ?? Qi(e.work, 25),
        r?.[1] ?? Qi(e.rest, 5, 0),
        Qi(e.long, 15, 0),
        Math.min(12, Math.round(Qi(e.rounds, 4))),
      );
    },
    c = s(n),
    l = n.since !== null,
    { phase: u, left: d } = Zi(c, Gi(n, r));
  L(() => {
    if (!l) return;
    let e = setInterval(() => i($()), 250);
    return () => clearInterval(e);
  }, [l]);
  let f = (t) =>
    Ki(
      e.id,
      t.since === null ? null : Zi(s(t), Gi(t, $())).left * 1e3 + 30,
      () => {
        (wr(e.sound), f(t));
      },
    );
  L(() => f(n), [n.since, n.before, String(n.set), e.sound]);
  let p = () => {
      let e = $();
      a({ ...n, before: Gi(n, e), since: l ? null : e });
    },
    m = async () => {
      let n = await Ji(
        W(`hub.focus_time`),
        c.find((e) => e.kind === `work`).seconds / 60,
      );
      if (n === null) return;
      let r = await Rr({
        value: o?.[1] ?? Qi(e.rest, 5, 0),
        label: W(`hub.break_time`),
        unit: `min`,
        min: 0,
        max: 999,
      });
      r !== null && a({ before: 0, since: $(), set: [n, r], was: t });
    },
    h =
      u.kind === `work`
        ? W(`hub.focus_round`, {
            n: u.round,
            of: c.filter((e) => e.kind === `work`).length,
          })
        : W(u.kind === `long` ? `hub.long_break` : `hub.short_break`),
    g = Ui(d),
    _ = ea(!0, String(g.length), 1);
  return G(Fi, {
    active: l && u.kind !== `work`,
    label: `${W(l ? `hub.name_running` : `hub.name_stopped`, { name: W(`hub.pomodoro`) })} · ${h} · ${g}`,
    class: `timer`,
    onPress: p,
    onHold: m,
    children: [
      G(`span`, {
        class: `value-head`,
        children: [
          G(K, { name: l ? `pause` : `play`, size: 16 }),
          G(`span`, { children: h }),
        ],
      }),
      G(`span`, {
        class: `timer-time`,
        ref: _,
        children: g
          .split(`:`)
          .map((e, t) =>
            G(
              `span`,
              {
                children: [
                  t > 0 && G(`span`, { class: `timer-colon`, children: `:` }),
                  e,
                ],
              },
              t,
            ),
          ),
      }),
    ],
  });
}
function ea(e, t, n = 9) {
  let r = R(null);
  return (
    Oe(() => {
      let t = r.current;
      if (!t) return;
      let i = () => {
        if (((t.style.fontSize = ``), !e || t.scrollWidth <= t.clientWidth + 1))
          return;
        let r = parseFloat(getComputedStyle(t).fontSize);
        t.style.fontSize = `${Math.max(n, Math.floor(((r * t.clientWidth) / t.scrollWidth) * 10) / 10)}px`;
      };
      i();
      let a = new ResizeObserver(i);
      return (
        a.observe(t),
        t.parentElement && a.observe(t.parentElement),
        document.fonts?.addEventListener(`loadingdone`, i),
        document.fonts?.ready.then(i),
        () => {
          (a.disconnect(),
            document.fonts?.removeEventListener(`loadingdone`, i));
        }
      );
    }, [e, t, n]),
    r
  );
}
function ta({ w: e }) {
  let t = sn(e.text ?? ``, q.value) || `…`,
    n = ea(e.fit !== !1, t);
  return G(`div`, {
    class: `value`,
    children: [
      G(`span`, {
        class: `value-head`,
        children: [
          e.icon && G(K, { name: e.icon, size: 18 }),
          G(`span`, { children: e.label }),
        ],
      }),
      G(`span`, { class: `value-text`, ref: n, children: t }),
    ],
  });
}
function na({ label: e, text: t, short: n, ratio: r, alert: i = 0.85 }) {
  let a = Math.min(1, Math.max(0, r || 0));
  return G(`div`, {
    class: `bar${a >= i ? ` high` : ``}`,
    children: [
      G(`span`, { class: `bar-label`, children: e }),
      G(`span`, {
        class: `bar-text${n ? ` has-short` : ``}`,
        children: [
          G(`span`, { class: `long`, children: t }),
          n && G(`span`, { class: `short`, children: n }),
        ],
      }),
      G(`span`, {
        class: `bar-track`,
        children: G(`span`, {
          class: `bar-fill`,
          style: { width: `${a * 100}%` },
        }),
      }),
    ],
  });
}
function ra({ w: e }) {
  let t = Number(tn(q.value, e.path ?? ``) ?? 0),
    n = Number(e.max) || 100;
  return G(`div`, {
    class: `bars`,
    children: G(na, {
      label: e.label || e.path,
      text: `${Math.round(t * 10) / 10} ${e.unit ?? ``}`.trim(),
      ratio: t / n,
      alert: (Number(e.alert) || 85) / 100,
    }),
  });
}
function ia({ w: e }) {
  let [t, n] = I([]),
    r = Number(e.max) || 100;
  L(() => {
    n([]);
    let t = () =>
      n((t) => [...t.slice(-59), Number(tn(q.peek(), e.path ?? ``)) || 0]);
    t();
    let r = setInterval(t, 2e3);
    return () => clearInterval(r);
  }, [e.path]);
  let i = t[t.length - 1] ?? 0,
    a = t.map(
      (e, t) =>
        `${(t / 59) * 100},${40 - Math.min(1, Math.max(0, e / r)) * 38}`,
    );
  return G(`div`, {
    class: `graph`,
    children: [
      G(`span`, {
        class: `value-head`,
        children: G(`span`, { children: e.label || e.path }),
      }),
      G(`span`, {
        class: `graph-now`,
        children: `${Math.round(i * 10) / 10} ${e.unit ?? ``}`.trim(),
      }),
      G(`svg`, {
        class: `graph-plot`,
        viewBox: `0 0 100 40`,
        preserveAspectRatio: `none`,
        role: `img`,
        "aria-label": W(`hub.name_over_time`, { name: e.label || e.path }),
        children: [
          a.length > 1 &&
            G(`polygon`, {
              class: `graph-area`,
              points: `0,40 ${a.join(` `)} ${((t.length - 1) / 59) * 100},40`,
            }),
          a.length > 1 &&
            G(`polyline`, { class: `graph-line`, points: a.join(` `) }),
        ],
      }),
    ],
  });
}
function aa({ w: e }) {
  return G(`div`, {
    class: `note note-${e.size ?? `m`} note-${e.align ?? `left`}`,
    children: sn(e.text ?? ``, q.value),
  });
}
function oa({ w: e }) {
  let t = sn(e.url ?? ``, q.value).trim(),
    [n, r] = I(0);
  if (
    (L(() => {
      let t = Number(e.reload) * 6e4;
      if (!t) return;
      let n = window.setInterval(() => r((e) => e + 1), Math.max(t, 6e4));
      return () => clearInterval(n);
    }, [e.reload]),
    !/^https?:\/\/\S+$/i.test(t))
  )
    return G(fa, {
      icon: `globe`,
      title: W(`hub.no_web_page`),
      hint: W(`hub.add_an_address_in_the_editor`),
    });
  let i = Math.min(Math.max(Number(e.zoom) || 100, 25), 300) / 100;
  return G(`div`, {
    class: `web`,
    children: G(
      `iframe`,
      {
        src: t,
        title: e.label || t,
        loading: `lazy`,
        referrerpolicy: `no-referrer`,
        sandbox: `allow-scripts allow-same-origin allow-forms allow-popups`,
        style: {
          width: `${100 / i}%`,
          height: `${100 / i}%`,
          transform: `scale(${i})`,
          pointerEvents: J.value || e.interactive === !1 ? `none` : void 0,
        },
      },
      n,
    ),
  });
}
function sa({ w: e }) {
  let t = q.value.system ?? {},
    n = (e, t) =>
      e === void 0
        ? `…`
        : t
          ? W(`hub.used_total_gb`, { used: e, total: t })
          : W(`hub.n_gb`, { n: e }),
    r = {
      cpu: {
        label: `CPU`,
        text: W(`hub.n`, { n: t.cpu ?? `…` }),
        ratio: (t.cpu ?? 0) / 100,
      },
      ram: {
        label: `RAM`,
        text: n(t.ram_used, t.ram_total),
        short: W(`hub.n`, { n: t.ram ?? `…` }),
        ratio: (t.ram ?? 0) / 100,
      },
      gpu: {
        label: `GPU`,
        text: W(`hub.n`, { n: t.gpu ?? `…` }),
        ratio: (t.gpu ?? 0) / 100,
      },
      vram: {
        label: `VRAM`,
        text: n(t.vram_used, t.vram_total),
        short: W(`hub.n`, { n: t.vram ?? `…` }),
        ratio: (t.vram ?? 0) / 100,
      },
      disk: {
        label: W(`hub.disk`),
        text: W(`hub.n`, { n: t.disk ?? `…` }),
        ratio: (t.disk ?? 0) / 100,
      },
      net: {
        label: W(`hub.network`),
        text: W(`hub.down_down_up_up_mb_s`, {
          down: t.net_down ?? 0,
          up: t.net_up ?? 0,
        }),
        short: `${t.net_down ?? 0} Mb/s`,
        ratio: Math.min(0.84, (t.net_down ?? 0) / 500),
      },
    };
  return G(`div`, {
    class: `bars`,
    children: (e.metrics?.length ? e.metrics : [`cpu`, `ram`, `vram`]).map(
      (e) => r[e] && G(na, { ...r[e] }, e),
    ),
  });
}
var ca = `M29 86.37 A42 42 0 1 1 71 86.37`,
  la = `M21.72 78.28 A40 40 0 1 1 78.28 78.28`;
function ua(e) {
  let t = R(null),
    [n, r] = I(null);
  return (
    Oe(() => {
      let e = t.current;
      if (!e) return;
      let n = new ResizeObserver(([t]) => {
        let { width: n, height: i } = t.contentRect,
          a = parseFloat(getComputedStyle(e).getPropertyValue(`--ts`)) || 1;
        r((e) =>
          e && e.width === n && e.height === i && e.ts === a
            ? e
            : { width: n, height: i, ts: a },
        );
      });
      return (n.observe(e), () => n.disconnect());
    }, [e]),
    [t, n]
  );
}
function da({ w: e }) {
  let t = Yr(q.value, e.metrics?.length ? e.metrics : Vr, e.device),
    [n, r] = ua(t.length > 0);
  if (!t.length)
    return G(fa, {
      icon: `battery`,
      title: e.device
        ? W(`hub.name_isnt_connected`, { name: e.device })
        : W(`hub.no_wireless_device`),
      hint: W(`hub.connected_wireless_devices_show_up_here`),
    });
  let i = e.design === `card`,
    a = r && ki(r.width, r.height, t.length, i, r.ts);
  return G(`div`, {
    ref: n,
    class: `rings${i ? ` cards` : ``}${a?.side ? ` side` : ``}${a?.big ? ` big` : ``}`,
    style: a
      ? { "--cols": a.cols, "--rows": a.rows, "--d": `${a.dial}px` }
      : void 0,
    children: [
      a &&
        a.shown < t.length &&
        G(`span`, { class: `rings-more`, children: [`+`, t.length - a.shown] }),
      a &&
        t.slice(0, a.shown).map((e) => {
          let t =
              e.level === void 0 || e.level === null
                ? null
                : Math.round(Math.min(100, Math.max(0, e.level))),
            n = `${e.name}, ${t === null ? `…` : W(`hub.n`, { n: t })}`,
            r = G(C, {
              children: [t ?? `…`, t !== null && G(`small`, { children: `%` })],
            }),
            a = (e, n) =>
              G(`svg`, {
                class: n,
                viewBox: i ? `0 0 100 100` : `0 0 100 94`,
                "aria-hidden": `true`,
                children: [
                  G(`path`, { d: e, pathLength: `100` }),
                  !!t &&
                    G(`path`, {
                      class: `ring-fill`,
                      d: e,
                      pathLength: `100`,
                      "stroke-dasharray": `${t} 100`,
                    }),
                ],
              });
          return i
            ? G(
                `div`,
                {
                  class: `rc${e.high ? ` high` : ``}${e.off ? ` off` : ``}`,
                  role: `img`,
                  "aria-label": n,
                  children: [
                    G(`span`, {
                      class: `rc-head`,
                      "aria-hidden": `true`,
                      children: [
                        G(K, { name: e.icon, size: 18 }),
                        G(`span`, { class: `rc-title`, children: e.name }),
                      ],
                    }),
                    G(`span`, {
                      class: `rc-dial`,
                      "aria-hidden": `true`,
                      children: [
                        a(la, `rc-arc`),
                        G(`span`, { class: `rc-value`, children: r }),
                        e.glyph &&
                          G(`span`, {
                            class: `rc-glyph`,
                            children: G(K, { name: e.glyph, size: 16 }),
                          }),
                      ],
                    }),
                  ],
                },
                e.key,
              )
            : G(
                `div`,
                {
                  class: `ring${e.high ? ` high` : ``}${e.off ? ` off` : ``}`,
                  role: `img`,
                  "aria-label": n,
                  children: [
                    G(`span`, {
                      class: `ring-dial`,
                      children: [
                        a(ca, `ring-arc`),
                        G(K, { name: e.icon, size: 20 }),
                      ],
                    }),
                    G(`span`, {
                      class: `ring-text`,
                      "aria-hidden": `true`,
                      children: [
                        G(`span`, { class: `ring-value`, children: r }),
                        G(`span`, { class: `ring-name`, children: e.name }),
                      ],
                    }),
                  ],
                },
                e.key,
              );
        }),
    ],
  });
}
(X(`button`, Ii),
  X(`slider`, Li),
  X(`clock`, Bi),
  X(`worldclock`, Vi),
  X(`timer`, Yi),
  X(`pomodoro`, $i),
  X(`value`, ta),
  X(`gauge`, ra),
  X(`graph`, ia),
  X(`text`, aa),
  X(`web`, oa),
  X(`system.stats`, sa),
  X(`rings`, da));
function fa({ icon: e, title: t, hint: n }) {
  return G(`div`, {
    class: `empty-state`,
    children: [
      G(`span`, { class: `es-icon`, children: G(K, { name: e, size: 26 }) }),
      G(`span`, { class: `es-title`, children: t }),
      n && G(`span`, { class: `es-hint`, children: n }),
    ],
  });
}
function pa({ items: e, empty: t }) {
  if (!e?.length) return G(fa, { ...t });
  let n = (e) =>
    new Date(e * 1e3).toLocaleTimeString(Xt(), {
      hour: `2-digit`,
      minute: `2-digit`,
    });
  return G(`ul`, {
    class: `feed`,
    children: [...e]
      .reverse()
      .map((e) =>
        G(
          `li`,
          {
            class: `feed-item`,
            children: [
              G(`span`, {
                class: `feed-icon`,
                children: G(K, { name: e.icon, size: 18 }),
              }),
              G(`span`, { class: `feed-title`, children: e.title }),
              G(`span`, { class: `feed-time`, children: n(e.time) }),
              e.body && G(`span`, { class: `feed-body`, children: e.body }),
            ],
          },
          e.id,
        ),
      ),
  });
}
Object.assign(window.DashHub, { Key: Fi, Bar: na, Empty: fa, Feed: pa });
var ma = [
    { x: 52, y: 55, fill: `r` },
    { x: 166, y: 55, fill: `s` },
    { x: 166, y: 169, fill: `c` },
    { x: 52, y: 169, fill: `s` },
  ],
  ha = 102,
  ga = { x: 160, y: 163 },
  _a = 0;
function va({ size: e = 28, intro: t, busy: n, class: r }) {
  let i = Ae(() => `lg${++_a}`, []);
  return G(`svg`, {
    class: [`logo`, t && `intro`, n && `busy`, r].filter(Boolean).join(` `),
    width: e,
    height: e,
    viewBox: `0 0 320 320`,
    "aria-hidden": `true`,
    children: [
      G(`defs`, {
        children: [
          G(`linearGradient`, {
            id: `${i}b`,
            x1: `0`,
            y1: `0`,
            x2: `0.16`,
            y2: `1`,
            children: [
              G(`stop`, { offset: `0`, "stop-color": `#3b3f46` }),
              G(`stop`, { offset: `1`, "stop-color": `#292c33` }),
            ],
          }),
          G(`linearGradient`, {
            id: `${i}r`,
            x1: `0`,
            y1: `0`,
            x2: `0.1`,
            y2: `1`,
            children: [
              G(`stop`, { offset: `0`, "stop-color": `#d52b3e` }),
              G(`stop`, { offset: `1`, "stop-color": `#cd2637` }),
            ],
          }),
          G(`linearGradient`, {
            id: `${i}s`,
            x1: `0`,
            y1: `0`,
            x2: `0.15`,
            y2: `1`,
            children: [
              G(`stop`, { offset: `0`, "stop-color": `#90939f` }),
              G(`stop`, { offset: `1`, "stop-color": `#818592` }),
            ],
          }),
          G(`linearGradient`, {
            id: `${i}c`,
            x1: `0`,
            y1: `0`,
            x2: `0.1`,
            y2: `1`,
            children: [
              G(`stop`, { offset: `0`, "stop-color": `#f64f4d` }),
              G(`stop`, { offset: `1`, "stop-color": `#ee4947` }),
            ],
          }),
          G(`linearGradient`, {
            id: `${i}e`,
            x1: `0`,
            y1: `0`,
            x2: `0`,
            y2: `1`,
            children: [
              G(`stop`, {
                offset: `0`,
                "stop-color": `#fff`,
                "stop-opacity": `.19`,
              }),
              G(`stop`, {
                offset: `1`,
                "stop-color": `#fff`,
                "stop-opacity": `.025`,
              }),
            ],
          }),
          G(`linearGradient`, {
            id: `${i}g`,
            x1: `0`,
            y1: `0`,
            x2: `1`,
            y2: `0`,
            children: [
              G(`stop`, {
                offset: `0`,
                "stop-color": `#fff`,
                "stop-opacity": `0`,
              }),
              G(`stop`, {
                offset: `0.5`,
                "stop-color": `#fff`,
                "stop-opacity": `.16`,
              }),
              G(`stop`, {
                offset: `1`,
                "stop-color": `#fff`,
                "stop-opacity": `0`,
              }),
            ],
          }),
          G(`clipPath`, {
            id: `${i}p`,
            children: G(`rect`, {
              x: `8`,
              y: `8`,
              width: `304`,
              height: `304`,
              rx: `65`,
            }),
          }),
        ],
      }),
      G(`rect`, {
        class: `lg-plate`,
        x: `8`,
        y: `8`,
        width: `304`,
        height: `304`,
        rx: `65`,
        fill: `url(#${i}b)`,
      }),
      G(`g`, {
        class: `lg-keys`,
        stroke: `url(#${i}e)`,
        "stroke-width": `1.15`,
        children: ma.map((e, t) =>
          G(
            `rect`,
            {
              class: `lg-key`,
              x: e.x,
              y: e.y,
              width: ha,
              height: ha,
              rx: `26`,
              fill: `url(#${i}${e.fill})`,
              style: {
                "--i": t,
                "--dx": `${ga.x - e.x - ha / 2}px`,
                "--dy": `${ga.y - e.y - ha / 2}px`,
              },
            },
            t,
          ),
        ),
      }),
      t &&
        G(`g`, {
          "clip-path": `url(#${i}p)`,
          children: G(`rect`, {
            class: `lg-sheen`,
            x: `-200`,
            y: `-40`,
            width: `160`,
            height: `400`,
            fill: `url(#${i}g)`,
          }),
        }),
    ],
  });
}
function ya({ text: e }) {
  return G(`div`, {
    class: `boot`,
    role: `status`,
    children: [
      G(va, { size: 112, intro: !0, busy: !0 }),
      G(`p`, { class: `boot-text`, children: e }),
    ],
  });
}
export {
  Mn as $,
  J as A,
  Vn as B,
  Sr as C,
  ir as D,
  Tr as E,
  Y as F,
  cr as G,
  wr as H,
  fr as I,
  q as J,
  Qn as K,
  Rn as L,
  Yn as M,
  ur as N,
  hr as O,
  Cr as P,
  En as Q,
  Zn as R,
  zn as S,
  fe as St,
  nr as T,
  Ln as U,
  Kn as V,
  qn as W,
  xr as X,
  Bn as Y,
  jn as Z,
  Mr as _,
  Fe as _t,
  Ci as a,
  tn as at,
  $n as b,
  Ae as bt,
  _i as c,
  en as ct,
  mi as d,
  U as dt,
  kn as et,
  yi as f,
  Xt as ft,
  Fr as g,
  Oe as gt,
  Br as h,
  L as ht,
  xi as i,
  cn as it,
  Jn as j,
  In as k,
  gi as l,
  K as lt,
  ui as m,
  H as mt,
  va as n,
  An as nt,
  wi as o,
  an as ot,
  li as p,
  W as pt,
  Xn as q,
  Ni as r,
  Sn as rt,
  pi as s,
  on as st,
  ya as t,
  Nn as tt,
  hi as u,
  G as ut,
  er as v,
  R as vt,
  br as w,
  or as x,
  C as xt,
  rr as y,
  I as yt,
  tr as z,
};
