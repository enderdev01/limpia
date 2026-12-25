//! Recorre un disco en paralelo con `getattrlistbulk`: una llamada trae nombre, tamaño y fecha de muchos archivos.

use crate::rules;
use rayon::prelude::*;
use std::collections::HashSet;
use std::ffi::CString;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant, SystemTime};

/// Por debajo de esto no se guarda el detalle: se vuelve a leer al entrar, que es instantáneo.
const KEEP_BYTES: u64 = 1_000_000;
const FORMAT: &[u8] = b"limpia-2";
/// Un análisis guardado hace menos que esto se da por bueno al abrir la app.
const RECENT: Duration = Duration::from_secs(10 * 60);
/// Falta en el crate `libc`; valor de <sys/attr.h>.
const ATTR_CMN_ERROR: u32 = 0x2000_0000;
/// Falta en el crate `libc`; valor de <sys/stat.h>.
const EF_MAY_SHARE_BLOCKS: u64 = 1;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    pub name: Box<str>,
    pub bytes: u64,
    pub files: u32,
    /// Último cambio de un archivo propio, en segundos. No cuenta lo regenerable ni `.git`.
    pub newest: u32,
    pub is_dir: bool,
    /// Posición en `rules::ARTIFACTS` si la carpeta se puede volver a generar.
    pub artifact: Option<u8>,
    /// Carpetas y archivos grandes, de mayor a menor.
    pub children: Vec<Node>,
}

impl Node {
    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| &*c.name == name)
    }

    /// Busca por ruta relativa a este nodo.
    pub fn find(&self, relative: &Path) -> Option<&Node> {
        relative.iter().try_fold(self, |node, part| node.child(part.to_str()?))
    }

    /// Quita un nodo y descuenta su peso de todas las carpetas que lo contienen.
    pub fn remove(&mut self, relative: &Path) -> Option<Node> {
        let mut parts = relative.iter();
        let name = parts.next()?.to_str()?;
        let index = self.children.iter().position(|c| &*c.name == name)?;
        let rest = parts.as_path();
        let removed = if rest.as_os_str().is_empty() {
            self.children.remove(index)
        } else {
            let removed = self.children[index].remove(rest)?;
            self.children.sort_unstable_by_key(|c| std::cmp::Reverse(c.bytes));
            removed
        };
        self.bytes = self.bytes.saturating_sub(removed.bytes);
        self.files = self.files.saturating_sub(removed.files);
        Some(removed)
    }
}

/// Avance visible mientras se recorre. También sirve para cancelar.
#[derive(Default)]
pub struct Progress {
    pub bytes: AtomicU64,
    pub files: AtomicU64,
    pub denied: AtomicU64,
    pub cancel: AtomicBool,
    /// Enlaces duros y clones de APFS: ocupan el disco una vez, así que se cuentan una sola vez.
    shared: Mutex<HashSet<Shared>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Shared {
    Link(u64),
    Clone(u64),
}

pub fn scan(root: &Path, progress: &Progress) -> Node {
    let mut node = folder(root, progress, false, KEEP_BYTES);
    node.name = root.to_string_lossy().into();
    node
}

/// Árbol de una carpeta pequeña, que el escaneo general no guardó con detalle.
pub fn detail(path: &Path) -> Node {
    folder(path, &Progress::default(), false, 0)
}

/// Lo que hay directamente en una carpeta. El peso de las subcarpetas sale de `known` o, si son pequeñas, se mide ahora.
pub fn shallow(path: &Path, known: &Node) -> Vec<Node> {
    let entries = list(path).unwrap_or_default();
    entries
        .into_par_iter()
        .map(|entry| {
            if !entry.is_dir {
                return Node { name: entry.name, bytes: entry.bytes, files: 1, newest: entry.modified, ..Default::default() };
            }
            match known.child(&entry.name) {
                Some(node) => Node { children: Vec::new(), name: entry.name, ..*node },
                None if entry.mounted => Node { name: entry.name, is_dir: true, ..Default::default() },
                None => Node { children: Vec::new(), name: entry.name.clone(), ..detail(&path.join(&*entry.name)) },
            }
        })
        .collect()
}

fn folder(path: &Path, progress: &Progress, inside_artifact: bool, keep: u64) -> Node {
    let mut node = Node { is_dir: true, ..Default::default() };
    if progress.cancel.load(Relaxed) {
        return node;
    }
    let Some(entries) = list(path) else {
        progress.denied.fetch_add(1, Relaxed);
        return node;
    };

    let mut folders = Vec::new();
    for entry in entries {
        if entry.is_dir {
            if !entry.mounted {
                folders.push(entry.name);
            }
            continue;
        }
        let repeated = entry.shared.is_some_and(|key| !progress.shared.lock().unwrap().insert(key));
        let bytes = if repeated { 0 } else { entry.bytes };
        node.bytes += bytes;
        node.files += 1;
        if &*entry.name != ".DS_Store" {
            node.newest = node.newest.max(entry.modified);
        }
        if bytes >= keep {
            node.children.push(Node { name: entry.name, bytes, files: 1, newest: entry.modified, ..Default::default() });
        }
    }
    progress.bytes.fetch_add(node.bytes, Relaxed);
    progress.files.fetch_add(node.files as u64, Relaxed);

    let scanned: Vec<Node> = folders
        .into_par_iter()
        .map(|name| {
            let child = path.join(&*name);
            let artifact = if inside_artifact { None } else { rules::artifact(&child) };
            let mut node = folder(&child, progress, inside_artifact || artifact.is_some(), KEEP_BYTES);
            (node.name, node.artifact) = (name, artifact);
            node
        })
        .collect();

    for child in scanned {
        node.bytes += child.bytes;
        node.files += child.files;
        if child.artifact.is_none() && &*child.name != ".git" {
            node.newest = node.newest.max(child.newest);
        }
        if child.bytes >= keep {
            node.children.push(child);
        }
    }
    node.children.sort_unstable_by_key(|c| std::cmp::Reverse(c.bytes));
    node.children.shrink_to_fit();
    node
}

struct Entry {
    name: Box<str>,
    is_dir: bool,
    mounted: bool,
    bytes: u64,
    modified: u32,
    shared: Option<Shared>,
}

fn list(path: &Path) -> Option<Vec<Entry>> {
    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: `path` termina en NUL y el descriptor, si es válido, pasa a ser propiedad de `OwnedFd`.
    let fd = unsafe {
        let fd = libc::open(path.as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC);
        if fd < 0 {
            return None;
        }
        OwnedFd::from_raw_fd(fd)
    };
    let mut wanted = libc::attrlist {
        bitmapcount: libc::ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: libc::ATTR_CMN_RETURNED_ATTRS
            | ATTR_CMN_ERROR
            | libc::ATTR_CMN_NAME
            | libc::ATTR_CMN_OBJTYPE
            | libc::ATTR_CMN_MODTIME
            | libc::ATTR_CMN_FILEID,
        volattr: 0,
        dirattr: libc::ATTR_DIR_MOUNTSTATUS,
        fileattr: libc::ATTR_FILE_LINKCOUNT | libc::ATTR_FILE_ALLOCSIZE,
        // Con FSOPT_ATTR_CMN_EXTENDED este campo pide atributos ATTR_CMNEXT_*.
        forkattr: libc::ATTR_CMNEXT_CLONEID | libc::ATTR_CMNEXT_EXT_FLAGS,
    };
    let mut buffer = vec![0u8; 64 * 1024];
    let mut entries = Vec::new();
    loop {
        // SAFETY: el núcleo escribe como mucho `buffer.len()` bytes en `buffer`.
        let count = unsafe {
            libc::getattrlistbulk(
                fd.as_raw_fd(),
                (&raw mut wanted).cast(),
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                libc::FSOPT_ATTR_CMN_EXTENDED as u64,
            )
        };
        if count < 0 {
            return None;
        }
        if count == 0 {
            return Some(entries);
        }
        let mut rest = &buffer[..];
        for _ in 0..count {
            let length = u32::from_ne_bytes(rest[..4].try_into().unwrap()) as usize;
            entries.extend(parse(&rest[..length]));
            rest = &rest[length..];
        }
    }
}

/// Cada registro trae solo los atributos que el sistema de archivos conoce, en orden fijo.
fn parse(record: &[u8]) -> Option<Entry> {
    let u32_at = |at: usize| Some(u32::from_ne_bytes(record.get(at..at + 4)?.try_into().ok()?));
    let u64_at = |at: usize| Some(u64::from_ne_bytes(record.get(at..at + 8)?.try_into().ok()?));
    let (common, dir, file, extended) = (u32_at(4)?, u32_at(12)?, u32_at(16)?, u32_at(20)?);
    let mut at = 24;
    let mut entry = Entry { name: "".into(), is_dir: false, mounted: false, bytes: 0, modified: 0, shared: None };
    let mut id = 0;

    if common & ATTR_CMN_ERROR != 0 {
        at += 4;
    }
    if common & libc::ATTR_CMN_NAME != 0 {
        let start = at + u32_at(at)? as usize;
        let length = u32_at(at + 4)? as usize;
        entry.name = String::from_utf8_lossy(record.get(start..start + length - 1)?).into();
        at += 8;
    }
    if common & libc::ATTR_CMN_OBJTYPE != 0 {
        entry.is_dir = u32_at(at)? == 2;
        at += 4;
    }
    if common & libc::ATTR_CMN_MODTIME != 0 {
        entry.modified = u64_at(at)?.min(u32::MAX as u64) as u32;
        at += 16;
    }
    if common & libc::ATTR_CMN_FILEID != 0 {
        id = u64_at(at)?;
        at += 8;
    }
    if dir & libc::ATTR_DIR_MOUNTSTATUS != 0 {
        entry.mounted = u32_at(at)? != 0;
        at += 4;
    }
    if file & libc::ATTR_FILE_LINKCOUNT != 0 {
        entry.shared = (u32_at(at)? > 1).then_some(Shared::Link(id));
        at += 4;
    }
    if file & libc::ATTR_FILE_ALLOCSIZE != 0 {
        entry.bytes = u64_at(at)?;
        at += 8;
    }
    let mut clone = 0;
    if extended & libc::ATTR_CMNEXT_CLONEID != 0 {
        clone = u64_at(at)?;
        at += 8;
    }
    if extended & libc::ATTR_CMNEXT_EXT_FLAGS != 0 && u64_at(at)? & EF_MAY_SHARE_BLOCKS != 0 && clone != 0 {
        entry.shared = Some(Shared::Clone(clone));
    }
    (!entry.name.is_empty()).then_some(entry)
}

/// Guarda el último análisis para abrir la app al instante. Un archivo dañado o de otra versión se ignora.
pub fn save(tree: &Node, file: &Path) -> std::io::Result<()> {
    fn write(node: &Node, out: &mut Vec<u8>) {
        out.extend((node.name.len() as u16).to_le_bytes());
        out.extend(node.name.as_bytes());
        out.extend(node.bytes.to_le_bytes());
        out.extend(node.files.to_le_bytes());
        out.extend(node.newest.to_le_bytes());
        out.push(node.is_dir as u8);
        out.push(node.artifact.map_or(0, |kind| kind + 1));
        out.extend((node.children.len() as u32).to_le_bytes());
        node.children.iter().for_each(|child| write(child, out));
    }
    let mut out = FORMAT.to_vec();
    write(tree, &mut out);
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(file, out)
}

pub fn load(file: &Path) -> Option<Node> {
    fn take<const N: usize>(data: &mut &[u8]) -> Option<[u8; N]> {
        let (head, rest) = data.split_first_chunk::<N>()?;
        *data = rest;
        Some(*head)
    }
    fn read(data: &mut &[u8]) -> Option<Node> {
        let length = u16::from_le_bytes(take(data)?) as usize;
        let name = std::str::from_utf8(data.get(..length)?).ok()?.into();
        *data = &data[length..];
        let (bytes, files) = (u64::from_le_bytes(take(data)?), u32::from_le_bytes(take(data)?));
        let newest = u32::from_le_bytes(take(data)?);
        let [is_dir, kind] = take(data)?;
        let artifact = kind.checked_sub(1).filter(|&k| (k as usize) < rules::ARTIFACTS.len());
        let count = u32::from_le_bytes(take(data)?);
        let children = (0..count).map(|_| read(data)).collect::<Option<_>>()?;
        Some(Node { name, bytes, files, newest, is_dir: is_dir != 0, artifact, children })
    }
    read(&mut std::fs::read(file).ok()?.strip_prefix(FORMAT)?)
}

/// Cuándo se hizo el análisis guardado, si todavía vale sin volver a medir.
pub fn recent(file: &Path) -> Option<Instant> {
    let age = std::fs::metadata(file).ok()?.modified().ok()?.elapsed().ok()?;
    if age < RECENT { Instant::now().checked_sub(age) } else { None }
}

/// El análisis guardado sirve para abrir al instante, pero la próxima vez hay que volver a medir.
pub fn expire(file: &Path) {
    // Si no existe o no se puede escribir, no hay nada que invalidar.
    let _ = std::fs::File::options().write(true).open(file).and_then(|f| f.set_modified(SystemTime::UNIX_EPOCH));
}

/// Evita que leer iCloud descargue archivos que solo están en la nube.
pub fn never_download() {
    const IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES: i32 = 3;
    const IOPOL_SCOPE_PROCESS: i32 = 0;
    const IOPOL_MATERIALIZE_DATALESS_FILES_OFF: i32 = 1;
    unsafe extern "C" {
        fn setiopolicy_np(kind: i32, scope: i32, policy: i32) -> i32;
    }
    // SAFETY: solo cambia una política de este proceso.
    unsafe {
        setiopolicy_np(IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES, IOPOL_SCOPE_PROCESS, IOPOL_MATERIALIZE_DATALESS_FILES_OFF);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Disk {
    pub name: String,
    pub mount: PathBuf,
    pub total: u64,
    pub free: u64,
}

/// Discos que el Finder muestra: el de arranque y los que tengas conectados.
pub fn disks() -> Vec<Disk> {
    let mut found: Vec<Disk> = std::fs::read_dir("/Volumes")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            // El de arranque aparece en /Volumes como enlace a «/».
            let mount = entry.path().canonicalize().ok()?;
            let (total, free) = capacity(&mount)?;
            // El Finder oculta los discos internos, como Recovery.
            let hidden = volume(&mount)?.f_flags & libc::MNT_DONTBROWSE as u32 != 0;
            let shown = mount == Path::new("/") || (mount.starts_with("/Volumes") && !hidden);
            shown.then(|| Disk { name: entry.file_name().to_string_lossy().into_owned(), mount, total, free })
        })
        .collect();
    found.sort_by_key(|d| d.mount != Path::new("/"));
    found
}

/// Bytes totales y libres.
pub fn capacity(mount: &Path) -> Option<(u64, u64)> {
    let info = volume(mount)?;
    let block = info.f_bsize as u64;
    Some((info.f_blocks * block, info.f_bavail * block))
}

fn volume(mount: &Path) -> Option<libc::statfs> {
    let path = CString::new(mount.as_os_str().as_bytes()).ok()?;
    // SAFETY: `statfs` rellena la estructura completa cuando devuelve 0.
    unsafe {
        let mut info: libc::statfs = std::mem::zeroed();
        (libc::statfs(path.as_ptr(), &mut info) == 0).then_some(info)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn mide_igual_que_du_y_cuenta_una_vez_los_enlaces_duros() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("a/b")).unwrap();
        fs::write(dir.path().join("a/grande"), vec![1u8; 3_000_000]).unwrap();
        fs::write(dir.path().join("a/b/mediano"), vec![1u8; 1_500_000]).unwrap();
        fs::write(dir.path().join("a/b/日本-🚀"), vec![1u8; 10]).unwrap();
        fs::hard_link(dir.path().join("a/grande"), dir.path().join("a/b/copia")).unwrap();

        let node = scan(dir.path(), &Progress::default());
        let du = std::process::Command::new("/usr/bin/du").arg("-sk").arg(dir.path()).output().unwrap();
        let expected: u64 = String::from_utf8(du.stdout).unwrap().split_whitespace().next().unwrap().parse::<u64>().unwrap() * 1024;

        assert_eq!(node.bytes, expected);
        assert_eq!(node.files, 4);
        assert!(detail(&dir.path().join("a/b")).child("日本-🚀").is_some());
    }

    #[test]
    fn cuenta_una_vez_los_clones() {
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("original");
        fs::write(&original, vec![1u8; 3_000_000]).unwrap();
        let alone = scan(dir.path(), &Progress::default()).bytes;
        for name in ["clon", "otro"] {
            let status = std::process::Command::new("/bin/cp").arg("-c").arg(&original).arg(dir.path().join(name)).status().unwrap();
            assert!(status.success());
        }
        fs::hard_link(dir.path().join("clon"), dir.path().join("enlace")).unwrap();
        // Mismo contenido, pero escrito aparte: ocupa su propio espacio.
        fs::write(dir.path().join("aparte"), vec![1u8; 3_000_000]).unwrap();

        let node = scan(dir.path(), &Progress::default());

        assert_eq!(node.bytes, alone * 2);
        assert_eq!(node.files, 5);
    }

    #[test]
    #[ignore = "manual: necesita un disco montado"]
    fn discos_conectados() {
        println!("{:#?}", disks());
    }

    #[test]
    fn guarda_y_recupera_el_analisis() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("añ/b")).unwrap();
        fs::write(dir.path().join("añ/b/x"), vec![1u8; 2_000_000]).unwrap();
        let tree = scan(dir.path(), &Progress::default());
        let file = dir.path().join("cache/disco.bin");

        save(&tree, &file).unwrap();
        assert_eq!(load(&file), Some(tree));

        let mut damaged = fs::read(&file).unwrap();
        damaged.truncate(damaged.len() - 5);
        fs::write(&file, damaged).unwrap();
        assert_eq!(load(&file), None);
    }

    #[test]
    fn un_analisis_guardado_caduca() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("disco.bin");
        assert!(recent(&file).is_none());
        save(&Node::default(), &file).unwrap();
        let changed = |to: SystemTime| fs::File::options().write(true).open(&file).unwrap().set_modified(to).unwrap();

        assert!(recent(&file).is_some());
        changed(SystemTime::now() - RECENT);
        assert!(recent(&file).is_none());
        // Con el reloj atrasado después de guardar no se sabe la edad: se vuelve a medir.
        changed(SystemTime::now() + RECENT);
        assert!(recent(&file).is_none());
        changed(SystemTime::now());
        expire(&file);
        assert!(recent(&file).is_none() && load(&file).is_some());
    }

    #[test]
    fn quitar_descuenta_en_toda_la_ruta() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("a/b")).unwrap();
        fs::write(dir.path().join("a/b/x"), vec![1u8; 2_000_000]).unwrap();
        fs::write(dir.path().join("a/y"), vec![1u8; 4_000_000]).unwrap();
        let mut node = scan(dir.path(), &Progress::default());
        let before = node.bytes;

        let removed = node.remove(Path::new("a/b")).unwrap();

        assert_eq!(node.bytes, before - removed.bytes);
        assert_eq!(node.find(Path::new("a")).unwrap().files, 1);
        assert!(node.find(Path::new("a/b")).is_none());
        assert!(node.remove(Path::new("a/no-existe")).is_none());
    }

    #[test]
    fn lo_regenerable_no_cuenta_como_actividad() {
        let dir = tempfile::tempdir().unwrap();
        let web = dir.path().join("web");
        fs::create_dir_all(web.join("node_modules/a")).unwrap();
        fs::write(web.join("package.json"), "{}").unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(90 * 86_400);
        fs::File::options().write(true).open(web.join("package.json")).unwrap().set_modified(old).unwrap();
        fs::write(web.join("node_modules/a/index.js"), vec![1u8; 2_000_000]).unwrap();

        let node = scan(dir.path(), &Progress::default());
        let web = node.child("web").unwrap();

        assert!(web.child("node_modules").unwrap().artifact.is_some());
        assert_eq!(web.newest as u64, old.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs());
    }
}
