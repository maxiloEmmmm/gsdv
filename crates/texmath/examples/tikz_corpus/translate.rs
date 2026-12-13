//! The dvipdfmx reference's drawing items in the gsdv driver's terms:
//! each construct that pgfsys-dvipdfmx.def writes differently from
//! pgfsys-gsdv.def is rewritten into the gsdv specials with the same
//! meaning, resolving dvipdfmx's named resources from PGF's page boxes
//! (`\pgfutil@abc`, `\pgfutil@abb`) of the same document. Everything
//! else passes unchanged, so that both item lists can go through
//! `texmath::pgf::parse` and be compared op by op.
//!
//! | Category | dvipdfmx | gsdv |
//! |---|---|---|
//! | picture | `pdf:bcontent` … `pdf:econtent` | `gsdv1:begin` … `gsdv1:end` |
//! | operators | `pdf:code OPS` | `gsdv1:pdf OPS` |
//! | text box | suspend (`q -1 0 0 -1 0 0 cm q`, `pdf: econtent`, `pdf: bcontent`, `-1 0 0 -1 0 0 cm`, `q`, `pdf: econtent`), `pdf:bcolor [1]`, `pdf:bcolor [0]`, [`pdf:btrans matrix M`], box, [`pdf:etrans`], `pdf:ecolor` ×2, unsuspend (`pdf: bcontent`, `Q Q Q`) | `color push gray 0`, `gsdv1:box [M]`, box, `gsdv1:ebox`, `color pop` |
//! | ExtGState | `/pgf@CA0.5 gs` + `pdf:put @pgfextgs << /pgf@CA0.5 << /CA 0.5 >> >>` | `<</CA 0.5>> gs` |
//! | pattern | `/pgfprgb cs … /pgfpat3 scn` + `pdf:put @pgfcolorspaces`, `pdf:put @pgfpatterns`, `pdf:stream @pgfpatternobject3 (cell) <<dict>>` | `[/Pattern /DeviceRGB] cs … <<dict /Stream (cell)>> scn` |
//! | shading | `pdf:uxobj @pgfshadeN` + `pdf:bxobj @pgfshadeN width W height H`, `pdf:put @resources << /Shading << /Sh <<dict>> >> >>` | `gsdv1:shade W H <<dict>>` (W, H in sp) |
//! | soft mask | `/pgfsmaskN gs` + ExtGState `/SMask << /G @pgfsmaskN >>` + `pdf:bxobj @pgfsmaskN width W height H depth D` … `pdf:exobj` | `gsdv1:smask W H D`, the XObject's items, `gsdv1:esmask` |
//! | transparency group | `pdf:uxobj @pgftransgroupN` + `pdf:bxobj @pgftransgroupN bbox B` … `pdf:exobj <</Group << /S /Transparency /I i /K k >> >>` | `gsdv1:group B I K`, the XObject's items, `gsdv1:egroup` |

use std::collections::HashMap;

use texmath::pgf::{Object, Token, object, tokens};

use crate::Item;

/// How often each category of rewriting was applied.
#[derive(Default, Clone, Debug)]
pub struct Counts {
    /// `pdf:bcontent`/`pdf:econtent` pairs.
    pub picture: usize,
    /// Text boxes (suspend … unsuspend).
    pub text_box: usize,
    /// `gs` with an ExtGState name (opacity, blend mode).
    pub ext_gstate: usize,
    /// `cs`/`scn` with pattern resources.
    pub pattern: usize,
    /// `pdf:uxobj` of a shading.
    pub shading: usize,
    /// `gs` with a soft mask.
    pub soft_mask: usize,
    /// `pdf:uxobj` of a transparency group.
    pub group: usize,
}

impl Counts {
    /// Adds `o`'s counts. Example: `{picture: 1}` + `{picture: 2}` -> `{picture: 3}`.
    pub fn add(&mut self, o: &Counts) {
        self.picture += o.picture;
        self.text_box += o.text_box;
        self.ext_gstate += o.ext_gstate;
        self.pattern += o.pattern;
        self.shading += o.shading;
        self.soft_mask += o.soft_mask;
        self.group += o.group;
    }
}

/// A form XObject from `pdf:bxobj` … `pdf:exobj` in the page boxes.
struct XObject {
    /// Width in sp.
    width: i32,
    /// Height in sp.
    height: i32,
    /// Depth in sp.
    depth: i32,
    /// `bbox LLX LLY URX URY` (bp) instead of a size: a transparency group.
    bbox: Option<String>,
    /// `/I`, `/K` of a transparency group's `pdf:exobj`.
    group: Option<(bool, bool)>,
    /// `/Sh` of its `pdf:put @resources` (shadings).
    shading: Option<Object>,
    /// Its other items, positions relative to the `pdf:bxobj` special.
    items: Vec<Item>,
}

/// dvipdfmx's named resources of one document.
#[derive(Default)]
pub struct Resources {
    /// `@pgfextgs` entries: name -> parameter dictionary.
    ext_gstates: HashMap<String, Object>,
    /// `@pgfcolorspaces` entries: name -> color space.
    color_spaces: HashMap<String, Object>,
    /// `@pgfpatterns` entries: name -> stream object name (`@…`).
    patterns: HashMap<String, String>,
    /// `pdf:stream` objects: `@name` -> dictionary with `/Stream`.
    streams: HashMap<String, Object>,
    /// `pdf:bxobj` objects: `@name` -> XObject.
    xobjects: HashMap<String, XObject>,
}

/// A dimension as TeX prints it with `pt` (§103) in sp, read back as
/// TeX reads it (§448, §452 `round_decimals`).
/// Example: `"28.45274pt"` -> `Some(1864679)`.
fn pt_to_sp(text: &str) -> Option<i32> {
    let t = text.strip_suffix("pt")?;
    let (neg, t) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t),
    };
    let (ip, fp) = t.split_once('.').unwrap_or((t, ""));
    let int: i64 = if ip.is_empty() { 0 } else { ip.parse().ok()? };
    let mut a: i64 = 0;
    for d in fp.bytes().take(17).collect::<Vec<_>>().iter().rev() {
        a = (a + (*d - b'0') as i64 * 0x20000) / 10;
    }
    let v = int * 65536 + (a + 1) / 2;
    i32::try_from(if neg { -v } else { v }).ok()
}

/// dvipdfmx's object references (`@name`) as names (`/@name`), so that
/// PDF syntax reads them. Example: `"<< /a @b >>"` -> `"<< /a /@b >>"`.
fn refs_as_names(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let mut prev = ' ';
    for c in text.chars() {
        if c == '@' && (prev.is_ascii_whitespace() || prev == '[' || prev == '<') {
            out.push('/');
        }
        out.push(c);
        prev = c;
    }
    out
}

/// The entries of a `pdf:put @target << … >>` special into `map`.
/// Example: `"<< /pgf@CA0.5 << /CA 0.5 >> >>"` -> `pgf@CA0.5 -> <</CA 0.5>>`.
fn put_entries(dict: &str, map: &mut HashMap<String, Object>) {
    if let Ok(Object::Dict(entries)) = object(&refs_as_names(dict)) {
        map.extend(entries);
    }
}

/// `width W height H depth D` of a `pdf:bxobj` (D optional).
/// Example: `"width 10.0pt height 5.0pt"` -> `Some((655360, 327680, 0))`.
fn bxobj_size(words: &[&str]) -> Option<(i32, i32, i32)> {
    let mut size = (0, 0, 0);
    for pair in words.chunks(2) {
        let v = pt_to_sp(pair.get(1)?)?;
        match pair[0] {
            "width" => size.0 = v,
            "height" => size.1 = v,
            "depth" => size.2 = v,
            _ => return None,
        }
    }
    Some(size)
}

impl Resources {
    /// Collects the resources from the items of PGF's page boxes (the
    /// expansion of `\pgfutil@abc` and the box `\pgfutil@abb`).
    /// Example: `[s "pdf:put @pgfextgs << /a << /CA 1 >> >>"]` -> `ext_gstates["a"]`.
    pub fn collect(items: &[Item]) -> Resources {
        let mut r = Resources::default();
        let mut open: Vec<(String, i64, i64, XObject)> = Vec::new();
        for it in items {
            let Item::Special(x, y, text) = it else {
                if let Some((_, ox, oy, xo)) = open.last_mut() {
                    xo.items.push(shifted(it, *ox, *oy));
                }
                continue;
            };
            let t = text.trim();
            if let Some(rest) = t.strip_prefix("pdf:bxobj ") {
                let words: Vec<&str> = rest.split_ascii_whitespace().collect();
                let mut xo = XObject {
                    width: 0,
                    height: 0,
                    depth: 0,
                    bbox: None,
                    group: None,
                    shading: None,
                    items: Vec::new(),
                };
                if words.get(1) == Some(&"bbox") && words.len() == 6 {
                    xo.bbox = Some(words[2..].join(" "));
                } else if let Some((w, h, d)) = bxobj_size(&words[1..]) {
                    (xo.width, xo.height, xo.depth) = (w, h, d);
                } else {
                    continue;
                }
                open.push((words[0].to_string(), *x, *y, xo));
                continue;
            }
            if let Some(rest) = t.strip_prefix("pdf:exobj") {
                if let Some((name, _, _, mut xo)) = open.pop() {
                    let g = object(rest).ok().and_then(|d| d.get("Group").cloned());
                    let flag = |g: &Object, k: &str| matches!(g.get(k), Some(Object::Bool(true)));
                    if let (Some(g), Some(_)) = (g, &xo.bbox) {
                        xo.group = Some((flag(&g, "I"), flag(&g, "K")));
                    }
                    r.xobjects.insert(name, xo);
                }
                continue;
            }
            if let Some(rest) = t.strip_prefix("pdf:put @resources") {
                if let Some((_, _, _, xo)) = open.last_mut()
                    && let Ok(d) = object(&refs_as_names(rest))
                {
                    xo.shading = d.get("Shading").and_then(|s| s.get("Sh")).cloned();
                }
                continue;
            }
            if let Some((_, ox, oy, xo)) = open.last_mut() {
                if t != "pdf:code /Sh sh" {
                    xo.items.push(shifted(it, *ox, *oy));
                }
                continue;
            }
            if let Some(rest) = t.strip_prefix("pdf:put @pgfextgs") {
                put_entries(rest, &mut r.ext_gstates);
            } else if let Some(rest) = t.strip_prefix("pdf:put @pgfcolorspaces") {
                put_entries(rest, &mut r.color_spaces);
            } else if let Some(rest) = t.strip_prefix("pdf:put @pgfpatterns") {
                let mut m = HashMap::new();
                put_entries(rest, &mut m);
                for (k, v) in m {
                    if let Object::Name(n) = v {
                        r.patterns.insert(k, n);
                    }
                }
            } else if let Some(rest) = t.strip_prefix("pdf:stream ")
                && let Some((name, body)) = rest.split_once(' ')
                && let Ok(toks) = tokens(body)
                && let [
                    Token::Operand(Object::Str(data)),
                    Token::Operand(Object::Dict(d)),
                ] = toks.as_slice()
            {
                let mut d = d.clone();
                d.push(("Stream".to_string(), Object::Str(data.clone())));
                r.streams.insert(name.to_string(), Object::Dict(d));
            }
        }
        r
    }

    /// `o` with references to `pdf:stream` objects (`/@name`) replaced by
    /// the objects. Example: `/Function /@pgfstream3` -> `/Function <<… /Stream (…)>>`.
    fn inline_streams(&self, o: &Object) -> Object {
        match o {
            Object::Name(n) if n.starts_with('@') => {
                self.streams.get(n).cloned().unwrap_or_else(|| o.clone())
            }
            Object::Array(a) => Object::Array(a.iter().map(|x| self.inline_streams(x)).collect()),
            Object::Dict(d) => Object::Dict(
                d.iter()
                    .map(|(k, v)| (k.clone(), self.inline_streams(v)))
                    .collect(),
            ),
            _ => o.clone(),
        }
    }
}

/// `it` moved by `(-ox, -oy)`. Example: glyph at (5, 5), origin (5, 0) -> (0, 5).
fn shifted(it: &Item, ox: i64, oy: i64) -> Item {
    match it {
        Item::Glyph(n, s, c, x, y) => Item::Glyph(n.clone(), *s, *c, x - ox, y - oy),
        Item::Rule(x, y, w, h) => Item::Rule(x - ox, y - oy, *w, *h),
        Item::Special(x, y, t) => Item::Special(x - ox, y - oy, t.clone()),
    }
}

/// The specials dvipdfmx's `\pgfsys@dvipdfmx@suspendcontent` writes.
const SUSPEND: [&str; 6] = [
    "pdf:code q -1 0 0 -1 0 0 cm q",
    "pdf: econtent",
    "pdf: bcontent",
    "pdf:code -1 0 0 -1 0 0 cm",
    "pdf:code q",
    "pdf: econtent",
];

/// The specials of `\pgfsys@dvipdfmx@unsuspendcontent`.
const UNSUSPEND: [&str; 2] = ["pdf: bcontent", "pdf:code Q Q Q"];

/// `true` when the specials from `items[i]` on are `texts`.
/// Example: `SUSPEND` at the start of an hbox -> `true`.
fn starts_with(items: &[Item], i: usize, texts: &[&str]) -> bool {
    texts
        .iter()
        .enumerate()
        .all(|(k, t)| matches!(items.get(i + k), Some(Item::Special(_, _, s)) if s.trim() == *t))
}

/// A text box being translated: whether it had `pdf:btrans`.
struct BoxFrame {
    /// `pdf:btrans` gave its matrix (its `pdf:etrans` closes the box).
    synced: bool,
}

/// The translator of one document's reference items.
pub struct Translator<'a> {
    /// The document's resources.
    res: &'a Resources,
    /// What was rewritten.
    pub counts: Counts,
    /// What could not be rewritten (unknown resource names).
    pub problems: Vec<String>,
}

impl<'a> Translator<'a> {
    /// A translator with the document's resources. Example: `Translator::new(&res)`.
    pub fn new(res: &'a Resources) -> Translator<'a> {
        Translator {
            res,
            counts: Counts::default(),
            problems: Vec::new(),
        }
    }

    /// The items with dvipdfmx's constructs rewritten (see the module's table).
    /// Example: `[s "pdf:bcontent", s "pdf:econtent"]` -> `[s "gsdv1:begin", s "gsdv1:end"]`.
    pub fn items(&mut self, items: &[Item]) -> Vec<Item> {
        let mut out = Vec::new();
        let mut boxes: Vec<BoxFrame> = Vec::new();
        let mut i = 0;
        while i < items.len() {
            let Item::Special(x, y, text) = &items[i] else {
                out.push(items[i].clone());
                i += 1;
                continue;
            };
            let (x, y) = (*x, *y);
            let t = text.trim();
            let sp = |s: String| Item::Special(x, y, s);
            if starts_with(items, i, &SUSPEND) {
                i += SUSPEND.len();
                continue;
            }
            if starts_with(items, i, &UNSUSPEND) {
                i += UNSUSPEND.len();
                continue;
            }
            if starts_with(items, i, &["pdf:bcolor [1]", "pdf:bcolor [0]"]) {
                self.counts.text_box += 1;
                out.push(sp("color push gray 0".to_string()));
                i += 2;
                let btrans = match items.get(i) {
                    Some(Item::Special(bx, by, s)) => s
                        .trim()
                        .strip_prefix("pdf:btrans matrix")
                        .map(|m| (*bx, *by, m.to_string())),
                    _ => None,
                };
                match btrans {
                    Some((bx, by, m)) => {
                        out.push(Item::Special(bx, by, format!("gsdv1:box {}", m.trim())));
                        boxes.push(BoxFrame { synced: true });
                        i += 1;
                    }
                    None => {
                        out.push(sp("gsdv1:box".to_string()));
                        boxes.push(BoxFrame { synced: false });
                    }
                }
                continue;
            }
            if t == "pdf:etrans" {
                out.push(sp("gsdv1:ebox".to_string()));
                i += 1;
                continue;
            }
            if starts_with(items, i, &["pdf:ecolor", "pdf:ecolor"]) {
                if boxes.pop().is_some_and(|f| !f.synced) {
                    out.push(sp("gsdv1:ebox".to_string()));
                }
                out.push(sp("color pop".to_string()));
                i += 2;
                continue;
            }
            i += 1;
            if t == "pdf:bcontent" {
                self.counts.picture += 1;
                out.push(sp("gsdv1:begin".to_string()));
            } else if t == "pdf:econtent" {
                out.push(sp("gsdv1:end".to_string()));
            } else if let Some(ops) = t.strip_prefix("pdf:code") {
                self.code(x, y, ops, &mut out);
            } else if let Some(name) = t.strip_prefix("pdf:uxobj ") {
                match self.res.xobjects.get(name.trim()) {
                    Some(XObject {
                        width,
                        height,
                        shading: Some(sh),
                        ..
                    }) => {
                        self.counts.shading += 1;
                        let sh = self.res.inline_streams(sh);
                        out.push(sp(format!("gsdv1:shade {width} {height} {sh}")));
                    }
                    Some(XObject {
                        bbox: Some(bbox),
                        group: Some((iso, ko)),
                        items: inner,
                        ..
                    }) => {
                        self.counts.group += 1;
                        let (iso, ko) = (*iso as u8, *ko as u8);
                        out.push(sp(format!("gsdv1:group {bbox} {iso} {ko}")));
                        let inner: Vec<Item> = inner.iter().map(|it| shifted(it, -x, -y)).collect();
                        let translated = self.items(&inner);
                        out.extend(translated);
                        out.push(sp("gsdv1:egroup".to_string()));
                    }
                    _ => {
                        self.problems.push(format!("unknown XObject {name}"));
                        out.push(items[i - 1].clone());
                    }
                }
            } else {
                out.push(items[i - 1].clone());
            }
        }
        out
    }

    /// One `pdf:code` special at `(x, y)`: operators with resource names
    /// inlined; a soft mask's `gs` becomes the mask's items.
    /// Example: `" /pgf@CA0.5 gs "` -> `gsdv1:pdf <</CA 0.5>> gs`.
    fn code(&mut self, x: i64, y: i64, ops: &str, out: &mut Vec<Item>) {
        let Ok(toks) = tokens(ops) else {
            out.push(Item::Special(x, y, format!("gsdv1:pdf{ops}")));
            return;
        };
        let mut pending: Vec<Token> = Vec::new();
        let mut changed = false;
        for t in toks {
            match (&t, pending.last()) {
                (Token::Operator(op), Some(Token::Operand(Object::Name(n)))) if op == "gs" => {
                    let n = n.clone();
                    match self.res.ext_gstates.get(&n) {
                        Some(d) if d.get("SMask").is_some() => {
                            pending.pop();
                            self.soft_mask(x, y, d, &mut pending, out);
                        }
                        Some(d) => {
                            self.counts.ext_gstate += 1;
                            pending.pop();
                            pending.push(Token::Operand(d.clone()));
                            pending.push(t);
                        }
                        None => {
                            self.problems.push(format!("unknown ExtGState /{n}"));
                            pending.push(t);
                        }
                    }
                    changed = true;
                }
                (Token::Operator(op), Some(Token::Operand(Object::Name(n)))) if op == "cs" => {
                    if let Some(cs) = self.res.color_spaces.get(n.as_str()) {
                        let cs = cs.clone();
                        pending.pop();
                        pending.push(Token::Operand(cs));
                        changed = true;
                    }
                    pending.push(t);
                }
                (Token::Operator(op), Some(Token::Operand(Object::Name(n)))) if op == "scn" => {
                    let obj = self
                        .res
                        .patterns
                        .get(n.as_str())
                        .and_then(|s| self.res.streams.get(s));
                    match obj {
                        Some(p) => {
                            self.counts.pattern += 1;
                            let p = p.clone();
                            pending.pop();
                            pending.push(Token::Operand(p));
                            changed = true;
                        }
                        None => self.problems.push(format!("unknown pattern /{n}")),
                    }
                    pending.push(t);
                }
                _ => pending.push(t),
            }
        }
        if !changed {
            out.push(Item::Special(x, y, format!("gsdv1:pdf{ops}")));
        } else if !pending.is_empty() {
            out.push(Item::Special(
                x,
                y,
                format!("gsdv1:pdf {}", joined(&pending)),
            ));
        }
    }

    /// A soft mask's `gs`: the operators before it, then `gsdv1:smask`,
    /// the XObject's items (translated, at `(x, y)`) and `gsdv1:esmask`.
    /// Example: `/pgfsmask5 gs` -> `[gsdv1:smask W H D, …, gsdv1:esmask]`.
    fn soft_mask(
        &mut self,
        x: i64,
        y: i64,
        d: &Object,
        pending: &mut Vec<Token>,
        out: &mut Vec<Item>,
    ) {
        let g = d.get("SMask").and_then(|m| m.get("G"));
        let Some(Object::Name(xname)) = g else {
            self.problems.push(format!("soft mask without /G: {d}"));
            return;
        };
        let Some(xo) = self.res.xobjects.get(xname.as_str()) else {
            self.problems.push(format!("unknown soft mask {xname}"));
            return;
        };
        self.counts.soft_mask += 1;
        if !pending.is_empty() {
            out.push(Item::Special(
                x,
                y,
                format!("gsdv1:pdf {}", joined(pending)),
            ));
            pending.clear();
        }
        out.push(Item::Special(
            x,
            y,
            format!("gsdv1:smask {} {} {}", xo.width, xo.height, xo.depth),
        ));
        let inner: Vec<Item> = xo.items.iter().map(|it| shifted(it, -x, -y)).collect();
        let translated = self.items(&inner);
        out.extend(translated);
        out.push(Item::Special(x, y, "gsdv1:esmask".to_string()));
    }
}

/// Tokens joined by blanks. Example: `[0, g]` -> `"0 g"`.
fn joined(toks: &[Token]) -> String {
    toks.iter()
        .map(|t| t.to_string())
        .collect::<Vec<_>>()
        .join(" ")
}
