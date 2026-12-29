// RecovMe — Copyright © 2026 Dhan Denvert Asuncion
// SPDX-License-Identifier: GPL-3.0-or-later (with additional terms: see NOTICE.md)
//
// The living dots behind the whole window. A lost file is only scattered pieces; RecovMe
// brings them together. So the dots rest in a quiet field, and when there is something to
// show they are pulled together, like by a magnet, into the app's icon, a drive, the arrow
// that comes round while a scan runs, or a number.
//
//   Cloud    how every dot moves (sums only: no page, no canvas)
//   Shapes   what the dots can become
//   start()  puts them on one see-through canvas with a small WebGL program
//
// Battery: nothing is drawn while nothing moves, while the window is hidden, or (but for
// news of the scan) while another program is in front.
(() => {
  "use strict";

  /** Numbers kept for every place in a shape: x, y, z, red, green, blue, radius. */
  const F = 7;
  const clamp = (v, a, b) => Math.min(b, Math.max(a, v));
  const mix = (a, b, k) => [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k];
  const points = (rows) => ({ n: rows.length / F, d: Float32Array.from(rows) });

  /** The same "random" numbers every time, so a picture never changes between two looks. */
  function numbers(n, seed) {
    const out = new Float32Array(n);
    let s = seed;
    for (let i = 0; i < n; i++) {
      s = (Math.imul(s, 1664525) + 1013904223) >>> 0;
      out[i] = s / 4294967296;
    }
    return out;
  }

  // ───────────────────────────────────────────────────────────── movement

  const REACH = 104;

  class Cloud {
    constructor(n) {
      this.n = n;
      this.out = new Float32Array(n * F); // x, y, radius, red, green, blue, strength
      this.p = new Float32Array(n * 3);
      this.v = new Float32Array(n * 3);
      this.c = new Float32Array(n * 3);
      this.size = new Float32Array(n);
      this.seen = new Float32Array(n);
      this.local = new Float32Array(n * 3); // the place in the shape
      this.rest = new Float32Array(n * 2); // the place in the field
      this.to = new Float32Array(n * 3);
      this.toSize = new Float32Array(n);
      this.restA = new Float32Array(n);
      this.restC = [0.2, 0.5, 0.45];
      this.who = new Uint8Array(n); // the shape a dot belongs to, 0 = the field
      this.place = new Uint32Array(n);
      this.landed = new Uint8Array(n);
      this.wait = new Float32Array(n);
      this.pull = new Float32Array(n).fill(1);
      this.flash = new Float32Array(n);
      this.hot = new Float32Array(n);
      this.seed = numbers(n, 7);
      const pick = numbers(n, 99);
      this.order = Uint32Array.from({ length: n }, (_, i) => i).sort((a, b) => pick[a] - pick[b]);
      this.bodies = new Map();
      this.byId = [null];
      this.rings = [];
      this.ry = this.rx = 0;
      this.dot = 1.2;
      this.moving = true;
      this.fresh = true;
    }

    /** The quiet field: rows of small dots over the whole window. */
    lay(W, H, colour, strength, dot) {
      const pitch = Math.max(20, Math.sqrt((W * H) / 2600));
      const cols = Math.ceil(W / pitch) + 1;
      const places = cols * (Math.ceil(H / pitch) + 1);
      for (let i = 0; i < this.n; i++) {
        const at = this.n > places ? i : Math.floor((i * places) / this.n);
        const inField = at < places;
        this.rest[i * 2] = inField ? (at % cols) * pitch : this.seed[i] * W;
        this.rest[i * 2 + 1] = inField ? Math.floor(at / cols) * pitch : ((this.seed[i] * 977) % 1) * H;
        this.restA[i] = inField ? strength : 0;
        if (this.fresh) {
          // At the very start the dots lie scattered, like the pieces of a lost file.
          this.p[i * 3] = this.seed[i] * W;
          this.p[i * 3 + 1] = ((this.seed[i] * 613) % 1) * H;
          this.c.set(colour, i * 3);
        }
        if (!this.who[i]) {
          this.to.set(colour, i * 3);
          this.toSize[i] = dot;
          this.pull[i] = Math.min(this.pull[i], 0.4);
        }
      }
      this.restC = colour;
      this.dot = dot;
      this.fresh = false;
      this.moving = true;
    }

    /**
     * Pulls dots to the places of a shape round (cx, cy). Its own dots are taken first, the
     * others come from all over the window. Places and dots are matched column by column, so
     * they stream together instead of crossing. With `keep`, a shape of the same size only
     * changes its colours: every dot stays where it is.
     */
    set(name, shape, cx, cy, o = {}) {
      let b = this.bodies.get(name);
      if (!b) {
        let id = 1;
        while (this.byId[id]) id++;
        b = { id, dots: new Uint32Array(0), n: 0, cx, cy, dx: 0, dy: 0, home: 0, scan: null };
        this.byId[id] = b;
        this.bodies.set(name, b);
      }
      b.tilt = !!o.tilt;
      b.cx = cx;
      b.cy = cy;
      if (o.keep && b.n === shape.n && b.dots.length) {
        for (const i of b.dots) {
          const at = this.place[i] * F;
          const q = i * 3;
          let changed = 0;
          for (let k = 0; k < 3; k++) {
            this.local[q + k] = shape.d[at + k];
            changed += Math.abs(this.to[q + k] - shape.d[at + 3 + k]);
            this.to[q + k] = shape.d[at + 3 + k];
          }
          this.toSize[i] = shape.d[at + 6];
          if (changed > 0.25) this.flash[i] = 1;
        }
        this.moving = true;
        return;
      }
      const own = b.dots;
      let free = 0;
      for (let i = 0; i < this.n; i++) if (!this.who[i]) free++;
      const m = Math.min(shape.n, own.length + free);
      const chosen = new Uint32Array(m);
      let k = 0;
      for (let i = 0; i < own.length && k < m; i++) chosen[k++] = own[i];
      for (let i = 0; i < this.n && k < m; i++) if (!this.who[this.order[i]]) chosen[k++] = this.order[i];
      for (const i of own) this.who[i] = 0;
      const places = Uint32Array.from({ length: m }, (_, i) => Math.floor((i * shape.n) / m));
      const per = Math.max(1, Math.ceil(m / Math.max(1, Math.round(Math.sqrt(m)))));
      const byColumn = (list, x, y) => {
        list.sort((a, c) => x(a) - x(c));
        for (let s = 0; s < m; s += per) list.subarray(s, s + per).sort((a, c) => y(a) - y(c));
      };
      byColumn(chosen, (i) => this.p[i * 3], (i) => this.p[i * 3 + 1]);
      byColumn(places, (i) => shape.d[i * F], (i) => shape.d[i * F + 1]);
      for (let j = 0; j < m; j++) {
        const i = chosen[j];
        const at = places[j] * F;
        this.who[i] = b.id;
        this.place[i] = places[j];
        this.landed[i] = 0;
        this.pull[i] = o.quick ? 0.35 : 0;
        const far = Math.hypot(this.p[i * 3] - cx - shape.d[at], this.p[i * 3 + 1] - cy - shape.d[at + 1]);
        this.wait[i] = o.quick ? 0.06 * this.seed[i] : 0.26 * this.seed[i] + Math.min(0.24, far / 3800);
        for (let q = 0; q < 3; q++) {
          this.local[i * 3 + q] = shape.d[at + q];
          this.to[i * 3 + q] = shape.d[at + 3 + q];
        }
        this.toSize[i] = shape.d[at + 6];
      }
      for (const i of own) if (!this.who[i]) this.letGo(i);
      b.dots = chosen;
      b.n = shape.n;
      b.home = 0;
      this.moving = true;
    }

    letGo(i) {
      this.who[i] = 0;
      this.pull[i] = 0;
      this.wait[i] = 0.2 * this.seed[i];
      this.to.set(this.restC, i * 3);
      this.toSize[i] = this.dot;
    }

    /** Lets a shape go: every dot drifts back to its place in the field. */
    drop(name) {
      const b = this.bodies.get(name);
      if (!b) return;
      for (const i of b.dots) this.letGo(i);
      this.byId[b.id] = null;
      this.bodies.delete(name);
      this.moving = true;
    }

    arrived(name) {
      const b = this.bodies.get(name);
      return b && b.dots.length ? b.home / b.dots.length : 0;
    }

    move(name, cx, cy) {
      const b = this.bodies.get(name);
      if (!b) return;
      b.dx += cx - b.cx;
      b.dy += cy - b.cy;
      if (Math.abs(cx - b.cx) + Math.abs(cy - b.cy) > 0.5) this.moving = true;
      b.cx = cx;
      b.cy = cy;
    }

    /** A ring runs outwards from (x, y) and nudges the dots it meets. */
    ring(x, y, force = 1) {
      if (this.rings.length > 4) this.rings.shift();
      this.rings.push({ x, y, t: 0, force, reach: 160 + 300 * force });
      this.moving = true;
    }

    /** A handful of resting dots leaves (x, y) in `colours`, cools down and drifts home. */
    burst(x, y, colours, force = 1) {
      const want = Math.min(this.n, Math.round(16 + 46 * force));
      for (let j = 0, k = 0; j < this.n && k < want; j++) {
        const i = this.order[j];
        if (this.who[i] || this.hot[i] > 0.3) continue;
        const q = i * 3;
        const turn = k * 2.39996; // the golden angle: even on all sides
        const speed = (120 + 560 * this.seed[i]) * Math.sqrt(force);
        this.p[q] = x + Math.cos(turn) * 6;
        this.p[q + 1] = y + Math.sin(turn) * 6;
        this.p[q + 2] = 0;
        this.v[q] = Math.cos(turn) * speed;
        this.v[q + 1] = Math.sin(turn) * speed;
        this.v[q + 2] = 0;
        this.c.set(colours[k % colours.length], q);
        this.hot[i] = 1;
        this.seen[i] = 1;
        this.wait[i] = 0;
        this.pull[i] = 0;
        k++;
      }
      this.moving = true;
    }

    /** Everything where it belongs, at once: for people who don't want movement. */
    snap() {
      for (let i = 0; i < this.n; i++) {
        const q = i * 3;
        const b = this.byId[this.who[i]];
        this.p[q] = b ? b.cx + this.local[q] : this.rest[i * 2];
        this.p[q + 1] = b ? b.cy + this.local[q + 1] : this.rest[i * 2 + 1];
        this.p[q + 2] = b ? this.local[q + 2] : 0;
        this.v[q] = this.v[q + 1] = this.v[q + 2] = 0;
        for (let k = 0; k < 3; k++) this.c[q + k] = this.to[q + k];
        this.size[i] = this.toSize[i];
        this.seen[i] = b ? 1 : this.restA[i];
        this.landed[i] = b ? 1 : 0;
        this.wait[i] = this.flash[i] = this.hot[i] = 0;
        this.pull[i] = 1;
      }
      for (const b of this.bodies.values()) {
        b.dx = b.dy = 0;
        b.home = b.dots.length;
      }
      this.rings = [];
      this.ry = this.rx = 0;
      this.write(0);
      this.moving = this.flying = false;
    }

    step(dt, a) {
      const h = Math.min(0.033, dt);
      const { p, v, c } = this;
      const turn = 1 - Math.exp(-h * 6);
      this.ry += (a.ry - this.ry) * turn;
      this.rx += (a.rx - this.rx) * turn;
      const sinY = Math.sin(this.ry), cosY = Math.cos(this.ry);
      const sinX = Math.sin(this.rx), cosX = Math.cos(this.rx);
      const tint = 1 - Math.exp(-h * 7);
      this.rings = this.rings.filter((r) => (r.t += h) < 0.9);
      const rings = this.rings.map((r) => {
        const k = r.t / 0.9;
        return { x: r.x, y: r.y, r: r.reach * (1 - (1 - k) ** 2.4), f: r.force * (1 - k) };
      });
      for (const b of this.bodies.values()) b.home = 0;
      let fast = 0, flying = 0;
      let first = 0, end = this.n; // the field is drawn first, shapes stand on it
      for (let i = 0; i < this.n; i++) {
        const q = i * 3;
        const b = this.byId[this.who[i]];
        let tx, ty, tz = 0;
        if (b) {
          const lx = this.local[q], ly = this.local[q + 1];
          let lz = this.local[q + 2];
          if (b.tilt) {
            if (a.breath > 0) lz += Math.sin(lx * 0.021 + ly * 0.013 + a.time * 1.6) * 4 * a.breath;
            const X = lx * cosY + lz * sinY;
            const Z0 = lz * cosY - lx * sinY;
            const Y = ly * cosX - Z0 * sinX;
            tz = ly * sinX + Z0 * cosX;
            const near = 1 + tz / 900;
            tx = b.cx + X * near;
            ty = b.cy + Y * near;
          } else {
            tx = b.cx + lx;
            ty = b.cy + ly;
            tz = lz;
          }
          // The page moved: what has arrived moves with it.
          if (this.landed[i]) {
            p[q] += b.dx;
            p[q + 1] += b.dy;
          }
        } else {
          tx = this.rest[i * 2];
          ty = this.rest[i * 2 + 1];
        }

        let ax, ay, az;
        if (this.wait[i] > 0) {
          this.wait[i] -= h;
          ax = -v[q] * 5;
          ay = -v[q + 1] * 5;
          az = -v[q + 2] * 5;
          fast++;
          flying++;
        } else {
          const g = (this.pull[i] = Math.min(1, this.pull[i] + h * (b ? 2.6 : 1.5)));
          const own = 0.75 + 0.5 * this.seed[i];
          const k = (b ? (this.landed[i] ? 175 : 92) : 34) * own * g * g;
          const damp = 2 * Math.sqrt(Math.max(k, 6)) * (this.landed[i] ? 0.74 : 0.84);
          ax = (tx - p[q]) * k - v[q] * damp;
          ay = (ty - p[q + 1]) * k - v[q + 1] * damp;
          az = (tz - p[q + 2]) * k - v[q + 2] * damp;
        }

        // The pointer: dots make way for it and light up.
        let lit = 0;
        if (a.feel > 0.01) {
          const ex = p[q] - a.px, ey = p[q + 1] - a.py;
          const d2 = ex * ex + ey * ey;
          if (d2 < REACH * REACH) {
            const d = Math.sqrt(d2) + 0.001;
            const w = (1 - d / REACH) * a.feel;
            const f = (w * w * (b ? 4200 : 1300)) / d;
            ax += ex * f;
            ay += ey * f;
            if (b) az += w * 2300;
            lit = w;
          }
        }
        for (const r of rings) {
          const ex = p[q] - r.x, ey = p[q + 1] - r.y;
          const d = Math.sqrt(ex * ex + ey * ey) + 0.001;
          const off = Math.abs(d - r.r);
          if (off > 44) continue;
          const w = (1 - off / 44) * r.f;
          const f = (w * 3200) / d;
          ax += ex * f;
          ay += ey * f;
          lit = Math.max(lit, w * 0.95);
        }

        v[q] += ax * h;
        v[q + 1] += ay * h;
        v[q + 2] += az * h;
        p[q] += v[q] * h;
        p[q + 1] += v[q + 1] * h;
        p[q + 2] += v[q + 2] * h;

        if (b) {
          if (this.landed[i]) b.home++;
          else if (this.wait[i] <= 0 && this.pull[i] > 0.4 && Math.abs(tx - p[q]) + Math.abs(ty - p[q + 1]) < 5) {
            this.landed[i] = 1;
            this.flash[i] = 1;
            b.home++;
          }
        } else this.landed[i] = 0;

        const hot = (this.hot[i] = Math.max(0, this.hot[i] - h * 1.2));
        const speed = Math.abs(v[q]) + Math.abs(v[q + 1]) + Math.abs(v[q + 2]);
        if (speed > 6 || hot > 0 || this.flash[i] > 0.06) fast++;
        if (speed > 60 || hot > 0 || this.flash[i] > 0.06) flying++;
        this.flash[i] *= Math.exp(-h * 5);
        const want = b ? 1 : Math.max(hot, Math.min(1, this.restA[i] * (1 + lit * 4) + (this.restA[i] > 0 ? lit * 0.16 : 0)));
        this.seen[i] += (want - this.seen[i]) * (b ? tint : 1 - Math.exp(-h * 12));
        this.size[i] += (this.toSize[i] - this.size[i]) * tint;
        if (hot < 0.35) for (let k = 0; k < 3; k++) c[q + k] += (this.to[q + k] - c[q + k]) * tint;
        this.lit(i, lit, b, b ? --end : first++);
      }
      for (const b of this.bodies.values()) b.dx = b.dy = 0;
      const turning = Math.abs(a.ry - this.ry) + Math.abs(a.rx - this.rx) > 0.004;
      this.moving = fast > this.n * 0.002 || rings.length > 0 || turning;
      // More than a shape that breathes: this needs every picture the screen can show.
      this.flying = flying > this.n * 0.002 || rings.length > 0;
    }

    /** What the canvas gets for one dot, as the `slot`th it draws. */
    lit(i, lit, b, slot) {
      const q = i * 3, o = slot * F;
      let glow = this.flash[i] * 0.7;
      if (b && b.scan !== null) {
        const off = Math.abs(this.local[q + 1] - b.scan);
        if (off < 15) glow = Math.max(glow, 1 - off / 15);
      }
      const way = b && !this.landed[i] ? 0.2 : 0;
      const white = Math.min(0.8, glow * 0.75 + way * 0.4 + (b ? lit * 0.3 : 0));
      const out = this.out;
      out[o] = this.p[q];
      out[o + 1] = this.p[q + 1];
      out[o + 2] = Math.max(0.4, this.size[i] * (1 + this.p[q + 2] / 420 + glow * 0.4 + this.hot[i] * 1.2 + lit * (b ? 0.25 : 0.9)));
      const t = this.bright;
      out[o + 3] = this.c[q] + (t[0] - this.c[q]) * white;
      out[o + 4] = this.c[q + 1] + (t[1] - this.c[q + 1]) * white;
      out[o + 5] = this.c[q + 2] + (t[2] - this.c[q + 2]) * white;
      out[o + 6] = this.seen[i];
    }
    write(lit) {
      let first = 0, end = this.n;
      for (let i = 0; i < this.n; i++) {
        const b = this.byId[this.who[i]];
        this.lit(i, lit, b, b ? --end : first++);
      }
    }
  }
  /** What a dot turns towards when it lights up: cream (dark look) or deep green (light look). */
  Cloud.prototype.bright = [1, 0.98, 0.92];

  // ───────────────────────────────────────────────────────────── shapes

  // The kinds of files, and how much of a drive each takes in the drawing.
  const KINDS = ["photos", "photos", "photos", "videos", "videos", "documents", "documents", "audio", "archives"];

  /** 5 by 7 dot letters, one row a number. */
  const FONT = {
    0: [14, 17, 17, 17, 17, 17, 14], 1: [4, 12, 4, 4, 4, 4, 14], 2: [14, 17, 1, 6, 8, 16, 31], 3: [14, 17, 1, 6, 1, 17, 14],
    4: [2, 6, 10, 18, 31, 2, 2], 5: [31, 16, 30, 1, 1, 17, 14], 6: [6, 8, 16, 30, 17, 17, 14], 7: [31, 1, 2, 4, 8, 8, 8],
    8: [14, 17, 17, 14, 17, 17, 14], 9: [14, 17, 17, 15, 1, 2, 12], "%": [24, 25, 2, 4, 8, 19, 3], K: [17, 18, 20, 24, 20, 18, 17], M: [17, 27, 21, 21, 17, 17, 17],
  };
  /** Narrow signs: their own width. */
  const NARROW = { ",": [2, [0, 0, 0, 0, 0, 1, 2]], ".": [1, [0, 0, 0, 0, 0, 0, 1]], " ": [2, [0, 0, 0, 0, 0, 0, 0]], "…": [5, [0, 0, 0, 0, 0, 0, 21]] };

  const Shapes = {
    /** A number as a dot matrix, as large as fits. */
    matrix(text, w, h, colour, cy = 0) {
      const glyphs = [...String(text)].map((ch) => NARROW[ch] || [5, FONT[ch] || NARROW[" "][1]]);
      const cols = glyphs.reduce((s, g) => s + g[0] + 1, -1);
      const pitch = Math.min(h / 7, w / cols);
      const rows = [];
      let x = (-(cols - 1) / 2) * pitch;
      for (const [width, bits] of glyphs) {
        for (let r = 0; r < 7; r++)
          for (let b = 0; b < width; b++)
            if (bits[r] & (1 << (width - 1 - b))) rows.push(x + b * pitch, cy + (r - 3) * pitch, 7, ...colour, pitch * 0.4);
        x += (width + 1) * pitch;
      }
      return points(rows);
    },

    /** A picture (the app's icon) as a relief of dots. */
    picture(img, size, max, dark) {
      const g = Math.max(20, Math.min(Math.floor(Math.sqrt(max)), Math.floor(size / 4.4)));
      const c = document.createElement("canvas");
      c.width = c.height = g;
      const pen = c.getContext("2d", { willReadFrequently: true });
      pen.imageSmoothingQuality = "high";
      pen.drawImage(img, 0, 0, g, g);
      const px = pen.getImageData(0, 0, g, g).data;
      const pitch = size / g;
      const rows = [];
      for (let j = 0; j < g; j++)
        for (let i = 0; i < g; i++) {
          const at = (j * g + i) * 4;
          if (px[at + 3] < 130) continue;
          const [r, gr, b] = [px[at] / 255, px[at + 1] / 255, px[at + 2] / 255];
          const l = 0.2126 * r + 0.7152 * gr + 0.0722 * b;
          // The green tile stays a quiet field, what stands on it comes forward.
          const front = l > 0.3 && gr < r + 0.07;
          rows.push((i - (g - 1) / 2) * pitch, (j - (g - 1) / 2) * pitch, front ? 8 + l * 22 : -6, ...(front ? [r, gr, b].map((v) => (dark ? v : v * (1.02 - l * 0.3))) : [r * 0.8, gr * 0.8 + 0.05, b * 0.8 + 0.05]), pitch * (front ? 0.42 : 0.27));
        }
      return points(rows);
    },

    /**
     * A drive, card or phone, with its memory inside. Each kind of file has its own colour;
     * the kinds that are switched on light up. `on` is a Set of kinds.
     */
    device(kind, w, h, on, P) {
      const form = DEVICE[kind] || DEVICE.external;
      const [cols, rows] = form.size;
      const pitch = Math.min(w / cols, h / rows);
      const inside = (i, j) => i >= 0 && j >= 0 && i < cols && j < rows && form.body(i, j);
      const all = on.has("everything");
      const seed = numbers(cols * rows + 8, 31);
      const out = [];
      let run = 0, now = KINDS[0], pick = 0;
      for (let j = 0; j < rows; j++)
        for (let i = 0; i < cols; i++) {
          if (!inside(i, j)) continue;
          const x = (i - (cols - 1) / 2) * pitch, y = (j - (rows - 1) / 2) * pitch;
          const edge = !inside(i - 1, j) || !inside(i + 1, j) || !inside(i, j - 1) || !inside(i, j + 1);
          if (edge) {
            // A front and a back edge: the drive is a solid thing when it turns.
            out.push(x, y, 9, ...P.teal, pitch * 0.4);
            out.push(x, y, -15, ...P.tealDim, pitch * 0.3);
            continue;
          }
          const part = form.part(i, j);
          if (part === "mark") out.push(x, y, 13, ...P.cream, pitch * 0.4);
          else if (part === "mem") {
            // Files lie in runs of neighbouring blocks, as they do on a real drive.
            if (run <= 0) {
              run = 2 + Math.floor(seed[pick % seed.length] * 6);
              now = KINDS[Math.floor(seed[(pick + 5) % seed.length] * KINDS.length)];
              pick++;
            }
            run--;
            const live = all || on.has(now);
            out.push(x, y, live ? 6 : -2, ...(live ? P[now] : P.quiet), pitch * (live ? 0.41 : 0.24));
          }
        }
      return points(out);
    },

    /**
     * The arrow of the app's icon: three small dots grow into a thick arc that ends in a tip.
     * `done` (0 to 1) is how far it has come round; null while the scan can't say.
     */
    arrow(size, done, P) {
      const R = size * 0.4;
      const pitch = Math.max(5.4, size / 50);
      const sweep = (274 * Math.PI) / 180;
      const from = (-78 * Math.PI) / 180;
      const steps = Math.round((R * sweep) / (pitch * 1.18));
      const out = [];
      const place = (x, y, k, r) => {
        const lit = done !== null && k <= done + 1e-6 && done > 0;
        out.push(x, y, lit ? 10 : 0, ...(lit ? mix(P.coral, P.amber, clamp(k * 1.5, 0, 1)) : P.quiet), lit ? r : r * 0.6);
      };
      for (let s = 0; s <= steps; s++) {
        const k = s / steps;
        const a = from - sweep * k;
        const thick = 1 + Math.round(3 * clamp(k * 1.7, 0, 1)); // 1 row at the start, 4 at the end
        const r = pitch * (0.3 + 0.13 * clamp(k * 2.2, 0, 1));
        for (let t = 0; t < thick; t++) {
          const rr = R + (t - (thick - 1) / 2) * pitch;
          place(Math.cos(a) * rr, Math.sin(a) * rr, k * 0.965, r);
        }
      }
      // The tip, pointing on along the circle.
      const end = from - sweep;
      const [ux, uy] = [Math.cos(end), Math.sin(end)]; // outwards
      const [vx, vy] = [Math.sin(end), -Math.cos(end)]; // onwards
      for (let row = 0; row < 7; row++) {
        const wide = 7 - row;
        for (let c = 0; c < wide; c++) {
          const off = (c - (wide - 1) / 2) * pitch * 1.12;
          const on = (row + 1) * pitch * 0.95;
          place(ux * (R + off) + vx * on, uy * (R + off) + vy * on, 0.97 + row * 0.005, pitch * 0.43);
        }
      }
      return points(out);
    },

    /** The outlines of things on the page, in window pixels: the dots become the interface. */
    outlines(list, max, P) {
      const boxes = list.filter((b) => b.w > 8 && b.h > 8);
      const around = boxes.reduce((s, b) => s + 2 * (b.w + b.h), 0);
      const gap = Math.max(7, around / Math.max(1, max));
      const out = [];
      for (const b of boxes) {
        const r = Math.min(b.r, b.w / 2, b.h / 2);
        const legs = [b.w - 2 * r, (Math.PI * r) / 2, b.h - 2 * r, (Math.PI * r) / 2];
        const long = 2 * (legs[0] + legs[1] + legs[2] + legs[3]);
        const n = Math.max(8, Math.round(long / gap));
        const colour = P[b.tone] || P.teal;
        for (let i = 0; i < n; i++) {
          let d = (i / n) * long;
          let x = b.x + r, y = b.y, dir = 0;
          for (let s = 0; s < 8; s++) {
            const leg = legs[s % 4];
            const [cx, cy] = [Math.cos(dir), Math.sin(dir)];
            if (s % 2 === 0) {
              const go = Math.min(d, leg);
              x += cx * go;
              y += cy * go;
            } else {
              const th = r > 0 ? Math.min(d, leg) / r : 0;
              x += r * (Math.sin(th) * cx - (1 - Math.cos(th)) * cy);
              y += r * (Math.sin(th) * cy + (1 - Math.cos(th)) * cx);
              dir += Math.PI / 2;
            }
            d -= leg;
            if (d <= 0) break;
          }
          out.push(x, y, 0, ...colour, 1.7);
        }
      }
      return points(out);
    },

    /** One line of text on the page, as dots exactly where its letters are. */
    words(el, colour, max) {
      const cs = getComputedStyle(el);
      const box = el.getBoundingClientRect();
      const px = parseFloat(cs.fontSize);
      if (!box.width || box.height > px * 1.9) return points([]);
      const cell = Math.max(2.6, Math.sqrt((box.width * box.height * 0.3) / Math.max(1, max)));
      const c = document.createElement("canvas");
      c.width = Math.ceil(box.width / cell);
      c.height = Math.ceil(box.height / cell);
      const pen = c.getContext("2d", { willReadFrequently: true });
      pen.font = `${cs.fontWeight} ${px / cell}px ${cs.fontFamily}`;
      pen.textAlign = "center";
      pen.textBaseline = "middle";
      pen.fillText(el.textContent.trim(), c.width / 2, c.height / 2 + (px / cell) * 0.05);
      const d = pen.getImageData(0, 0, c.width, c.height).data;
      const out = [];
      for (let j = 0; j < c.height; j++)
        for (let i = 0; i < c.width; i++)
          if (d[(j * c.width + i) * 4 + 3] > 115) out.push(box.left + (i + 0.5) * cell, box.top + (j + 0.5) * cell, 0, ...colour, cell * 0.42);
      return points(out);
    },

    together(list) {
      const d = new Float32Array(list.reduce((s, p) => s + p.d.length, 0));
      let at = 0;
      for (const p of list) {
        d.set(p.d, at);
        at += p.d.length;
      }
      return { n: d.length / F, d };
    },
  };

  /** A rounded box of cells. */
  const box = (cols, rows, r) => (i, j) => {
    const x = Math.max(r - i, i - (cols - 1 - r), 0), y = Math.max(r - j, j - (rows - 1 - r), 0);
    return x * x + y * y <= (r + 0.35) * (r + 0.35);
  };
  const phoneBody = box(20, 36, 4);
  const pageBody = (i, j) => box(26, 32, 2)(i, j) && !(i - j > 18);
  const DEVICE = {
    removable: {
      size: [26, 32],
      body: (i, j) => box(26, 32, 2)(i, j) && !(i - j > 18),
      part: (i, j) => (j >= 3 && j <= 7 ? (i >= 4 && i <= 19 && (i - 4) % 4 < 2 ? "mark" : "") : j >= 11 && j <= 28 && i >= 3 && i <= 22 ? "mem" : ""),
    },
    external: {
      size: [38, 25],
      body: box(38, 25, 4),
      part: (i, j) => (i >= 32 && i <= 33 && j >= 18 && j <= 19 ? "mark" : i >= 4 && i <= 28 && j >= 4 && j <= 20 ? "mem" : i >= 32 && i <= 33 && j >= 5 && j <= 14 && j % 2 ? "mark" : ""),
    },
    internal: {
      size: [30, 36],
      body: box(30, 36, 3),
      part: (i, j) => {
        const d = Math.hypot(i - 14.5, j - 14.5);
        // The arm, from its pivot to the platter.
        const along = (j - 17) / 13;
        if (j >= 17 && j <= 30 && Math.abs(i - (16 + along * 7.5)) < 0.9) return "mark";
        if (Math.hypot(i - 23.5, j - 30) < 1.7 || d < 1.6) return "mark";
        return d > 3 && d < 11.4 ? "mem" : "";
      },
    },
    android: {
      size: [20, 36],
      body: phoneBody,
      part: (i, j) => (j === 2 && i >= 8 && i <= 11 ? "mark" : j >= 5 && j <= 30 && i >= 3 && i <= 16 ? "mem" : j === 33 && i >= 7 && i <= 12 ? "mark" : ""),
    },
    "ios-backup": {
      size: [20, 36],
      body: phoneBody,
      part: (i, j) => {
        const c = Math.abs(i - 9.5);
        if ((c < 1 && j >= 10 && j <= 22) || (j >= 18 && j <= 23 && Math.abs(c - (23 - j)) < 1)) return "mark";
        if (c < 7 && j >= 9 && j <= 24 && c < 3 + (24 - j) * 0.2 && c < 8) return "";
        return j >= 5 && j <= 30 && i >= 3 && i <= 16 ? "mem" : j === 33 && i >= 7 && i <= 12 ? "mark" : "";
      },
    },
    image: {
      size: [26, 32],
      body: pageBody,
      part: (i, j) => {
        const d = Math.hypot(i - 12.5, j - 18);
        if (d < 1.6) return "mark";
        return d > 2.8 && d < 9.4 ? "mem" : "";
      },
    },
  };

  // ───────────────────────────────────────────────────────────── on the screen

  const VERT = `
attribute vec3 aPos;
attribute vec4 aColour;
uniform vec2 uSize;
uniform float uScale;
varying vec4 vColour;
varying float vEdge;
void main() {
  gl_Position = vec4(aPos.x / uSize.x * 2.0 - 1.0, 1.0 - aPos.y / uSize.y * 2.0, 0.0, 1.0);
  float d = max(1.5, aPos.z * 2.0 * uScale + 1.0);
  gl_PointSize = d;
  vEdge = 1.2 / d;
  vColour = aColour;
}`;
  const FRAG = `
precision mediump float;
varying vec4 vColour;
varying float vEdge;
void main() {
  float d = length(gl_PointCoord - 0.5);
  float a = (1.0 - smoothstep(0.5 - vEdge, 0.5, d)) * vColour.a;
  gl_FragColor = vec4(vColour.rgb * a, a);
}`;
  /** How long a shape breathes by itself after the last movement of the pointer. */
  const BREATH_MS = 12000;
  /** Breathing is slow: this many milliseconds between two pictures look just as smooth. */
  const BREATH_STEP = 42;
  /**
   * What the computer can keep up with, from all of it to a still picture. The design is the
   * same everywhere; an old computer gets fewer pictures a second and fewer dots in the field.
   */
  const LEVELS = [
    { sharp: 2, dots: 4400, step: 0 },
    { sharp: 1, dots: 4400, step: 0 },
    { sharp: 1, dots: 3000, step: 31 },
  ];

  /**
   * `palette()` answers the colours of the look now: { dark, rest, strength, bright, teal, … },
   * each colour red, green, blue from 0 to 1. Answers null when the computer can't draw them.
   * `level` is what this computer kept up with the last time.
   */
  function start(canvas, palette, level = 0) {
    // The window keeps showing the last picture, so nothing is drawn while the dots sleep.
    const wish = { alpha: true, antialias: false, depth: false, premultipliedAlpha: true, powerPreference: "low-power" };
    let gl = canvas.getContext("webgl", { ...wish, failIfMajorPerformanceCaveat: true });
    if (!gl) {
      // No graphics card to draw with: the processor does it, so it gets less to do.
      gl = canvas.getContext("webgl", wish);
      level = Math.max(level, 2);
    }
    if (!gl) return null;
    const info = gl.getExtension("WEBGL_debug_renderer_info");
    if (/swiftshader|basic render|warp|llvmpipe|software/i.test((info && gl.getParameter(info.UNMASKED_RENDERER_WEBGL)) || "")) level = Math.max(level, 2);
    level = clamp(Math.round(level) || 0, 0, LEVELS.length - 1);
    let uSize, uScale;
    const setup = () => {
      const make = (type, src) => {
        const s = gl.createShader(type);
        gl.shaderSource(s, src);
        gl.compileShader(s);
        return s;
      };
      const prog = gl.createProgram();
      gl.attachShader(prog, make(gl.VERTEX_SHADER, VERT));
      gl.attachShader(prog, make(gl.FRAGMENT_SHADER, FRAG));
      gl.linkProgram(prog);
      if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) return false;
      gl.useProgram(prog);
      gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
      const pos = gl.getAttribLocation(prog, "aPos"), col = gl.getAttribLocation(prog, "aColour");
      gl.enableVertexAttribArray(pos);
      gl.vertexAttribPointer(pos, 3, gl.FLOAT, false, 28, 0);
      gl.enableVertexAttribArray(col);
      gl.vertexAttribPointer(col, 4, gl.FLOAT, false, 28, 12);
      gl.enable(gl.BLEND);
      gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
      uSize = gl.getUniformLocation(prog, "uSize");
      uScale = gl.getUniformLocation(prog, "uScale");
      return true;
    };
    if (!setup()) return null;

    let cloud = new Cloud(LEVELS[level].dots);
    /** What each shape is and where: name → { el, build, key, tilt }. */
    const held = new Map();
    let W = 0, H = 0, scale = 1, P = palette(), calm = false, dead = false;
    let raf = 0, last = 0, lastInput = performance.now(), slow = 0, seenFrames = 0;
    let px = -999, py = -999, feel = 0, wantFeel = 0, sweepAt = 0, working = false;
    const input = { px: 0, py: 0, feel: 0, ry: 0, rx: 0, breath: 0, time: 0 };

    const paint = () => {
      P = palette();
      cloud.bright = P.bright;
      cloud.lay(W, H, P.rest, P.strength, P.dark ? 1.25 : 1.35);
    };
    const size = (force) => {
      const w = window.innerWidth, h = window.innerHeight;
      if (!force && w === W && h === H) return;
      W = w;
      H = h;
      canvas.width = Math.round(W * scale);
      canvas.height = Math.round(H * scale);
      gl.viewport(0, 0, canvas.width, canvas.height);
      paint();
      for (const name of held.keys()) build(name, true);
    };

    /** Makes a shape again, for its place as large as it is now. */
    const build = (name, quick) => {
      const s = held.get(name);
      const r = s.el.getBoundingClientRect();
      if (r.width < 20 || r.height < 20) return;
      s.w = r.width;
      s.h = r.height;
      const shape = s.make(r.width, r.height, P);
      if (shape && shape.n) cloud.set(name, shape, r.left + r.width / 2, r.top + r.height / 2, { tilt: s.tilt, keep: s.keep, quick: quick || s.quick });
    };

    /** The page around a shape changed, so its place has another size now. */
    const sizes = window.ResizeObserver && new ResizeObserver(() => {
      for (const [name, s] of held) {
        const r = s.el.getBoundingClientRect();
        if (Math.abs(r.width - s.w) + Math.abs(r.height - s.h) > 1.5) build(name, true);
      }
      wake();
    });

    /** The computer can't keep up: less to draw, and at last a still picture. */
    const ease = () => {
      if (level + 1 >= LEVELS.length) {
        calm = true;
        document.documentElement.classList.add("calm");
        return;
      }
      level++;
      if (LEVELS[level].dots !== cloud.n) {
        const old = cloud;
        cloud = new Cloud(LEVELS[level].dots);
        for (const key of ["p", "v", "c", "size", "seen"]) cloud[key].set(old[key].subarray(0, cloud[key].length));
        cloud.fresh = false;
      }
      scale = Math.min(window.devicePixelRatio || 1, LEVELS[level].sharp);
      size(true);
    };

    const draw = () => {
      gl.uniform2f(uSize, W, H);
      gl.uniform1f(uScale, scale);
      gl.bufferData(gl.ARRAY_BUFFER, cloud.out, gl.DYNAMIC_DRAW);
      gl.clearColor(0, 0, 0, 0);
      gl.clear(gl.COLOR_BUFFER_BIT);
      gl.drawArrays(gl.POINTS, 0, cloud.n);
    };
    const follow = () => {
      for (const [name, s] of held) {
        const r = s.el.getBoundingClientRect();
        if (r.width) cloud.move(name, r.left + r.width / 2, r.top + r.height / 2);
      }
    };

    const frame = (now) => {
      raf = 0;
      if (dead || document.hidden) return;
      if (calm) {
        follow();
        cloud.snap();
        draw();
        return;
      }
      const breathing = held.has("hero") && document.hasFocus() && now - lastInput < BREATH_MS;
      // Nothing but breathing needs few pictures. 120 Hz screens: every other one is enough.
      const quietly = !cloud.flying && !sweepAt && now - lastInput > 900;
      const pace = Math.max(LEVELS[level].step, working ? 31 : 0);
      const step = Math.max(10, pace, quietly ? BREATH_STEP : 0);
      if (last && now - last < step - 4) return again();
      const dt = last ? (now - last) / 1000 : 0.016;
      // Half a second in which most pictures came too late: one level down.
      if (last && dt < 0.5 && !quietly) {
        seenFrames++;
        if (dt > (pace ? 0.056 : 0.034)) slow++;
        if (seenFrames >= 24) {
          if (slow > 15) ease();
          seenFrames = slow = 0;
          if (calm) return again();
        }
      }
      last = now;
      follow();
      feel += (wantFeel - feel) * Math.min(1, dt * 12);
      input.px = px;
      input.py = py;
      input.feel = feel;
      const hero = cloud.bodies.get("hero");
      if (hero) {
        const t = now / 1000;
        const lean = wantFeel > 0;
        input.ry = lean ? clamp(((px - hero.cx) / W) * 1.1, -0.6, 0.6) : breathing ? Math.sin(t * 0.55) * 0.3 : 0;
        input.rx = lean ? clamp(((hero.cy - py) / H) * 0.55, -0.35, 0.35) : breathing ? Math.cos(t * 0.4) * 0.08 : 0;
        input.breath = breathing ? 1 : 0;
        input.time = t;
        // One line of light passes down the shape when something about it changed.
        const k = sweepAt ? (now - sweepAt) / 850 : 2;
        const tall = (held.get("hero").h || 0) + 40;
        hero.scan = k <= 1 ? (k - 0.5) * tall : null;
        if (k > 1) sweepAt = 0;
      }
      for (let left = Math.min(0.1, dt); left > 0.001; left -= 0.033) cloud.step(Math.min(0.033, left), input);
      draw();
      if (cloud.moving || breathing || sweepAt || now - lastInput < 700 || Math.abs(feel - wantFeel) > 0.02) again();
      else last = 0;
    };
    const again = () => {
      if (!raf) raf = requestAnimationFrame(frame);
    };
    const wake = () => {
      if (!dead && !document.hidden) again();
    };
    const touched = () => {
      lastInput = performance.now();
      wake();
    };

    const CONTROL = "button, summary, label, [role='button']";
    const rgbOf = (el) => P[(el.closest("[data-tone]") || {}).dataset?.tone] || P.teal;
    const quiet = { passive: true };
    window.addEventListener("pointermove", (e) => {
      px = e.clientX;
      py = e.clientY;
      wantFeel = 1;
      touched();
    }, quiet);
    window.addEventListener("pointerdown", (e) => {
      px = e.clientX;
      py = e.clientY;
      if (!calm) cloud.ring(px, py, e.target.closest?.(CONTROL) ? 0.8 : 0.4);
      touched();
    }, quiet);
    window.addEventListener("click", (e) => {
      const on = e.target.closest?.("button, summary");
      if (!on || calm) return;
      let [x, y] = [e.clientX, e.clientY];
      if (!e.detail) {
        const r = on.getBoundingClientRect();
        [x, y] = [r.left + r.width / 2, r.top + r.height / 2];
      }
      cloud.burst(x, y, [rgbOf(on)], 0.6);
      touched();
    }, { capture: true, passive: true });
    document.documentElement.addEventListener("pointerleave", () => {
      wantFeel = 0;
      touched();
    }, quiet);
    window.addEventListener("scroll", wake, { capture: true, passive: true });
    window.addEventListener("resize", () => {
      size();
      touched();
    });
    window.addEventListener("focus", touched);
    document.addEventListener("visibilitychange", () => {
      last = 0;
      touched();
    });
    canvas.addEventListener("webglcontextlost", (e) => {
      e.preventDefault();
      dead = true;
      document.documentElement.classList.remove("dots-on");
    });
    canvas.addEventListener("webglcontextrestored", () => {
      if (!setup()) return;
      dead = false;
      document.documentElement.classList.add("dots-on");
      size(true);
      touched();
    });

    scale = Math.min(window.devicePixelRatio || 1, LEVELS[level].sharp);
    size(true);
    document.documentElement.classList.add("dots-on");
    touched();

    let formEnd = null;
    return {
      /** The dots become `make(width, height, palette)` in the middle of `el`. */
      show(name, el, make, o = {}) {
        held.set(name, { el, make, tilt: !!o.tilt, keep: !!o.keep, quick: !!o.quick });
        if (sizes) sizes.observe(el);
        build(name);
        wake();
      },
      drop(name) {
        held.delete(name);
        cloud.drop(name);
        wake();
      },
      /**
       * The dots fly to the outlines of `els` and make them; after `ms` the real things
       * stand there (`done`), and the dots go on. A click or a key hurries it along.
       */
      form(els, ms, done) {
        // Another one is still being made: it is there at once.
        if (formEnd) formEnd(false);
        const end = (letGo) => {
          if (formEnd !== end) return;
          formEnd = null;
          clearTimeout(timer);
          window.removeEventListener("pointerdown", hurry, true);
          window.removeEventListener("keydown", hurry, true);
          done();
          if (letGo) cloud.drop("ui");
          wake();
        };
        const hurry = () => end(true);
        if (calm || dead || document.hidden) {
          done();
          return;
        }
        const boxes = [], words = [];
        for (const el of els) {
          if (el.dataset.form === "words") words.push(Shapes.words(el, P.cream, 700));
          else {
            const r = el.getBoundingClientRect();
            if (r.bottom < 0 || r.top > H) continue;
            boxes.push({ x: r.left, y: r.top, w: r.width, h: r.height, r: parseFloat(getComputedStyle(el).borderTopLeftRadius) || 0, tone: el.dataset.tone });
          }
        }
        const shape = Shapes.together([...words, Shapes.outlines(boxes, 1300, P)]);
        formEnd = end;
        const timer = setTimeout(hurry, ms);
        window.addEventListener("pointerdown", hurry, true);
        window.addEventListener("keydown", hurry, true);
        if (shape.n) cloud.set("ui", shape, 0, 0, { quick: ms < 600 });
        touched();
      },
      sweep() {
        if (calm) return;
        sweepAt = performance.now();
        wake();
      },
      burst(x, y, tone, force) {
        if (calm || document.hidden || !document.hasFocus()) return;
        cloud.burst(x, y, [P[tone] || P.teal], force);
        wake();
      },
      /** The look changed: the colours are read again. */
      repaint() {
        paint();
        for (const name of held.keys()) build(name, true);
        wake();
      },
      /** While a scan runs the computer works for the scan: half the pictures. */
      setWorking(on) {
        working = on;
      },
      /** What this computer keeps up with, for the next start. */
      level: () => level,
      setCalm(on) {
        calm = on;
        last = 0;
        wake();
      },
    };
  }

  window.RecovDots = { start, Shapes, Cloud };
})();
