//! El mapa de cuadros: cada carpeta ocupa un área igual a su peso, con las suyas dentro.

use crate::scan::Node;
use crate::theme::{self, Scheme, ink, layer};
use crate::widgets::{line_of_text, size};
use eframe::egui::{
    self, Color32, CornerRadius, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use std::path::{Path, PathBuf};

const LEVELS: u8 = 3;
const HEADER: f32 = 19.0;
/// Un cuadro más pequeño no se distingue ni se puede apuntar con el ratón.
const MIN_AREA: f32 = 60.0;

/// Algo que ocupa un cuadro.
pub struct Block<'a> {
    pub label: String,
    /// Sin ruta no se puede abrir ni borrar: es un grupo o un resto.
    pub path: Option<PathBuf>,
    pub bytes: u64,
    pub hue: Option<u8>,
    pub is_dir: bool,
    pub regenerable: bool,
    pub inside: Vec<(PathBuf, &'a Node)>,
}

impl<'a> Block<'a> {
    pub fn of(node: &'a Node, path: PathBuf, label: String, hue: Option<u8>) -> Self {
        Self {
            label,
            bytes: node.bytes,
            hue,
            is_dir: node.is_dir,
            regenerable: node.artifact.is_some(),
            inside: node.children.iter().map(|c| (path.join(&*c.name), c)).collect(),
            path: Some(path),
        }
    }

    pub fn rest(label: String, bytes: u64) -> Self {
        Self { label, path: None, bytes, hue: None, is_dir: false, regenerable: false, inside: Vec::new() }
    }
}

#[derive(Clone, Debug)]
pub struct Tile {
    pub rect: Rect,
    pub label: String,
    pub path: Option<PathBuf>,
    pub bytes: u64,
    pub is_dir: bool,
    regenerable: bool,
    hue: Option<u8>,
    depth: u8,
    open: bool,
}

pub fn layout(blocks: Vec<Block>, area: Rect) -> Vec<Tile> {
    let mut tiles = Vec::new();
    place(blocks, area, 0, &mut tiles);
    tiles
}

fn place(mut blocks: Vec<Block>, area: Rect, depth: u8, tiles: &mut Vec<Tile>) {
    blocks.sort_by_key(|b| std::cmp::Reverse(b.bytes));
    let total: u64 = blocks.iter().map(|b| b.bytes).sum();
    if total == 0 || area.width() < 4.0 || area.height() < 4.0 {
        return;
    }
    // Lo que no alcanza a verse se junta en un solo cuadro al final.
    let visible = |b: &Block| b.bytes as f64 / total as f64 * area.area() as f64 >= MIN_AREA as f64;
    let count = blocks.iter().take_while(|b| visible(b)).count();
    if blocks.len() - count > 1 {
        let hidden = blocks.split_off(count);
        let mut rest = Block::rest(format!("{} más", hidden.len()), hidden.iter().map(|b| b.bytes).sum());
        rest.hue = if depth > 0 { hidden[0].hue } else { None };
        blocks.push(rest);
    }
    let weights: Vec<f64> = blocks.iter().map(|b| b.bytes as f64).collect();
    for (block, rect) in blocks.into_iter().zip(squarify(&weights, area)) {
        let rect = rect.shrink(1.0);
        let open = depth + 1 < LEVELS && !block.inside.is_empty() && rect.width() > 84.0 && rect.height() > 58.0;
        let (hue, regenerable) = (block.hue, block.regenerable);
        tiles.push(Tile {
            rect,
            label: block.label,
            path: block.path,
            bytes: block.bytes,
            is_dir: block.is_dir,
            regenerable,
            hue,
            depth,
            open,
        });
        if open {
            let known: u64 = block.inside.iter().map(|(_, n)| n.bytes).sum();
            let mut inner: Vec<Block> = block
                .inside
                .into_iter()
                .map(|(path, node)| {
                    let label = node.name.to_string();
                    let mut inner = Block::of(node, path, label, hue);
                    inner.regenerable |= regenerable;
                    inner
                })
                .collect();
            if block.bytes > known {
                let mut rest = Block::rest("Archivos pequeños".into(), block.bytes - known);
                (rest.hue, rest.regenerable) = (hue, regenerable);
                inner.push(rest);
            }
            place(inner, Rect::from_min_max(rect.min + vec2(3.0, HEADER), rect.max - Vec2::splat(3.0)), depth + 1, tiles);
        }
    }
}

/// Reparte el área en filas cuyos cuadros se acercan lo más posible a un cuadrado (Bruls, Huizing y van Wijk).
fn squarify(weights: &[f64], area: Rect) -> Vec<Rect> {
    let total: f64 = weights.iter().sum();
    let scale = area.area() as f64 / total;
    let mut rects = Vec::with_capacity(weights.len());
    let mut free = area;
    let mut start = 0;
    while start < weights.len() {
        let side = free.width().min(free.height()) as f64;
        let worst = |row: &[f64]| {
            let sum: f64 = row.iter().sum::<f64>() * scale;
            let (max, min) = (row[0] * scale, row[row.len() - 1] * scale);
            (side * side * max / (sum * sum)).max(sum * sum / (side * side * min))
        };
        let mut end = start + 1;
        while end < weights.len() && worst(&weights[start..=end]) <= worst(&weights[start..end]) {
            end += 1;
        }
        let sum: f64 = weights[start..end].iter().sum::<f64>() * scale;
        let thickness = (sum / side) as f32;
        let mut at = free.min;
        for weight in &weights[start..end] {
            let length = (weight * scale / thickness as f64) as f32;
            let step = if free.width() >= free.height() { vec2(thickness, length) } else { vec2(length, thickness) };
            rects.push(Rect::from_min_size(at, step));
            if free.width() >= free.height() { at.y += length } else { at.x += length }
        }
        if free.width() >= free.height() {
            free.min.x += thickness
        } else {
            free.min.y += thickness
        }
        start = end;
    }
    rects
}

/// Lo que pidió un gesto del trackpad al soltar los dedos.
#[derive(Clone, Debug, PartialEq)]
pub enum Gesture {
    /// Pellizco abriendo los dedos sobre una carpeta.
    Into(PathBuf),
    /// Pellizco cerrando los dedos.
    Out,
    /// Dos dedos hacia la derecha, como en Safari.
    Back,
    Forward,
}

/// Desplazamiento que sigue a los dedos mientras están en el trackpad.
#[derive(Clone, Copy, Debug)]
enum Live {
    Scale { factor: f32, focus: Pos2 },
    Shift(f32),
}

impl Live {
    fn at(self, p: Pos2) -> Pos2 {
        match self {
            Live::Scale { factor, focus } => focus + (p - focus) * factor,
            Live::Shift(x) => p + vec2(x, 0.0),
        }
    }

    fn rect(self, rect: Rect) -> Rect {
        Rect::from_min_max(self.at(rect.min), self.at(rect.max))
    }

    /// El mismo desplazamiento, recorrido en `left` (1 entero, 0 en reposo).
    fn scaled(self, left: f32) -> Self {
        match self {
            Live::Scale { factor, focus } => Live::Scale { factor: 1.0 + (factor - 1.0) * left, focus },
            Live::Shift(x) => Live::Shift(x * left),
        }
    }
}

const ENTER: f32 = 1.3;
const LEAVE: f32 = 0.77;
const SWIPE: f32 = 90.0;

/// Mapa listo para dibujar; se recalcula solo si cambian los datos o el tamaño.
#[derive(Default)]
pub struct Map {
    tiles: Vec<Tile>,
    area: Option<Rect>,
    /// Transición en curso: al empezar, el rectángulo `.0` se ve donde está `.1`.
    zoom: Option<(Rect, Rect, f64)>,
    live: Option<Live>,
    /// Vuelta a su sitio de un gesto que no llegó.
    settle: Option<(Live, f64)>,
    pinch_at: f64,
    /// Recorrido de los dedos, velocidad horizontal en puntos por segundo y hora del último movimiento.
    swipe: Option<(Vec2, f32, f64)>,
    /// Dónde quedó a la vista lo que el gesto abrió, para seguir desde ahí.
    handoff: Option<(PathBuf, Rect)>,
    /// Al salir de una carpeta: su cuadro en el mapa nuevo crece desde la pantalla entera.
    leaving: Option<PathBuf>,
    /// «Reducir movimiento»: los gestos siguen los dedos, pero sin transiciones.
    calm: bool,
}

pub struct MapResponse {
    pub response: Response,
    pub hovered: Option<Tile>,
    pub gesture: Option<Gesture>,
}

impl Map {
    pub fn new(calm: bool) -> Self {
        Self { calm, ..Self::default() }
    }

    pub fn has_hatching(&self) -> bool {
        self.tiles.iter().any(|t| t.regenerable && !t.open)
    }

    pub fn invalidate(&mut self) {
        self.area = None;
    }

    /// Entra en un cuadro: lo nuevo crece desde donde estaba.
    pub fn zoom_into(&mut self, path: &Path, now: f64) {
        let handoff = self.handoff.take().filter(|(p, _)| p == path).map(|(_, rect)| rect);
        if let (Some(area), Some(tile), false) = (self.area, handoff.or_else(|| self.find(path)), self.calm) {
            self.zoom = Some((area, tile, now));
        }
        self.area = None;
    }

    /// Sale a la carpeta de arriba: la carpeta que se deja se encoge hasta su cuadro.
    pub fn zoom_out(&mut self, child: PathBuf) {
        self.leaving = (!self.calm).then_some(child);
        self.area = None;
    }

    /// Cambia a otra carpeta de lado, como al pasar de página.
    pub fn slide(&mut self, direction: f32, now: f64) {
        if let (Some(area), false) = (self.area, self.calm) {
            self.zoom = Some((area, area.translate(vec2(direction * 70.0, 0.0)), now));
        }
        self.area = None;
    }

    #[cfg(test)]
    pub fn tiles(&self) -> &[Tile] {
        &self.tiles
    }

    fn find(&self, path: &Path) -> Option<Rect> {
        self.tiles.iter().find(|t| t.path.as_deref() == Some(path)).map(|t| t.rect)
    }

    pub fn show<'a>(&mut self, ui: &mut Ui, name: &str, highlight: Option<&Path>, blocks: impl FnOnce() -> Vec<Block<'a>>) -> MapResponse {
        let (area, response) = ui.allocate_exact_size(ui.available_size(), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, format!("Mapa de {name}")));
        let now = ui.input(|i| i.time);
        if self.area != Some(area) {
            let previous = self.area.unwrap_or(area);
            self.tiles = layout(blocks(), area);
            self.area = Some(area);
            if let Some(child) = self.leaving.take()
                && let Some(rect) = self.find(&child)
            {
                let shown = self.handoff.take().map_or(previous, |(_, rect)| rect);
                self.zoom = Some((rect, shown, now));
            }
        }
        let s = Scheme::of(ui);
        let painter = ui.painter_at(area);
        let gesture = self.read_gestures(ui, area, &response, now);

        const SECONDS: f64 = 0.22;
        let progress = self.zoom.map_or(1.0, |(_, _, start)| ((now - start) / SECONDS).clamp(0.0, 1.0) as f32);
        let eased = 1.0 - (1.0 - progress).powi(4);
        let moving = progress < 1.0;
        if moving {
            ui.ctx().request_repaint();
        } else {
            self.zoom = None;
        }
        let live = self.live.or_else(|| {
            let (live, start) = self.settle?;
            let left = 1.0 - ((now - start) / 0.18).clamp(0.0, 1.0) as f32;
            if left == 0.0 {
                self.settle = None;
                return None;
            }
            ui.ctx().request_repaint();
            Some(live.scaled(left.powi(3)))
        });
        let zoom = self.zoom.map(|(from, to, _)| (from, to));
        let moved = |rect: Rect| {
            let rect = match zoom {
                None => rect,
                Some((from, to)) => {
                    let at = |p: Pos2| {
                        let k = vec2((p.x - from.left()) / from.width(), (p.y - from.top()) / from.height());
                        pos2(to.left() + k.x * to.width(), to.top() + k.y * to.height()).lerp(p, eased)
                    };
                    Rect::from_min_max(at(rect.min), at(rect.max))
                }
            };
            live.map_or(rect, |live| live.rect(rect))
        };

        // Los de dentro van después: el último que contiene el puntero es el más profundo.
        let still = !moving && live.is_none();
        let hovered = response.hover_pos().filter(|_| still).and_then(|pointer| self.tile_at(pointer, false)).cloned();
        for tile in &self.tiles {
            paint(&painter, tile, moved(tile.rect), &s, still);
        }
        let outlined = hovered.as_ref().map(|t| t.rect).or_else(|| highlight.filter(|_| still).and_then(|p| self.find(p)));
        if let Some(rect) = outlined {
            painter.rect_stroke(rect, CornerRadius::same(3), Stroke::new(2.5, s.on_surface), StrokeKind::Inside);
        }
        MapResponse { response, hovered, gesture }
    }

    /// Vuelve a su sitio un gesto que no llegó; con «Reducir movimiento», de inmediato.
    fn release(&mut self, live: Live, now: f64) {
        self.settle = (!self.calm).then_some((live, now));
    }

    fn tile_at(&self, pointer: Pos2, folder: bool) -> Option<&Tile> {
        self.tiles.iter().rev().find(|t| t.rect.contains(pointer) && (!folder || (t.is_dir && t.path.is_some())))
    }

    /// Pellizco y deslizamiento con dos dedos. Mientras los dedos se mueven, el mapa los sigue;
    /// al soltar, cumple el gesto si pasó el umbral o vuelve a su sitio.
    fn read_gestures(&mut self, ui: &Ui, area: Rect, response: &Response, now: f64) -> Option<Gesture> {
        use egui::{Event, MouseWheelSource, TouchPhase};
        let pointer = response.hover_pos();
        let (zoom, swipes) = ui.input(|i| {
            let swipes: Vec<(TouchPhase, Vec2)> = i
                .events
                .iter()
                .filter_map(|e| match e {
                    Event::MouseWheel { phase, delta, source: MouseWheelSource::Trackpad, .. } => Some((*phase, *delta)),
                    _ => None,
                })
                .collect();
            (i.zoom_delta(), swipes)
        });

        let pinching = matches!(self.live, Some(Live::Scale { .. }));
        // Nunca se bloquea la entrada: un gesto puede empezar en plena transición.
        if zoom != 1.0 && (pinching || pointer.is_some()) {
            let (factor, focus) = match self.live {
                Some(Live::Scale { factor, focus }) => (factor, focus),
                _ => (1.0, pointer.unwrap_or(area.center())),
            };
            self.live = Some(Live::Scale { factor: (factor * zoom).clamp(0.5, 2.0), focus });
            (self.pinch_at, self.settle) = (now, None);
        }
        // El pellizco no avisa cuando termina: se da por terminado tras un instante sin cambios.
        if let Some(live @ Live::Scale { factor, focus }) = self.live {
            if now - self.pinch_at < 0.12 {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(40));
                return None;
            }
            self.live = None;
            if factor >= ENTER
                && let Some(tile) = self.tile_at(focus, true)
            {
                let path = tile.path.clone()?;
                self.handoff = Some((path.clone(), live.rect(tile.rect)));
                return Some(Gesture::Into(path));
            }
            if factor <= LEAVE {
                self.handoff = Some((PathBuf::new(), live.rect(area)));
                return Some(Gesture::Out);
            }
            self.release(live, now);
            return None;
        }

        for (phase, delta) in swipes {
            match phase {
                TouchPhase::Start if pointer.is_some() => self.swipe = Some((Vec2::ZERO, 0.0, now)),
                TouchPhase::Move => {
                    let Some((total, speed, at)) = &mut self.swipe else { continue };
                    *total += delta;
                    let elapsed = (now - *at) as f32;
                    if elapsed > 0.0 {
                        // Suavizada: un solo evento rápido no basta para contar como golpe.
                        *speed = *speed * 0.5 + delta.x / elapsed * 0.5;
                        *at = now;
                    }
                    if total.x.abs() > 12.0 && total.x.abs() > total.y.abs() * 1.5 {
                        // Sigue al dedo y se resiste un poco al pasar el umbral.
                        let beyond = (total.x.abs() - SWIPE * 1.6).max(0.0);
                        self.live = Some(Live::Shift(total.x.signum() * (total.x.abs() - beyond * 0.7)));
                    } else if total.y.abs() > 24.0 && total.y.abs() > total.x.abs() {
                        // Es un desplazamiento vertical, no un gesto para el mapa.
                        self.swipe = None;
                        self.live = None;
                    }
                }
                TouchPhase::End | TouchPhase::Cancel => {
                    let Some((total, speed, _)) = self.swipe.take() else { continue };
                    let Some(live @ Live::Shift(_)) = self.live.take() else { continue };
                    // Cuenta la distancia o un golpe rápido en la misma dirección, aunque sea corto.
                    let flick = speed.abs() > 700.0 && speed.signum() == total.x.signum() && total.x.abs() > 30.0;
                    if phase == TouchPhase::End && (total.x.abs() >= SWIPE || flick) {
                        return Some(if total.x > 0.0 { Gesture::Back } else { Gesture::Forward });
                    }
                    self.release(live, now);
                }
                _ => {}
            }
        }
        None
    }
}

fn paint(painter: &Painter, tile: &Tile, rect: Rect, s: &Scheme, with_text: bool) {
    // Las hojas comparten intensidad: así cada color lleva siempre la misma tinta.
    let strength = if tile.open { [0.26, 0.42, 0.56][tile.depth as usize] } else { 0.82 };
    let fill = layer(s.surface, s.hue(tile.hue), strength);
    let ink = ink(fill);
    painter.rect_filled(rect, CornerRadius::same(3), fill);
    let labeled = with_text && rect.width() >= 34.0 && rect.height() >= 15.0;
    if tile.regenerable && !tile.open {
        // Las rayas empiezan bajo el texto para que se lea limpio.
        let top = if labeled && rect.height() > 46.0 { 32.0 } else { 0.0 };
        let free = Rect::from_min_max(rect.min + vec2(0.0, top), rect.max);
        hatch(&painter.with_clip_rect(free.intersect(painter.clip_rect())), rect, ink.gamma_multiply(if top > 0.0 { 0.24 } else { 0.13 }));
    }
    if !labeled {
        return;
    }
    let ink = |alpha: f32| ink.gamma_multiply(alpha);
    let inner = rect.shrink2(vec2(5.0, 3.0));
    let used = line_of_text(painter, inner.min, &tile.label, theme::semibold(11.5), ink(1.0), inner.width());
    // Un peso cortado a la mitad engaña: o cabe entero o no se muestra.
    let bytes = painter.layout_no_wrap(size(tile.bytes), egui::FontId::proportional(11.0), ink(0.9));
    let (at, space) = if tile.open {
        (inner.min + vec2(used + 8.0, 0.5), inner.width() - used - 8.0)
    } else {
        (inner.min + vec2(0.0, 14.0), if rect.height() > 31.0 { inner.width() } else { 0.0 })
    };
    if bytes.size().x <= space {
        painter.galley(at, bytes, ink(0.9));
    }
}

/// Rayas: se puede volver a generar.
pub fn hatch(painter: &Painter, rect: Rect, color: Color32) {
    let mut x = rect.left() - rect.height();
    while x < rect.right() {
        painter.line_segment([pos2(x, rect.bottom()), pos2(x + rect.height(), rect.top())], Stroke::new(2.0, color));
        x += 8.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_cuadro_mide_lo_que_pesa_y_no_se_sale() {
        let area = Rect::from_min_size(pos2(10.0, 20.0), vec2(600.0, 400.0));
        let weights = [60.0, 25.0, 8.0, 4.0, 2.0, 1.0];
        let rects = squarify(&weights, area);

        for (weight, rect) in weights.iter().zip(&rects) {
            assert!((rect.area() as f64 - weight * area.area() as f64 / 100.0).abs() < 5.0, "{rect:?}");
            assert!(area.expand(0.1).contains_rect(*rect));
        }
        for (i, a) in rects.iter().enumerate() {
            assert!(rects[i + 1..].iter().all(|b| !a.shrink(0.1).intersects(b.shrink(0.1))));
        }
    }

    #[test]
    fn junta_lo_que_no_se_veria() {
        let node = |name: &str, bytes| Node { name: name.into(), bytes, ..Default::default() };
        let mut children = vec![node("grande", 1_000_000_000)];
        children.extend((0..500).map(|i| node(&format!("f{i}"), 1_000_000)));
        let blocks = children.iter().map(|n| Block::of(n, PathBuf::from(&*n.name), n.name.to_string(), None)).collect();

        let tiles = layout(blocks, Rect::from_min_size(Pos2::ZERO, vec2(300.0, 100.0)));

        assert_eq!(tiles.iter().map(|t| t.label.as_str()).collect::<Vec<_>>(), ["grande", "500 más"]);
        assert_eq!(tiles.iter().map(|t| t.bytes).sum::<u64>(), 1_500_000_000);
    }
}
