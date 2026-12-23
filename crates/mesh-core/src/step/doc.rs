//! STEP dosyasının nesne ağacı: ölçü birimi ve montajdaki parça yerleşimleri (truck bunları okumuyor).
use nalgebra::{Matrix3, Matrix4, Vector3 as V3};
use std::collections::{HashMap, HashSet};

/// Yazım birimi: `#id = AD(args);` ya da `#id = (AD(args) AD(args) ...);`
pub(crate) struct Doc(HashMap<u64, Vec<(String, String)>>);

impl Doc {
    pub(crate) fn parse(src: &str) -> Self {
        // tırnak içi ve açıklamalar atılır: ad metinleri ';' '(' '#' içerebilir
        let mut clean = String::with_capacity(src.len());
        let mut it = src.chars().peekable();
        while let Some(c) = it.next() {
            if c == '\'' {
                while it.next().map_or(false, |x| x != '\'') {}
                clean.push_str("''");
            } else if c == '/' && it.peek() == Some(&'*') {
                let mut prev = ' ';
                it.next();
                for x in it.by_ref() {
                    if prev == '*' && x == '/' {
                        break;
                    }
                    prev = x;
                }
            } else if !c.is_whitespace() {
                clean.push(c);
            }
        }
        let mut map = HashMap::new();
        for st in clean.split(';') {
            let Some((id, body)) = st.split_once('=') else { continue };
            let Some(id) = id.strip_prefix('#').and_then(|x| x.parse().ok()) else { continue };
            let body = if body.starts_with('(') && body.ends_with(')') { &body[1..body.len() - 1] } else { body };
            map.insert(id, records(body));
        }
        Doc(map)
    }
    fn args(&self, id: u64, name: &str) -> Option<&str> {
        self.0.get(&id)?.iter().find(|r| r.0 == name).map(|r| r.1.as_str())
    }
    pub(crate) fn refs(&self, id: u64) -> Vec<u64> {
        self.0.get(&id).map(|v| v.iter().flat_map(|r| refs(&r.1)).collect()).unwrap_or_default()
    }
    fn xyz(&self, id: u64, name: &str) -> Option<V3<f64>> {
        let a = self.args(id, name)?;
        let v: Vec<f64> = a[a.rfind('(')? + 1..].trim_end_matches(')').split(',').filter_map(|x| x.parse().ok()).collect();
        (v.len() == 3).then(|| V3::new(v[0], v[1], v[2]))
    }
    /// AXIS2_PLACEMENT_3D -> yerel eksenden ana eksene dönüşüm
    fn placement(&self, id: u64) -> Option<Matrix4<f64>> {
        let a = self.args(id, "AXIS2_PLACEMENT_3D")?;
        let f: Vec<Option<u64>> = a.split(',').skip(1).map(|x| refs(x).first().copied()).collect();
        let p = self.xyz((*f.first()?)?, "CARTESIAN_POINT")?;
        let dir = |k: usize| f.get(k).copied().flatten().and_then(|i| self.xyz(i, "DIRECTION"));
        let z = dir(1).unwrap_or(V3::z()).try_normalize(1e-12)?;
        let x = dir(2).unwrap_or(if z.x.abs() > 0.9 { V3::y() } else { V3::x() });
        let x = (x - z * z.dot(&x)).try_normalize(1e-9).or_else(|| (V3::y() - z * z.y).try_normalize(1e-9))?;
        Some(Matrix3::from_columns(&[x, z.cross(&x), z]).to_homogeneous().append_translation(&p))
    }
    /// MAPPED_ITEM hedefi: eksen takımı ya da ölçekli / aynalı dönüşüm
    fn target(&self, id: u64) -> Option<Matrix4<f64>> {
        let Some(a) = self.args(id, "CARTESIAN_TRANSFORMATION_OPERATOR_3D") else { return self.placement(id) };
        // karmaşık yazımda alanlar üst türlerin kayıtlarında durur
        let base = self.args(id, "CARTESIAN_TRANSFORMATION_OPERATOR");
        let all = base.map_or(a.to_string(), |b| format!("'',{b},{a}"));
        let f: Vec<&str> = all.split(',').skip(all.split(',').take_while(|x| !x.contains('#') && !x.contains('$')).count()).collect();
        let at = |k: usize| f.get(k).and_then(|x| refs(x).first().copied());
        let o = self.xyz(at(2)?, "CARTESIAN_POINT")?;
        let k = f.get(3).and_then(|x| x.parse().ok()).unwrap_or(1.0f64);
        let dir = |i: usize| at(i).and_then(|d| self.xyz(d, "DIRECTION"));
        let z = dir(4).unwrap_or(V3::z()).try_normalize(1e-12)?;
        let x = dir(0).unwrap_or(V3::x());
        let x = (x - z * z.dot(&x)).try_normalize(1e-9)?;
        let y = z.cross(&x);
        let y = if dir(1).map_or(false, |d| d.dot(&y) < 0.0) { -y } else { y }; // ayna
        Some((Matrix3::from_columns(&[x, y, z]) * k).to_homogeneous().append_translation(&o))
    }
    /// 1 birim = kaç mm
    pub(crate) fn unit_mm(&self) -> f64 {
        let used: HashSet<u64> = self.0.values().flatten().filter(|r| r.0 == "GLOBAL_UNIT_ASSIGNED_CONTEXT").flat_map(|r| refs(&r.1)).collect();
        let mut ids: Vec<u64> = self.0.keys().copied().filter(|i| self.args(*i, "LENGTH_UNIT").is_some()).collect();
        ids.sort_by_key(|i| (!used.contains(i), *i));
        ids.first().and_then(|&i| self.length_mm(i, 0)).filter(|u| u.is_finite() && *u > 0.0).unwrap_or(1.0)
    }
    fn length_mm(&self, id: u64, depth: usize) -> Option<f64> {
        if let Some(a) = self.args(id, "SI_UNIT") {
            let pre = a.split(',').next().unwrap_or("");
            return Some(match pre {
                ".MILLI." => 1.0,
                ".CENTI." => 10.0,
                ".DECI." => 100.0,
                ".MICRO." => 1e-3,
                ".KILO." => 1e6,
                _ => 1000.0,
            });
        }
        // CONVERSION_BASED_UNIT('INCH',#ölçü) -> LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),#mm)
        let m = *refs(self.args(id, "CONVERSION_BASED_UNIT")?).first()?;
        let r = self.0.get(&m)?.iter().find(|r| r.1.contains("LENGTH_MEASURE("))?;
        let v = r.1.split("LENGTH_MEASURE(").nth(1)?.split(')').next()?.parse::<f64>().ok()?;
        let base = if depth < 4 { refs(&r.1).last().and_then(|&u| self.length_mm(u, depth + 1)) } else { None };
        Some(v * base.unwrap_or(1.0))
    }

    /// Her kabuğun yerleşimleri: (kabuk, dönüşüm). Montajda aynı parça birden çok yerde durabilir.
    pub(crate) fn instances(&self, shells: &HashSet<u64>) -> Vec<(u64, Matrix4<f64>)> {
        let mut links: HashMap<u64, Vec<u64>> = HashMap::new(); // aynı parçanın eş gösterimleri
        let mut placed = Vec::new(); // (ilişki, rep1, rep2, dönüşüm)
        for (&id, recs) in &self.0 {
            let Some(rel) = recs.iter().find(|r| matches!(r.0.as_str(), "REPRESENTATION_RELATIONSHIP" | "SHAPE_REPRESENTATION_RELATIONSHIP") && refs(&r.1).len() == 2) else { continue };
            let r = refs(&rel.1);
            match self.args(id, "REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION").and_then(|a| refs(a).first().copied()) {
                Some(t) => placed.push((id, r[0], r[1], t)),
                None => {
                    links.entry(r[0]).or_default().push(r[1]);
                    links.entry(r[1]).or_default().push(r[0]);
                }
            }
        }
        placed.sort_unstable();
        let group = |start: u64| {
            let (mut g, mut k) = (vec![start], 0);
            while k < g.len() {
                for &n in links.get(&g[k]).into_iter().flatten() {
                    if !g.contains(&n) {
                        g.push(n);
                    }
                }
                k += 1;
            }
            g
        };
        // ürün ağacı: hangi gösterim hangi parçanın, hangi ilişkide üst parça hangisi
        let product: HashMap<u64, u64> = self
            .0
            .values()
            .flatten()
            .filter(|r| r.0 == "SHAPE_DEFINITION_REPRESENTATION")
            .filter_map(|r| {
                let a = refs(&r.1);
                Some((*a.get(1)?, *refs(self.args(*a.first()?, "PRODUCT_DEFINITION_SHAPE")?).first()?))
            })
            .collect();
        let parent_of: HashMap<u64, u64> = self
            .0
            .values()
            .flatten()
            .filter(|r| r.0 == "CONTEXT_DEPENDENT_SHAPE_REPRESENTATION")
            .filter_map(|r| {
                let a = refs(&r.1);
                let use_id = *refs(self.args(*a.get(1)?, "PRODUCT_DEFINITION_SHAPE")?).first()?;
                Some((*a.first()?, *refs(self.args(use_id, "NEXT_ASSEMBLY_USAGE_OCCURRENCE")?).first()?))
            })
            .collect();
        let mut kids: HashMap<u64, Vec<(u64, Matrix4<f64>)>> = HashMap::new();
        let mut child = HashSet::new();
        for (id, r0, r1, t) in placed {
            let Some(a) = self.args(t, "ITEM_DEFINED_TRANSFORMATION").map(refs).filter(|a| a.len() == 2) else { continue };
            // olağan sıra: rep1 alt parça, rep2 üst parça; ürün ağacı tersini söylüyorsa çevrilir
            let is_parent = |rep: u64| parent_of.get(&id).map_or(false, |p| group(rep).iter().any(|x| product.get(x) == Some(p)));
            let rev = is_parent(r0) && !is_parent(r1);
            let (c, p, mut from, mut to) = if rev { (r1, r0, a[1], a[0]) } else { (r0, r1, a[0], a[1]) };
            // eksenlerin sırası ilişkiye uymuyorsa hangisinin alt parçada olduğuna bakılır
            let inside = |rep: u64, ax: u64| group(rep).iter().any(|&g| self.refs(g).contains(&ax));
            if !inside(c, from) && inside(c, to) && !inside(p, to) {
                std::mem::swap(&mut from, &mut to);
            }
            let (Some(f), Some(g)) = (self.placement(from), self.placement(to)) else { continue };
            let Some(inv) = f.try_inverse() else { continue };
            kids.entry(p).or_default().push((c, g * inv));
            child.insert(c);
        }
        let is_rep = |r: &(String, String)| r.0.ends_with("REPRESENTATION") && !r.0.contains("DEFINITION") && !r.0.contains("DEPENDENT");
        let mut reps: Vec<u64> = self.0.iter().filter(|(_, v)| v.iter().any(is_rep)).map(|(k, _)| *k).collect();
        reps.sort_unstable();
        // MAPPED_ITEM içindeki gösterimler yalnız yerleştirildikleri yerde görünür
        let mapped: HashSet<u64> = self.0.values().flatten().filter(|r| r.0 == "REPRESENTATION_MAP").filter_map(|r| refs(&r.1).get(1).copied()).collect();
        let mut out = Vec::new();
        let mut done = HashSet::new();
        for &r in &reps {
            if done.contains(&r) {
                continue;
            }
            let g = group(r);
            done.extend(g.iter().copied());
            if g.iter().any(|x| child.contains(x) || mapped.contains(x)) {
                continue;
            }
            self.walk(&g, Matrix4::identity(), 0, &group, &kids, shells, &mut out);
        }
        let seen: HashSet<u64> = out.iter().map(|o| o.0).collect();
        let mut rest: Vec<u64> = shells.difference(&seen).copied().collect();
        rest.sort_unstable();
        out.extend(rest.into_iter().map(|s| (s, Matrix4::identity())));
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn walk(
        &self,
        group_ids: &[u64],
        m: Matrix4<f64>,
        depth: usize,
        group: &dyn Fn(u64) -> Vec<u64>,
        kids: &HashMap<u64, Vec<(u64, Matrix4<f64>)>>,
        shells: &HashSet<u64>,
        out: &mut Vec<(u64, Matrix4<f64>)>,
    ) {
        if depth > 24 || out.len() > 20_000 {
            return; // kendine dönen montaj
        }
        let mut items: HashSet<u64> = HashSet::new();
        for &g in group_ids {
            for &(c, t) in kids.get(&g).into_iter().flatten() {
                self.walk(&group(c), m * t, depth + 1, group, kids, shells, out);
            }
            items.extend(self.refs(g));
        }
        let mut items: Vec<u64> = items.into_iter().collect();
        items.sort_unstable();
        let mut mine = HashSet::new();
        for i in items {
            if let Some(a) = self.args(i, "MAPPED_ITEM").map(refs).filter(|a| a.len() == 2) {
                let Some(map) = self.args(a[0], "REPRESENTATION_MAP").map(refs).filter(|x| x.len() == 2) else { continue };
                let t = self.placement(map[0]).and_then(|o| o.try_inverse()).zip(self.target(a[1])).map_or(Matrix4::identity(), |(inv, g)| g * inv);
                self.walk(&group(map[1]), m * t, depth + 1, group, kids, shells, out);
            } else {
                self.shells_of(i, 0, shells, &mut mine);
            }
        }
        let mut mine: Vec<u64> = mine.into_iter().collect();
        mine.sort_unstable();
        out.extend(mine.into_iter().map(|s| (s, m)));
    }
    /// Dosyaya gömülü üçgen ağlar (Onshape ağ modellerini böyle yazar), dosyanın kendi biriminde; her gövde ayrı
    pub(crate) fn meshes(&self) -> Vec<Vec<[[f64; 3]; 3]>> {
        const FACES: [&str; 4] = ["COMPLEX_TRIANGULATED_FACE", "COMPLEX_TRIANGULATED_SURFACE_SET", "TRIANGULATED_FACE", "TRIANGULATED_SURFACE_SET"];
        let mut coords: HashMap<u64, Vec<Vec<f64>>> = HashMap::new();
        let mut read = |id: u64| -> Option<Vec<[[f64; 3]; 3]>> {
            let rec = self.0.get(&id)?.iter().find(|r| FACES.contains(&r.0.as_str()))?;
            let a = split_args(&rec.1);
            // yüzde `geometric_link` fazladan bir alandır
            let k = if rec.0.ends_with("FACE") { 5 } else { 4 };
            let c = *refs(a.get(1)?).first()?;
            let pts = coords.entry(c).or_insert_with(|| self.args(c, "COORDINATES_LIST").and_then(|x| split_args(x).last().map(|l| rows(l))).unwrap_or_default());
            let index: Vec<usize> = rows::<usize>(&format!("({})", a.get(k)?)).concat();
            let at = |i: usize| -> Option<[f64; 3]> {
                let i = if index.is_empty() { i } else { *index.get(i.checked_sub(1)?)? };
                pts.get(i.checked_sub(1)?)?.as_slice().try_into().ok()
            };
            let mut out = Vec::new();
            let mut add = |x: usize, y: usize, z: usize| {
                if let (Some(x), Some(y), Some(z)) = (at(x), at(y), at(z)) {
                    if x != y && y != z && x != z {
                        out.push([x, y, z]);
                    }
                }
            };
            let first = rows::<usize>(a.get(k + 1)?);
            if rec.0.starts_with("COMPLEX") {
                for s in first {
                    for (i, w) in s.windows(3).enumerate() {
                        if i % 2 == 0 { add(w[0], w[1], w[2]) } else { add(w[1], w[0], w[2]) }
                    }
                }
                for f in rows::<usize>(a.get(k + 2)?) {
                    (2..f.len()).for_each(|i| add(f[0], f[i - 1], f[i]));
                }
            } else {
                first.iter().filter(|t| t.len() == 3).for_each(|t| add(t[0], t[1], t[2]));
            }
            Some(out)
        };
        let mut ids: Vec<u64> = self.0.iter().filter(|(_, v)| v.iter().any(|r| FACES.contains(&r.0.as_str()))).map(|x| *x.0).collect();
        ids.sort_unstable();
        let mut shells: Vec<u64> = self.0.iter().filter(|(_, v)| v.iter().any(|r| r.0 == "TESSELLATED_SHELL" || r.0 == "TESSELLATED_SOLID")).map(|x| *x.0).collect();
        shells.sort_unstable();
        let mut used = HashSet::new();
        let mut out = Vec::new();
        for s in shells {
            let mine: Vec<u64> = self.refs(s).into_iter().filter(|x| ids.binary_search(x).is_ok() && used.insert(*x)).collect();
            out.push(mine.into_iter().filter_map(&mut read).flatten().collect());
        }
        out.extend(ids.into_iter().filter(|x| !used.contains(x)).filter_map(read));
        out.retain(|t: &Vec<_>| !t.is_empty());
        out
    }
    /// Kabuğun ait olduğu katı (boşluklu katının iç kabuğu dışıyla aynı gövdedir) ve kapalı olup olmadığı
    pub(crate) fn solid_of(&self, shells: &HashSet<u64>) -> HashMap<u64, (u64, bool)> {
        let mut out: HashMap<u64, (u64, bool)> = shells.iter().map(|&s| (s, (s, self.args(s, "CLOSED_SHELL").is_some()))).collect();
        for (&id, v) in &self.0 {
            if v.iter().any(|r| r.0.contains("BREP") && !r.0.ends_with("REPRESENTATION")) {
                let mut mine = HashSet::new();
                self.shells_of(id, 0, shells, &mut mine);
                mine.into_iter().for_each(|s| {
                    out.insert(s, (id, true));
                });
            }
        }
        out
    }
    fn shells_of(&self, id: u64, depth: usize, shells: &HashSet<u64>, out: &mut HashSet<u64>) {
        if shells.contains(&id) {
            out.insert(id);
        } else if depth < 4 && self.0.get(&id).map_or(false, |v| v.iter().any(|r| !r.0.ends_with("REPRESENTATION") && (r.0.contains("BREP") || r.0.contains("SHELL") || r.0.contains("SURFACE_MODEL")))) {
            for r in self.refs(id) {
                self.shells_of(r, depth + 1, shells, out);
            }
        }
    }
}

/// Metni truck'ın okuyabileceği hale getirir:
/// - Bütün uzunluklar `k` ile çarpılır. truck sabit 1e-6 birim payla çalışır: metreyle yazılmış dosyada (Onshape) bu kaba
///   kalır ve eğriler milimetrelerce kayar; mm'ye çevrilen dosyada kalmaz.
/// - Ad metinleri boşaltılır, açıklamalar ve başlık atılır: içlerindeki özel işaretler okuyucuyu durdurabiliyor.
/// - Boşluklar atılır, parçalı yazımın (`#1=(A() B())`) parçaları ada göre dizilir: truck yalnız o sırayı tanıyor.
/// - Gömülü üçgen ağlar atılır; onları `Doc::meshes` okur.
/// - Kendine değen simit, denklemi aynı olduğu için olağan simit olarak yazılır (truck türü tanımıyor).
pub(crate) fn tidy(src: &str, k: f64) -> String {
    let b = src.as_bytes();
    let mut out = String::with_capacity(src.len() + src.len() / 4);
    // (sayı adedi, parantez derinliği, bu yazımın çıktıdaki sayıları, simit mi)
    let mut open: Option<(usize, i32, Vec<(usize, usize)>, bool)> = None;
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let end = |i: usize, f: &dyn Fn(u8) -> bool| (i..b.len()).find(|&x| !f(b[x])).unwrap_or(b.len());
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'\'' {
            // metin içindeki '' art arda iki metin gibi geçer
            while i < b.len() && b[i] == b'\'' {
                i = src[i + 1..].find('\'').map_or(b.len(), |e| i + e + 2);
            }
            out.push_str("''");
        } else if c == b'/' && b.get(i + 1) == Some(&b'*') {
            i = src[i + 2..].find("*/").map_or(b.len(), |e| i + e + 4);
        } else if c == b'#' {
            let e = end(i + 1, &|x| x.is_ascii_digit());
            out.push_str(&src[i..e]);
            i = e;
        } else if open.is_some() && (c.is_ascii_digit() || c == b'-' || c == b'+') {
            let e = end(i + 1, &|x| x.is_ascii_digit() || matches!(x, b'.' | b'e' | b'E' | b'+' | b'-'));
            if let Some(o) = &mut open {
                o.2.push((out.len(), out.len() + e - i));
            }
            out.push_str(&src[i..e]);
            i = e;
        } else if word(c) {
            let e = end(i, &word);
            let name = &src[i..e];
            let most = match name {
                "CARTESIAN_POINT" => 3,
                "VECTOR" | "CIRCLE" | "PARABOLA" | "CYLINDRICAL_SURFACE" | "CONICAL_SURFACE" | "SPHERICAL_SURFACE" | "OFFSET_SURFACE" => 1,
                "ELLIPSE" | "HYPERBOLA" | "TOROIDAL_SURFACE" | "DEGENERATE_TOROIDAL_SURFACE" => 2,
                _ => 0,
            };
            if open.is_none() && most > 0 {
                open = Some((most, 0, Vec::new(), name.starts_with("DEG")));
            }
            out.push_str(name.trim_start_matches("DEGENERATE_"));
            i = e;
        } else {
            i += src[i..].chars().next().map_or(1, char::len_utf8);
            if !c.is_ascii() || c.is_ascii_whitespace() {
                continue;
            }
            if let Some(o) = &mut open {
                o.1 += (c == b'(') as i32 - (c == b')') as i32;
                if c == b')' && o.1 <= 0 {
                    let (most, _, nums, torus) = open.take().unwrap_or_default();
                    // simidin son sözü (.T. / .F.) atılır
                    if let Some(&(_, e)) = nums.get(1).filter(|_| torus) {
                        out.truncate(e);
                    }
                    // iki sayılı nokta yüzeyin (u, v) düzlemindedir, uzunluk değildir
                    if k != 1.0 && (most != 3 || nums.len() == 3) {
                        for &(a, e) in nums.iter().take(most).rev() {
                            if let Ok(x) = out[a..e].parse::<f64>() {
                                out.replace_range(a..e, &format!("{:.12}", x * k));
                            }
                        }
                    }
                }
            }
            out.push(c as char);
        }
    }
    let data = match (out.find("HEADER;"), out.find("DATA;")) {
        (Some(a), Some(d)) if a < d => &out[d..],
        _ => return out,
    };
    let mut text = String::with_capacity(data.len() + data.len() / 8);
    text.push_str("ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('AP214'));\nENDSEC;\n");
    for st in data.split_inclusive(';') {
        let (id, body) = st.split_once('=').unwrap_or(("", st));
        if ["TESSELLATED_", "COORDINATES_LIST(", "COMPLEX_TRIANGULATED_", "TRIANGULATED_"].iter().any(|x| body.starts_with(x)) {
            continue;
        }
        match body.strip_prefix('(').and_then(|x| x.strip_suffix(");")) {
            Some(parts) if !id.is_empty() => {
                let mut parts = records(parts);
                parts.sort_by(|a, b| a.0.cmp(&b.0));
                text.push_str(id);
                text.push_str("=(");
                for (name, args) in parts {
                    text.extend([name.as_str(), "(", args.as_str(), ")"]);
                }
                text.push_str(");\n");
            }
            _ => {
                text.push_str(st);
                text.push('\n');
            }
        }
    }
    text
}

/// En dıştaki virgüllerden böler
fn split_args(s: &str) -> Vec<&str> {
    let (mut v, mut depth, mut from) = (Vec::new(), 0, 0);
    for (i, c) in s.bytes().enumerate() {
        match c {
            b'(' => depth += 1,
            b')' => depth -= 1,
            b',' if depth == 0 => {
                v.push(&s[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    v.push(&s[from..]);
    v
}

/// `((1,2,3),(4,5))` → satırlar
fn rows<T: std::str::FromStr>(s: &str) -> Vec<Vec<T>> {
    let s = s.strip_prefix('(').and_then(|x| x.strip_suffix(')')).unwrap_or("");
    if s.is_empty() {
        return Vec::new();
    }
    split_args(s).iter().map(|r| r.trim_matches(['(', ')']).split(',').filter_map(|x| x.parse().ok()).collect()).collect()
}

fn records(mut s: &str) -> Vec<(String, String)> {
    let mut v = Vec::new();
    while let Some(p) = s.find('(') {
        let mut depth = 0i32;
        let Some(e) = s[p..].char_indices().find_map(|(k, c)| {
            depth += (c == '(') as i32 - (c == ')') as i32;
            (depth == 0).then_some(p + k)
        }) else {
            break;
        };
        v.push((s[..p].to_string(), s[p + 1..e].to_string()));
        s = &s[e + 1..];
    }
    v
}

fn refs(s: &str) -> Vec<u64> {
    s.split('#').skip(1).filter_map(|x| x[..x.find(|c: char| !c.is_ascii_digit()).unwrap_or(x.len())].parse().ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use nalgebra::Point3 as P3;

    #[test]
    fn lengths_become_mm() {
        let s = tidy("#1=CARTESIAN_POINT('CIRCLE(1.) it''s ş',(0.,3.E-3,-0.05));#2=CARTESIAN_POINT('',(1.,2.));#3=CIRCLE('',#4967,0.047); /* VECTOR('',#1,2.) */ #4=CONICAL_SURFACE('',#5,1.,0.78);#6=DIRECTION('',(0.,0.,1.));#7=DEGENERATE_TOROIDAL_SURFACE('',#5,1.,2.,.T.);", 1000.0);
        assert_eq!(s, "#1=CARTESIAN_POINT('',(0.000000000000,3.000000000000,-50.000000000000));#2=CARTESIAN_POINT('',(1.,2.));#3=CIRCLE('',#4967,47.000000000000);#4=CONICAL_SURFACE('',#5,1000.000000000000,0.78);#6=DIRECTION('',(0.,0.,1.));#7=TOROIDAL_SURFACE('',#5,1000.000000000000,2000.000000000000);");
        assert!(tidy("ISO-10303-21;HEADER;FILE_NAME('a;b');ENDSEC;DATA;#1=X();ENDSEC;", 1.0).ends_with("ENDSEC;\nDATA;\n#1=X();\nENDSEC;\n"));
        assert!(tidy("HEADER;DATA;#1=( SURFACE()  B_SPLINE_SURFACE(3,(#2)) BOUNDED_SURFACE() );#3=TESSELLATED_SHELL('',(#4),$);", 1.0).ends_with("DATA;\n#1=(BOUNDED_SURFACE()B_SPLINE_SURFACE(3,(#2))SURFACE());\n"));
    }

    #[test]
    fn embedded_mesh() {
        let src = "DATA;#1=COORDINATES_LIST('',4,((0.,0.,0.),(1.,0.,0.),(0.,1.,0.),(0.,0.,1.)));#2=COMPLEX_TRIANGULATED_FACE('',#1,4,((0.,0.,1.)),$,(),((1,3,2,4)),((3,1,4)));#3=TESSELLATED_SHELL('',(#2),$);#4=TRIANGULATED_SURFACE_SET('',#1,3,(),(2,3,4),((1,2,3)));";
        let m = Doc::parse(src).meshes();
        assert_eq!(m.iter().map(Vec::len).collect::<Vec<_>>(), [3, 1]);
        assert_eq!(m[0][1], [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]);
        assert_eq!(m[1][0], [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]);
    }

    /// Montaj, birim ve ad içindeki özel işaretler
    #[test]
    fn step_tree_places_parts() {
        let d = Doc::parse(
            "#1=CARTESIAN_POINT('',(0.,0.,0.)); #2=CARTESIAN_POINT('a;b(#9',(10.,0.,0.)); #3=DIRECTION('',(0.,0.,1.)); #4=DIRECTION('',(0.,1.,0.));
             #5=AXIS2_PLACEMENT_3D('',#1,$,$); #6=AXIS2_PLACEMENT_3D('',#2,#3,#4);
             #10=CLOSED_SHELL('',()); #11=MANIFOLD_SOLID_BREP('',#10); #12=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#11,#5),#90);
             #13=SHAPE_REPRESENTATION('',(#5),#90); #14=SHAPE_REPRESENTATION_RELATIONSHIP('','',#13,#12);
             #20=SHAPE_REPRESENTATION('',(#5,#6),#90);
             #21=(REPRESENTATION_RELATIONSHIP('','',#13,#20) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#22) SHAPE_REPRESENTATION_RELATIONSHIP());
             #22=ITEM_DEFINED_TRANSFORMATION('','',#5,#6);
             #23=(REPRESENTATION_RELATIONSHIP('','',#13,#20) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#24) SHAPE_REPRESENTATION_RELATIONSHIP());
             #24=ITEM_DEFINED_TRANSFORMATION('','',#5,#5);
             #30=(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.)); #31=LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),#30);
             #32=(CONVERSION_BASED_UNIT('INCH',#31) LENGTH_UNIT() NAMED_UNIT(#33));
             #90=(GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNIT_ASSIGNED_CONTEXT((#32)) REPRESENTATION_CONTEXT('',''));",
        );
        assert!((d.unit_mm() - 25.4).abs() < 1e-9);
        let inst = d.instances(&HashSet::from([10]));
        assert_eq!(inst.len(), 2, "aynı parça iki yerde");
        let mut at: Vec<_> = inst.iter().map(|i| i.1.transform_point(&P3::new(1.0, 0.0, 0.0))).collect();
        at.sort_by(|a, b| a.x.total_cmp(&b.x));
        assert!((at[0] - P3::new(1.0, 0.0, 0.0)).norm() < 1e-9);
        assert!((at[1] - P3::new(10.0, 1.0, 0.0)).norm() < 1e-9, "{:?}", at[1]);
    }

    /// Üst parçayı önce yazan dosya: yön ürün ağacından anlaşılır
    #[test]
    fn step_tree_reversed_relation() {
        let d = Doc::parse(
            "#1=CARTESIAN_POINT('',(0.,0.,0.));#2=CARTESIAN_POINT('',(10.,0.,0.));#5=AXIS2_PLACEMENT_3D('',#1,$,$);#6=AXIS2_PLACEMENT_3D('',#2,$,$);
             #10=CLOSED_SHELL('',());#11=MANIFOLD_SOLID_BREP('',#10);#12=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#11,#5),#90);#20=SHAPE_REPRESENTATION('',(#6),#90);
             #21=(REPRESENTATION_RELATIONSHIP('','',#20,#12) REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#22) SHAPE_REPRESENTATION_RELATIONSHIP());#22=ITEM_DEFINED_TRANSFORMATION('','',#6,#5);
             #40=PRODUCT_DEFINITION('','',#1,#1);#41=PRODUCT_DEFINITION('','',#1,#1);#42=PRODUCT_DEFINITION_SHAPE('','',#40);#43=PRODUCT_DEFINITION_SHAPE('','',#41);
             #44=SHAPE_DEFINITION_REPRESENTATION(#42,#20);#45=SHAPE_DEFINITION_REPRESENTATION(#43,#12);#46=NEXT_ASSEMBLY_USAGE_OCCURRENCE('','','',#40,#41,$);
             #47=PRODUCT_DEFINITION_SHAPE('','',#46);#48=CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#21,#47);",
        );
        let i = d.instances(&HashSet::from([10]));
        assert_eq!(i.len(), 1);
        assert!((i[0].1.transform_point(&P3::origin()) - P3::new(10.0, 0.0, 0.0)).norm() < 1e-9, "{}", i[0].1);
    }

    /// Aynalı ve ölçekli MAPPED_ITEM
    #[test]
    fn step_tree_mirrored_item() {
        let d = Doc::parse(
            "#1=CARTESIAN_POINT('',(0.,0.,0.));#2=CARTESIAN_POINT('',(5.,0.,0.));#3=DIRECTION('',(0.,-1.,0.));#5=AXIS2_PLACEMENT_3D('',#1,$,$);
             #10=CLOSED_SHELL('',());#11=MANIFOLD_SOLID_BREP('',#10);#12=SHAPE_REPRESENTATION('',(#11),#90);#13=REPRESENTATION_MAP(#5,#12);
             #14=CARTESIAN_TRANSFORMATION_OPERATOR_3D('','','',$,#3,#2,2.,$);#15=MAPPED_ITEM('',#13,#14);#16=SHAPE_REPRESENTATION('',(#15),#90);",
        );
        let i = d.instances(&HashSet::from([10]));
        assert_eq!(i.len(), 1);
        assert!((i[0].1.transform_point(&P3::new(1.0, 1.0, 0.0)) - P3::new(7.0, -2.0, 0.0)).norm() < 1e-9, "{}", i[0].1);
        assert!(i[0].1.determinant() < 0.0);
    }
}
