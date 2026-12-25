//! Convierte el árbol del disco en grupos que se pueden limpiar, cada uno con su motivo.

use crate::mac::{self, Processes};
use crate::rules::{self, ARTIFACTS, TOOL_CACHES};
use crate::scan::{self, Node};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Para siempre. Solo rutas que pasan `rules::cleanable`.
    Delete,
    Trash,
    EmptyTrash,
    Simulator(String),
    Docker,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub title: String,
    pub detail: String,
    pub paths: Vec<PathBuf>,
    pub bytes: u64,
    pub action: Action,
    /// App dueña, para mostrar su icono.
    pub app: Option<PathBuf>,
    /// Días sin cambios del proyecto.
    pub idle_days: Option<u32>,
    /// Aviso que impide sugerirlo.
    pub warning: Option<String>,
    /// Ni siquiera se puede marcar a mano.
    pub locked: bool,
    pub suggested: bool,
    pub selected: bool,
}

impl Item {
    fn new(title: impl Into<String>, detail: impl Into<String>, bytes: u64) -> Self {
        Self {
            title: title.into(),
            detail: detail.into(),
            paths: Vec::new(),
            bytes,
            action: Action::Delete,
            app: None,
            idle_days: None,
            warning: None,
            locked: false,
            suggested: true,
            selected: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Group {
    pub title: &'static str,
    pub note: &'static str,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, Default)]
pub struct Findings {
    pub dev: Vec<Group>,
    pub junk: Vec<Group>,
}

/// Marca lo seguro: proyectos con al menos `idle_days` sin tocar y nada que esté en uso.
pub fn suggest(groups: &mut [Group], idle_days: u32) {
    for item in groups.iter_mut().flat_map(|g| &mut g.items) {
        item.selected = item.suggested && item.warning.is_none() && item.idle_days.is_none_or(|days| days >= idle_days);
    }
}

pub fn selected_bytes(groups: &[Group]) -> u64 {
    groups.iter().flat_map(|g| &g.items).filter(|i| i.selected).map(|i| i.bytes).sum()
}

/// `fresh`: el árbol es de ahora y no el guardado. Solo entonces se pregunta a simctl y a Docker, que tardan segundos.
pub fn find(tree: &Node, mount: &Path, home: &Path, real: bool, fresh: bool, processes: &Processes) -> Findings {
    let Some(home_node) = home.strip_prefix(mount).ok().and_then(|relative| tree.find(relative)) else {
        return Findings::default();
    };
    let search = Search { home, home_node, processes, open_apps: mac::open_apps() };
    let mut dev = search.projects();
    dev.sort_by_key(|g| std::cmp::Reverse(g.items.iter().map(|i| i.bytes).sum::<u64>()));
    dev.push(search.tool_caches());
    if real && fresh {
        // Fuera de la carpeta de prueba estas órdenes tocarían los simuladores y el Docker de verdad.
        dev.push(search.simulators());
        dev.push(docker());
    }
    let mut junk = vec![search.app_caches(), search.logs(), search.cookies(), search.installers()];
    if real {
        junk.push(search.trash());
    }
    for groups in [&mut dev, &mut junk] {
        groups.retain(|g| !g.items.is_empty());
        groups.iter_mut().for_each(|g| g.items.sort_by_key(|i| (i.locked, std::cmp::Reverse(i.bytes))));
    }
    Findings { dev, junk }
}

struct Search<'a> {
    home: &'a Path,
    home_node: &'a Node,
    processes: &'a Processes,
    open_apps: HashSet<PathBuf>,
}

impl Search<'_> {
    fn node(&self, relative: &str) -> Option<&Node> {
        self.home_node.find(Path::new(relative))
    }

    fn projects(&self) -> Vec<Group> {
        let mut groups: Vec<Group> = ARTIFACTS.iter().map(|a| Group { title: a.label, note: a.restore, items: Vec::new() }).collect();
        for child in self.home_node.children.iter().filter(|c| rules::may_hold_projects(&c.name)) {
            walk_artifacts(child, &self.home.join(&*child.name), &mut |node, path, kind| {
                groups[kind as usize].items.push(self.project(node, path, kind));
            });
        }
        groups
    }

    fn project(&self, node: &Node, path: &Path, kind: u8) -> Item {
        let parent = path.parent().unwrap();
        let inside_home = || parent.ancestors().take_while(|a| *a != self.home);
        // Un repositorio cuenta entero: si tocaste cualquier parte, sigue vivo.
        let root = inside_home().find(|a| a.join(".git").exists()).unwrap_or(parent);
        let newest = root.strip_prefix(self.home).ok().and_then(|r| self.home_node.find(r)).map_or(u32::MAX, |n| n.newest);
        let idle_days = now().saturating_sub(newest.max(last_commit(root))) / 86_400;

        let relative = parent.strip_prefix(self.home).unwrap_or(parent);
        let title: PathBuf = if relative.iter().count() > 1 { relative.iter().skip(1).collect() } else { relative.into() };
        let mut item = Item::new(title.to_string_lossy(), untouched(idle_days), node.bytes);
        item.paths.push(path.into());
        item.idle_days = Some(idle_days);
        const LOCKS: [&str; 5] = ["package-lock.json", "pnpm-lock.yaml", "yarn.lock", "bun.lock", "bun.lockb"];
        if self.processes.use_any(path, parent) {
            item.warning = Some("Hay un programa trabajando ahí".into());
        } else if ARTIFACTS[kind as usize].label == "node_modules" && !inside_home().any(|a| LOCKS.iter().any(|lock| a.join(lock).exists()))
        {
            item.warning = Some("Sin lockfile: podría instalar otras versiones".into());
        }
        item
    }

    fn tool_caches(&self) -> Group {
        let items = TOOL_CACHES.iter().filter_map(|cache| {
            let path = self.home.join(cache.path);
            let mut item = Item::new(cache.title, cache.restore, self.node(cache.path)?.bytes);
            item.suggested = cache.suggested;
            if self.processes.use_any(&path, &path) {
                item.warning = Some("En uso ahora".into());
            }
            item.paths.push(path);
            Some(item)
        });
        Group { title: "Cachés de herramientas", note: "npm, Cargo, Gradle, Xcode y similares", items: items.collect() }
    }

    fn simulators(&self) -> Group {
        let devices = self.node("Library/Developer/CoreSimulator/Devices");
        let list = devices.and_then(|_| mac::run("/usr/bin/xcrun", &["simctl", "list", "devices"])).unwrap_or_default();
        let items = list.lines().filter_map(|line| {
            let (name, id, state) = simulator(line)?;
            let bytes = devices?.child(id)?.bytes;
            if bytes < 100_000_000 {
                return None; // Uno sin usar; borrarlo no recupera nada.
            }
            let mut item = Item::new(name, "Queda como recién creado, sin las apps que instalaste en él", bytes);
            item.action = Action::Simulator(id.into());
            item.suggested = false;
            if state != "Shutdown" {
                item.warning = Some("Está encendido: apágalo para limpiarlo".into());
                item.locked = true;
            }
            Some(item)
        });
        Group { title: "Simuladores de iOS", note: "Datos dentro de cada iPhone simulado", items: items.collect() }
    }

    fn app_caches(&self) -> Group {
        let mut found: Vec<(String, PathBuf, u64)> = Vec::new();
        let mut add = |owner: &str, path: PathBuf, bytes: u64| {
            // La de Limpia guarda el último análisis, para abrir al instante.
            if owner != "dev.onilabs.limpia"
                && rules::cleanable(&path, self.home)
                && !TOOL_CACHES.iter().any(|c| self.home.join(c.path) == path)
            {
                found.push((owner.into(), path, bytes));
            }
        };
        for (folder, inner) in [("Library/Caches", ""), ("Library/Containers", "Data/Library/Caches")] {
            for owner in self.node(folder).map_or(&[][..], |n| &n.children) {
                if let Some(cache) = owner.find(Path::new(inner)) {
                    add(&owner.name, self.home.join(folder).join(&*owner.name).join(inner).components().collect(), cache.bytes);
                }
            }
        }
        let support = "Library/Application Support";
        for owner in self.node(support).map_or(&[][..], |n| &n.children) {
            walk(owner, &self.home.join(support).join(&*owner.name), 3, &mut |node, path| {
                let cleanable = rules::cleanable(path, self.home);
                if cleanable {
                    add(&owner.name, path.into(), node.bytes);
                }
                !cleanable
            });
        }

        let mut apps: BTreeMap<PathBuf, Item> = BTreeMap::new();
        for (owner, path, bytes) in found {
            let app = mac::app_for(&owner);
            let item = apps.entry(app.clone().unwrap_or_else(|| owner.clone().into())).or_insert_with(|| {
                let title = app.as_deref().and_then(Path::file_stem).map_or(owner.clone().into(), |s| s.to_string_lossy());
                let mut item = Item::new(title, "La app la vuelve a crear", 0);
                if app.as_ref().is_some_and(|a| self.open_apps.contains(a)) {
                    item.warning = Some("Está abierta: ciérrala para limpiarla".into());
                    item.locked = true;
                }
                item.app = app;
                item
            });
            if self.processes.use_any(&path, &path) && item.warning.is_none() {
                item.warning = Some("En uso ahora".into());
            }
            item.bytes += bytes;
            item.paths.push(path);
        }
        Group { title: "Cachés de apps", note: "Copias temporales, separadas por app", items: apps.into_values().collect() }
    }

    fn logs(&self) -> Group {
        let items = self.node("Library/Logs").map_or(&[][..], |n| &n.children).iter().map(|log| {
            let mut item = Item::new(&*log.name, "Historial de lo que hizo la app", log.bytes);
            item.paths.push(self.home.join("Library/Logs").join(&*log.name));
            item
        });
        Group { title: "Registros", note: "Solo sirven para investigar fallos", items: items.collect() }
    }

    fn cookies(&self) -> Group {
        let items = rules::BROWSERS.iter().filter_map(|(name, id, folder)| {
            let mut paths = Vec::new();
            for profile in std::fs::read_dir(self.home.join(folder)).ok()?.flatten() {
                for inner in ["", "Network"] {
                    let folder = profile.path().join(inner);
                    paths.extend(rules::COOKIE_FILES.iter().map(|file| folder.join(file)).filter(|p| p.is_file()));
                }
            }
            let paths: Vec<PathBuf> = paths.into_iter().map(|p| p.components().collect()).collect();
            let bytes = paths.iter().filter_map(|p| p.metadata().ok()).map(|m| m.len()).sum();
            let mut item = Item::new(*name, "Cerrará tu sesión en todas las páginas y casi no libera espacio", bytes);
            item.app = mac::app_for(id);
            item.suggested = false;
            if item.app.as_ref().is_some_and(|a| self.open_apps.contains(a)) {
                item.warning = Some("Está abierto: ciérralo para borrarlas".into());
                item.locked = true;
            }
            item.paths = paths;
            (!item.paths.is_empty()).then_some(item)
        });
        Group { title: "Cookies", note: "Guardan tus sesiones iniciadas", items: items.collect() }
    }

    fn installers(&self) -> Group {
        let items = ["", "Downloads"].into_iter().flat_map(|folder| {
            let folder: PathBuf = self.home.join(folder).components().collect();
            std::fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|entry| {
                let path = entry.path();
                let kind = path.extension()?.to_str()?.to_lowercase();
                if !matches!(kind.as_str(), "dmg" | "pkg" | "iso") {
                    return None;
                }
                let mut item = Item::new(entry.file_name().to_string_lossy(), "Va a la Papelera", entry.metadata().ok()?.len());
                item.action = Action::Trash;
                item.suggested = false;
                item.paths.push(path);
                Some(item)
            })
        });
        Group { title: "Instaladores descargados", note: "Archivos .dmg y .pkg que quizá ya usaste", items: items.collect() }
    }

    fn trash(&self) -> Group {
        let bytes = self.node(".Trash").map_or(0, |n| n.bytes);
        let mut item = Item::new("Papelera", "Vaciarla no se puede deshacer", bytes);
        item.action = Action::EmptyTrash;
        item.suggested = false;
        Group { title: "Papelera", note: "Sigue ocupando espacio hasta vaciarla", items: if bytes > 0 { vec![item] } else { vec![] } }
    }
}

/// Artefactos dentro de una carpeta, sin entrar en ocultas ni en apps empaquetadas.
pub fn walk_artifacts(node: &Node, path: &Path, found: &mut impl FnMut(&Node, &Path, u8)) {
    walk(node, path, usize::MAX, &mut |node, path| {
        if let Some(kind) = node.artifact {
            found(node, path, kind);
        }
        node.artifact.is_none() && !node.name.starts_with('.') && !node.name.ends_with(".app")
    });
}

/// Visita carpetas; `enter` decide si se sigue hacia dentro.
fn walk(node: &Node, path: &Path, depth: usize, enter: &mut impl FnMut(&Node, &Path) -> bool) {
    if enter(node, path) && depth > 0 {
        for child in node.children.iter().filter(|c| c.is_dir) {
            walk(child, &path.join(&*child.name), depth - 1, enter);
        }
    }
}

fn now() -> u32 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as u32)
}

/// Último commit o cambio de rama. En un worktree, `.git` es un archivo que apunta a la carpeta real.
fn last_commit(root: &Path) -> u32 {
    let git = root.join(".git");
    let folder = std::fs::read_to_string(&git)
        .ok()
        .and_then(|text| text.strip_prefix("gitdir: ").map(|target| root.join(target.trim())))
        .unwrap_or(git);
    let modified = std::fs::metadata(folder.join("logs/HEAD")).and_then(|m| m.modified()).ok();
    modified.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as u32)
}

fn untouched(days: u32) -> String {
    let (count, one, many) = match days {
        0 => return "Cambió hoy".into(),
        1..30 => (days, "día", "días"),
        30..365 => (days / 30, "mes", "meses"),
        _ => (days / 365, "año", "años"),
    };
    let verb = if days < 30 { "Cambió" } else { "Sin tocar" };
    format!("{verb} hace {count} {}", if count == 1 { one } else { many })
}

/// «    iPhone Air (6A8F…) (Shutdown) » a nombre, identificador y estado.
fn simulator(line: &str) -> Option<(&str, &str, &str)> {
    let (rest, state) = line.trim().strip_suffix(')')?.rsplit_once(" (")?;
    let (name, id) = rest.strip_suffix(')')?.rsplit_once(" (")?;
    (id.len() == 36).then_some((name, id, state))
}

fn docker() -> Group {
    let mut items = Vec::new();
    if let Some(program) = docker_program() {
        let mut item = Item::new("Imágenes sin contenedor y caché de compilación", "Los volúmenes con tus datos no se tocan", 0);
        item.action = Action::Docker;
        item.suggested = false;
        match mac::run(program, &["system", "df", "--format", "{{.Type}}\t{{.Reclaimable}}"]) {
            Some(output) => item.bytes = docker_reclaimable(&output),
            None => {
                item.warning = Some("Abre Docker Desktop y vuelve a analizar".into());
                item.locked = true;
            }
        }
        items.push(item);
    }
    Group { title: "Docker", note: "Se descarga o compila otra vez", items }
}

pub fn docker_program() -> Option<&'static str> {
    ["/usr/local/bin/docker", "/opt/homebrew/bin/docker"].into_iter().find(|p| Path::new(p).exists())
}

/// Suma las filas «Images» y «Build Cache», con formato «5.3GB (40%)».
fn docker_reclaimable(output: &str) -> u64 {
    let row = |line: &str| {
        let (kind, size) = line.split_once('\t')?;
        let size = size.split(' ').next()?;
        let units = [("TB", 1e12), ("GB", 1e9), ("MB", 1e6), ("kB", 1e3), ("B", 1.0)];
        let (number, factor) = units.iter().find_map(|(unit, factor)| Some((size.strip_suffix(unit)?, factor)))?;
        matches!(kind, "Images" | "Build Cache").then(|| (number.parse::<f64>().unwrap_or(0.0) * factor) as u64)
    };
    output.lines().filter_map(row).sum()
}

/// Contenido de una carpeta para la lista: todos los archivos, con el peso ya medido de cada subcarpeta.
pub fn listing(path: &Path, known: &Node) -> Vec<Node> {
    let mut rows = scan::shallow(path, known);
    rows.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::Duration;

    fn file(home: &Path, path: &str, days_old: u64) {
        let path = home.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, vec![1u8; 1_200_000]).unwrap();
        let date = SystemTime::now() - Duration::from_secs(days_old * 86_400 + 60);
        fs::File::options().write(true).open(&path).unwrap().set_modified(date).unwrap();
    }

    fn selected(home: &Path, idle_days: u32) -> Vec<String> {
        let tree = scan::scan(home, &Default::default());
        let mut found = find(&tree, home, home, false, true, &Processes::now());
        suggest(&mut found.dev, idle_days);
        let mut titles: Vec<_> = found.dev.iter().flat_map(|g| &g.items).filter(|i| i.selected).map(|i| i.title.clone()).collect();
        titles.sort();
        titles
    }

    #[test]
    fn sugiere_proyectos_sin_tocar_segun_el_plazo() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        for (name, days) in [("viejo", 90), ("mes-y-medio", 45), ("activo", 2)] {
            file(&home, &format!("DEV/{name}/package.json"), days);
            file(&home, &format!("DEV/{name}/package-lock.json"), days);
            file(&home, &format!("DEV/{name}/node_modules/a/x"), 0);
        }
        file(&home, "DEV/sin-lock/package.json", 90);
        file(&home, "DEV/sin-lock/node_modules/x", 90);

        assert_eq!(selected(&home, 60), ["viejo"]);
        assert_eq!(selected(&home, 30), ["mes-y-medio", "viejo"]);
    }

    #[test]
    fn tocar_cualquier_parte_del_repositorio_lo_mantiene_vivo() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        file(&home, "DEV/mono/.git/HEAD", 200);
        file(&home, "DEV/mono/apps/web/package.json", 200);
        file(&home, "DEV/mono/apps/web/.next/x", 200);
        assert_eq!(selected(&home, 60), ["mono/apps/web"]);

        file(&home, "DEV/mono/apps/api/main.rs", 1);
        assert!(selected(&home, 60).is_empty());

        fs::remove_file(home.join("DEV/mono/apps/api/main.rs")).unwrap();
        file(&home, "DEV/mono/.git/logs/HEAD", 1);
        assert!(selected(&home, 60).is_empty());
    }

    #[test]
    fn separa_la_cache_por_app_y_no_toca_sus_datos() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        file(&home, "Library/Caches/com.ejemplo.una/x", 0);
        file(&home, "Library/Caches/com.apple.Safari/x", 0);
        file(&home, "Library/Application Support/Otra/Default/Cache/x", 0);
        file(&home, "Library/Application Support/Otra/Default/Preferences", 0);
        file(&home, "Library/Application Support/Otra/Default/Historial", 0);

        let tree = scan::scan(&home, &Default::default());
        let found = find(&tree, &home, &home, false, true, &Processes::now());
        let caches = &found.junk[0].items;

        assert_eq!(caches.iter().map(|i| i.title.as_str()).collect::<Vec<_>>().len(), 2);
        let other = caches.iter().find(|i| i.title == "Otra").unwrap();
        assert_eq!(other.paths, [home.join("Library/Application Support/Otra/Default/Cache")]);
    }

    #[test]
    fn lee_las_salidas_de_docker_y_simctl() {
        let output = "Images\t5.3GB (40%)\nContainers\t1.2MB (100%)\nLocal Volumes\t9GB (90%)\nBuild Cache\t700MB\n";
        assert_eq!(docker_reclaimable(output), 6_000_000_000);
        let line = "    iPad Pro 13-inch (M5) (DF712C27-12E4-4EC5-B5B5-7375FC748792) (Shutdown) ";
        assert_eq!(simulator(line), Some(("iPad Pro 13-inch (M5)", "DF712C27-12E4-4EC5-B5B5-7375FC748792", "Shutdown")));
        assert_eq!(simulator("-- iOS 27.0 --"), None);
    }
}
