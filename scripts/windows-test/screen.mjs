// What the search engine's screen says, read from its screen file by the test
// itself. The rules are those of src-tauri/src/core/progress.rs, on purpose: the
// test compares what they give with what RecovMe's window was told.
// The size the engine draws for: a longer line goes on in the next row.
const ROWS = 24, COLS = 80;
const blank = () => Array(COLS).fill(" ");

export class Screen {
  rows = Array.from({ length: ROWS }, blank);
  r = 0; c = 0; saved = [0, 0]; top = 0; bottom = ROWS - 1; state = ""; params = "";

  up() { if (this.top < this.bottom) { this.rows.splice(this.top, 1); this.rows.splice(this.bottom, 0, blank()); } }
  down() { if (this.top < this.bottom) { this.rows.splice(this.bottom, 1); this.rows.splice(this.top, 0, blank()); } }

  next() { if (this.r === this.bottom) this.up(); else if (this.r < ROWS - 1) this.r++; }

  feed(bytes) {
    for (const b of bytes) {
      const ch = String.fromCharCode(b);
      if (this.state === "esc") {
        this.state = "";
        if (ch === "[") { this.state = "csi"; this.params = ""; }
        else if ("()*+".includes(ch)) this.state = "set";
        else if (ch === "M") this.r === this.top ? this.down() : (this.r = Math.max(0, this.r - 1));
        else if (ch === "D") this.r === this.bottom ? this.up() : (this.r = Math.min(ROWS - 1, this.r + 1));
        else if (ch === "7") this.saved = [this.r, this.c];
        else if (ch === "8") [this.r, this.c] = this.saved;
        else if (ch === "c") Object.assign(this, new Screen());
      } else if (this.state === "set") this.state = "";
      else if (this.state === "csi") {
        if (b >= 0x40 && b <= 0x7e) { this.state = ""; this.code(ch); }
        else if ((this.params += ch).length > 32) this.state = "";
      } else if (b === 0x1b) this.state = "esc";
      else if (ch === "\r") this.c = 0;
      else if (ch === "\n") this.next();
      else if (b === 8) this.c = Math.max(0, this.c - 1);
      else if (b === 9) this.c = Math.min((Math.floor(this.c / 8) + 1) * 8, COLS - 1);
      else if (b >= 0x20 && b !== 0x7f && (b < 0x80 || b > 0xbf)) { // not the rest of a letter such as "é"
        this.rows[this.r][this.c++] = ch;
        if (this.c === COLS) { this.c = 0; this.next(); }
      }
    }
  }

  code(f) {
    if (this.params.startsWith("?") && f !== "J" && f !== "K") return;
    const n = this.params.replace(/^[?>=]+/, "").split(";").map((x) => (/^\d+$/.test(x) ? +x : 0));
    const p = (i, d) => (n[i] > 0 ? n[i] : d);
    const inR = (v) => Math.min(v, ROWS - 1), inC = (v) => Math.min(v, COLS - 1);
    const c = Math.min(this.c, COLS), k = p(0, 1);
    const row = this.rows[this.r];
    if (f === "H" || f === "f") { this.r = inR(p(0, 1) - 1); this.c = inC(p(1, 1) - 1); }
    else if (f === "d") this.r = inR(k - 1);
    else if (f === "G" || f === "`") this.c = inC(k - 1);
    else if (f === "A") this.r = Math.max(0, this.r - k);
    else if (f === "B" || f === "e") this.r = inR(this.r + k);
    else if (f === "C" || f === "a") this.c = inC(this.c + k);
    else if (f === "D") this.c = Math.max(0, this.c - k);
    else if (f === "K") n[0] === 1 ? row.fill(" ", 0, Math.min(c, COLS - 1) + 1) : n[0] === 2 ? row.fill(" ") : row.fill(" ", c);
    else if (f === "J") {
      if (n[0] === 1) this.rows.slice(0, this.r).forEach((x) => x.fill(" "));
      else if (n[0] === 2 || n[0] === 3) this.rows.forEach((x) => x.fill(" "));
      else { row.fill(" ", c); this.rows.slice(this.r + 1).forEach((x) => x.fill(" ")); }
    } else if (f === "X") row.fill(" ", c, Math.min(c + k, COLS));
    else if (f === "P") this.rows[this.r] = [...row.slice(0, c), ...row.slice(c + k), ...blank()].slice(0, COLS);
    else if (f === "@") this.rows[this.r] = [...row.slice(0, c), ...Array(k).fill(" "), ...row.slice(c)].slice(0, COLS);
    else if (f === "r") { this.top = inR(p(0, 1) - 1); this.bottom = inR(p(1, ROWS) - 1); this.r = this.c = 0; }
    else if (f === "L" || f === "M") {
      const was = this.top;
      this.top = this.r;
      for (let i = 0; i < k; i++) f === "L" ? this.down() : this.up();
      this.top = was;
    }
  }

  /** "46799360/134182912", or null while the screen doesn't say it. */
  sectors() {
    const text = this.rows.map((r) => r.join("").trimEnd()).join("\n");
    const m = [...text.matchAll(/Pass (\d+) - Reading sector\s+(\d+)\/(\d+), (\d+) files? found/g)].at(-1);
    return m ? { read: +m[2], total: +m[3] } : null;
  }
}
