//! Estado de la ventana y sus pantallas. El disco se lee y se borra en otros hilos, que avisan por un canal.

use crate::find::{self, Action, Findings, Group, Item};
use crate::icons::{self, Icon};
use crate::scan::{self, Disk, Node, Progress};
use crate::theme::{self, Scheme};
use crate::treemap::{Block, Gesture, Map, Tile, hatch};
use crate::usage::{self, Kind};
use crate::widgets::{self, line_of_text, size, thousands};
use crate::{clean, mac, rules};
use eframe::egui::{
    self, Align, Align2, Color32, Context, CornerRadius, FontId, Frame, Key, Layout, Margin, Modifiers, Rect, Response, RichText, Role,
    ScrollArea, Sense, Stroke, StrokeKind, TextureHandle, Ui, Vec2, WidgetInfo, vec2,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Home,
    Explore,
    Dev,
    Junk,
    Resources,
}

enum Message {
    Scanned { mount: PathBuf, tree: Node, findings: Option<Findings>, denied: u64, at: Option<Instant> },
    Listed { path: PathBuf, rows: Vec<Node>, small: Option<Node> },
    Cleaning { done: usize, title: String },
    Cleaned { outcomes: Vec<(Item, Result<(), String>)>, freed: u64 },
    Measured { sample: usage::Sample, apps: Vec<usage::App> },
}

/// Lo que pide la interfaz; se ejecuta al terminar de dibujar.
enum Do {
    Show(Screen),
    Open(PathBuf),
    Reveal(PathBuf),
    Copy(PathBuf),
    Ask(Vec<Item>),
    PickDisk(usize),
    Scan,
    GiveAccess,
    Back,
    Forward,
    Up,
    Quit(i32),
}

struct DiskState {
    disk: Disk,
    tree: Option<Node>,
    progress: Option<Arc<Progress>>,
    denied: u64,
    scanned: Option<Instant>,
    /// Dónde se guarda su análisis. Solo el disco de arranque.
    saved: Option<PathBuf>,
}

struct Explore {
    path: PathBuf,
    rows: Option<Vec<Node>>,
    /// Detalle de una carpeta pequeña, que el análisis no guarda.
    small: Option<Node>,
    hovered_row: Option<PathBuf>,
    map: Map,
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
}

#[derive(Clone, Copy, PartialEq)]
enum Filter {
    All,
    Open,
    Background,
}

#[derive(Clone, Copy, PartialEq)]
enum Sort {
    Now,
    Memory,
    Total,
}

/// Lo que usan las apps. Se mide cada dos segundos mientras la pantalla está a la vista.
struct Usage {
    previous: Option<usage::Sample>,
    apps: Vec<usage::App>,
    measuring: bool,
    filter: Filter,
    sort: Sort,
}

struct Work {
    done: usize,
    total: usize,
    title: String,
    stop: Arc<AtomicBool>,
}

struct Notice {
    text: String,
    errors: Vec<String>,
    since: Instant,
}

pub struct App {
    home: PathBuf,
    real: bool,
    disks: Vec<DiskState>,
    current: usize,
    screen: Screen,
    idle_days: u32,
    findings: Findings,
    open_groups: HashSet<&'static str>,
    explore: Explore,
    home_map: Map,
    ask: Option<Vec<Item>>,
    work: Option<Work>,
    notice: Option<Notice>,
    /// Borrado mientras un análisis seguía en marcha: ese resultado aún lo trae.
    forgotten: Vec<PathBuf>,
    icons: HashMap<PathBuf, Option<TextureHandle>>,
    usage: Usage,
    full_access: bool,
    /// Sin permiso, macOS pregunta carpeta por carpeta: se avisa antes de empezar.
    welcome: bool,
    sender: Sender<Message>,
    receiver: Receiver<Message>,
}

impl App {
    pub fn new(ctx: &Context) -> Self {
        let home = rules::home();
        let real = std::env::home_dir().as_ref() == Some(&home);
        let disks = if real {
            scan::disks()
        } else {
            let (total, free) = scan::capacity(&home).unwrap_or_default();
            vec![Disk { name: "Disco de prueba".into(), mount: home.clone(), total, free }]
        };
        Self::with(ctx, home, real, disks, mac::has_full_access())
    }

    fn with(ctx: &Context, home: PathBuf, real: bool, disks: Vec<Disk>, full_access: bool) -> Self {
        theme::install(ctx);
        let (sender, receiver) = channel();
        let calm = Map::new(mac::reduced_motion());
        let explore =
            Explore { path: home.clone(), rows: None, small: None, hovered_row: None, map: calm, back: Vec::new(), forward: Vec::new() };
        let saved = real.then(|| saved_scan(&home));
        let state = |disk: Disk| {
            let saved = saved.clone().filter(|_| disk.mount == Path::new("/"));
            DiskState { disk, tree: None, progress: None, denied: 0, scanned: None, saved }
        };
        let mut app = Self {
            home,
            real,
            disks: disks.into_iter().map(state).collect(),
            current: 0,
            screen: Screen::Home,
            idle_days: 60,
            findings: Findings::default(),
            open_groups: ["Cachés de apps"].into(),
            explore,
            home_map: Map::new(mac::reduced_motion()),
            ask: None,
            work: None,
            notice: None,
            forgotten: Vec::new(),
            icons: HashMap::new(),
            usage: Usage { previous: None, apps: Vec::new(), measuring: false, filter: Filter::All, sort: Sort::Now },
            full_access,
            welcome: real && !full_access && !saved_scan(&rules::home()).exists(),
            sender,
            receiver,
        };
        if !app.welcome {
            app.scan(ctx);
        }
        app
    }

    fn mount(&self) -> &Path {
        &self.disks[self.current].disk.mount
    }

    fn node(&self, path: &Path) -> Option<&Node> {
        let disk = &self.disks[self.current];
        disk.tree.as_ref()?.find(path.strip_prefix(&disk.disk.mount).ok()?)
    }

    // ---- Trabajo en otros hilos

    fn scan(&mut self, ctx: &Context) {
        let state = &mut self.disks[self.current];
        if state.progress.is_some() {
            return;
        }
        let progress = Arc::new(Progress::default());
        state.progress = Some(progress.clone());
        self.forgotten.clear();
        let (sender, ctx, home, real) = (self.sender.clone(), ctx.clone(), self.home.clone(), self.real);
        let (mount, first) = (state.disk.mount.clone(), state.tree.is_none());
        let (saved, full_access) = (state.saved.clone(), self.full_access);
        std::thread::spawn(move || {
            // Se consulta mientras se mide el disco: con el sistema cargado tarda segundos.
            let processes = std::thread::spawn(mac::Processes::now);
            let mut processes = Some(processes);
            let mut known = None;
            let mut send = |tree: Node, at: Option<Instant>, denied: u64| {
                if let Some(running) = processes.take() {
                    known = running.join().ok();
                }
                let findings = known
                    .as_ref()
                    .filter(|_| home.starts_with(&mount))
                    .map(|processes| find::find(&tree, &mount, &home, real, at.is_some(), processes));
                let _ = sender.send(Message::Scanned { mount: mount.clone(), tree, findings, denied, at });
                ctx.request_repaint();
            };
            if first
                && let Some(file) = &saved
                && let Some(tree) = scan::load(file)
            {
                let at = scan::recent(file);
                send(tree, at, 0);
                if at.is_some() {
                    return;
                }
            }
            let tree = scan::scan(&mount, &progress);
            if let Some(file) = saved {
                // Si no se puede guardar, solo se pierde la apertura instantánea.
                let _ = scan::save(&tree, &file);
                if !full_access {
                    // Si dan el permiso y vuelven a abrir, hay que ver lo que antes no se podía leer.
                    scan::expire(&file);
                }
            }
            send(tree, Some(Instant::now()), progress.denied.load(Relaxed));
        });
    }

    fn open(&mut self, path: PathBuf, ctx: &Context) {
        self.navigate(path, ctx, 0.0);
    }

    /// Abre una carpeta y la guarda en el historial, como el Finder.
    fn visit(&mut self, path: PathBuf, ctx: &Context) {
        if self.screen == Screen::Explore && path != self.explore.path {
            self.explore.back.push(self.explore.path.clone());
            self.explore.forward.clear();
        }
        self.navigate(path, ctx, 0.0);
    }

    fn back(&mut self, ctx: &Context) {
        // Lo que se borró ya no se puede abrir: se salta.
        while let Some(path) = self.explore.back.pop() {
            if path.exists() {
                self.explore.forward.push(self.explore.path.clone());
                return self.navigate(path, ctx, -1.0);
            }
        }
        self.up(ctx);
    }

    fn forward(&mut self, ctx: &Context) {
        while let Some(path) = self.explore.forward.pop() {
            if path.exists() {
                self.explore.back.push(self.explore.path.clone());
                return self.navigate(path, ctx, 1.0);
            }
        }
    }

    fn up(&mut self, ctx: &Context) {
        let mount = self.mount().to_owned();
        if let Some(parent) = self.explore.path.parent().filter(|_| self.explore.path != mount) {
            self.visit(parent.to_owned(), ctx);
        }
    }

    /// `direction` dice de qué lado llega una carpeta que no está dentro ni encima de la actual.
    fn navigate(&mut self, path: PathBuf, ctx: &Context, direction: f32) {
        let (current, now) = (self.explore.path.clone(), ctx.input(|i| i.time));
        let map = &mut self.explore.map;
        let above = current.strip_prefix(&path).ok().and_then(|rest| rest.iter().next()).map(|first| path.join(first));
        match (self.screen == Screen::Explore, above) {
            (true, _) if path.starts_with(&current) && path != current => map.zoom_into(&path, now),
            (true, Some(child)) => map.zoom_out(child),
            (true, None) if direction != 0.0 => map.slide(direction, now),
            _ => map.invalidate(),
        }
        self.screen = Screen::Explore;
        self.explore.path = path.clone();
        (self.explore.rows, self.explore.small, self.explore.hovered_row) = (None, None, None);

        // Solo hace falta el primer nivel para conocer el peso de cada subcarpeta.
        let known = self.node(&path).map(|node| {
            let children = node.children.iter().map(|c| Node { children: Vec::new(), name: c.name.clone(), ..*c }).collect();
            Node { children, name: node.name.clone(), ..*node }
        });
        let (sender, ctx) = (self.sender.clone(), ctx.clone());
        std::thread::spawn(move || {
            let small = known.as_ref().is_none_or(|n| n.children.is_empty()).then(|| scan::detail(&path));
            let rows = find::listing(&path, small.as_ref().or(known.as_ref()).unwrap());
            let _ = sender.send(Message::Listed { path, rows, small });
            ctx.request_repaint();
        });
    }

    fn clean(&mut self, items: Vec<Item>, ctx: &Context) {
        // Antes de borrar: aunque se cierre la app a medias, al abrirla se vuelve a medir.
        self.disks.iter().filter_map(|d| d.saved.as_deref()).for_each(scan::expire);
        let stop = Arc::new(AtomicBool::new(false));
        self.work = Some(Work { done: 0, total: items.len(), title: String::new(), stop: stop.clone() });
        let (sender, ctx, home) = (self.sender.clone(), ctx.clone(), self.home.clone());
        std::thread::spawn(move || {
            let free = || scan::capacity(&home).map_or(0, |(_, free)| free);
            let before = free();
            let in_use = mac::working_folders();
            let mut outcomes = Vec::new();
            for (done, item) in items.into_iter().enumerate() {
                if stop.load(Relaxed) {
                    break;
                }
                let _ = sender.send(Message::Cleaning { done, title: item.title.clone() });
                ctx.request_repaint();
                let result = clean::clean(&item, &home, &in_use);
                outcomes.push((item, result));
            }
            // El sistema tarda un momento en devolver el espacio.
            std::thread::sleep(Duration::from_secs(1));
            let _ = sender.send(Message::Cleaned { outcomes, freed: free().saturating_sub(before) });
            ctx.request_repaint();
        });
    }

    fn receive(&mut self, ctx: &Context) {
        while let Ok(message) = self.receiver.try_recv() {
            match message {
                Message::Scanned { mount, tree, findings, denied, at } => self.scanned(&mount, tree, findings, denied, at, ctx),
                Message::Listed { path, rows, small } if path == self.explore.path => {
                    if small.is_some() {
                        self.explore.map.invalidate();
                    }
                    (self.explore.rows, self.explore.small) = (Some(rows), small);
                }
                Message::Listed { .. } => {}
                Message::Cleaning { done, title } => {
                    if let Some(work) = &mut self.work {
                        (work.done, work.title) = (done, title);
                    }
                }
                Message::Cleaned { outcomes, freed } => self.cleaned(outcomes, freed, ctx),
                Message::Measured { sample, apps } => {
                    (self.usage.previous, self.usage.apps, self.usage.measuring) = (Some(sample), apps, false);
                }
            }
        }
    }

    /// Sin `at` es el árbol guardado, para mostrar algo mientras se vuelve a medir.
    fn scanned(&mut self, mount: &Path, mut tree: Node, findings: Option<Findings>, denied: u64, at: Option<Instant>, ctx: &Context) {
        let Some(state) = self.disks.iter_mut().find(|d| d.disk.mount == mount) else { return };
        for path in self.forgotten.iter().filter(|p| !p.exists()) {
            path.strip_prefix(mount).ok().and_then(|relative| tree.remove(relative));
        }
        state.tree = Some(tree);
        if at.is_some() {
            (state.progress, state.denied, state.scanned) = (None, denied, at);
            // Se borró algo mientras se medía: lo recién guardado puede incluirlo todavía.
            if let Some(file) = &state.saved
                && (self.work.is_some() || !self.forgotten.is_empty())
            {
                scan::expire(file);
            }
        }
        refresh_capacity(state);
        if let Some(mut new) = findings {
            find::suggest(&mut new.dev, self.idle_days);
            find::suggest(&mut new.junk, 0);
            // Lo que la persona ya marcó o desmarcó se respeta.
            let chosen = |groups: &[Group]| -> HashMap<_, _> {
                groups.iter().flat_map(|g| g.items.iter().map(|i| ((g.title, i.title.clone()), i.selected))).collect()
            };
            let before = [chosen(&self.findings.dev), chosen(&self.findings.junk)];
            for (groups, before) in [&mut new.dev, &mut new.junk].into_iter().zip(before) {
                for group in groups {
                    for item in group.items.iter_mut().filter(|i| !i.locked) {
                        item.selected = before.get(&(group.title, item.title.clone())).copied().unwrap_or(item.selected);
                    }
                }
            }
            self.findings = new;
            for path in std::mem::take(&mut self.forgotten) {
                self.forget(&path);
            }
        }
        self.home_map.invalidate();
        self.explore.map.invalidate();
        if self.screen == Screen::Explore {
            let path = self.explore.path.clone();
            self.open(path, ctx);
        }
    }

    fn cleaned(&mut self, outcomes: Vec<(Item, Result<(), String>)>, freed: u64, ctx: &Context) {
        self.work = None;
        let mut errors = Vec::new();
        let mut trashed = 0;
        for (item, result) in outcomes {
            for path in item.paths.iter().filter(|p| !p.exists()) {
                self.forget(path);
                self.forgotten.push(path.clone());
            }
            match result {
                Err(reason) => errors.push(format!("{}: {reason}", item.title)),
                Ok(()) if item.action == Action::Trash => trashed += item.bytes,
                Ok(()) => {}
            }
        }
        let text = match (trashed, freed) {
            (0, _) => format!("Liberaste {}", size(freed)),
            (moved, 0..50_000_000) => format!("{} en la Papelera. Vacíala para liberar ese espacio", size(moved)),
            (moved, _) => format!("Liberaste {}. Otros {} esperan en la Papelera", size(freed), size(moved)),
        };
        self.notice = Some(Notice { text, errors, since: Instant::now() });
        self.disks.iter_mut().for_each(refresh_capacity);
        self.home_map.invalidate();
        if self.screen == Screen::Explore {
            let mut path = self.explore.path.clone();
            while !path.exists() && path.pop() {}
            self.open(path, ctx);
        }
    }

    /// Quita una ruta que ya no existe del árbol y de los hallazgos.
    fn forget(&mut self, path: &Path) {
        for state in &mut self.disks {
            if let (Some(tree), Ok(relative)) = (&mut state.tree, path.strip_prefix(&state.disk.mount)) {
                tree.remove(relative);
            }
        }
        for groups in [&mut self.findings.dev, &mut self.findings.junk] {
            for group in groups.iter_mut() {
                group.items.retain(|item| item.paths.is_empty() || !item.paths.iter().all(|p| p.starts_with(path)));
            }
            groups.retain(|g| !g.items.is_empty());
        }
    }

    /// Suma los discos recién conectados y quita los que ya no están.
    fn refresh_disks(&mut self) {
        if !self.real {
            return;
        }
        let current = self.mount().to_owned();
        let connected = scan::disks();
        self.disks.retain(|state| connected.iter().any(|d| d.mount == state.disk.mount));
        for disk in connected {
            if !self.disks.iter().any(|state| state.disk.mount == disk.mount) {
                self.disks.push(DiskState { disk, tree: None, progress: None, denied: 0, scanned: None, saved: None });
            }
        }
        self.current = self.disks.iter().position(|state| state.disk.mount == current).unwrap_or(0);
        if !self.explore.path.starts_with(self.mount()) {
            self.explore.path = self.home.clone();
        }
    }

    fn act(&mut self, action: Do, ctx: &Context) {
        match action {
            Do::Show(Screen::Explore) => {
                let path = self.explore.path.clone();
                self.open(path, ctx);
            }
            Do::Show(screen) => self.screen = screen,
            Do::Open(path) => self.visit(path, ctx),
            Do::Back => self.back(ctx),
            Do::Forward => self.forward(ctx),
            Do::Up => self.up(ctx),
            Do::Quit(pid) => {
                mac::quit(pid);
            }
            Do::Reveal(path) => mac::reveal(&path),
            Do::Copy(path) => ctx.copy_text(path.to_string_lossy().into_owned()),
            Do::Ask(items) => self.ask = Some(items),
            Do::PickDisk(index) => {
                self.current = index;
                self.explore.path = if self.home.starts_with(self.mount()) { self.home.clone() } else { self.mount().into() };
                self.home_map.invalidate();
                if self.disks[index].tree.is_none() {
                    self.scan(ctx);
                }
            }
            Do::Scan => {
                self.welcome = false;
                self.refresh_disks();
                self.scan(ctx);
            }
            Do::GiveAccess => mac::open("x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles"),
        }
    }

    // ---- Pantallas

    fn sidebar(&self, ui: &mut Ui, acts: &mut Vec<Do>) {
        let s = Scheme::of(ui);
        ui.add_space(40.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        let value = |groups: &[Group]| Some(find::selected_bytes(groups)).filter(|b| *b > 0).map(size);
        for (screen, icon, label, value) in [
            (Screen::Home, Icon::Home, "Inicio", None),
            (Screen::Explore, Icon::Map, "Explorar", None),
            (Screen::Dev, Icon::Code, "Desarrollo", value(&self.findings.dev)),
            (Screen::Junk, Icon::Trash, "Basura", value(&self.findings.junk)),
            (Screen::Resources, Icon::Pulse, "Recursos", None),
        ] {
            if widgets::nav_row(ui, icon, label, value, self.screen == screen).clicked() {
                acts.push(Do::Show(screen));
            }
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.add_space(14.0);
            let state = &self.disks[self.current];
            match &state.progress {
                Some(progress) => {
                    let used = state.disk.total - state.disk.free;
                    widgets::meter(ui, progress.bytes.load(Relaxed) as f32 / used.max(1) as f32, 4.0);
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(if state.tree.is_some() { "Actualizando" } else { "Analizando" }).small().color(s.on_surface_variant),
                    );
                    // Al actualizar solo se mueve la barra: no hace falta redibujar el mapa entero ocho veces por segundo.
                    ui.ctx().request_repaint_after(Duration::from_millis(if state.tree.is_some() { 500 } else { 120 }));
                }
                None if !self.welcome => {
                    if widgets::text_button(ui, "Volver a analizar").clicked() {
                        acts.push(Do::Scan);
                    }
                    ui.add_space(6.0);
                    let minutes = state.scanned.map_or(0, |t| t.elapsed().as_secs() / 60);
                    let text = if minutes == 0 { "Analizado ahora".into() } else { format!("Analizado hace {minutes} min") };
                    ui.label(RichText::new(text).small().color(s.on_surface_variant));
                }
                None => {}
            }
        });
    }

    fn welcome_screen(&self, ui: &mut Ui, acts: &mut Vec<Do>) {
        ui.add_space(ui.available_height() * 0.26);
        widgets::empty_state(
            ui,
            Icon::Disk,
            "Limpia necesita ver tu disco",
            "Activa Limpia en «Acceso total al disco» y vuelve a abrirla: así mide todo, también la Papelera. \
             Sin ese permiso macOS te preguntará carpeta por carpeta y faltarán algunas.",
        );
        ui.horizontal(|ui| {
            ui.add_space((ui.available_width() - 330.0).max(0.0) / 2.0);
            if widgets::filled_button(ui, "Abrir Ajustes del Sistema").clicked() {
                acts.push(Do::GiveAccess);
            }
            if widgets::text_button(ui, "Analizar sin permiso").clicked() {
                acts.push(Do::Scan);
            }
        });
    }

    fn home_screen(&mut self, ui: &mut Ui, acts: &mut Vec<Do>) {
        let s = Scheme::of(ui);
        let gap = 12.0;
        ui.spacing_mut().item_spacing = Vec2::splat(gap);
        let cards = self.disks.len() + 2;
        let columns = if ui.available_width() / cards as f32 > 210.0 { cards } else { 3.min(cards) };
        let width = ((ui.available_width() - gap * (columns - 1) as f32) / columns as f32).floor();

        ui.horizontal_wrapped(|ui| {
            for (index, state) in self.disks.iter().enumerate() {
                let Disk { name, total, free, .. } = &state.disk;
                let detail = format!("{} libres de {}", size(*free), size(*total));
                let picked = self.disks.len() > 1 && index == self.current;
                let card = summary_card(ui, width, Icon::Disk, name, &detail, None, picked, |ui, rect| {
                    let used = (total - free) as f32 / (*total).max(1) as f32;
                    let bar = Rect::from_min_size(rect.left_bottom() - vec2(0.0, 8.0), vec2(rect.width(), 8.0));
                    ui.painter().rect_filled(bar, CornerRadius::same(4), s.surface_container_highest);
                    let color = if used > 0.9 { s.hue(Some(3)) } else { s.primary };
                    ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * used, 8.0)), CornerRadius::same(4), color);
                });
                if card.clicked() {
                    acts.push(Do::PickDisk(index));
                }
            }
            let months = if self.idle_days == 60 { "2 meses" } else { "1 mes" };
            for (screen, icon, title, detail, groups) in [
                (Screen::Dev, Icon::Code, "Desarrollo", format!("Proyectos sin tocar hace {months} y cachés"), &self.findings.dev),
                (Screen::Junk, Icon::Trash, "Basura", "Cachés de apps y registros".into(), &self.findings.junk),
            ] {
                let bytes = find::selected_bytes(groups);
                let ready = self.disks[self.current].tree.is_some();
                let value = if ready { format!("{} para limpiar", size(bytes)) } else { "Calculando".into() };
                if summary_card(ui, width, icon, title, &detail, Some(&value), false, |_, _| {}).clicked() {
                    acts.push(Do::Show(screen));
                }
            }
        });

        let state = &self.disks[self.current];
        let Some(tree) = &state.tree else {
            let progress = state.progress.as_ref().map_or((0, 0), |p| (p.files.load(Relaxed), p.bytes.load(Relaxed)));
            ui.add_space(ui.available_height() * 0.28);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("Midiendo tu disco").font(theme::semibold(16.0)));
                ui.label(RichText::new(format!("{} archivos, {}", thousands(progress.0), size(progress.1))).color(s.on_surface_variant));
                ui.allocate_ui(vec2(320.0, 6.0), |ui| {
                    widgets::meter(ui, progress.1 as f32 / (state.disk.total - state.disk.free).max(1) as f32, 6.0);
                });
            });
            return;
        };

        let used = state.disk.total - state.disk.free;
        let missing = if self.real && state.disk.mount == Path::new("/") { used.saturating_sub(tree.bytes) } else { 0 };
        if !self.full_access && state.denied > 0 && missing > 5_000_000_000 {
            let text = format!("macOS no deja leer {} carpetas. Con «Acceso total al disco» sabrás qué hay ahí.", thousands(state.denied));
            if widgets::banner(ui, &text, "Dar acceso") {
                acts.push(Do::GiveAccess);
            }
        }
        map_heading(ui, "En qué se va el espacio", self.home_map.has_hatching());
        let (home, mount) = (&self.home, &state.disk.mount);
        let map = self.home_map.show(ui, &state.disk.name, None, || home_blocks(tree, mount, home, missing));
        if let Some(Gesture::Into(path)) = map.gesture.clone() {
            acts.push(Do::Open(path));
        }
        let target = map.hovered.as_ref().and_then(Target::of_tile);
        map_interaction(ui, &map.response, map.hovered.as_ref(), target, tree, mount, home, acts);
    }

    fn explore_screen(&mut self, ui: &mut Ui, acts: &mut Vec<Do>) {
        let state = &self.disks[self.current];
        let (mount, home, path) = (&state.disk.mount, &self.home, &self.explore.path);
        let Some(tree) = &state.tree else {
            ui.add_space(ui.available_height() * 0.3);
            return widgets::empty_state(ui, Icon::Disk, "Aún estoy midiendo el disco", "En cuanto termine podrás entrar a cada carpeta.");
        };
        let known = path.strip_prefix(mount).ok().and_then(|relative| tree.find(relative));
        let node = self.explore.small.as_ref().or(known);
        let bytes = known.or(node).map_or(0, |n| n.bytes);

        ui.horizontal(|ui| {
            // Atrás sin historial sube una carpeta, así nunca deja sin salida.
            ui.add_enabled_ui(path != mount || !self.explore.back.is_empty(), |ui| {
                if widgets::icon_button(ui, Icon::Back, "Atrás").clicked() {
                    acts.push(Do::Back);
                }
            });
            ui.add_enabled_ui(!self.explore.forward.is_empty(), |ui| {
                if widgets::icon_button(ui, Icon::Right, "Adelante").clicked() {
                    acts.push(Do::Forward);
                }
            });
            breadcrumbs(ui, path, mount, &state.disk.name, acts);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(size(bytes)).font(theme::semibold(15.0)));
                if self.explore.map.has_hatching() {
                    ui.add_space(14.0);
                    legend(ui);
                }
            });
        });
        let keys = ui.input(|i| {
            let command = i.modifiers.command;
            [Key::ArrowUp, Key::OpenBracket, Key::CloseBracket].map(|key| command && i.key_pressed(key))
        });
        acts.extend(keys.into_iter().zip([Do::Up, Do::Back, Do::Forward]).filter(|(pressed, _)| *pressed).map(|(_, act)| act));
        ui.add_space(8.0);

        let s = Scheme::of(ui);
        let list_width = (ui.available_width() * 0.36).clamp(280.0, 400.0);
        let (full, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        let list = Rect::from_min_size(full.min, vec2(list_width, full.height()));
        let area = Rect::from_min_max(full.min + vec2(list_width + 14.0, 0.0), full.max);

        let mut hovered_row = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| {
            let fallback;
            let rows = match (&self.explore.rows, node) {
                (Some(rows), _) => rows,
                (None, Some(node)) => &node.children,
                (None, None) => {
                    fallback = Vec::new();
                    &fallback
                }
            };
            if rows.is_empty() && self.explore.rows.is_some() {
                ui.add_space(40.0);
                return widgets::empty_state(ui, Icon::Folder, "Carpeta vacía", "O macOS no deja leerla.");
            }
            let heaviest = rows.first().map_or(1, |r| r.bytes).max(1);
            ui.spacing_mut().item_spacing.y = 1.0;
            ScrollArea::vertical().id_salt(path).auto_shrink([false, false]).show_rows(ui, 30.0, rows.len(), |ui, range| {
                for row in &rows[range] {
                    // El mismo color que su cuadro en el mapa.
                    let slot = node.and_then(|n| n.children.iter().take(8).position(|c| c.name == row.name));
                    let color = s.hue(slot.map(|i| i as u8));
                    let target = Target { path: path.join(&*row.name), label: row.name.to_string(), bytes: row.bytes, is_dir: row.is_dir };
                    let response = file_row(ui, row, heaviest, color, &s);
                    if response.hovered() {
                        hovered_row = Some(target.path.clone());
                    }
                    if response.clicked() && row.is_dir {
                        acts.push(Do::Open(target.path.clone()));
                    }
                    response.context_menu(|ui| menu(ui, &target, tree, mount, home, acts));
                }
            });
        });

        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            let Some(node) = node else { return };
            let highlight = self.explore.hovered_row.as_deref();
            let map = self.explore.map.show(ui, &place_name(path, home), highlight, || folder_blocks(node, path));
            acts.extend(map.gesture.clone().map(|gesture| match gesture {
                Gesture::Into(path) => Do::Open(path),
                Gesture::Out => Do::Up,
                Gesture::Back => Do::Back,
                Gesture::Forward => Do::Forward,
            }));
            let target = map.hovered.as_ref().and_then(Target::of_tile);
            map_interaction(ui, &map.response, map.hovered.as_ref(), target, tree, mount, home, acts);
        });
        if hovered_row != self.explore.hovered_row {
            self.explore.hovered_row = hovered_row;
            ui.ctx().request_repaint();
        }
    }

    fn groups_screen(&mut self, ui: &mut Ui, dev: bool, acts: &mut Vec<Do>) {
        let s = Scheme::of(ui);
        let busy = self.work.is_some();
        let (title, support) = if dev {
            ("Desarrollo", "Lo que tus herramientas vuelven a generar. Tu código no se toca.")
        } else {
            ("Basura", "Copias temporales y restos. Tus documentos no se tocan.")
        };
        let groups = if dev { &mut self.findings.dev } else { &mut self.findings.junk };
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(title).font(theme::semibold(22.0)));
                ui.label(RichText::new(support).color(s.on_surface_variant));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let bytes = find::selected_bytes(groups);
                let label = if bytes > 0 { format!("Limpiar {}", size(bytes)) } else { "Limpiar".into() };
                let button = ui.add_enabled_ui(bytes > 0 && !busy, |ui| widgets::filled_button(ui, &label)).inner;
                if button.clicked() {
                    acts.push(Do::Ask(groups.iter().flat_map(|g| &g.items).filter(|i| i.selected).cloned().collect()));
                }
            });
        });
        ui.add_space(10.0);

        if groups.is_empty() {
            ui.add_space(ui.available_height() * 0.25);
            let waiting = self.disks[self.current].tree.is_none();
            let (title, body) = if waiting {
                ("Aún estoy midiendo el disco", "Tardará unos segundos.")
            } else {
                ("Todo limpio", "No encontré nada que limpiar aquí.")
            };
            return widgets::empty_state(ui, Icon::Check, title, body);
        }
        if dev {
            ui.horizontal(|ui| {
                ui.label("Sugerir proyectos sin tocar hace");
                let options = [(30, "1 mes".to_owned()), (60, "2 meses".to_owned())];
                if widgets::segmented(ui, &mut self.idle_days, &options) {
                    find::suggest(groups, self.idle_days);
                }
                let advice = if self.idle_days == 60 { "Lo más seguro" } else { "Libera más, pero quizá reinstales algo pronto" };
                ui.label(RichText::new(advice).color(s.on_surface_variant));
            });
            ui.add_space(10.0);
        }
        ScrollArea::vertical().id_salt(title).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            for group in groups.iter_mut() {
                group_card(ui, group, &mut self.open_groups, &mut self.icons, busy, acts);
            }
            ui.add_space(20.0);
        });
    }

    fn measure(&mut self, ctx: &Context) {
        // Medir recorre todos los procesos: con otra app delante basta con hacerlo menos.
        let steady = if ctx.input(|i| i.focused) { 2.0 } else { 5.0 };
        // La primera vuelta solo deja la base: la CPU de ahora sale de comparar con la siguiente, un instante después.
        let wait = if self.usage.previous.as_ref().is_some_and(|_| self.usage.apps.iter().any(|a| a.cpu_now > 0.0)) { steady } else { 0.6 };
        let due = self.usage.previous.as_ref().is_none_or(|p| p.at.elapsed().as_secs_f32() >= wait);
        if due && !self.usage.measuring {
            self.usage.measuring = true;
            let (previous, sender, ctx) = (self.usage.previous.take(), self.sender.clone(), ctx.clone());
            std::thread::spawn(move || {
                let running = mac::running_apps();
                let sample = usage::sample();
                let apps = usage::group(&sample, previous.as_ref(), &running);
                let _ = sender.send(Message::Measured { sample, apps });
                ctx.request_repaint();
            });
        }
        ctx.request_repaint_after(Duration::from_secs_f32(wait));
    }

    fn resources_screen(&mut self, ui: &mut Ui, acts: &mut Vec<Do>) {
        let s = Scheme::of(ui);
        ui.label(RichText::new("Recursos").font(theme::semibold(22.0)));
        ui.label(RichText::new("Qué usa cada app ahora y todo lo que ha usado desde que se abrió.").color(s.on_surface_variant));
        ui.add_space(12.0);
        let Usage { apps, filter, sort, .. } = &mut self.usage;
        let (apps, filter, sort) = (&*apps, filter, sort);
        if apps.is_empty() {
            ui.add_space(ui.available_height() * 0.25);
            return widgets::empty_state(ui, Icon::Pulse, "Midiendo tus apps", "Tarda un segundo.");
        }

        let (ram, swap) = usage::memory();
        let memory: u64 = apps.iter().map(|a| a.memory).sum();
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f32;
        let cpu = apps.iter().map(|a| a.cpu_now).sum::<f32>() / cores;
        let count = |kinds: &[Kind]| apps.iter().filter(|a| kinds.contains(&a.kind)).count();
        let (open, background) = (count(&[Kind::Window, Kind::MenuBar]), count(&[Kind::Background, Kind::System]));
        let processes: usize = apps.iter().map(|a| a.processes).sum();
        let gap = 12.0;
        let width = ((ui.available_width() - 2.0 * gap) / 3.0).floor();
        let swapped = if swap > 0 { format!("y {} pasaron al disco (swap)", size(swap)) } else { "Nada pasó al disco".into() };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            let cards = [
                (Icon::Chip, "Memoria", format!("{} de {}", size(memory), size(ram)), swapped),
                (Icon::Pulse, "CPU", format!("{cpu:.0} % en uso"), format!("Entre los {cores} núcleos")),
                (Icon::Apps, "Apps", format!("{open} abiertas"), format!("{background} en segundo plano, {processes} procesos")),
            ];
            for (icon, title, value, detail) in cards {
                summary_card(ui, width, icon, title, &detail, Some(&value), false, |_, _| {});
            }
        });
        ui.add_space(14.0);

        ui.horizontal(|ui| {
            let filters =
                [(Filter::All, "Todas".into()), (Filter::Open, "Abiertas".into()), (Filter::Background, "En segundo plano".into())];
            widgets::segmented(ui, filter, &filters);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let sorts = [(Sort::Total, "En total".into()), (Sort::Memory, "Memoria".into()), (Sort::Now, "CPU ahora".into())];
                widgets::segmented(ui, sort, &sorts);
                ui.label(RichText::new("Ordenar por").color(s.on_surface_variant));
            });
        });
        ui.add_space(8.0);

        let mut shown: Vec<&usage::App> = apps
            .iter()
            .filter(|a| match *filter {
                Filter::All => true,
                Filter::Open => matches!(a.kind, Kind::Window | Kind::MenuBar),
                Filter::Background => matches!(a.kind, Kind::Background | Kind::System),
            })
            .collect();
        let sort = *sort;
        let metric = |a: &usage::App| match sort {
            Sort::Now => a.cpu_now as f64,
            Sort::Memory => a.memory as f64,
            Sort::Total => a.cpu_ns as f64,
        };
        shown.sort_by(|a, b| metric(b).total_cmp(&metric(a)).then_with(|| a.name.cmp(&b.name)));
        let top = shown.first().map_or(1.0, |a| metric(a)).max(1e-9);

        const COLUMN: f32 = 104.0;
        let (header, _) = ui.allocate_exact_size(vec2(ui.available_width() - 8.0, 18.0), Sense::hover());
        for (index, title) in ["CPU usada en total", "Memoria", "CPU ahora"].into_iter().enumerate() {
            let at = header.right_center() - vec2(12.0 + index as f32 * COLUMN, 0.0);
            ui.painter().text(at, Align2::RIGHT_CENTER, title, FontId::proportional(11.5), s.on_surface_variant);
        }
        ui.painter().text(
            header.left_center() + vec2(12.0, 0.0),
            Align2::LEFT_CENTER,
            "App",
            FontId::proportional(11.5),
            s.on_surface_variant,
        );
        ui.add_space(2.0);

        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        ui.spacing_mut().item_spacing.y = 1.0;
        ScrollArea::vertical().id_salt("recursos").auto_shrink([false, false]).show_rows(ui, 44.0, shown.len(), |ui, range| {
            for app in &shown[range] {
                let age = now.saturating_sub(app.started);
                let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width() - 8.0, 44.0), Sense::click());
                let spoken =
                    format!("{}, CPU {:.1} %, {}, {}", app.name, app.cpu_now, size(app.memory), duration(app.cpu_ns / 1_000_000_000));
                response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &spoken));
                let share = (metric(app) / top) as f32;
                let bar = Rect::from_min_size(rect.min, vec2(rect.width() * share.clamp(0.0, 1.0), rect.height())).shrink2(vec2(0.0, 1.0));
                ui.painter().rect_filled(bar, CornerRadius::same(5), s.primary.gamma_multiply(if s.dark { 0.16 } else { 0.11 }));
                widgets::row_highlight(ui, rect, &response, false);

                let icon = Rect::from_center_size(rect.left_center() + vec2(24.0, 0.0), Vec2::splat(26.0));
                // Solo las apps tienen icono propio; el genérico de ejecutable no dice nada.
                let texture = (app.path.extension().is_some_and(|e| e == "app")).then(|| {
                    let load =
                        || Some(ui.ctx().load_texture(app.path.to_string_lossy(), mac::icon(&app.path)?, egui::TextureOptions::LINEAR));
                    self.icons.entry(app.path.clone()).or_insert_with(load).clone()
                });
                match texture.flatten() {
                    Some(texture) => {
                        ui.painter().image(texture.id(), icon, Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    None => {
                        ui.painter().rect_filled(icon.shrink(2.0), CornerRadius::same(6), s.surface_container_highest);
                        let glyph = if app.kind == Kind::System { Icon::Chip } else { Icon::Code };
                        icons::paint(ui.painter(), icon.shrink(6.0), glyph, s.on_surface_variant);
                    }
                }
                let numbers = [duration(app.cpu_ns / 1_000_000_000), size(app.memory), format!("{:.1} %", app.cpu_now)];
                for (index, number) in numbers.into_iter().enumerate() {
                    let at = rect.right_center() - vec2(12.0 + index as f32 * COLUMN, 0.0);
                    ui.painter().text(at, Align2::RIGHT_CENTER, number, FontId::proportional(13.0), s.on_surface);
                }
                let left = rect.left() + 48.0;
                let width = rect.right() - 3.0 * COLUMN - left - 12.0;
                let kind = match app.kind {
                    Kind::Window => "Abierta",
                    Kind::MenuBar => "En la barra de menús",
                    Kind::Background => "En segundo plano",
                    Kind::System => "Servicio de macOS",
                };
                let many = if app.processes > 1 { format!(", {} procesos", app.processes) } else { String::new() };
                let detail = format!("{kind} desde hace {}{many}", duration(age));
                line_of_text(ui.painter(), egui::pos2(left, rect.top() + 6.0), &app.name, theme::medium(13.0), s.on_surface, width);
                line_of_text(
                    ui.painter(),
                    egui::pos2(left, rect.top() + 23.0),
                    &detail,
                    FontId::proportional(12.0),
                    s.on_surface_variant,
                    width,
                );

                let average = app.cpu_ns as f64 / 1e9 / age.max(1) as f64 * 100.0;
                let response = response.on_hover_text(format!(
                    "En promedio {average:.1} % de un núcleo desde que se abrió.\nEscribió {} en el disco.",
                    size(app.written)
                ));
                response.context_menu(|ui| {
                    if let Some(pid) = app.pid.filter(|_| app.kind != Kind::System) {
                        if ui.button(format!("Salir de {}", app.name)).clicked() {
                            acts.push(Do::Quit(pid));
                        }
                        ui.separator();
                    }
                    if ui.button("Mostrar en el Finder").clicked() {
                        acts.push(Do::Reveal(app.path.clone()));
                    }
                });
            }
        });
    }

    fn dialog(&mut self, ctx: &Context) {
        let Some(items) = &self.ask else { return };
        let (title, button, lines) = question(items, &self.home);
        let (mut accept, mut cancel) = (false, false);
        let frame = Frame::popup(&ctx.global_style()).inner_margin(Margin::same(22)).corner_radius(14);
        let modal = egui::Modal::new(egui::Id::unique("ask")).frame(frame).show(ctx, |ui| {
            let s = Scheme::of(ui);
            ui.set_width(400.0);
            ui.label(RichText::new(title).font(theme::semibold(17.0)));
            ui.add_space(6.0);
            for line in lines {
                ui.add(egui::Label::new(RichText::new(line).color(s.on_surface_variant)).wrap());
                ui.add_space(4.0);
            }
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                accept = widgets::filled_button(ui, &button).clicked();
                cancel = widgets::text_button(ui, "Cancelar").clicked();
            });
        });
        if accept {
            let items = self.ask.take().unwrap_or_default();
            self.clean(items, ctx);
        } else if cancel || modal.should_close() {
            self.ask = None;
        }
    }

    /// Avance del borrado y su resultado, abajo.
    fn status(&mut self, ui: &mut Ui) {
        let s = Scheme::of(ui);
        let finished = self.notice.as_ref().is_some_and(|n| n.errors.is_empty() && n.since.elapsed() > Duration::from_secs(10));
        if finished {
            self.notice = None;
        }
        if self.work.is_none() && self.notice.is_none() {
            return;
        }
        let frame = Frame::new().fill(s.surface_container).inner_margin(Margin::symmetric(20, 12));
        egui::Panel::bottom("status").frame(frame).show(ui, |ui| {
            if let Some(work) = &self.work {
                ui.horizontal(|ui| {
                    let done = format!("Limpiando {} de {}", (work.done + 1).min(work.total), work.total);
                    ui.label(RichText::new(done).font(theme::medium(13.0)));
                    let width = ui.available_width() - 110.0;
                    let (rect, _) = ui.allocate_exact_size(vec2(width, 16.0), Sense::hover());
                    line_of_text(ui.painter(), rect.min, &work.title, FontId::proportional(13.0), s.on_surface_variant, width);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::text_button(ui, "Detener").clicked() {
                            work.stop.store(true, Relaxed);
                        }
                    });
                });
                ui.add_space(4.0);
                widgets::meter(ui, work.done as f32 / work.total.max(1) as f32, 4.0);
            } else if let Some(notice) = &self.notice {
                let close = ui.horizontal(|ui| {
                    ui.label(RichText::new(&notice.text).font(theme::medium(13.0)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| widgets::text_button(ui, "Cerrar").clicked()).inner
                });
                if !notice.errors.is_empty() {
                    ui.label(RichText::new(format!("No se pudo con {}:", notice.errors.len())).color(s.warning));
                    ScrollArea::vertical().max_height(90.0).show(ui, |ui| notice.errors.iter().for_each(|e| drop(ui.label(e))));
                }
                // Con errores el aviso no se va solo: no hay nada que esperar.
                if notice.errors.is_empty() {
                    ui.ctx().request_repaint_after(Duration::from_secs(2));
                }
                if close.inner {
                    self.notice = None;
                }
            }
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.receive(&ctx);
        let s = Scheme::of(ui);
        let mut acts = Vec::new();
        let frame = |fill, x, y| Frame::new().fill(fill).inner_margin(Margin::symmetric(x, y));

        egui::Panel::left("nav")
            .resizable(false)
            .exact_size(212.0)
            .frame(frame(s.surface_container, 10, 0))
            .show(ui, |ui| self.sidebar(ui, &mut acts));
        self.status(ui);
        egui::CentralPanel::default().frame(frame(s.surface, 20, 18)).show(ui, |ui| match self.screen {
            // Recursos no lee el disco: no espera el permiso.
            Screen::Resources => self.resources_screen(ui, &mut acts),
            _ if self.welcome => self.welcome_screen(ui, &mut acts),
            Screen::Home => self.home_screen(ui, &mut acts),
            Screen::Explore => self.explore_screen(ui, &mut acts),
            Screen::Dev => self.groups_screen(ui, true, &mut acts),
            Screen::Junk => self.groups_screen(ui, false, &mut acts),
        });
        self.dialog(&ctx);
        if self.screen == Screen::Resources {
            self.measure(&ctx);
        }

        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::R)) && !self.welcome {
            acts.push(Do::Scan);
        }
        for action in acts {
            self.act(action, &ctx);
        }
    }
}

/// 45 s, 12 min, 3 h 20 min, 2 días.
fn duration(seconds: u64) -> String {
    match seconds {
        0 => "menos de 1 s".into(),
        1..60 => format!("{seconds} s"),
        60..3_600 => format!("{} min", seconds / 60),
        3_600..86_400 if seconds % 3_600 >= 60 => format!("{} h {} min", seconds / 3_600, seconds % 3_600 / 60),
        3_600..86_400 => format!("{} h", seconds / 3_600),
        86_400..172_800 => "1 día".into(),
        _ => format!("{} días", seconds / 86_400),
    }
}

fn saved_scan(home: &Path) -> PathBuf {
    home.join("Library/Caches/dev.onilabs.limpia/disco.bin")
}

fn refresh_capacity(state: &mut DiskState) {
    if let Some((total, free)) = scan::capacity(&state.disk.mount) {
        (state.disk.total, state.disk.free) = (total, free);
    }
}

// ---- Mapa

/// Carpeta o archivo sobre el que se abre el menú.
struct Target {
    path: PathBuf,
    label: String,
    bytes: u64,
    is_dir: bool,
}

impl Target {
    fn of_tile(tile: &Tile) -> Option<Self> {
        Some(Self { path: tile.path.clone()?, label: tile.label.clone(), bytes: tile.bytes, is_dir: tile.is_dir })
    }
}

fn place_name(path: &Path, home: &Path) -> String {
    if path.parent() == Some(home) {
        let known = match path.file_name().and_then(|n| n.to_str()).unwrap_or("") {
            "Library" => "Datos de apps (Library)",
            "Downloads" => "Descargas",
            "Documents" => "Documentos",
            "Desktop" => "Escritorio",
            "Movies" => "Películas",
            "Music" => "Música",
            "Pictures" => "Imágenes",
            _ => "",
        };
        if !known.is_empty() {
            return known.into();
        }
    }
    match path.to_str() {
        Some("/Applications") => "Aplicaciones".into(),
        Some("/opt") => "Homebrew (/opt)".into(),
        _ => path.file_name().map_or("Disco".into(), |n| n.to_string_lossy().into_owned()),
    }
}

/// Primer nivel del inicio: tus carpetas y las apps con color; lo de macOS, en gris.
fn home_blocks<'a>(tree: &'a Node, mount: &Path, home: &Path, missing: u64) -> Vec<Block<'a>> {
    let Some(home_node) = home.strip_prefix(mount).ok().and_then(|relative| tree.find(relative)) else {
        return folder_blocks(tree, mount);
    };
    let group = |label: &str, inside: Vec<(PathBuf, &'a Node)>| Block {
        bytes: inside.iter().map(|(_, n)| n.bytes).sum(),
        inside,
        ..Block::rest(label.into(), 0)
    };
    let (hidden, own): (Vec<_>, Vec<_>) =
        home_node.children.iter().map(|n| (home.join(&*n.name), n)).partition(|(_, n)| n.name.starts_with('.'));
    let outside = tree.children.iter().map(|n| (mount.join(&*n.name), n)).filter(|(p, _)| home != mount && !home.starts_with(p));
    let (shown, system): (Vec<_>, Vec<_>) =
        outside.partition(|(p, _)| matches!(p.to_str(), Some("/Applications" | "/opt")) || mount != Path::new("/"));

    let mut blocks: Vec<Block> = own.into_iter().chain(shown).map(|(p, n)| Block::of(n, p.clone(), place_name(&p, home), None)).collect();
    blocks.push(group("Carpetas ocultas", hidden));
    blocks.sort_by_key(|b| std::cmp::Reverse(b.bytes));
    blocks.iter_mut().zip(0..8).for_each(|(block, slot)| block.hue = Some(slot));
    blocks.push(group("macOS", system));
    blocks.push(Block::rest("Sin acceso y memoria virtual".into(), missing));
    blocks.retain(|b| b.bytes > 0);
    blocks
}

fn folder_blocks<'a>(node: &'a Node, path: &Path) -> Vec<Block<'a>> {
    let known: u64 = node.children.iter().map(|c| c.bytes).sum();
    let mut blocks: Vec<Block> = node
        .children
        .iter()
        .enumerate()
        .map(|(i, child)| Block::of(child, path.join(&*child.name), child.name.to_string(), (i < 8).then_some(i as u8)))
        .collect();
    if node.bytes > known {
        blocks.push(Block::rest("Archivos pequeños".into(), node.bytes - known));
    }
    blocks
}

fn map_heading(ui: &mut Ui, title: &str, hatched: bool) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).font(theme::semibold(15.0)));
        if hatched {
            ui.with_layout(Layout::right_to_left(Align::Center), legend);
        }
    });
}

fn legend(ui: &mut Ui) {
    let s = Scheme::of(ui);
    ui.spacing_mut().item_spacing.x = 8.0;
    ui.label(RichText::new("Se puede volver a generar").color(s.on_surface_variant));
    let (swatch, _) = ui.allocate_exact_size(vec2(22.0, 14.0), Sense::hover());
    ui.painter().rect_filled(swatch, CornerRadius::same(3), s.outline);
    hatch(&ui.painter_at(swatch), swatch, theme::ink(s.outline).gamma_multiply(0.35));
}

#[allow(clippy::too_many_arguments)]
fn map_interaction(
    ui: &mut Ui,
    response: &Response,
    hovered: Option<&Tile>,
    target: Option<Target>,
    tree: &Node,
    mount: &Path,
    home: &Path,
    acts: &mut Vec<Do>,
) {
    // El menú conserva lo señalado al abrirlo: el puntero se mueve para elegir.
    let id = response.id.with("target");
    if response.secondary_clicked() {
        let picked = target.as_ref().map(|t| (t.path.clone(), t.label.clone(), t.bytes, t.is_dir));
        ui.data_mut(|d| d.insert_temp(id, picked));
    }
    if response.clicked()
        && let Some(target) = &target
    {
        let folder = if target.is_dir { target.path.clone() } else { target.path.parent().unwrap_or(mount).into() };
        acts.push(Do::Open(folder));
    }
    let picked = ui.data(|d| d.get_temp::<Option<(PathBuf, String, u64, bool)>>(id)).flatten();
    if let Some((path, label, bytes, is_dir)) = picked {
        response.context_menu(|ui| menu(ui, &Target { path, label, bytes, is_dir }, tree, mount, home, acts));
    }
    if response.context_menu_opened() {
        return;
    }
    let Some(tile) = hovered else { return };
    response.clone().on_hover_ui_at_pointer(|ui| {
        let s = Scheme::of(ui);
        ui.set_max_width(320.0);
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.label(RichText::new(&tile.label).font(theme::semibold(13.5)));
        let percent = tile.bytes as f64 * 100.0 / tree.bytes.max(1) as f64;
        ui.label(RichText::new(format!("{}, {percent:.1} % de lo medido", size(tile.bytes))).color(s.on_surface_variant));
        let inside = tile.path.as_ref().and_then(|p| tree.find(p.strip_prefix(mount).ok()?)).map_or(&[][..], |n| &n.children);
        if !inside.is_empty() {
            ui.add_space(4.0);
            ui.label(RichText::new("Lo más pesado de adentro").small().color(s.on_surface_variant));
            for child in inside.iter().take(5) {
                let (row, _) = ui.allocate_exact_size(vec2(270.0, 16.0), Sense::hover());
                line_of_text(ui.painter(), row.min, &child.name, FontId::proportional(12.5), s.on_surface, 190.0);
                ui.painter().text(row.right_top(), Align2::RIGHT_TOP, size(child.bytes), FontId::proportional(12.5), s.on_surface_variant);
            }
        }
    });
}

fn menu(ui: &mut Ui, target: &Target, tree: &Node, mount: &Path, home: &Path, acts: &mut Vec<Do>) {
    let s = Scheme::of(ui);
    ui.set_min_width(250.0);
    ui.label(RichText::new(format!("{}, {}", target.label, size(target.bytes))).small().color(s.on_surface_variant));
    let path = &target.path;
    if target.is_dir && ui.button("Abrir").clicked() {
        acts.push(Do::Open(path.clone()));
    }
    if ui.button("Mostrar en el Finder").clicked() {
        acts.push(Do::Reveal(path.clone()));
    }
    if ui.button("Copiar ruta").clicked() {
        acts.push(Do::Copy(path.clone()));
    }
    ui.separator();

    let item = |title: String, bytes, action, paths| Item {
        title,
        detail: String::new(),
        paths,
        bytes,
        action,
        app: None,
        idle_days: None,
        warning: None,
        locked: false,
        suggested: true,
        selected: true,
    };
    if rules::cleanable(path, home) {
        if ui.button(format!("Limpiar, se vuelve a generar ({})", size(target.bytes))).clicked() {
            acts.push(Do::Ask(vec![item(target.label.clone(), target.bytes, Action::Delete, vec![path.clone()])]));
        }
    } else if let Some(node) = path.strip_prefix(mount).ok().and_then(|relative| tree.find(relative)) {
        // Un repositorio entero casi nunca es lo que se quiere borrar: primero se ofrece lo que sobra dentro.
        let (mut bytes, mut inside) = (0, Vec::new());
        find::walk_artifacts(node, path, &mut |artifact, path, _| {
            bytes += artifact.bytes;
            inside.push(path.to_owned());
        });
        inside.retain(|p| rules::cleanable(p, home));
        if !inside.is_empty() && ui.button(format!("Limpiar lo regenerable de adentro ({})", size(bytes))).clicked() {
            let each = inside.into_iter().map(|p| {
                let bytes = p.strip_prefix(mount).ok().and_then(|r| tree.find(r)).map_or(0, |n| n.bytes);
                item(p.strip_prefix(home).unwrap_or(&p).to_string_lossy().into_owned(), bytes, Action::Delete, vec![p])
            });
            acts.push(Do::Ask(each.collect()));
        }
    }
    let reason = rules::protected(path, home);
    let trash = ui.add_enabled(reason.is_none(), egui::Button::new("Mover a la Papelera"));
    if trash.clicked() {
        acts.push(Do::Ask(vec![item(target.label.clone(), target.bytes, Action::Trash, vec![path.clone()])]));
    }
    if let Some(reason) = reason {
        ui.label(RichText::new(reason).small().color(s.on_surface_variant));
    }
}

/// Título, botón y consecuencias, según lo que se vaya a hacer.
fn question(items: &[Item], home: &Path) -> (String, String, Vec<String>) {
    let bytes = size(items.iter().map(|i| i.bytes).sum());
    let count = |wanted: fn(&Action) -> bool| items.iter().filter(|i| wanted(&i.action)).count();
    if let [Item { action: Action::Trash, title, paths, .. }] = items {
        let mut lines = vec![format!("Ocupa {bytes}. Puedes recuperarlo desde la Papelera hasta que la vacíes.")];
        if paths[0].join(".git").exists() {
            lines.insert(0, "Es un repositorio completo, con tu código y su historial.".into());
        }
        return (format!("¿Mover «{title}» a la Papelera?"), "Mover a la Papelera".into(), lines);
    }
    let mut lines = Vec::new();
    let is_cookie = |i: &Item| i.paths.iter().any(|p| p.file_name().is_some_and(|n| rules::COOKIE_FILES.iter().any(|c| n == *c)));
    let cookies: Vec<&str> = items.iter().filter(|i| is_cookie(i)).map(|i| i.title.as_str()).collect();
    let deleted = count(|a| *a == Action::Delete) - cookies.len();
    if deleted > 0 {
        let projects = items
            .iter()
            .flat_map(|i| &i.paths)
            .any(|p| p.strip_prefix(home).ok().and_then(|r| r.iter().next()?.to_str()).is_some_and(rules::may_hold_projects));
        lines.push(match deleted {
            1 => "Se borra para siempre, pero se vuelve a generar cuando haga falta.".into(),
            n => format!("{n} elementos se borran para siempre, pero se vuelven a generar cuando hagan falta."),
        });
        if projects {
            lines.push("Tu código no se toca. Al retomar un proyecto tendrás que instalar o compilar.".into());
        }
    }
    if !cookies.is_empty() {
        lines.push(format!("Se cerrará tu sesión en todas las páginas de {}.", cookies.join(", ")));
    }
    if count(|a| matches!(a, Action::Simulator(_))) > 0 {
        lines.push("Los simuladores marcados quedan como nuevos, sin tus apps ni sus datos.".into());
    }
    if count(|a| *a == Action::Docker) > 0 {
        lines.push("Docker borra las imágenes que ningún contenedor usa. Tus volúmenes se quedan.".into());
    }
    if count(|a| *a == Action::Trash) > 0 {
        lines.push("Los instaladores van a la Papelera.".into());
    }
    if count(|a| *a == Action::EmptyTrash) > 0 {
        lines.push("Se vacía la Papelera. Eso no se puede deshacer.".into());
    }
    (format!("¿Limpiar {bytes}?"), format!("Limpiar {bytes}"), lines)
}

fn breadcrumbs(ui: &mut Ui, path: &Path, mount: &Path, disk: &str, acts: &mut Vec<Do>) {
    let s = Scheme::of(ui);
    ui.spacing_mut().item_spacing.x = 2.0;
    let parts: Vec<&Path> = path.ancestors().take_while(|a| a.starts_with(mount)).collect();
    // Rutas largas: se muestran el disco y las últimas cuatro carpetas.
    let hidden = parts.len().saturating_sub(5);
    for (index, part) in parts.iter().rev().enumerate() {
        if index > 0 && index <= hidden {
            if index == 1 {
                ui.label(RichText::new("…").color(s.on_surface_variant));
            }
            continue;
        }
        if index > 0 {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
            icons::paint(ui.painter(), rect, Icon::Right, s.outline);
        }
        let name = if index == 0 { disk.into() } else { part.file_name().unwrap_or_default().to_string_lossy().into_owned() };
        let last = index + 1 == parts.len();
        let font = if last { theme::semibold(15.0) } else { FontId::proportional(13.5) };
        let color = if last { s.on_surface } else { s.on_surface_variant };
        let galley = ui.painter().layout_no_wrap(name.clone(), font.clone(), color);
        let width = galley.size().x.min(220.0);
        let (rect, response) = ui.allocate_exact_size(vec2(width + 10.0, 26.0), if last { Sense::hover() } else { Sense::click() });
        if !last {
            response.widget_info(|| WidgetInfo::labeled(Role::Link, true, &name));
            widgets::row_highlight(ui, rect, &response, false);
        }
        line_of_text(ui.painter(), rect.min + vec2(5.0, (26.0 - galley.size().y) / 2.0), &name, font, color, width);
        if response.on_hover_text(part.to_string_lossy()).clicked() {
            acts.push(Do::Open(part.to_path_buf()));
        }
    }
}

fn file_row(ui: &mut Ui, row: &Node, heaviest: u64, color: Color32, s: &Scheme) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width() - 8.0, 30.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{}, {}", row.name, size(row.bytes))));
    let share = (row.bytes as f32 / heaviest as f32).clamp(0.0, 1.0);
    let bar = Rect::from_min_size(rect.min, vec2(rect.width() * share, rect.height())).shrink2(vec2(0.0, 1.0));
    ui.painter().rect_filled(bar, CornerRadius::same(5), color.gamma_multiply(if s.dark { 0.28 } else { 0.22 }));
    widgets::row_highlight(ui, rect, &response, false);
    let icon = Rect::from_center_size(rect.left_center() + vec2(15.0, 0.0), Vec2::splat(15.0));
    icons::paint(ui.painter(), icon, if row.is_dir { Icon::Folder } else { Icon::File }, s.on_surface_variant);
    let right = ui.painter().text(
        rect.right_center() - vec2(8.0, 0.0),
        Align2::RIGHT_CENTER,
        size(row.bytes),
        FontId::proportional(12.5),
        s.on_surface_variant,
    );
    let left = rect.left() + 29.0;
    line_of_text(
        ui.painter(),
        egui::pos2(left, rect.center().y - 8.0),
        &row.name,
        FontId::proportional(13.0),
        s.on_surface,
        right.left() - left - 10.0,
    );
    response
}

#[allow(clippy::too_many_arguments)]
fn summary_card(
    ui: &mut Ui,
    width: f32,
    icon: Icon,
    title: &str,
    detail: &str,
    value: Option<&str>,
    picked: bool,
    extra: impl FnOnce(&Ui, Rect),
) -> Response {
    let s = Scheme::of(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 92.0), Sense::click());
    let spoken = format!("{title}. {}. {detail}", value.unwrap_or(""));
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &spoken));
    ui.painter().add(widgets::card_frame(&s).paint(rect));
    widgets::row_highlight(ui, rect, &response, false);
    if picked {
        ui.painter().rect_stroke(rect, CornerRadius::same(10), Stroke::new(2.0, s.primary), StrokeKind::Inside);
    }
    let inner = rect.shrink2(vec2(14.0, 12.0));
    icons::paint(ui.painter(), Rect::from_min_size(inner.min, Vec2::splat(18.0)), icon, s.primary);
    line_of_text(ui.painter(), inner.min + vec2(26.0, 0.0), title, theme::semibold(14.0), s.on_surface, inner.width() - 26.0);
    if let Some(value) = value {
        line_of_text(ui.painter(), inner.min + vec2(0.0, 25.0), value, theme::semibold(18.0), s.on_surface, inner.width());
        line_of_text(ui.painter(), inner.min + vec2(0.0, 51.0), detail, FontId::proportional(12.0), s.on_surface_variant, inner.width());
    } else {
        line_of_text(ui.painter(), inner.min + vec2(0.0, 28.0), detail, FontId::proportional(13.0), s.on_surface, inner.width());
        extra(ui, inner);
    }
    response
}

// ---- Grupos para limpiar

fn group_card(
    ui: &mut Ui,
    group: &mut Group,
    opened: &mut HashSet<&'static str>,
    icon_cache: &mut HashMap<PathBuf, Option<TextureHandle>>,
    busy: bool,
    acts: &mut Vec<Do>,
) {
    let s = Scheme::of(ui);
    let open = opened.contains(group.title);
    widgets::card_frame(&s).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let available = group.items.iter().filter(|i| !i.locked).count();
        let chosen = group.items.iter().filter(|i| i.selected).count();
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::click());
        let total = size(group.items.iter().map(|i| i.bytes).sum());
        response.widget_info(|| {
            WidgetInfo::labeled(Role::Button, true, format!("{}, {total}. {}", group.title, if open { "Ocultar" } else { "Ver" }))
        });
        widgets::row_highlight(ui, rect, &response, false);

        let state = if chosen == 0 {
            Some(false)
        } else if chosen == available {
            Some(true)
        } else {
            None
        };
        let check = Rect::from_center_size(rect.left_center() + vec2(22.0, 0.0), Vec2::splat(16.0));
        let toggle = ui
            .add_enabled_ui(available > 0 && !busy, |ui| {
                widgets::checkbox(ui, check, group.title, &format!("Elegir {}", group.title), state)
            })
            .inner;
        if toggle.clicked() {
            group.items.iter_mut().filter(|i| !i.locked).for_each(|i| i.selected = state == Some(false));
        } else if response.clicked() && !opened.remove(group.title) {
            opened.insert(group.title);
        }

        let chevron = Rect::from_center_size(rect.right_center() - vec2(20.0, 0.0), Vec2::splat(16.0));
        icons::paint(ui.painter(), chevron, if open { Icon::Down } else { Icon::Right }, s.on_surface_variant);
        let number =
            ui.painter().text(rect.right_center() - vec2(38.0, 0.0), Align2::RIGHT_CENTER, total, theme::semibold(14.0), s.on_surface);
        let of = match chosen {
            0 => format!("{} en total", group.items.len()),
            _ => format!(
                "{chosen} de {} elegidos, {}",
                group.items.len(),
                size(group.items.iter().filter(|i| i.selected).map(|i| i.bytes).sum())
            ),
        };
        let count = ui.painter().text(
            egui::pos2(rect.right() - 138.0, number.center().y),
            Align2::RIGHT_CENTER,
            of,
            FontId::proportional(12.5),
            s.on_surface_variant,
        );
        let left = rect.left() + 44.0;
        let width = count.left() - left - 12.0;
        line_of_text(ui.painter(), egui::pos2(left, rect.top() + 10.0), group.title, theme::semibold(14.0), s.on_surface, width);
        line_of_text(
            ui.painter(),
            egui::pos2(left, rect.top() + 29.0),
            group.note,
            FontId::proportional(12.0),
            s.on_surface_variant,
            width,
        );

        if open {
            let icons = group.items.iter().any(|i| i.app.is_some());
            for item in &mut group.items {
                ui.painter().hline(rect.x_range().shrink(14.0), ui.cursor().top(), Stroke::new(1.0, s.hairline));
                item_row(ui, group.title, item, icons, icon_cache, busy, acts);
            }
        }
    });
}

fn item_row(
    ui: &mut Ui,
    group: &str,
    item: &mut Item,
    icons: bool,
    icon_cache: &mut HashMap<PathBuf, Option<TextureHandle>>,
    busy: bool,
    acts: &mut Vec<Do>,
) {
    let s = Scheme::of(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
    let enabled = !item.locked && !busy;
    let check = Rect::from_center_size(rect.left_center() + vec2(22.0, 0.0), Vec2::splat(16.0));
    let spoken = format!("{}, {}, {}", item.title, size(item.bytes), item.warning.as_deref().unwrap_or(&item.detail));
    let toggle = ui.add_enabled_ui(enabled, |ui| widgets::checkbox(ui, check, (group, &item.title), &spoken, Some(item.selected))).inner;
    widgets::row_highlight(ui, rect, &response, false);
    if enabled && (toggle.clicked() || response.clicked()) {
        item.selected = !item.selected;
    }
    // La casilla se queda para el teclado y VoiceOver; lo demás solo se dibuja si se ve.
    if !ui.is_rect_visible(rect) {
        return;
    }

    let mut left = rect.left() + 44.0;
    if icons {
        let at = Rect::from_center_size(egui::pos2(left + 13.0, rect.center().y), Vec2::splat(26.0));
        let texture = item.app.as_ref().and_then(|app| {
            let load = || Some(ui.ctx().load_texture(app.to_string_lossy(), mac::icon(app)?, egui::TextureOptions::LINEAR));
            icon_cache.entry(app.clone()).or_insert_with(load).as_ref()
        });
        if let Some(texture) = texture {
            let tint = if item.locked { Color32::from_white_alpha(150) } else { Color32::WHITE };
            ui.painter().image(texture.id(), at, Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), tint);
        } else {
            ui.painter().rect_filled(at.shrink(2.0), CornerRadius::same(6), s.surface_container_highest);
            icons::paint(ui.painter(), at.shrink(6.0), Icon::Folder, s.on_surface_variant);
        }
        left += 36.0;
    }
    let dim = if item.locked { 0.6 } else { 1.0 };
    let bytes = if item.bytes == 0 { "Sin medir".into() } else { size(item.bytes) };
    let number = ui.painter().text(
        rect.right_center() - vec2(16.0, 0.0),
        Align2::RIGHT_CENTER,
        bytes,
        FontId::proportional(13.0),
        s.on_surface.gamma_multiply(dim),
    );
    let width = number.left() - left - 14.0;
    line_of_text(
        ui.painter(),
        egui::pos2(left, rect.top() + 6.0),
        &item.title,
        theme::medium(13.0),
        s.on_surface.gamma_multiply(dim),
        width,
    );
    let (detail, color) = match &item.warning {
        // Muchas apps abiertas a la vez son lo normal, no una alarma.
        Some(reason) if item.locked => (reason.clone(), s.on_surface_variant),
        Some(warning) => (format!("{}. {warning}", item.detail), s.warning),
        None => (item.detail.clone(), s.on_surface_variant),
    };
    line_of_text(ui.painter(), egui::pos2(left, rect.top() + 23.0), &detail, FontId::proportional(12.0), color, width);

    if let Some(path) = item.paths.first().cloned() {
        response.context_menu(|ui| {
            if path.is_dir() && ui.button("Ver en el mapa").clicked() {
                acts.push(Do::Open(path.clone()));
            }
            if ui.button("Mostrar en el Finder").clicked() {
                acts.push(Do::Reveal(path.clone()));
            }
            if ui.button("Copiar ruta").clicked() {
                acts.push(Do::Copy(path.clone()));
            }
        });
        let all: Vec<_> = item.paths.iter().take(8).map(|p| p.to_string_lossy()).collect();
        response.on_hover_text(all.join("\n"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{Harness, kittest::Queryable};
    use std::fs;
    use std::time::SystemTime;

    fn file(home: &Path, path: &str, megabytes: usize, days_old: u64) {
        let path = home.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, vec![1u8; megabytes * 1_000_000 + 10]).unwrap();
        let date = SystemTime::now() - Duration::from_secs(days_old * 86_400 + 60);
        fs::File::options().write(true).open(&path).unwrap().set_modified(date).unwrap();
    }

    fn project(home: &Path, name: &str, days_old: u64, megabytes: usize) {
        for path in ["package.json", "package-lock.json", "src/index.ts"] {
            file(home, &format!("DEV/{name}/{path}"), 0, days_old);
        }
        file(home, &format!("DEV/{name}/node_modules/a/x.js"), megabytes, days_old);
        file(home, &format!("DEV/{name}/.next/cache"), 5, days_old);
    }

    fn sample() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        project(&home, "tienda", 200, 30);
        project(&home, "panel", 45, 20);
        project(&home, "activo", 1, 12);
        file(&home, "DEV/juego/nivel-日本語-con-un-nombre-larguisimo-que-no-cabe-en-ninguna-fila.fbx", 18, 5);
        file(&home, "Library/Caches/com.ejemplo.musica/x", 14, 0);
        file(&home, "Library/Logs/ejemplo.log", 3, 0);
        file(&home, "Documents/tesis/datos.csv", 9, 400);
        file(&home, "Downloads/instalador.dmg", 11, 3);
        file(&home, ".cache/modelos/x", 8, 0);
        (dir, home)
    }

    fn window(home: &Path, dark: bool) -> Harness<'static, App> {
        let disk = Disk { name: "Macintosh HD".into(), mount: home.into(), total: 494_000_000_000, free: 15_000_000_000 };
        let home = home.to_owned();
        let mut harness = Harness::builder()
            .with_size([1180.0, 780.0])
            .with_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light })
            .with_max_steps(400)
            .build_eframe(move |cc| App::with(&cc.egui_ctx, home, false, vec![disk], true));
        wait(&mut harness, |app| app.disks[0].progress.is_none() && app.disks[0].tree.is_some());
        harness
    }

    /// Los hilos responden cuando pueden: se avanza cuadro a cuadro hasta que se cumpla.
    fn wait(harness: &mut Harness<'_, App>, ready: impl Fn(&App) -> bool) {
        let start = Instant::now();
        while !ready(harness.state()) {
            assert!(start.elapsed() < Duration::from_secs(60), "no terminó a tiempo");
            harness.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        (0..40).for_each(|_| harness.step());
    }

    /// Con `--features shots` y `LIMPIA_SHOTS=carpeta` guarda cada estado como imagen para revisarlo a ojo.
    #[cfg_attr(not(feature = "shots"), allow(unused_variables))]
    fn shot(harness: &mut Harness<'_, App>, name: &str) {
        if let Some(folder) = std::env::var_os("LIMPIA_SHOTS") {
            #[cfg(feature = "shots")]
            harness.render().unwrap().save(PathBuf::from(folder).join(format!("{name}.png"))).unwrap();
            #[cfg(not(feature = "shots"))]
            panic!("LIMPIA_SHOTS necesita --features shots");
        }
    }

    fn center(map: &Map, path: &Path) -> egui::Pos2 {
        let tile = map.tiles().iter().find(|t| t.path.as_deref() == Some(path)).unwrap_or_else(|| panic!("sin cuadro {path:?}"));
        // Cerca del título: el centro suele taparlo otra carpeta más profunda.
        tile.rect.min + vec2(12.0, 8.0)
    }

    fn pointer(harness: &mut Harness<'_, App>, at: egui::Pos2, button: Option<egui::PointerButton>) {
        harness.event(egui::Event::PointerMoved(at));
        harness.step();
        for pressed in [true, false] {
            if let Some(button) = button {
                harness.event(egui::Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::NONE });
                harness.step();
            }
        }
        (0..40).for_each(|_| harness.step());
    }

    #[test]
    fn se_recorre_el_mapa_y_se_limpia_un_proyecto_con_el_menu() {
        let (_dir, home) = sample();
        let mut h = window(&home, true);
        shot(&mut h, "1-inicio");
        let dev = center(&h.state().home_map, &home.join("DEV"));
        pointer(&mut h, dev, None);
        shot(&mut h, "2-inicio-al-pasar-el-raton");

        pointer(&mut h, dev, Some(egui::PointerButton::Primary));
        wait(&mut h, |app| app.explore.rows.is_some());
        assert!(h.state().explore.path == home.join("DEV"));
        shot(&mut h, "3-explorar-dev");

        let shop = center(&h.state().explore.map, &home.join("DEV/tienda"));
        pointer(&mut h, shop, Some(egui::PointerButton::Secondary));
        shot(&mut h, "4-menu");
        h.get_by_label_contains("Limpiar lo regenerable de adentro").click();
        (0..20).for_each(|_| h.step());
        shot(&mut h, "5-confirmar");
        h.get_all_by_label_contains("Limpiar 35").last().unwrap().click();
        (0..3).for_each(|_| h.step());
        wait(&mut h, |app| app.work.is_none() && app.notice.is_some());
        shot(&mut h, "6-resultado");

        assert!(!home.join("DEV/tienda/node_modules").exists() && !home.join("DEV/tienda/.next").exists());
        assert!(home.join("DEV/tienda/src/index.ts").exists() && home.join("DEV/panel/node_modules").exists());
        assert!(h.state().node(&home.join("DEV/tienda")).is_none_or(|n| n.bytes < 1_000_000));
    }

    #[test]
    fn desarrollo_limpia_por_tipo_y_respeta_el_plazo() {
        let (_dir, home) = sample();
        let mut h = window(&home, true);
        h.get_by_label("Desarrollo").click();
        (0..20).for_each(|_| h.step());
        h.get_by_label_contains("node_modules, ").click();
        (0..20).for_each(|_| h.step());
        shot(&mut h, "7-desarrollo");
        let chosen = |h: &Harness<'_, App>| -> Vec<String> {
            let items = h.state().findings.dev.iter().filter(|g| g.title == "node_modules").flat_map(|g| &g.items);
            items.filter(|i| i.selected).map(|i| i.title.clone()).collect()
        };
        assert_eq!(chosen(&h), ["tienda"]);
        h.get_by_label("1 mes").click();
        (0..20).for_each(|_| h.step());
        assert_eq!(chosen(&h), ["tienda", "panel"]);

        h.get_by_label_contains("Limpiar 60").click();
        (0..20).for_each(|_| h.step());
        shot(&mut h, "8-confirmar-desarrollo");
        h.get_all_by_label_contains("Limpiar 60").last().unwrap().click();
        (0..3).for_each(|_| h.step());
        wait(&mut h, |app| app.work.is_none() && app.notice.is_some());

        assert!(!home.join("DEV/tienda/node_modules").exists() && !home.join("DEV/panel/node_modules").exists());
        assert!(home.join("DEV/activo/node_modules").exists() && home.join("DEV/panel/src/index.ts").exists());
    }

    #[test]
    fn las_filas_fuera_de_la_vista_no_se_dibujan() {
        let (_dir, home) = sample();
        let mut h = window(&home, true);
        let mut group = h.state().findings.junk.iter().find(|g| g.title == "Cachés de apps").unwrap().clone();
        let one = group.items[0].clone();
        let numbered = |i| Item { title: format!("Caché {i}"), app: Some(home.join(format!("{i}.app"))), ..one.clone() };
        group.items = (0..100).map(numbered).collect();
        h.state_mut().findings.junk = vec![group];
        h.get_by_label("Basura").click();
        (0..20).for_each(|_| h.step());

        // El icono se carga al dibujar la fila.
        assert!((1..50).contains(&h.state().icons.len()), "{}", h.state().icons.len());
        h.get_by_label_contains("Caché 99, ");
    }

    fn swipe(harness: &mut Harness<'_, App>, at: egui::Pos2, dx: f32) {
        harness.event(egui::Event::PointerMoved(at));
        harness.step();
        let phases =
            [egui::TouchPhase::Start, egui::TouchPhase::Move, egui::TouchPhase::Move, egui::TouchPhase::Move, egui::TouchPhase::End];
        for (index, phase) in phases.into_iter().enumerate() {
            let delta = if matches!(phase, egui::TouchPhase::Move) { vec2(dx / 3.0, 1.0) } else { Vec2::ZERO };
            let source = egui::MouseWheelSource::Trackpad;
            let unit = egui::MouseWheelUnit::Point;
            harness.event(egui::Event::MouseWheel { unit, delta, phase, source, modifiers: Modifiers::NONE });
            harness.step();
            // A ritmo de dedos de verdad: sin pausa, cualquier deslizamiento parecería un golpe.
            std::thread::sleep(Duration::from_millis(60));
            if index == 2 {
                shot(harness, "12-deslizando");
            }
        }
        (0..40).for_each(|_| harness.step());
    }

    fn pinch(harness: &mut Harness<'_, App>, at: egui::Pos2, factor: f32) {
        harness.event(egui::Event::PointerMoved(at));
        harness.step();
        for _ in 0..5 {
            harness.event(egui::Event::Zoom(factor.powf(0.2)));
            harness.step();
        }
        // El pellizco termina cuando dejan de llegar cambios.
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(400) {
            harness.step();
            std::thread::sleep(Duration::from_millis(10));
        }
        (0..40).for_each(|_| harness.step());
    }

    #[test]
    fn el_trackpad_entra_sale_y_recorre_el_historial() {
        let (_dir, home) = sample();
        let mut h = window(&home, true);
        let dev = center(&h.state().home_map, &home.join("DEV"));
        pinch(&mut h, dev, 1.6);
        wait(&mut h, |app| app.explore.rows.is_some());
        assert!(h.state().explore.path == home.join("DEV"), "pellizcar abre la carpeta");

        let shop = center(&h.state().explore.map, &home.join("DEV/tienda"));
        pinch(&mut h, shop, 1.1);
        assert!(h.state().explore.path == home.join("DEV"), "un pellizco corto vuelve a su sitio");
        pinch(&mut h, shop, 1.6);
        assert!(h.state().explore.path == home.join("DEV/tienda"));

        let middle = h.state().explore.map.tiles()[0].rect.center();
        swipe(&mut h, middle, 40.0);
        assert!(h.state().explore.path == home.join("DEV/tienda"), "un deslizamiento corto y lento vuelve a su sitio");
        swipe(&mut h, middle, 160.0);
        assert!(h.state().explore.path == home.join("DEV"), "deslizar a la derecha vuelve atrás");
        swipe(&mut h, middle, -160.0);
        assert!(h.state().explore.path == home.join("DEV/tienda"), "a la izquierda va adelante");

        pinch(&mut h, middle, 0.6);
        assert!(h.state().explore.path == home.join("DEV"), "cerrar los dedos sube una carpeta");
        h.key_press_modifiers(Modifiers::COMMAND, Key::OpenBracket);
        (0..10).for_each(|_| h.step());
        assert!(h.state().explore.path == home.join("DEV/tienda"), "Cmd+[ vuelve atrás");
    }

    #[test]
    fn recursos_muestra_las_apps_y_lo_que_usan() {
        let (_dir, home) = sample();
        let mut h = window(&home, true);
        h.get_by_label("Recursos").click();
        h.step();
        wait(&mut h, |app| app.usage.apps.iter().any(|a| a.cpu_now > 0.0));
        let me = std::env::current_exe().unwrap();
        let own = h.state().usage.apps.iter().find(|a| a.path == me).expect("este proceso aparece").clone();
        assert!(own.memory > 1_000_000 && own.kind == Kind::Background);
        shot(&mut h, "13-recursos");
        h.get_by_label("Memoria").click();
        (0..10).for_each(|_| h.step());
        assert!(h.state().usage.sort == Sort::Memory);
    }

    #[test]
    fn al_reabrir_pronto_vale_el_analisis_guardado_salvo_que_se_haya_limpiado() {
        let (_dir, home) = sample();
        let folder = tempfile::tempdir().unwrap();
        let saved = folder.path().join("disco.bin");
        let mut h = window(&home, true);
        let ctx = h.ctx.clone();
        let reopen = |h: &mut Harness<'_, App>| {
            let app = h.state_mut();
            (app.disks[0].tree, app.disks[0].saved) = (None, Some(saved.clone()));
            app.scan(&ctx);
            wait(h, |app| app.disks[0].progress.is_none());
        };
        let sees = |h: &Harness<'_, App>, name: &str| h.state().node(&home.join("DEV").join(name)).is_some();
        reopen(&mut h);

        file(&home, "DEV/nuevo/x", 5, 0);
        reopen(&mut h);
        assert!(!sees(&h, "nuevo"), "el análisis es reciente: no se vuelve a medir");

        h.state_mut().clean(Vec::new(), &ctx);
        wait(&mut h, |app| app.work.is_none());
        reopen(&mut h);
        assert!(sees(&h, "nuevo"), "después de limpiar se vuelve a medir");

        // Un análisis hecho sin acceso total no vale cuando se da el permiso.
        scan::expire(&saved);
        h.state_mut().full_access = false;
        reopen(&mut h);
        file(&home, "DEV/otro/x", 5, 0);
        h.state_mut().full_access = true;
        reopen(&mut h);
        assert!(sees(&h, "otro"));
    }

    #[test]
    fn todo_cabe_en_la_ventana_minima() {
        let (_dir, home) = sample();
        let mut h = window(&home, true);
        h.set_size(vec2(860.0, 560.0));
        for (label, name) in [("Inicio", "11-min-inicio"), ("Desarrollo", "11-min-desarrollo"), ("Explorar", "11-min-explorar")] {
            h.get_by_label(label).click();
            (0..60).for_each(|_| h.step());
            shot(&mut h, name);
            let outside: Vec<_> = h.state().home_map.tiles().iter().filter(|t| t.rect.right() > 860.0 || t.rect.bottom() > 560.0).collect();
            assert!(outside.is_empty(), "{outside:?}");
        }
    }

    #[test]
    fn otro_disco_conectado_se_elige_y_se_recorre() {
        let (_dir, home) = sample();
        let external = tempfile::tempdir().unwrap();
        let mount = external.path().canonicalize().unwrap();
        file(&mount, "Fotos/2025/a.raw", 40, 10);
        file(&mount, "Respaldo/b.zip", 25, 10);
        let disk = |name: &str, mount: &Path| Disk { name: name.into(), mount: mount.into(), total: 1_000_000_000, free: 200_000_000 };
        let disks = vec![disk("Macintosh HD", &home), disk("Disco externo", &mount)];
        let mut h = Harness::builder()
            .with_size([1180.0, 780.0])
            .with_theme(egui::Theme::Dark)
            .with_max_steps(400)
            .build_eframe(move |cc| App::with(&cc.egui_ctx, home, false, disks, true));
        wait(&mut h, |app| app.disks[0].progress.is_none());

        h.get_by_label_contains("Disco externo. ").click();
        h.step();
        wait(&mut h, |app| app.disks[1].tree.is_some());
        shot(&mut h, "10-dos-discos");
        let photos = center(&h.state().home_map, &mount.join("Fotos"));
        pointer(&mut h, photos, Some(egui::PointerButton::Primary));
        wait(&mut h, |app| app.explore.rows.is_some());

        assert!(h.state().explore.path == mount.join("Fotos"));
        assert_eq!(h.state().explore.rows.as_ref().unwrap()[0].bytes / 1_000_000, 40);
        assert!(!h.state().findings.dev.is_empty(), "los hallazgos del disco principal se conservan");
    }

    #[test]
    fn cada_pantalla_se_dibuja_en_claro_y_oscuro() {
        let (_dir, home) = sample();
        for dark in [true, false] {
            let mode = if dark { "oscuro" } else { "claro" };
            let mut h = window(&home, dark);
            shot(&mut h, &format!("9-inicio-{mode}"));
            h.get_by_label("Basura").click();
            (0..20).for_each(|_| h.step());
            shot(&mut h, &format!("9-basura-{mode}"));
            h.get_by_label("Explorar").click();
            h.step();
            wait(&mut h, |app| app.explore.rows.is_some());
            let downloads = center(&h.state().explore.map, &home.join("Downloads"));
            pointer(&mut h, downloads, Some(egui::PointerButton::Secondary));
            assert!(h.query_by_label("macOS la necesita. Entra y elige qué borrar").is_some());
            shot(&mut h, &format!("9-protegida-{mode}"));
        }
    }

    /// Megas del archivo del que salen todos los demás de la demostración.
    const SEED: u64 = 400;

    /// Clon de APFS recortado a `megabytes`: el análisis lo cuenta entero, pero no ocupa disco.
    fn clone_of(seed: &Path, home: &Path, path: &str, megabytes: u64, days_old: u64) {
        use std::os::unix::ffi::OsStrExt;
        assert!(megabytes <= SEED, "{path}: alargar un clon deja un hueco que no cuenta");
        let path = home.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).unwrap();
        // Sin copia de respaldo: copiar de verdad escribiría más de 100 GB.
        // SAFETY: las dos rutas terminan en NUL y viven hasta que vuelve la llamada.
        let cloned = unsafe { libc::clonefile(c(seed).as_ptr(), c(&path).as_ptr(), 0) };
        assert_eq!(cloned, 0, "{path:?}: {}", std::io::Error::last_os_error());
        let file = fs::File::options().write(true).open(&path).unwrap();
        file.set_len(megabytes * 1_000_000).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(days_old * 86_400 + 60)).unwrap();
    }

    /// Carpeta de prueba con nombres genéricos y pesos creíbles, para las capturas de la documentación.
    /// Una ruta que termina en «/» se llena con varios archivos; sus nombres quedan fuera de la vista.
    fn demo() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let (seed, home) = (root.join("semilla"), root.join("demo"));
        fs::write(&seed, vec![7u8; SEED as usize * 1_000_000]).unwrap();
        let put = |path: &str, megabytes: u64, days: u64| match path.strip_suffix('/') {
            Some(folder) => (0..megabytes.div_ceil(SEED)).for_each(|i| {
                clone_of(&seed, &home, &format!("{folder}/{i:02}.bin"), SEED.min(megabytes - i * SEED), days);
            }),
            None => clone_of(&seed, &home, path, megabytes, days),
        };

        let project = |name: &str, days: u64, parts: &[(&str, u64)]| {
            parts.iter().for_each(|(part, megabytes)| put(&format!("DEV/{name}/{part}"), *megabytes, days));
        };
        project(
            "juego-unity",
            300,
            &[
                ("ProjectSettings/ProjectVersion.txt", 0),
                ("Library/Artifacts/", 6200),
                ("Library/ShaderCache/", 2900),
                ("Library/Bee/", 1400),
                ("Library/PackageCache/", 700),
                ("Assets/Texturas/", 3400),
                ("Assets/Modelos/", 2300),
                ("Assets/Audio/", 1200),
                ("Assets/Escenas/", 300),
                ("Logs/editor/", 60),
            ],
        );
        project(
            "servicio-rust",
            70,
            &[
                ("Cargo.toml", 0),
                ("Cargo.lock", 0),
                ("target/debug/", 5400),
                ("target/release/", 1900),
                ("src/rutas/", 3),
                (".git/objects/", 90),
            ],
        );
        project(
            "analisis-datos",
            400,
            &[
                ("requirements.txt", 0),
                (".venv/lib/", 3100),
                (".venv/bin/", 20),
                ("datos/ventas-2023.csv", 380),
                ("datos/ventas-2024.csv", 400),
                ("datos/clientes.parquet", 220),
                ("notebooks/exploracion.ipynb", 6),
            ],
        );
        project(
            "tienda-online",
            210,
            &[
                ("package.json", 0),
                ("package-lock.json", 0),
                ("node_modules/@next/", 410),
                ("node_modules/next/", 160),
                ("node_modules/@swc/", 120),
                ("node_modules/typescript/", 65),
                ("node_modules/@img/", 48),
                ("node_modules/lucide-react/", 34),
                ("node_modules/@esbuild/", 30),
                ("node_modules/@babel/", 26),
                ("node_modules/prettier/", 22),
                ("node_modules/react-dom/", 18),
                (".next/cache/", 720),
                (".next/server/", 95),
                (".next/static/", 30),
                ("public/imagenes/", 45),
                ("src/app/", 6),
                (".git/objects/", 140),
            ],
        );
        project(
            "panel-admin",
            45,
            &[
                ("package.json", 0),
                ("package-lock.json", 0),
                ("node_modules/@angular/", 210),
                ("node_modules/@angular-devkit/", 140),
                ("node_modules/typescript/", 65),
                ("node_modules/@esbuild/", 30),
                ("node_modules/rxjs/", 12),
                (".angular/cache/", 850),
                ("src/app/", 4),
                (".git/objects/", 80),
            ],
        );
        project(
            "app-movil",
            130,
            &[
                ("Podfile", 0),
                ("Podfile.lock", 0),
                ("Pods/Realm/", 380),
                ("Pods/Lottie/", 90),
                ("Pods/Alamofire/", 25),
                ("Pods/Kingfisher/", 20),
                ("Pods/SDWebImage/", 18),
                ("Pods/SnapKit/", 8),
                ("App/Recursos/", 140),
                ("App/Vistas/", 12),
                (".git/objects/", 210),
            ],
        );
        project(
            "api-pagos",
            95,
            &[
                ("package.json", 0),
                ("yarn.lock", 0),
                ("node_modules/@prisma/", 160),
                ("node_modules/@aws-sdk/", 140),
                ("node_modules/prisma/", 95),
                ("node_modules/typescript/", 65),
                ("node_modules/jest/", 40),
                ("node_modules/@types/", 30),
                ("src/rutas/", 3),
                (".git/objects/", 60),
            ],
        );
        project(
            "blog",
            20,
            &[
                ("package.json", 0),
                ("pnpm-lock.yaml", 0),
                ("node_modules/.pnpm/", 260),
                ("node_modules/astro/", 90),
                ("node_modules/@astrojs/", 30),
                ("src/contenido/", 25),
                ("public/fotos/", 60),
                (".git/objects/", 30),
            ],
        );
        project(
            "app-flutter",
            160,
            &[
                ("pubspec.yaml", 0),
                ("pubspec.lock", 0),
                ("build/app/", 1900),
                ("build/ios/", 1100),
                (".dart_tool/flutter_build/", 350),
                ("assets/imagenes/", 120),
                ("lib/pantallas/", 5),
                (".git/objects/", 70),
            ],
        );
        project("bot-soporte", 50, &[("requirements.txt", 0), (".venv/lib/", 600), ("bot/respuestas/", 2), (".git/objects/", 15)]);
        // Sin lockfile: Desarrollo avisa en lugar de sugerirlo.
        project(
            "extension-navegador",
            25,
            &[
                ("package.json", 0),
                ("node_modules/typescript/", 65),
                ("node_modules/@rollup/", 60),
                ("node_modules/vite/", 45),
                ("dist/assets/", 4),
            ],
        );
        project("cli-respaldos", 3, &[("go.mod", 0), ("cmd/respaldo/", 2), ("internal/copia/", 3), (".git/objects/", 12)]);

        for (path, megabytes, days) in [
            ("Library/Developer/CoreSimulator/Devices/", 9000, 20),
            ("Library/Developer/Xcode/DerivedData/", 9800, 3),
            ("Library/Application Support/Estudio de Música/Sonidos/", 5200, 90),
            ("Library/Application Support/Chat de Equipo/Cache/", 1100, 0),
            ("Library/Application Support/Chat de Equipo/IndexedDB/", 380, 0),
            ("Library/Application Support/Chat de Equipo/Code Cache/", 280, 0),
            ("Library/Application Support/Chat de Equipo/GPUCache/", 40, 0),
            ("Library/Application Support/Chat de Equipo/Preferences", 0, 0),
            ("Library/Application Support/Editor de Código/CachedData/", 420, 1),
            ("Library/Application Support/Editor de Código/User/", 310, 1),
            ("Library/Application Support/Editor de Código/Cache/", 260, 1),
            ("Library/Application Support/Editor de Código/Preferences", 0, 1),
            ("Library/Caches/com.ejemplo.musica/", 2600, 0),
            ("Library/Caches/com.ejemplo.navegador/", 1700, 0),
            ("Library/Caches/Homebrew/", 1300, 12),
            ("Library/Caches/com.ejemplo.fotos/", 850, 2),
            ("Library/Caches/pip/", 640, 40),
            ("Library/Caches/CocoaPods/", 410, 130),
            ("Library/Caches/com.ejemplo.mapas/", 320, 9),
            ("Library/Containers/com.ejemplo.notas/Data/Library/Caches/", 450, 1),
            ("Library/Containers/com.ejemplo.notas/Data/Documents/", 300, 1),
            ("Library/Logs/Editor de Código/", 230, 1),
            ("Library/Logs/com.ejemplo.navegador/", 95, 0),
            ("Library/Logs/instalador.log", 40, 30),
            ("Pictures/Fototeca.photoslibrary/originals/", 23000, 5),
            ("Pictures/Fototeca.photoslibrary/resources/", 3800, 5),
            ("Pictures/Fototeca.photoslibrary/database/", 450, 5),
            ("Movies/Documental.fcpbundle/Render Files/", 6200, 60),
            ("Movies/Documental.fcpbundle/Original Media/", 4100, 60),
            ("Movies/Documental.fcpbundle/Transcoded Media/", 900, 60),
            ("Documents/Diseño/portada.psd", 380, 40),
            ("Documents/Diseño/catalogo.psd", 320, 40),
            ("Documents/Diseño/folleto.indd", 140, 40),
            ("Documents/Diseño/logotipo.ai", 90, 40),
            ("Documents/Respaldos/telefono-2024.zip", 400, 300),
            ("Documents/Respaldos/telefono-2025.zip", 400, 20),
            ("Documents/Tesis/figuras/", 200, 500),
            ("Documents/Tesis/encuesta.csv", 120, 500),
            ("Documents/Facturas/2025/", 30, 10),
            ("Documents/Facturas/2024/", 25, 200),
            ("Downloads/suite-de-oficina.pkg", 400, 60),
            ("Downloads/fotos-del-evento.zip", 400, 8),
            ("Downloads/imagen-de-instalacion.iso", 400, 150),
            ("Downloads/editor-de-video-3.2.dmg", 380, 25),
            ("Downloads/herramientas-cli.pkg", 95, 90),
            ("Downloads/presentacion-final.key", 85, 4),
            ("Music/Proyectos de audio/pistas/", 1600, 70),
            ("Music/Proyectos de audio/mezcla-final.wav", 380, 70),
            ("Music/Proyectos de audio/maqueta.wav", 290, 70),
            ("Desktop/borrador-video.mov", 360, 2),
            ("Desktop/presentacion.key", 220, 2),
            (".cache/modelos/", 2400, 30),
            (".npm/_cacache/", 2100, 20),
            (".cargo/registry/", 1700, 70),
            (".rustup/toolchains/", 1600, 70),
            (".gradle/caches/", 800, 150),
            (".vscode/extensions/", 650, 10),
            (".cache/uv/", 300, 40),
            (".npm/_npx/", 260, 20),
            (".cargo/bin/", 90, 70),
        ] {
            put(path, megabytes, days);
        }
        // Tamaños variados, como los de verdad.
        for i in 1..=10 {
            put(&format!("Movies/Vacaciones 2025/clip-{i:02}.mov"), 220 + i * 61 % 180, 200);
        }
        for i in 1..=8 {
            put(&format!("Movies/Grabaciones de pantalla/grabacion-{i:02}.mov"), 90 + i * 53 % 230, 30);
        }
        for i in 1..=12 {
            put(&format!("Pictures/Exportadas/panorama-{i:02}.tif"), 60 + i * 29 % 90, 120);
        }
        for i in 1..=6 {
            put(&format!("Downloads/curso-de-diseño/leccion-{i}.mp4"), 180 + i * 41 % 200, 15);
        }
        (dir, home)
    }

    /// Sin el puntero encima no queda ningún cuadro resaltado ni etiqueta flotante.
    fn settle(harness: &mut Harness<'_, App>) {
        harness.event(egui::Event::PointerGone);
        (0..40).for_each(|_| harness.step());
    }

    #[test]
    #[ignore = "genera las capturas: LIMPIA_SHOTS=$PWD/docs/images cargo test --features shots capturas -- --ignored"]
    fn capturas_para_la_documentacion() {
        let (_dir, home) = demo();
        // La tarjeta mostraría el espacio del disco de quien genera las capturas.
        let disk = |h: &mut Harness<'_, App>| {
            let disk = &mut h.state_mut().disks[0].disk;
            (disk.total, disk.free) = (494_384_795_648, 41_700_000_000);
        };
        let mut h = window(&home, true);
        disk(&mut h);
        settle(&mut h);
        shot(&mut h, "inicio");

        let dev = center(&h.state().home_map, &home.join("DEV"));
        pointer(&mut h, dev, Some(egui::PointerButton::Primary));
        wait(&mut h, |app| app.explore.rows.is_some());
        settle(&mut h);
        shot(&mut h, "explorar");

        h.get_by_label("Desarrollo").click();
        (0..20).for_each(|_| h.step());
        h.get_by_label_contains("node_modules, ").click();
        settle(&mut h);
        shot(&mut h, "desarrollo");

        h.get_by_label("Basura").click();
        settle(&mut h);
        shot(&mut h, "basura");

        let mut h = window(&home, false);
        disk(&mut h);
        settle(&mut h);
        shot(&mut h, "inicio-claro");
    }
}
