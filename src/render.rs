// Renderizador por software (z-buffer) para dar "olhos" à IA: frente, lado, topo e isométrica.
use crate::geom::{self, Solid, Tri};
use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

struct Cam {
    r: [f64; 3],
    u: [f64; 3],
    f: [f64; 3],
}

fn cam(nome: &str) -> Cam {
    let (fwd, up_hint): ([f64; 3], [f64; 3]) = match nome.trim().to_lowercase().as_str() {
        "frente" | "front" => ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        "costas" | "back" | "tras" => ([0.0, -1.0, 0.0], [0.0, 0.0, 1.0]),
        "lado" | "side" | "direita" | "right" => ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        "esquerda" | "left" => ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        "topo" | "top" => ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
        "baixo" | "bottom" | "fundo" => ([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
        "iso_back" | "iso_costas" => ([1.0, -1.0, -1.0], [0.0, 0.0, 1.0]),
        "iso_bottom" | "iso_baixo" => ([-1.0, 1.0, 1.0], [0.0, 0.0, 1.0]),
        _ => ([-1.0, 1.0, -1.0], [0.0, 0.0, 1.0]),
    };
    let f = geom::normalize(fwd);
    let r = geom::normalize(geom::cross(f, up_hint));
    let u = geom::normalize(geom::cross(r, f));
    Cam { r, u, f }
}

struct Proj {
    cam: Cam,
    cx0: f64,
    cy0: f64,
    escala: f64,
    w: f64,
    h: f64,
    zmin: f64,
    zrange: f64,
    bias: f64,
}

impl Proj {
    fn ponto(&self, p: [f64; 3]) -> (f64, f64, f64) {
        let x = geom::dot(p, self.cam.r);
        let y = geom::dot(p, self.cam.u);
        let z = geom::dot(p, self.cam.f);
        (
            self.w / 2.0 + (x - self.cx0) * self.escala,
            self.h / 2.0 - (y - self.cy0) * self.escala,
            z,
        )
    }
}

fn preparar(cam: Cam, tris: &[Tri], w: u32, h: u32) -> Option<Proj> {
    let mut minx = f64::INFINITY;
    let mut maxx = f64::NEG_INFINITY;
    let mut miny = f64::INFINITY;
    let mut maxy = f64::NEG_INFINITY;
    let mut zmin = f64::INFINITY;
    let mut zmax = f64::NEG_INFINITY;
    for t in tris {
        for p in t.p {
            let x = geom::dot(p, cam.r);
            let y = geom::dot(p, cam.u);
            let z = geom::dot(p, cam.f);
            minx = minx.min(x);
            maxx = maxx.max(x);
            miny = miny.min(y);
            maxy = maxy.max(y);
            zmin = zmin.min(z);
            zmax = zmax.max(z);
        }
    }
    if !minx.is_finite() {
        return None;
    }
    let sx = (maxx - minx).max(1e-6);
    let sy = (maxy - miny).max(1e-6);
    let margem = 0.08;
    let escala =
        (((w as f64) * (1.0 - 2.0 * margem)) / sx).min(((h as f64) * (1.0 - 2.0 * margem)) / sy);
    let diag = ((maxx - minx).powi(2) + (maxy - miny).powi(2) + (zmax - zmin).powi(2)).sqrt();
    Some(Proj {
        cam,
        cx0: (minx + maxx) / 2.0,
        cy0: (miny + maxy) / 2.0,
        escala,
        w: w as f64,
        h: h as f64,
        zmin,
        zrange: (zmax - zmin).max(1e-6),
        bias: diag.max(1.0) * 0.004,
    })
}

fn fundo(w: usize, h: usize) -> Vec<u8> {
    let mut img = vec![0u8; w * h * 3];
    for y in 0..h {
        let t = y as f64 / (h.saturating_sub(1).max(1)) as f64;
        let c = [15.0 + 14.0 * t, 19.0 + 18.0 * t, 27.0 + 24.0 * t];
        for x in 0..w {
            let i = (y * w + x) * 3;
            img[i] = c[0] as u8;
            img[i + 1] = c[1] as u8;
            img[i + 2] = c[2] as u8;
        }
    }
    img
}

fn render_vista(cam_nome: &str, tris: &[Tri], w: u32, h: u32) -> Vec<u8> {
    let (wu, hu) = (w as usize, h as usize);
    let mut img = fundo(wu, hu);
    let c = cam(cam_nome);
    let Some(proj) = preparar(c, tris, w, h) else {
        return img;
    };
    let mut zbuf = vec![f64::INFINITY; wu * hu];
    let mut nbuf = vec![[0.0f64; 3]; wu * hu];
    let luz = geom::normalize([
        0.42 * proj.cam.r[0] + 0.62 * proj.cam.u[0] - 0.66 * proj.cam.f[0],
        0.42 * proj.cam.r[1] + 0.62 * proj.cam.u[1] - 0.66 * proj.cam.f[1],
        0.42 * proj.cam.r[2] + 0.62 * proj.cam.u[2] - 0.66 * proj.cam.f[2],
    ]);
    let vista_dir = [-proj.cam.f[0], -proj.cam.f[1], -proj.cam.f[2]];

    for t in tris {
        let mut n = geom::normalize(geom::cross(
            geom::sub(t.p[1], t.p[0]),
            geom::sub(t.p[2], t.p[0]),
        ));
        if geom::dot(n, proj.cam.f) > 0.0 {
            n = [-n[0], -n[1], -n[2]];
        }
        let dif = geom::dot(n, luz).max(0.0);
        let meio = geom::normalize([
            luz[0] + vista_dir[0],
            luz[1] + vista_dir[1],
            luz[2] + vista_dir[2],
        ]);
        let spec = geom::dot(n, meio).max(0.0).powi(20) * 0.22;
        let sombra = 0.30 + 0.68 * dif;
        let base = [
            (t.color[0] as f64 / 255.0) * sombra,
            (t.color[1] as f64 / 255.0) * sombra,
            (t.color[2] as f64 / 255.0) * sombra,
        ];

        let (x0, y0, z0) = proj.ponto(t.p[0]);
        let (x1, y1, z1) = proj.ponto(t.p[1]);
        let (x2, y2, z2) = proj.ponto(t.p[2]);
        let area2 = (x1 - x0) * (y2 - y0) - (x2 - x0) * (y1 - y0);
        if area2.abs() < 1e-9 {
            continue;
        }
        let bx0 = x0.min(x1).min(x2).floor().max(0.0) as usize;
        let bx1 = (x0.max(x1).max(x2).ceil() as i64).clamp(0, wu as i64 - 1) as usize;
        let by0 = y0.min(y1).min(y2).floor().max(0.0) as usize;
        let by1 = (y0.max(y1).max(y2).ceil() as i64).clamp(0, hu as i64 - 1) as usize;
        let inv = 1.0 / area2;
        for py in by0..=by1 {
            let fy = py as f64 + 0.5;
            for px in bx0..=bx1 {
                let fx = px as f64 + 0.5;
                let b0 = ((y1 - y2) * (fx - x2) + (x2 - x1) * (fy - y2)) * inv;
                let b1 = ((y2 - y0) * (fx - x2) + (x0 - x2) * (fy - y2)) * inv;
                let b2 = 1.0 - b0 - b1;
                if b0 < -1e-9 || b1 < -1e-9 || b2 < -1e-9 {
                    continue;
                }
                let z = b0 * z0 + b1 * z1 + b2 * z2;
                let idx = py * wu + px;
                if z < zbuf[idx] {
                    zbuf[idx] = z;
                    nbuf[idx] = n;
                    let tn = ((z - proj.zmin) / proj.zrange).clamp(0.0, 1.0);
                    let fog = 1.0 - 0.18 * tn;
                    let r = ((base[0] * fog + spec) * 255.0).clamp(0.0, 255.0);
                    let g = ((base[1] * fog + spec) * 255.0).clamp(0.0, 255.0);
                    let b = ((base[2] * fog + spec) * 255.0).clamp(0.0, 255.0);
                    let o = idx * 3;
                    img[o] = r as u8;
                    img[o + 1] = g as u8;
                    img[o + 2] = b as u8;
                }
            }
        }
    }

    // Contorno por diferença de profundidade e de normal entre pixels vizinhos.
    let cos_lim = (30.0_f64).to_radians().cos();
    let limiar_z = proj.bias * 1.5;
    let cor = [12.0, 14.0, 20.0];
    let mut marcas: Vec<(usize, f64)> = Vec::new();
    for y in 0..hu {
        for x in 0..wu {
            let i = y * wu + x;
            let a = zbuf[i].is_finite();
            // vizinho da direita
            if x + 1 < wu {
                let j = i + 1;
                let b = zbuf[j].is_finite();
                match (a, b) {
                    (true, false) => marcas.push((i, 0.8)),
                    (false, true) => marcas.push((j, 0.8)),
                    (true, true) => {
                        if geom::dot(nbuf[i], nbuf[j]) < cos_lim || (zbuf[i] - zbuf[j]).abs() > limiar_z {
                            marcas.push((i, 0.75));
                            marcas.push((j, 0.75));
                        }
                    }
                    _ => {}
                }
            }
            // vizinho de baixo
            if y + 1 < hu {
                let j = i + wu;
                let b = zbuf[j].is_finite();
                match (a, b) {
                    (true, false) => marcas.push((i, 0.8)),
                    (false, true) => marcas.push((j, 0.8)),
                    (true, true) => {
                        if geom::dot(nbuf[i], nbuf[j]) < cos_lim || (zbuf[i] - zbuf[j]).abs() > limiar_z {
                            marcas.push((i, 0.75));
                            marcas.push((j, 0.75));
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    for (i, alpha) in marcas {
        let o = i * 3;
        for k in 0..3 {
            img[o + k] = (img[o + k] as f64 * (1.0 - alpha) + cor[k] * alpha) as u8;
        }
    }
    img
}

pub fn salvar_png(path: &Path, w: u32, h: u32, rgb: &[u8]) -> Result<(), String> {
    let file =
        File::create(path).map_err(|e| format!("não consegui criar {}: {e}", path.display()))?;
    let mut enc = png::Encoder::new(BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc
        .write_header()
        .map_err(|e| format!("erro PNG em {}: {e}", path.display()))?;
    writer
        .write_image_data(rgb)
        .map_err(|e| format!("erro PNG em {}: {e}", path.display()))?;
    Ok(())
}

/// Renderiza uma única vista (ex.: bottom, back, iso_bottom) com foco opcional em uma peça.
pub fn renderizar_unica(
    solids: &[Solid],
    vista: &str,
    focus_part: Option<&str>,
    isolate: bool,
    w: u32,
    h: u32,
) -> Result<Vec<u8>, String> {
    let alvo_solids: Vec<Solid> = match focus_part {
        Some(nome) if isolate => solids.iter().filter(|s| s.name == nome).cloned().collect(),
        _ => solids.to_vec(),
    };
    let tris = geom::triangulos(&alvo_solids);
    if tris.is_empty() {
        return Err("nada visível para desenhar".into());
    }
    let tris_enq = if let Some(nome) = focus_part.filter(|_| !isolate) {
        let f_sols: Vec<Solid> = solids.iter().filter(|s| s.name == nome).cloned().collect();
        let ft = geom::triangulos(&f_sols);
        if ft.is_empty() {
            return Err(format!("peça '{nome}' não encontrada ou vazia"));
        }
        ft
    } else {
        tris.clone()
    };
    desenhar_tris(vista, &tris, &tris_enq, w, h)
}

/// Renderiza uma lista de triângulos já pronta (ex.: vista explodida).
pub fn renderizar_tris(tris: &[Tri], vista: &str, w: u32, h: u32) -> Result<Vec<u8>, String> {
    if tris.is_empty() {
        return Err("nada visível para desenhar".into());
    }
    desenhar_tris(vista, tris, tris, w, h)
}

/// Renderiza com enquadramento fixo para sequências de animação.
pub fn renderizar_enquadrado(tris: &[Tri], referencia: &[Tri], w: u32, h: u32) -> Result<Vec<u8>, String> {
    desenhar_tris("iso", tris, referencia, w, h)
}

fn desenhar_tris(vista: &str, tris: &[Tri], tris_enq: &[Tri], w: u32, h: u32) -> Result<Vec<u8>, String> {
    let (wu, hu) = (w as usize, h as usize);
    let c = cam(vista);
    let Some(proj) = preparar(c, tris_enq, w, h) else {
        return Err("falha ao enquadrar câmera".into());
    };
    let mut img = fundo(wu, hu);
    let mut zbuf = vec![f64::INFINITY; wu * hu];
    let mut nbuf = vec![[0.0f64; 3]; wu * hu];
    let luz = geom::normalize([
        0.42 * proj.cam.r[0] + 0.62 * proj.cam.u[0] - 0.66 * proj.cam.f[0],
        0.42 * proj.cam.r[1] + 0.62 * proj.cam.u[1] - 0.66 * proj.cam.f[1],
        0.42 * proj.cam.r[2] + 0.62 * proj.cam.u[2] - 0.66 * proj.cam.f[2],
    ]);
    let vista_dir = [-proj.cam.f[0], -proj.cam.f[1], -proj.cam.f[2]];
    for t in tris {
        let mut n = geom::normalize(geom::cross(geom::sub(t.p[1], t.p[0]), geom::sub(t.p[2], t.p[0])));
        if geom::dot(n, proj.cam.f) > 0.0 {
            n = [-n[0], -n[1], -n[2]];
        }
        let dif = geom::dot(n, luz).max(0.0);
        let meio = geom::normalize([luz[0] + vista_dir[0], luz[1] + vista_dir[1], luz[2] + vista_dir[2]]);
        let spec = geom::dot(n, meio).max(0.0).powi(20) * 0.22;
        let sombra = 0.30 + 0.68 * dif;
        let base = [
            (t.color[0] as f64 / 255.0) * sombra,
            (t.color[1] as f64 / 255.0) * sombra,
            (t.color[2] as f64 / 255.0) * sombra,
        ];
        let (x0, y0, z0) = proj.ponto(t.p[0]);
        let (x1, y1, z1) = proj.ponto(t.p[1]);
        let (x2, y2, z2) = proj.ponto(t.p[2]);
        let area2 = (x1 - x0) * (y2 - y0) - (x2 - x0) * (y1 - y0);
        if area2.abs() < 1e-9 { continue; }
        let bx0 = x0.min(x1).min(x2).floor().max(0.0) as usize;
        let bx1 = (x0.max(x1).max(x2).ceil() as i64).clamp(0, wu as i64 - 1) as usize;
        let by0 = y0.min(y1).min(y2).floor().max(0.0) as usize;
        let by1 = (y0.max(y1).max(y2).ceil() as i64).clamp(0, hu as i64 - 1) as usize;
        let inv = 1.0 / area2;
        for py in by0..=by1 {
            let fy = py as f64 + 0.5;
            for px in bx0..=bx1 {
                let fx = px as f64 + 0.5;
                let b0 = ((y1 - y2) * (fx - x2) + (x2 - x1) * (fy - y2)) * inv;
                let b1 = ((y2 - y0) * (fx - x2) + (x0 - x2) * (fy - y2)) * inv;
                let b2 = 1.0 - b0 - b1;
                if b0 < -1e-9 || b1 < -1e-9 || b2 < -1e-9 { continue; }
                let z = b0 * z0 + b1 * z1 + b2 * z2;
                let idx = py * wu + px;
                if z < zbuf[idx] {
                    zbuf[idx] = z;
                    nbuf[idx] = n;
                    let tn = ((z - proj.zmin) / proj.zrange).clamp(0.0, 1.0);
                    let fog = 1.0 - 0.18 * tn;
                    let o = idx * 3;
                    img[o] = ((base[0] * fog + spec) * 255.0).clamp(0.0, 255.0) as u8;
                    img[o + 1] = ((base[1] * fog + spec) * 255.0).clamp(0.0, 255.0) as u8;
                    img[o + 2] = ((base[2] * fog + spec) * 255.0).clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
    Ok(img)
}

/// Gera vista_frente/lado/topo/iso.png e a folha 2x2 vistas.png (frente, lado / topo, iso).
pub fn renderizar(solids: &[Solid], out: &Path, w: u32, h: u32) -> Result<(), String> {
    let tris = geom::triangulos(solids);
    if tris.is_empty() {
        return Err("nada visível para desenhar".into());
    }
    let nomes = ["frente", "lado", "topo", "iso"];
    let mut imgs = Vec::new();
    for n in nomes {
        let buf = render_vista(n, &tris, w, h);
        salvar_png(&out.join(format!("vista_{n}.png")), w, h, &buf)?;
        imgs.push(buf);
    }
    // Folha 2x2 com margem escura.
    let gap = 6usize;
    let (wu, hu) = (w as usize, h as usize);
    let sw = wu * 2 + gap * 3;
    let sh = hu * 2 + gap * 3;
    let mut folha = vec![10u8; sw * sh * 3];
    for (k, buf) in imgs.iter().enumerate() {
        let col = k % 2;
        let lin = k / 2;
        let ox = gap + col * (wu + gap);
        let oy = gap + lin * (hu + gap);
        for y in 0..hu {
            let src = y * wu * 3;
            let dst = ((oy + y) * sw + ox) * 3;
            folha[dst..dst + wu * 3].copy_from_slice(&buf[src..src + wu * 3]);
        }
    }
    salvar_png(out.join("vistas.png").as_path(), sw as u32, sh as u32, &folha)?;
    Ok(())
}
